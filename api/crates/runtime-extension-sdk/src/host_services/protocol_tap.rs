use crate::{
    HostServiceError, MultiplexEmitter, MultiplexError, MultiplexHostService, ProtocolTapRequest,
    ProtocolTapResponse, ProtocolTapSubscription,
};
use serde::Deserialize;

#[derive(Debug, thiserror::Error)]
pub enum ProtocolTapClientError {
    #[error(transparent)]
    Transport(#[from] MultiplexError),
    #[error(transparent)]
    Host(#[from] HostServiceError),
    #[error("invalid protocol tap response")]
    InvalidResponse,
}

#[derive(Clone)]
pub struct ProtocolTapClient(MultiplexEmitter);

#[derive(Deserialize)]
#[serde(untagged, deny_unknown_fields)]
enum Envelope {
    Result { result: ProtocolTapResponse },
    Error { error: HostServiceError },
}

impl ProtocolTapClient {
    pub fn new(emitter: MultiplexEmitter) -> Self {
        Self(emitter)
    }

    /// Pass None to explicitly unsubscribe this managed installation.
    pub async fn set_subscription(
        &self,
        subscription: Option<ProtocolTapSubscription>,
    ) -> Result<ProtocolTapResponse, ProtocolTapClientError> {
        self.execute(ProtocolTapRequest::SetSubscription { subscription })
            .await
    }

    pub async fn get_subscription(&self) -> Result<ProtocolTapResponse, ProtocolTapClientError> {
        self.execute(ProtocolTapRequest::GetSubscription {}).await
    }

    async fn execute(
        &self,
        request: ProtocolTapRequest,
    ) -> Result<ProtocolTapResponse, ProtocolTapClientError> {
        let request =
            serde_json::to_value(request).map_err(|_| ProtocolTapClientError::InvalidResponse)?;
        let response = self
            .0
            .callback(MultiplexHostService::ProtocolTapV1, request)
            .await?;
        match serde_json::from_value(response)
            .map_err(|_| ProtocolTapClientError::InvalidResponse)?
        {
            Envelope::Result { result } => Ok(result),
            Envelope::Error { error } => Err(error.into()),
        }
    }
}

#[cfg(test)]
#[path = "../_tests/host_services/protocol_tap_client.rs"]
mod tests;
