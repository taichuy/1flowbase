use super::{invalid, process::ManagedChild, LoadedManagedBinding};
use crate::plugin_scope::PluginScopeLease;
use extension_contracts::{
    provider_contract::ProviderRuntimeError, CapabilityStdioError, CapabilityStdioRequest,
    CapabilityStdioResponse,
};
use extension_package_runtime::{FrameworkResult, PluginFrameworkError};
use serde_json::Value;
use std::path::Path;
use std::{process::Stdio, sync::Arc};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
const MAX_OUTPUT_BYTES: u64 = extension_contracts::CAPABILITY_STDIO_FRAME_BYTES;
pub(super) async fn exchange(
    binding: &LoadedManagedBinding,
    request: &CapabilityStdioRequest,
    lease: Arc<PluginScopeLease>,
) -> FrameworkResult<Value> {
    let payload =
        serde_json::to_vec(request).map_err(|_| invalid("managed capability cannot be encoded"))?;
    if payload.len() > MAX_OUTPUT_BYTES as usize {
        return Err(invalid("managed capability request exceeds frame limit"));
    }
    let child = crate::worker_supervisor::spawn_worker(crate::worker_supervisor::WorkerSpawnSpec {
        executable: &binding.runtime_executable,
        protocol: binding.protocol.as_str(),
        memory_bytes: binding.limits.memory_bytes,
        stderr: Stdio::piped(),
        args: &[],
    })
    .map_err(|_| invalid("managed capability worker could not start"))?;
    let mut owner = ManagedChild::new(child, lease);
    let child = owner.child();
    let mut stdin = child
        .stdin
        .take()
        .ok_or_else(|| invalid("managed capability stdin unavailable"))?;
    let stdout = child
        .stdout
        .take()
        .ok_or_else(|| invalid("managed capability stdout unavailable"))?;
    let stderr = child
        .stderr
        .take()
        .ok_or_else(|| invalid("managed capability stderr unavailable"))?;
    let write = async move {
        stdin.write_all(&payload).await?;
        stdin.shutdown().await
    };
    async fn read(stream: impl tokio::io::AsyncRead + Unpin) -> std::io::Result<Vec<u8>> {
        let mut bytes = Vec::new();
        stream
            .take(MAX_OUTPUT_BYTES + 1)
            .read_to_end(&mut bytes)
            .await?;
        if bytes.len() > MAX_OUTPUT_BYTES as usize {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "managed capability output exceeds frame limit",
            ));
        }
        Ok(bytes)
    }
    let (_, stdout, stderr, status) =
        tokio::try_join!(write, read(stdout), read(stderr), child.wait())
            .map_err(|_| invalid("managed capability exchange failed or exceeded output limit"))?;
    if !status.success() {
        return Err(invalid("managed capability worker exited unsuccessfully"));
    }
    parse_stdio_response(&binding.runtime_executable, &stdout, &stderr)
}

fn parse_stdio_response(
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
