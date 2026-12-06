use crate::{MultiplexEmitter, MultiplexError, MultiplexHostService};
use extension_contracts::{
    AuthenticationExchangeError, AuthenticationExchangeRequest, AuthenticationExchangeResponse,
};
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum AuthenticationExchangeClientError {
    #[error(transparent)]
    Transport(#[from] MultiplexError),
    #[error(transparent)]
    Host(#[from] AuthenticationExchangeError),
    #[error("invalid authentication exchange host response")]
    InvalidResponse,
}
#[derive(Clone)]
pub struct AuthenticationExchangeClient {
    emitter: MultiplexEmitter,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ResponseEnvelope {
    result: Option<AuthenticationExchangeResponse>,
    error: Option<AuthenticationExchangeError>,
}
impl AuthenticationExchangeClient {
    pub fn new(emitter: MultiplexEmitter) -> Self {
        Self { emitter }
    }
    pub async fn execute(
        &self,
        request: AuthenticationExchangeRequest,
    ) -> Result<AuthenticationExchangeResponse, AuthenticationExchangeClientError> {
        let request = serde_json::to_value(request)
            .map_err(|_| AuthenticationExchangeClientError::InvalidResponse)?;
        let response = self
            .emitter
            .callback(MultiplexHostService::AuthenticationExchangeV1, request)
            .await?;
        let response: ResponseEnvelope = serde_json::from_value(response)
            .map_err(|_| AuthenticationExchangeClientError::InvalidResponse)?;
        match (response.result, response.error) {
            (Some(result), None) => Ok(result),
            (None, Some(error)) => Err(error.into()),
            _ => Err(AuthenticationExchangeClientError::InvalidResponse),
        }
    }
}
