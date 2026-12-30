use std::process::Stdio;

use extension_contracts::{
    ManagedEventHostFrame, ManagedEventOutcome, ManagedEventWorkerFrame,
    MANAGED_EVENT_MAX_FRAME_BYTES,
};
use extension_package_runtime::FrameworkResult;

use super::{invalid, LoadedManagedBinding};

/// Isolated additive wire family. Provider/capability stdout parsing is intentionally not involved.
pub(super) async fn exchange(
    binding: &LoadedManagedBinding,
    frame: &ManagedEventHostFrame,
    payload: Vec<u8>,
    lease: std::sync::Arc<crate::plugin_scope::PluginScopeLease>,
) -> FrameworkResult<ManagedEventOutcome> {
    let output = super::process::spawn(binding, Stdio::null(), "event")?
        .exchange(
            &payload,
            Some(MANAGED_EVENT_MAX_FRAME_BYTES as u64),
            Some(lease),
        )
        .await
        .map_err(|_| invalid("managed event worker exchange failed"))?;
    let response: ManagedEventWorkerFrame = serde_json::from_slice(&output.stdout)
        .map_err(|_| invalid("managed event response is malformed"))?;
    response
        .validate_for(frame)
        .map_err(|error| invalid(&error.to_string()))?;
    if !matches!(response.result, ManagedEventOutcome::Failed { .. }) {
        output
            .completion
            .map_err(|_| invalid("managed event worker exited unsuccessfully"))?;
    }
    Ok(response.result)
}
