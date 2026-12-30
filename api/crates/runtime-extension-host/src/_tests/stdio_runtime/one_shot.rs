use crate::{
    capability_stdio, data_source_stdio, stdio_runtime,
    worker_supervisor::{spawn_worker, WorkerSpawnSpec},
};
use extension_package_runtime::{
    data_source_contract::{DataSourceStdioMethod, DataSourceStdioRequest},
    error::PluginFrameworkError,
    provider_contract::{ProviderStdioMethod, ProviderStdioRequest},
    PluginRuntimeLimits,
};
use serde_json::json;
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::time::timeout;

struct Script(PathBuf);
impl Script {
    fn new(body: &str) -> Self {
        let dir = std::env::temp_dir().join(uuid::Uuid::now_v7().to_string());
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("worker");
        super::write_executable_fixture(&path, format!("#!/bin/sh\n{body}\n").as_bytes(), 0o700);
        Self(path)
    }
}
impl Drop for Script {
    fn drop(&mut self) {
        std::fs::remove_dir_all(self.0.parent().unwrap()).unwrap();
    }
}

fn large_request() -> capability_stdio::CapabilityStdioRequest {
    capability_stdio::CapabilityStdioRequest {
        method: capability_stdio::CapabilityStdioMethod::ValidateConfig,
        input: json!("x".repeat(2 << 20)),
    }
}

#[tokio::test]
async fn drains_both_outputs_before_worker_consumes_large_eof_request() {
    let request = large_request();
    let len = serde_json::to_vec(&request).unwrap().len();
    let script = Script::new(&format!(
        r#"head -c 2097152 /dev/zero | tr '\000' ' '
 head -c 2097152 /dev/zero >&2
 test "$(wc -c)" -eq {len} || exit 7
 echo '{{"ok":true,"result":42}}'"#
    ));
    let value = timeout(
        Duration::from_secs(8),
        capability_stdio::call_executable(&script.0, &request, &Default::default()),
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(value, json!(42));
}

#[tokio::test]
async fn blocked_write_deadline_and_cancellation_reap_the_worker() {
    for cancel in [false, true] {
        let script = Script::new(r#"echo $$ > "$0.pid"; exec sleep 30"#);
        let request = large_request();
        let limits = PluginRuntimeLimits {
            timeout_ms: Some(if cancel { 20000 } else { 1000 }),
            ..Default::default()
        };
        let mut call = Box::pin(capability_stdio::call_executable(
            &script.0, &request, &limits,
        ));
        let pid = timeout(Duration::from_secs(4), async {
            loop {
                tokio::select! {
                    result = &mut call => panic!("unexpected completion: {result:?}"),
                    _ = tokio::time::sleep(Duration::from_millis(10)) => {}
                }
                if let Some(pid) = std::fs::read_to_string(script.0.with_extension("pid"))
                    .ok()
                    .and_then(|s| s.trim().parse::<i32>().ok())
                {
                    break pid;
                }
            }
        })
        .await
        .unwrap();
        if !cancel {
            assert!(timeout(Duration::from_secs(4), &mut call)
                .await
                .unwrap()
                .unwrap_err()
                .to_string()
                .contains("timed out"));
        }
        drop(call);
        timeout(Duration::from_secs(3), async {
            while unsafe { libc::kill(pid, 0) } == 0 {
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
    }
}

#[tokio::test]
async fn early_rejection_survives_broken_stdin_and_nonzero_exit() {
    let script = Script::new(
        r#"exec 0<&-
    echo '{"ok":false,"error":{"message":"early rejection","provider_summary":"upstream"}}'
    exit 4"#,
    );
    let error = capability_stdio::call_executable(&script.0, &large_request(), &Default::default())
        .await
        .unwrap_err();
    let PluginFrameworkError::RuntimeContract { error } = error else {
        panic!("lost early rejection")
    };
    assert_eq!(error.message, "early rejection");
    assert_eq!(error.provider_summary.as_deref(), Some("upstream"));
}

#[tokio::test]
async fn deadline_includes_exit_after_both_pipes_close() {
    let script =
        Script::new(r#"cat >/dev/null; echo '{"ok":true}'; exec 1>&- 2>&-; exec sleep 30"#);
    let limits = PluginRuntimeLimits {
        timeout_ms: Some(1000),
        ..Default::default()
    };
    let error = timeout(
        Duration::from_secs(5),
        capability_stdio::call_executable(&script.0, &large_request(), &limits),
    )
    .await
    .unwrap()
    .unwrap_err();
    assert!(error.to_string().contains("timed out"));
}

#[tokio::test]
async fn nonzero_exit_cannot_confirm_success_but_preserves_provider_error() {
    for reply in [
        r#"{"ok":true,"result":42}"#,
        r#"{"ok":false,"error":{"kind":"rate_limited","message":"original","provider_details":{"status":429}}}"#,
    ] {
        let script = Script::new(&format!(
            "IFS= read -r request || exit 2; echo '{reply}'; exit 3"
        ));
        let error = stdio_runtime::call_executable(
            &script.0,
            &ProviderStdioRequest {
                method: ProviderStdioMethod::Invoke,
                input: json!({}),
            },
            &Default::default(),
        )
        .await
        .unwrap_err();
        if reply.contains("original") {
            let PluginFrameworkError::RuntimeContract { error } = error else {
                panic!("lost provider error")
            };
            assert_eq!(error.provider_details, Some(json!({"status":429})));
        }
    }
}

#[tokio::test]
async fn dispatched_sql_requires_confirmation_and_never_replays() {
    for (reply, status, expected) in [
        (r#"{"ok":true}"#, 7, "outcome_unknown"),
        ("", 0, "outcome_unknown"),
        ("{", 0, "outcome_unknown"),
        (
            r#"{"ok":false,"error":{"message":"denied","code":"rejected"}}"#,
            7,
            "rejected",
        ),
    ] {
        let script = Script::new(&format!(
            "cat >/dev/null; echo x >> \"$0.calls\"; echo '{reply}'; exit {status}"
        ));
        let error = data_source_stdio::call_executable(
            &script.0,
            &DataSourceStdioRequest {
                method: DataSourceStdioMethod::ExecuteSql,
                input: json!({}),
            },
            &Default::default(),
        )
        .await
        .unwrap_err();
        let PluginFrameworkError::RuntimeContract { error } = error else {
            panic!("missing SQL outcome")
        };
        assert_eq!(error.provider_details.unwrap()["code"], expected);
        assert_eq!(
            std::fs::read_to_string(script.0.with_extension("calls")).unwrap(),
            "x\n"
        );
    }
}

#[tokio::test]
async fn per_pipe_frame_limit_is_inclusive_and_stderr_can_be_null() {
    for (body, stderr, ok) in [
        ("printf abcd; printf abcd >&2", Stdio::piped(), true),
        ("printf abcde", Stdio::null(), false),
        ("printf abcde >&2", Stdio::piped(), false),
        ("printf abcd", Stdio::null(), true),
    ] {
        let child = spawn_worker(WorkerSpawnSpec {
            executable: Path::new("/bin/sh"),
            protocol: "stdio_json",
            memory_bytes: None,
            stderr,
            args: &["-c".as_ref(), body.as_ref()],
        })
        .unwrap();
        let output = child.exchange(&[], Some(4), None).await;
        assert_eq!(output.is_ok(), ok);
    }
}

#[tokio::test]
async fn overflow_keeps_managed_permit_until_reap() {
    use std::sync::Arc;
    let budget = Arc::new(tokio::sync::Semaphore::new(1));
    let scope = crate::plugin_scope::PluginScope::managed(1, budget.clone());
    let lease = Arc::new(scope.admit().unwrap());
    let worker = spawn_worker(WorkerSpawnSpec {
        executable: Path::new("/bin/sh"),
        protocol: "stdio_json",
        memory_bytes: None,
        stderr: Stdio::null(),
        args: &["-c".as_ref(), "printf abcde; exec sleep 30".as_ref()],
    })
    .unwrap();
    let pid = worker.id().unwrap() as i32;
    let result = timeout(
        Duration::from_secs(4),
        worker.exchange(&[], Some(4), Some(lease)),
    )
    .await
    .unwrap();
    assert!(matches!(result,Err(error) if error.kind()==std::io::ErrorKind::InvalidData));
    // Current-thread runtime: the cleanup task cannot run until this test yields.
    assert_eq!(budget.available_permits(), 0);
    let _permit = timeout(Duration::from_secs(4), budget.acquire())
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unsafe { libc::kill(pid, 0) }, -1);
    assert_eq!(
        std::io::Error::last_os_error().raw_os_error(),
        Some(libc::ESRCH)
    );
}
