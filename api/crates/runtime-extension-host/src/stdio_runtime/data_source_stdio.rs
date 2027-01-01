use std::path::Path;

use extension_package_runtime::{
    data_source_contract::{DataSourceStdioError, DataSourceStdioRequest, DataSourceStdioResponse},
    error::{FrameworkResult, PluginFrameworkError},
    provider_contract::ProviderRuntimeError,
    PluginRuntimeLimits,
};
use serde_json::Value;

pub async fn call_executable(
    executable_path: &Path,
    request: &DataSourceStdioRequest,
    limits: &PluginRuntimeLimits,
) -> FrameworkResult<Value> {
    let payload = serde_json::to_vec(request)
        .map_err(|error| PluginFrameworkError::serialization(None, error.to_string()))?;
    let sql = request.method
        == extension_package_runtime::data_source_contract::DataSourceStdioMethod::ExecuteSql;
    let dispatched = |message| {
        if sql {
            outcome_unknown(message)
        } else {
            PluginFrameworkError::io(Some(executable_path), message)
        }
    };
    let output = crate::stdio_runtime::exchange_stdio(
        executable_path,
        limits,
        &payload,
        limits.timeout_ms.unwrap_or(30_000),
        || dispatched("data source runtime timed out".to_string()),
        dispatched,
    )
    .await?;
    let stdout = String::from_utf8_lossy(&output.stdout);
    if sql && matches!(stdout, std::borrow::Cow::Owned(_)) {
        return Err(outcome_unknown(
            "data source runtime returned invalid UTF-8".to_string(),
        ));
    }
    let stdout = stdout.trim();
    let stderr = String::from_utf8_lossy(&output.stderr).trim().to_string();
    if stdout.is_empty() {
        let message = if stderr.is_empty() {
            "data source runtime returned empty output".to_string()
        } else {
            stderr
        };
        if sql {
            return Err(dispatched(message));
        }
        return Err(PluginFrameworkError::runtime(
            ProviderRuntimeError::normalize("data_source_runtime", message, None),
        ));
    }
    let envelope = serde_json::from_str::<DataSourceStdioResponse>(stdout).map_err(|error| {
        if sql {
            dispatched(error.to_string())
        } else {
            PluginFrameworkError::serialization(Some(executable_path), error.to_string())
        }
    })?;
    if sql && envelope.ok == envelope.error.is_some() {
        return Err(dispatched(
            "data source runtime returned inconsistent ok/error fields".to_string(),
        ));
    }
    if envelope.ok {
        output
            .completion
            .map_err(|error| dispatched(error.to_string()))?;
        return Ok(envelope.result);
    }
    let error = envelope.error.unwrap_or_else(|| DataSourceStdioError {
        code: None,
        message: if stderr.is_empty() {
            "data source runtime execution failed".to_string()
        } else {
            stderr.clone()
        },
        detail: None,
        provider_summary: None,
    });
    let code = error.code.as_deref().unwrap_or("data_source_runtime");
    let mut runtime_error =
        ProviderRuntimeError::normalize(code, error.message, error.provider_summary.as_deref());
    if error.code.is_some() || error.detail.is_some() {
        runtime_error = runtime_error.with_provider_details(serde_json::json!({
            "code": error.code,
            "detail": error.detail,
        }));
    }
    Err(PluginFrameworkError::runtime(runtime_error))
}

fn outcome_unknown(message: String) -> PluginFrameworkError {
    PluginFrameworkError::runtime(
        ProviderRuntimeError::new(
            extension_package_runtime::provider_contract::ProviderRuntimeErrorKind::ProviderTransportUnavailable,
            message,
        )
        .with_provider_summary("outcome_unknown")
        .with_provider_details(serde_json::json!({ "code": "outcome_unknown" })),
    )
}

#[cfg(all(test, unix))]
mod tests {
    use std::{
        fs,
        path::{Path, PathBuf},
        time::{SystemTime, UNIX_EPOCH},
    };

    use extension_package_runtime::{
        data_source_contract::{DataSourceStdioMethod, DataSourceStdioRequest},
        PluginRuntimeLimits,
    };
    use serde_json::json;
    use tokio::time::{sleep, Duration};

    use super::call_executable;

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
                .join(format!("data-source-stdio-timeout-{nonce}"));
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
    async fn timeout_terminates_data_source_child_process() {
        let temp = TempRuntime::new();
        write_sleeping_runtime(&temp);
        let request = DataSourceStdioRequest {
            method: DataSourceStdioMethod::ValidateConfig,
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
            "timed out data source child process should be terminated"
        );
    }
}
