use super::{invalid, LoadedManagedBinding};
use crate::{
    capability_stdio::{parse_stdio_response, CapabilityStdioRequest},
    plugin_scope::PluginScopeLease,
};
use extension_package_runtime::FrameworkResult;
use serde_json::Value;
use std::{process::Stdio, sync::Arc};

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
    let output = super::process::spawn(binding, Stdio::piped(), "capability")?
        .exchange(&payload, Some(MAX_OUTPUT_BYTES), Some(lease))
        .await
        .map_err(|_| invalid("managed capability exchange failed or exceeded output limit"))?;
    let value = parse_stdio_response(&binding.runtime_executable, &output.stdout, &output.stderr)?;
    output
        .completion
        .map_err(|_| invalid("managed capability worker exited unsuccessfully"))?;
    Ok(value)
}
