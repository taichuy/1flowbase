use super::*;
use extension_contracts::AuthenticationExchangeError;
use serde_json::{json, Value};

fn failure(code: &str) -> AuthenticationExchangeError {
    AuthenticationExchangeError {
        code: code.into(),
        redirect_path: "/sign-in?auth_error=external_auth_failed".into(),
    }
}
pub(super) async fn dispatch(context: Option<ProviderHostCallContext>, request: Value) -> Value {
    let result = async {
        let (binding, port) = context
            .and_then(|c| c.authentication_exchange)
            .ok_or_else(|| failure("authentication_exchange_not_granted"))?;
        let request = serde_json::from_value(request)
            .map_err(|_| failure("authentication_exchange_request_invalid"))?;
        let remaining = binding.deadline_unix_ms.saturating_sub(now_unix_ms());
        if remaining <= 0 {
            return Err(failure("authentication_exchange_deadline"));
        }
        let future = port.execute(&binding, request);
        if binding.deadline_unix_ms == i64::MAX {
            return future.await;
        }
        tokio::time::timeout(Duration::from_millis(remaining as u64), future)
            .await
            .map_err(|_| failure("authentication_exchange_deadline"))?
    }
    .await;
    match result {
        Ok(value) => json!({"result":value}),
        Err(error) => json!({"error":error}),
    }
}
