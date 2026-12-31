use std::process::Stdio;

use extension_contracts::{
    ManagedHookHostFrame, ManagedHookOutcome, ManagedHookWorkerFrame, MANAGED_HOOK_MAX_FRAME_BYTES,
};
use extension_package_runtime::FrameworkResult;

use super::{invalid, LoadedManagedBinding};

/// Isolated additive wire family. Provider/capability stdout parsing is intentionally not involved.
pub(super) async fn exchange(
    binding: &LoadedManagedBinding,
    frame: &HookFrame,
    payload: Vec<u8>,
    lease: std::sync::Arc<crate::plugin_scope::PluginScopeLease>,
) -> FrameworkResult<ManagedHookOutcome> {
    let output = super::process::spawn(binding, Stdio::null(), "hook")?
        .exchange(&payload, Some(frame.reply_limit() as u64), Some(lease))
        .await
        .map_err(|_| invalid("managed hook worker exchange failed"))?;
    let outcome = frame.decode_response(&output.stdout)?;
    if !matches!(
        outcome,
        ManagedHookOutcome::Failed { .. } | ManagedHookOutcome::Deny { .. }
    ) {
        output
            .completion
            .map_err(|_| invalid("managed hook worker exited unsuccessfully"))?;
    }
    Ok(outcome)
}

pub(super) enum HookFrame {
    LegacyCreate(ManagedHookHostFrame),
    Interface(extension_contracts::ManagedInterfaceHostFrame),
    InterfaceReference(extension_contracts::ManagedInterfaceReferenceHostFrame),
}
impl HookFrame {
    fn reply_limit(&self) -> usize {
        match self {
            Self::InterfaceReference(_) => extension_contracts::MANAGED_INTERFACE_MAX_REPLY_BYTES,
            _ => MANAGED_HOOK_MAX_FRAME_BYTES,
        }
    }
    fn request_limit(&self) -> usize {
        match self {
            Self::InterfaceReference(_) => extension_contracts::MANAGED_INTERFACE_MAX_REQUEST_BYTES,
            _ => MANAGED_HOOK_MAX_FRAME_BYTES,
        }
    }

    pub(super) fn encode(&self) -> FrameworkResult<Vec<u8>> {
        let bytes = match self {
            Self::LegacyCreate(frame) => {
                frame
                    .validate()
                    .map_err(|error| invalid(&error.to_string()))?;
                serde_json::to_vec(frame)
            }
            Self::Interface(frame) => {
                frame
                    .validate()
                    .map_err(|error| invalid(&error.to_string()))?;
                serde_json::to_vec(frame)
            }
            Self::InterfaceReference(frame) => {
                frame
                    .validate()
                    .map_err(|error| invalid(&error.to_string()))?;
                serde_json::to_vec(frame)
            }
        }
        .map_err(|_| invalid("managed hook frame cannot be encoded"))?;
        if bytes.len() > self.request_limit() {
            return Err(invalid("managed hook request exceeds frame limit"));
        }
        Ok(bytes)
    }
    fn decode_response(&self, bytes: &[u8]) -> FrameworkResult<ManagedHookOutcome> {
        if bytes.len() > self.reply_limit() {
            return Err(invalid("managed hook response exceeds frame limit"));
        }
        match self {
            Self::InterfaceReference(frame) => {
                let response: extension_contracts::ManagedInterfaceReferenceWorkerFrame =
                    serde_json::from_slice(bytes)
                        .map_err(|_| invalid("managed reference response is malformed"))?;
                response
                    .validate_for(frame)
                    .map_err(|error| invalid(&error.to_string()))?;
                Ok(response.outcome)
            }
            Self::LegacyCreate(frame) => {
                let response: ManagedHookWorkerFrame = serde_json::from_slice(bytes)
                    .map_err(|_| invalid("managed hook response is malformed"))?;
                response
                    .validate_for(frame)
                    .map_err(|error| invalid(&error.to_string()))?;
                Ok(response.outcome)
            }
            Self::Interface(frame) => {
                let response: extension_contracts::ManagedInterfaceWorkerFrame =
                    serde_json::from_slice(bytes)
                        .map_err(|_| invalid("managed interface response is malformed"))?;
                response
                    .validate_for(frame)
                    .map_err(|error| invalid(&error.to_string()))?;
                Ok(response.outcome)
            }
        }
    }
}
