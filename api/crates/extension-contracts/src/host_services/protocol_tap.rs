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
#[cfg(test)]
#[path = "_tests/protocol_tap.rs"]
mod tests;
