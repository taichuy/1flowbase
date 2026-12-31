//! Worker process boundary. Protocol owners retain their cancellation and drain semantics.
use crate::plugin_scope::PluginScopeLease;
use std::{
    env, fs, io,
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
    process::Stdio,
    sync::Arc,
};
use tokio::{
    io::{AsyncRead, AsyncReadExt, AsyncWriteExt},
    process::{Child, Command},
};

pub(crate) mod os_isolation;

pub(crate) struct WorkerSpawnSpec<'a> {
    pub executable: &'a Path,
    pub protocol: &'a str,
    pub memory_bytes: Option<u64>,
    pub stderr: Stdio,
    pub args: &'a [&'a std::ffi::OsStr],
}

#[derive(Debug)]
struct WorkerTemp(PathBuf);
impl WorkerTemp {
    fn create() -> io::Result<Self> {
        let dir = env::temp_dir().join(format!("flowbase-worker-{}", uuid::Uuid::now_v7()));
        let mut builder = fs::DirBuilder::new();
        #[cfg(unix)]
        {
            use std::os::unix::fs::DirBuilderExt;
            builder.mode(0o700);
        }
        builder.create(&dir)?;
        Ok(Self(dir))
    }
}
impl Drop for WorkerTemp {
    fn drop(&mut self) {
        if let Err(error) = fs::remove_dir_all(&self.0) {
            tracing::warn!(%error, "worker temporary directory cleanup failed");
        }
    }
}

#[derive(Debug)]
pub(crate) struct Worker {
    child: Child,
    _temp: WorkerTemp,
}
impl Deref for Worker {
    type Target = Child;
    fn deref(&self) -> &Child {
        &self.child
    }
}
impl DerefMut for Worker {
    fn deref_mut(&mut self) -> &mut Child {
        &mut self.child
    }
}

pub(crate) struct Exchange {
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    // Decode a protocol rejection first, but never accept success without this receipt.
    pub completion: io::Result<()>,
}

struct ReapGuard(Option<(Worker, Option<Arc<PluginScopeLease>>)>);
impl Drop for ReapGuard {
    fn drop(&mut self) {
        let Some((mut child, lease)) = self.0.take() else {
            return;
        };
        if let Err(error) = child.start_kill() {
            tracing::warn!(%error, "worker kill request failed; awaiting reap");
        }
        tokio::spawn(async move {
            if let Err(error) = child.wait().await {
                tracing::error!(%error, "worker reap failed; shutdown remains unfinished");
                // Never certify a managed scope as drained without exit evidence.
                std::mem::forget(lease);
            }
        });
    }
}

async fn drain(mut pipe: impl AsyncRead + Unpin, limit: Option<u64>) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    if let Some(limit) = limit {
        pipe.take(limit.saturating_add(1))
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() as u64 > limit {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "worker output exceeds frame limit",
            ));
        }
    } else {
        pipe.read_to_end(&mut bytes).await?;
    }
    Ok(bytes)
}

impl Worker {
    /// The caller's deadline encloses this entire future, including a blocked write.
    pub(crate) async fn exchange(
        self,
        payload: &[u8],
        limit: Option<u64>,
        lease: Option<Arc<PluginScopeLease>>,
    ) -> io::Result<Exchange> {
        let mut owner = ReapGuard(Some((self, lease)));
        let (child, _) = owner.0.as_mut().expect("armed one-shot worker");
        let mut stdin = child.stdin.take().expect("piped worker stdin");
        let stdout = child.stdout.take().expect("piped worker stdout");
        let stderr = child.stderr.take();
        // A worker may reject a request before consuming all of stdin. Drain its reply
        // even on EPIPE. Drop stdin at write completion to deliver EOF immediately.
        let write = async move {
            let result = stdin.write_all(payload).await;
            drop(stdin);
            Ok::<_, io::Error>(result)
        };
        let (written, stdout, stderr) =
            tokio::try_join!(write, drain(stdout, limit), async move {
                match stderr {
                    Some(pipe) => drain(pipe, limit).await,
                    None => Ok(Vec::new()),
                }
            })?;
        // Retain the unreaped group leader while descendants can still hold pipes.
        let exit = child.wait().await;
        if exit.is_ok() {
            owner.0.take();
        }
        let completion = written.and(exit).and_then(|status| {
            if status.success() {
                Ok(())
            } else {
                Err(io::Error::other(format!(
                    "worker exited unsuccessfully: {status}"
                )))
            }
        });
        Ok(Exchange {
            stdout,
            stderr,
            completion,
        })
    }
    #[cfg(unix)]
    fn kill_group(&self) -> io::Result<()> {
        // Never signal a cached PID after the owned child has been reaped.
        if let Some(id) = self.id() {
            if unsafe { libc::kill(-(id as libc::pid_t), libc::SIGKILL) } != 0 {
                let err = io::Error::last_os_error();
                if err.raw_os_error() != Some(libc::ESRCH) {
                    return Err(err);
                }
            }
        }
        Ok(())
    }
    pub(crate) fn start_kill(&mut self) -> io::Result<()> {
        #[cfg(unix)]
        self.kill_group()?;
        self.child.start_kill()
    }
    pub(crate) async fn kill(&mut self) -> io::Result<()> {
        self.start_kill()?;
        self.wait().await.map(|_| ())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        #[cfg(unix)]
        if let Err(error) = self.kill_group() {
            tracing::warn!(%error,"worker group termination failed");
        }
    }
}

pub(crate) fn spawn_worker(spec: WorkerSpawnSpec<'_>) -> io::Result<Worker> {
    let temp = WorkerTemp::create()?;
    let mut command = Command::new(spec.executable);
    command.env_clear();
    configure_environment(&mut command, &temp, |key| env::var_os(key))?;
    command
        .env("TMPDIR", &temp.0)
        .env("1FLOWBASE_WORKER_PROTOCOL", spec.protocol)
        .args(spec.args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(spec.stderr)
        .kill_on_drop(true);
    #[cfg(windows)]
    command.env("TMP", &temp.0).env("TEMP", &temp.0);
    #[cfg(unix)]
    {
        command.process_group(0);
        let limit = spec
            .memory_bytes
            .map(libc::rlim_t::try_from)
            .transpose()
            .map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "worker address space limit out of range",
                )
            })?;
        // Resolve the OnceLock before fork. The child only makes raw OS calls.
        let isolation = os_isolation::mode(os_isolation::runtime());
        if limit.is_some()
            || isolation == runtime_core::runtime_backend::OsIsolationMode::ProcessHardened
        {
            unsafe {
                command.pre_exec(move || os_isolation::apply(isolation, limit));
            }
        }
    }
    Ok(Worker {
        child: command.spawn()?,
        _temp: temp,
    })
}

#[cfg(test)]
#[test]
fn worker_env_is_private_and_proxy_policy_is_explicit() {
    let temp = WorkerTemp::create().unwrap();
    let second = WorkerTemp::create().unwrap();
    for (policy, expected) in [
        ("inherit", Some("http://proxy")),
        ("off", None),
        ("override", Some("http://override")),
    ] {
        let mut cmd = Command::new("unused");
        cmd.env_clear();
        configure_environment(&mut cmd, &temp, |key| match key {
            "API_WORKER_PROXY_POLICY" => Some(policy.into()),
            "HTTP_PROXY" | "https_proxy" => Some("http://proxy".into()),
            "API_WORKER_HTTP_PROXY" if policy == "override" => Some("http://override".into()),
            "HOME" | "PATH" | "API_DATABASE_URL" | "API_MASTER_KEY" | "TOKEN" => {
                Some("secret".into())
            }
            _ => None,
        })
        .unwrap();
        let values: std::collections::BTreeMap<_, _> = cmd
            .as_std()
            .get_envs()
            .filter_map(|(k, v)| Some((k.to_str()?, v?.to_str()?)))
            .collect();
        assert_eq!(values.get("HTTP_PROXY").copied(), expected);
        assert!(!values.values().any(|v| *v == "secret"));
        assert_eq!(Path::new(values["HOME"]), temp.0.join("home"));
        assert!(temp.0.join("home").is_dir());
        assert_ne!(temp.0, second.0);
        assert!(env::split_paths(values["PATH"]).any(|p| p.is_absolute() && p.is_dir()));
    }
}

fn configure_environment(
    command: &mut Command,
    temp: &WorkerTemp,
    lookup: impl Fn(&str) -> Option<std::ffi::OsString>,
) -> io::Result<()> {
    let home = temp.0.join("home");
    fs::create_dir_all(&home)?;
    command.env("HOME", &home);
    for key in ["LANG", "LC_ALL", "TZ", "SSL_CERT_FILE", "SSL_CERT_DIR"] {
        if let Some(value) = lookup(key) {
            command.env(key, value);
        }
    }
    // Explicit policy: inherit only network proxy keys (default), override only
    // from API_WORKER_* or disable. Unknown policy values fail closed.
    let policy = lookup("API_WORKER_PROXY_POLICY");
    let mode = policy
        .as_deref()
        .map(|s| s.to_str().unwrap_or("off"))
        .unwrap_or("inherit");
    if matches!(mode, "inherit" | "override") {
        for key in ["HTTP_PROXY", "HTTPS_PROXY", "ALL_PROXY", "NO_PROXY"] {
            let replacement = lookup(&format!("API_WORKER_{key}"));
            for spelling in [key.to_owned(), key.to_ascii_lowercase()] {
                let value = if mode == "inherit" {
                    lookup(&spelling)
                } else {
                    replacement.clone()
                };
                if let Some(value) = value.filter(|v| !v.is_empty()) {
                    command.env(spelling, value);
                }
            }
        }
    }
    // Never import the interactive PATH. Only administrator-selected absolute
    // tool directories may supplement OS-owned locations (e.g. a Node runtime).
    #[cfg(windows)]
    let mut dirs = {
        let root = PathBuf::from(
            env::var_os("SystemRoot").ok_or_else(|| io::Error::other("missing SystemRoot"))?,
        );
        if !root.is_absolute() {
            return Err(io::Error::other("invalid SystemRoot"));
        }
        command.env("SystemRoot", &root).env("USERPROFILE", &home);
        vec![root.join("System32"), root]
    };
    #[cfg(not(windows))]
    let mut dirs = vec![
        PathBuf::from("/usr/bin"),
        PathBuf::from("/bin"),
        PathBuf::from("/usr/sbin"),
        PathBuf::from("/sbin"),
        PathBuf::from("/usr/local/bin"),
    ];
    #[cfg(target_os = "macos")]
    dirs.push(PathBuf::from("/opt/homebrew/bin"));
    if let Some(paths) = lookup("API_WORKER_TOOL_DIRS") {
        for dir in env::split_paths(&paths) {
            if !dir.is_absolute() {
                return Err(io::Error::other("worker tool directories must be absolute"));
            }
            dirs.push(dir);
        }
    }
    command.env("PATH", env::join_paths(dirs).map_err(io::Error::other)?);
    Ok(())
}
