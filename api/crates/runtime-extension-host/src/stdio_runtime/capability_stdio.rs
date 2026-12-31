use std::path::Path;

pub(crate) use extension_contracts::{
    CapabilityStdioError, CapabilityStdioMethod, CapabilityStdioRequest, CapabilityStdioResponse,
};
use extension_package_runtime::{
    error::{FrameworkResult, PluginFrameworkError},
    provider_contract::ProviderRuntimeError,
    PluginRuntimeLimits,
};
use serde_json::Value;

pub async fn call_executable(
    executable_path: &Path,
    request: &CapabilityStdioRequest,
    limits: &PluginRuntimeLimits,
) -> FrameworkResult<Value> {
    let payload = serde_json::to_vec(request)
        .map_err(|error| PluginFrameworkError::serialization(None, error.to_string()))?;
    let output = crate::stdio_runtime::exchange_stdio(
        executable_path,
        limits,
        &payload,
        limits.timeout_ms.unwrap_or(30_000),
        || {
            PluginFrameworkError::runtime(ProviderRuntimeError::normalize(
                "capability_runtime",
                "capability runtime timed out",
                None,
            ))
        },
        |error| PluginFrameworkError::io(Some(executable_path), error),
    )
    .await?;
    let value = parse_stdio_response(executable_path, &output.stdout, &output.stderr)?;
    output
        .completion
        .map_err(|error| PluginFrameworkError::io(Some(executable_path), error.to_string()))?;
    Ok(value)
}

pub(crate) fn parse_stdio_response(
    executable_path: &Path,
    stdout: &[u8],
    stderr: &[u8],
) -> FrameworkResult<Value> {
    let stdout = String::from_utf8_lossy(stdout).trim().to_string();
    let stderr = String::from_utf8_lossy(stderr).trim().to_string();
    if stdout.is_empty() {
        return Err(PluginFrameworkError::runtime(
            ProviderRuntimeError::normalize(
                "capability_runtime",
                if stderr.is_empty() {
                    "capability runtime returned empty output"
                } else {
                    stderr.as_str()
                },
                None,
            ),
        ));
    }

    let envelope = serde_json::from_str::<CapabilityStdioResponse>(&stdout).map_err(|error| {
        PluginFrameworkError::serialization(Some(executable_path), error.to_string())
    })?;

    if envelope.ok {
        return Ok(envelope.result);
    }

    let error = envelope.error.unwrap_or_else(|| CapabilityStdioError {
        message: if stderr.is_empty() {
            "capability runtime execution failed".to_string()
        } else {
            stderr.clone()
        },
        provider_summary: None,
    });

    Err(PluginFrameworkError::runtime(
        ProviderRuntimeError::normalize(
            "capability_runtime",
            error.message,
            error.provider_summary.as_deref(),
        ),
    ))
}

#[cfg(all(test, unix))]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        time::{SystemTime, UNIX_EPOCH},
    };

    use extension_package_runtime::PluginRuntimeLimits;
    use serde_json::json;
    use tokio::time::{sleep, Duration};

    use super::{call_executable, CapabilityStdioMethod, CapabilityStdioRequest};

    struct TempRuntime {
        root: PathBuf,
    }

    impl TempRuntime {
        fn new() -> Self {
            let nonce = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("target/test-fixtures")
                .join(format!("capability-stdio-timeout-{nonce}"));
            fs::create_dir_all(&root).unwrap();
            Self { root }
        }

        fn script_path(&self) -> PathBuf {
            self.root.join("runtime.sh")
        }

        fn pid_path(&self) -> PathBuf {
            self.root.join("runtime.pid")
        }
    }

    impl Drop for TempRuntime {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    fn write_sleeping_runtime(temp: &TempRuntime) {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/_fixtures/timeout_runtime.sh");
        fs::hard_link(fixture, temp.script_path()).unwrap();
    }

    fn process_exists(pid: i32) -> bool {
        unsafe { libc::kill(pid, 0) == 0 }
    }

    async fn read_pid(path: &Path) -> i32 {
        for _ in 0..20 {
            if let Ok(raw) = fs::read_to_string(path) {
                return raw.trim().parse::<i32>().unwrap();
            }
            sleep(Duration::from_millis(10)).await;
        }
        panic!("runtime did not write pid file");
    }

    #[tokio::test]
    async fn timeout_terminates_capability_child_process() {
        let temp = TempRuntime::new();
        write_sleeping_runtime(&temp);
        let request = CapabilityStdioRequest {
            method: CapabilityStdioMethod::ValidateConfig,
            input: json!({}),
        };
        let limits = PluginRuntimeLimits {
            // Leave enough time for a loaded CI runner to schedule the shell and write its PID.
            timeout_ms: Some(1_000),
            ..Default::default()
        };

        let error = call_executable(&temp.script_path(), &request, &limits)
            .await
            .expect_err("sleeping runtime should time out");
        let pid = read_pid(&temp.pid_path()).await;
        sleep(Duration::from_millis(100)).await;

        assert!(error.to_string().contains("timed out"));
        assert!(
            !process_exists(pid),
            "timed out capability child process should be terminated"
        );
    }
}
