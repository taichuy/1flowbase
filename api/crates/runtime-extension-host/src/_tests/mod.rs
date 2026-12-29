mod conformance_echo;
mod managed_event_transport;
mod managed_hook_transport;
mod network_egress_runtime;
mod provider_stdio_streaming;
mod stdio_host_calls;

mod managed_capability_multiplex;

#[cfg(unix)]
mod executable_fixture;
#[cfg(unix)]
pub(crate) use executable_fixture::write_executable_fixture;

#[cfg(unix)]
#[tokio::test]
async fn worker_does_not_inherit_host_jemalloc_policy() {
    const TEST: &str = "_tests::worker_does_not_inherit_host_jemalloc_policy";
    const MARKER: &str = "FLOWBASE_TEST_JEMALLOC_PARENT";
    // Re-enter the test harness with a controlled parent environment; never mutate the shared
    // process environment while other tests are spawning workers.
    if std::env::var_os(MARKER).is_none() {
        let output = std::process::Command::new(std::env::current_exe().unwrap())
            .args(["--exact", TEST, "--nocapture"])
            .env(MARKER, "inherited")
            .env("FLOWBASE_CANARY_SECRET", "canary")
            .env("API_DATABASE_URL", "canary")
            .env("DATABASE_URL", "canary")
            .env("API_PROVIDER_SECRET_MASTER_KEY", "canary")
            .env("API_SYSTEM_BACKUP_PASSWORD", "canary")
            .env("_RJEM_MALLOC_CONF", "thp:never,background_thread:true")
            .output()
            .unwrap();
        assert!(
            output.status.success(),
            "{}\n{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        assert!(String::from_utf8_lossy(&output.stdout).contains("1 passed"));
        return;
    }

    assert!(std::env::var_os("_RJEM_MALLOC_CONF").is_some());
    let root = std::env::temp_dir().join(format!("flowbase-worker-env-{}", std::process::id()));
    std::fs::create_dir(&root).unwrap();
    let worker = root.join("worker");
    write_executable_fixture(&worker, br#"#!/bin/sh
cat >/dev/null || exit 1
if [ -n "${_RJEM_MALLOC_CONF+x}${FLOWBASE_TEST_JEMALLOC_PARENT+x}${FLOWBASE_CANARY_SECRET+x}${API_DATABASE_URL+x}${DATABASE_URL+x}${API_PROVIDER_SECRET_MASTER_KEY+x}${API_SYSTEM_BACKUP_PASSWORD+x}" ] || [ ! -d "$TMPDIR" ]; then
    printf '{"ok":true,"result":false}\n'
else
    printf '{"ok":true,"result":true}\n'
fi
"#, 0o700);
    let output =
        crate::worker_supervisor::spawn_worker(crate::worker_supervisor::WorkerSpawnSpec {
            executable: &worker,
            args: &[],
            protocol: "stdio_json",
            memory_bytes: None,
            stderr: std::process::Stdio::piped(),
        })
        .unwrap()
        .wait_with_output()
        .await
        .unwrap();
    std::fs::remove_dir_all(root).unwrap();
    assert!(output.status.success());
    let response: extension_contracts::CapabilityStdioResponse =
        serde_json::from_slice(&output.stdout).unwrap();
    assert!(response.ok);
    assert_eq!(response.result, serde_json::Value::Bool(true));
}

#[cfg(unix)]
#[tokio::test]
async fn worker_temporary_directories_are_private_and_scoped_to_the_handle() {
    use crate::worker_supervisor::{spawn_worker, WorkerSpawnSpec};
    use std::{os::unix::fs::PermissionsExt, path::Path, process::Stdio};
    let launch = || {
        spawn_worker(WorkerSpawnSpec {
            executable: Path::new("/bin/sh"),
            args: &["-c".as_ref(), "printf '%s' \"$TMPDIR\"".as_ref()],
            protocol: "stdio_json",
            memory_bytes: None,
            stderr: Stdio::piped(),
        })
        .unwrap()
    };
    async fn directory(worker: &mut crate::worker_supervisor::Worker) -> std::path::PathBuf {
        use tokio::io::AsyncReadExt;
        let mut dir = String::new();
        worker
            .stdout
            .take()
            .unwrap()
            .read_to_string(&mut dir)
            .await
            .unwrap();
        assert!(worker.wait().await.unwrap().success());
        let path = std::path::PathBuf::from(dir);
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        path
    }
    let (mut a, mut b) = (launch(), launch());
    let (left, right) = (directory(&mut a).await, directory(&mut b).await);
    assert_ne!(left, right);
    drop(a);
    assert!(!left.exists());
    assert!(right.is_dir());
    drop(b);
    assert!(!right.exists());
}

#[test]
fn available_primitives_alone_never_imply_a_sandbox() {
    use crate::worker_supervisor::os_isolation::mode;
    use runtime_core::runtime_backend::{OsIsolationCapabilities, OsIsolationMode};
    let mut caps = OsIsolationCapabilities {
        pdeathsig: true,
        landlock_abi: Some(1),
        seccomp_filter: true,
        rlimit_as: true,
        rlimit_nofile: true,
        ..Default::default()
    };
    for (nnp, core) in [(false, false), (true, false), (false, true)] {
        caps.no_new_privs = nnp;
        caps.rlimit_core = core;
        assert_eq!(mode(caps), OsIsolationMode::PortableEnvOnly);
    }
}

#[cfg(target_os = "linux")]
#[tokio::test]
async fn worker_launch_hardening_survives_exec_without_mutating_host() {
    use crate::worker_supervisor::{os_isolation, spawn_worker, WorkerSpawnSpec};
    use std::{path::Path, process::Stdio};

    fn host_core_limit() -> (libc::rlim_t, libc::rlim_t) {
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        assert_eq!(unsafe { libc::getrlimit(libc::RLIMIT_CORE, &mut limit) }, 0);
        (limit.rlim_cur, limit.rlim_max)
    }
    let host_nnp = || {
        let zero: libc::c_ulong = 0;
        unsafe { libc::prctl(libc::PR_GET_NO_NEW_PRIVS, zero, zero, zero, zero) }
    };
    let before = (host_core_limit(), host_nnp());
    let policy = os_isolation::runtime();
    assert!(policy.rlimit_core);
    assert_eq!(policy.no_new_privs, matches!(before.1, 0 | 1));
    let output = spawn_worker(WorkerSpawnSpec {
        executable: Path::new("/bin/sh"),
        args: &[
            "-c".as_ref(),
            r#"ulimit -Sc; ulimit -Hc
            if test -r /proc/self/status; then
                while read key value; do
                    if test "$key" = NoNewPrivs:; then echo "$value"; fi
                done < /proc/self/status
            fi"#
            .as_ref(),
        ],
        protocol: "stdio_json",
        memory_bytes: None,
        stderr: Stdio::piped(),
    })
    .unwrap()
    .wait_with_output()
    .await
    .unwrap();
    assert!(output.status.success());
    let stdout = String::from_utf8(output.stdout).unwrap();
    if policy.no_new_privs && policy.rlimit_core {
        assert!(stdout.starts_with("0\n0\n"), "{stdout:?}");
        if std::fs::read_to_string("/proc/self/status").is_ok_and(|s| s.contains("NoNewPrivs:")) {
            assert_eq!(stdout.lines().nth(2), Some("1"));
        }
    } else {
        assert_eq!(
            os_isolation::mode(policy),
            runtime_core::runtime_backend::OsIsolationMode::PortableEnvOnly
        );
    }
    assert_eq!(before, (host_core_limit(), host_nnp()));
}
