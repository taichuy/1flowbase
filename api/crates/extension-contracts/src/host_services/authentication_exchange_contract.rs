//! Worker assertions and the separate, host-owned invocation binding.
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{future::Future, pin::Pin};

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationExchangeRequest {
    pub subject_type: String,
    pub subject_value: String,
    pub issuer: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub realm: Option<String>,
    pub profile: Value,
    #[serde(default = "default_true")]
    pub registration_eligible: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub invitation_token: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub intent_ticket: Option<String>,
}
fn default_true() -> bool {
    true
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AuthenticationExchangeOutcomeKind {
    SignedIn,
    Bound,
    PasswordVerified,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AuthenticationExchangeResponse {
    pub outcome: AuthenticationExchangeOutcomeKind,
    pub redirect_path: String,
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, thiserror::Error)]
#[serde(deny_unknown_fields)]
#[error("{code}")]
pub struct AuthenticationExchangeError {
    pub code: String,
    pub redirect_path: String,
}
#[derive(Debug, Clone)]
pub struct AuthenticationExchangeBinding {
    pub installation_id: String,
    pub contribution_id: String,
    pub deadline_unix_ms: i64,
}
pub type AuthenticationExchangeFuture<'a> = Pin<
    Box<
        dyn Future<Output = Result<AuthenticationExchangeResponse, AuthenticationExchangeError>>
            + Send
            + 'a,
    >,
>;
pub trait AuthenticationExchangePort: Send + Sync {
    fn execute<'a>(
        &'a self,
        binding: &'a AuthenticationExchangeBinding,
        request: AuthenticationExchangeRequest,
    ) -> AuthenticationExchangeFuture<'a>;
}
impl std::fmt::Debug for dyn AuthenticationExchangePort {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("AuthenticationExchangePort")
    }
}
