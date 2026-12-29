//! Read-only protocol observation. The worker cannot supply installation or scope.
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

pub const PROTOCOL_TAP_V1: &str = "1flowbase.telemetry.protocol_tap/v1";
pub const PROTOCOL_TAP_READ: &str = "telemetry.protocol_tap.read";
pub const PROTOCOL_TAP_PAYLOAD: &str = "telemetry.protocol_tap.payload";
pub const TELEMETRY_SET_SUBSCRIPTION: &str = "telemetry.set_subscription";
pub const TELEMETRY_GET_SUBSCRIPTION: &str = "telemetry.get_subscription";
pub const TELEMETRY_INGEST_BATCH: &str = "telemetry.ingest_batch";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TapProtocol {
    Http,
    Mcp,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum TapMode {
    All,
    Allowlist,
    Denylist,
}

#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolTapSubscription {
    pub protocols: BTreeSet<TapProtocol>,
    pub mode: TapMode,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub source_types: BTreeSet<String>,
    #[serde(default, skip_serializing_if = "BTreeSet::is_empty")]
    pub source_ids: BTreeSet<String>,
    pub route_keys: BTreeSet<String>,
    pub capture_payload: bool,
    pub exclude_self: bool,
}
impl ProtocolTapSubscription {
    pub fn authorize(&self, grants: &[&str]) -> Result<(), crate::HostServiceError> {
        if !grants.contains(&PROTOCOL_TAP_READ)
            || (self.capture_payload && !grants.contains(&PROTOCOL_TAP_PAYLOAD))
        {
            return Err(crate::HostServiceError::new(
                "protocol_tap_permission_denied",
            ));
        }
        Ok(())
    }
}
/// Only subscription management travels from worker to host. The operation
/// discriminator is carried alongside the input fields on the callback wire.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "operation", deny_unknown_fields)]
pub enum ProtocolTapRequest {
    #[serde(rename = "telemetry.set_subscription")]
    SetSubscription {
        // Missing is invalid; only an explicit JSON null may unsubscribe.
        #[serde(deserialize_with = "Deserialize::deserialize")]
        subscription: Option<ProtocolTapSubscription>,
    },
    #[serde(rename = "telemetry.get_subscription")]
    GetSubscription {},
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolTapResponse {
    #[serde(deserialize_with = "Deserialize::deserialize")]
    pub subscription: Option<ProtocolTapSubscription>,
    pub targets: Vec<String>,
}

/// Additive host projection on each span. Never accepted as callback authority.
#[derive(Default, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct ProtocolTapEvent {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flow_run_id: Option<String>,
    #[serde(flatten)]
    pub fields: serde_json::Map<String, serde_json::Value>,
}

/// Input to the host-initiated managed operation TELEMETRY_INGEST_BATCH.
#[derive(Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProtocolTapIngestBatch {
    pub spans: Vec<serde_json::Value>,
    pub dropped_total: u64,
}

/// Host-only identity and declared permission ceiling, not live authority.
#[derive(Clone, Debug)]
pub struct ProtocolTapBinding {
    pub subject: crate::ManagedContributionSubject,
    pub publisher_namespace: String,
    pub plugin_code: String,
    pub plugin_version: String,
    pub can_capture_payload: bool,
    pub deadline_unix_ms: i64,
}

pub type ProtocolTapFuture<'a> = std::pin::Pin<
    Box<
        dyn std::future::Future<Output = Result<ProtocolTapResponse, crate::HostServiceError>>
            + Send
            + 'a,
    >,
>;

/// Implementations must check the live subject grants and deadline on each
/// request, including reads and unsubscribe, before accessing host state.
pub trait ProtocolTapPort: Send + Sync {
    fn execute<'a>(
        &'a self,
        binding: &'a ProtocolTapBinding,
        request: &'a ProtocolTapRequest,
    ) -> ProtocolTapFuture<'a>;
}

#[cfg(test)]
#[path = "_tests/protocol_tap.rs"]
mod tests;
