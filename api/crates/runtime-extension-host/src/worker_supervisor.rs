//! Worker process boundary. Protocol owners retain their cancellation and drain semantics.
use std::{
    env, fs, io,
    ops::{Deref, DerefMut},
    path::{Path, PathBuf},
    process::{Output, Stdio},
};
use tokio::{
    io::AsyncReadExt,
    process::{Child, Command},
};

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
impl Worker {
    // Keep the owner (and cancellation guard) alive while draining both pipes.
    pub(crate) async fn wait_with_output(mut self) -> io::Result<Output> {
        drop(self.stdin.take());
        let mut stdout = self.stdout.take().expect("piped worker stdout");
        let mut stderr = self.stderr.take().expect("piped worker stderr");
        let mut out = Vec::new();
        let mut err = Vec::new();
        let (status, _, _) = tokio::try_join!(
            self.wait(),
            stdout.read_to_end(&mut out),
            stderr.read_to_end(&mut err)
        )?;
        Ok(Output {
            status,
            stdout: out,
            stderr: err,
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
    for key in ["LANG", "LC_ALL", "TZ", "SSL_CERT_FILE", "SSL_CERT_DIR"] {
        if let Some(value) = env::var_os(key) {
            command.env(key, value);
        }
    }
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
        if let Some(bytes) = spec.memory_bytes {
            let limit = libc::rlim_t::try_from(bytes).map_err(|_| {
                io::Error::new(
                    io::ErrorKind::InvalidInput,
                    "worker address space limit out of range",
                )
            })?;
            // Only async-signal-safe operations are allowed between fork and exec.
            unsafe {
                command.pre_exec(move || {
                    let rlimit = libc::rlimit {
                        rlim_cur: limit,
                        rlim_max: limit,
                    };
                    if libc::setrlimit(libc::RLIMIT_AS, &rlimit) != 0 {
                        return Err(io::Error::last_os_error());
                    }
                    Ok(())
                });
            }
        }
    }
    Ok(Worker {
        child: command.spawn()?,
        _temp: temp,
    })
}
