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
    let result = crate::capability_stdio::call_executable(
        &worker,
        &extension_contracts::CapabilityStdioRequest {
            method: extension_contracts::CapabilityStdioMethod::Execute,
            input: serde_json::Value::Null,
        },
        &Default::default(),
    )
    .await;
    std::fs::remove_dir_all(root).unwrap();
    assert_eq!(result.unwrap(), serde_json::Value::Bool(true));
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
