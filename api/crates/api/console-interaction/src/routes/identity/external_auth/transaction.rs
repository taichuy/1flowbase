//! Short-lived, session-bound security intents; protocol state belongs to the worker.
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use control_plane::ports::CacheStore;
use rand::rngs::SysRng;
use rand_core::{Rng, UnwrapErr};
use serde::{Deserialize, Serialize};

use uuid::Uuid;

use crate::error_response::ApiError;

pub(super) const TTL_SECONDS: i64 = 600;

test_support_item! { pub(crate), [#[derive(Clone, Serialize, Deserialize)]
]
struct BindingIntent {
    pub actor_id: Uuid,
    pub session_hash: String,
}
}

test_support_item! { pub(crate), [#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
]
enum Purpose {
    #[default]
    Bind,
    PasswordSetup,
}
}

#[derive(Serialize, Deserialize)]
pub(super) struct Transaction {
    pub snapshot: super::exchange::Snapshot,
    pub expires_at_unix: i64,
    pub binding: BindingIntent,
    pub purpose: Purpose,
}
test_support_item! { pub(crate), []
fn random_token() -> String {
    let mut bytes = [0; 32];
    UnwrapErr(SysRng).fill_bytes(&mut bytes);
    URL_SAFE_NO_PAD.encode(bytes)
}
}

test_support_item! { pub(crate), []
fn digest(value: &str) -> String {
    control_plane::auth::hash_api_key_token(value)
}
}

pub(super) fn valid_token(value: &str) -> bool {
    value.len() == 43
        && value
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

pub(super) fn key(state: &str) -> String {
    format!("external-auth:intent:{}", digest(state))
}

test_support_item! { pub(super), []
fn denied() -> ApiError {
    control_plane::errors::ControlPlaneError::PermissionDenied("external_auth_invalid_state").into()
}
}

pub(super) async fn store(
    cache: &dyn CacheStore,
    state: &str,
    transaction: &Transaction,
) -> Result<(), ApiError> {
    if !cache
        .set_if_absent_json(
            &key(state),
            serde_json::to_value(transaction)?,
            Some(time::Duration::seconds(TTL_SECONDS)),
        )
        .await?
    {
        return Err(denied());
    }
    Ok(())
}

/// The atomic claim marker has a longer
/// TTL than the transaction and is shared by every server instance.
pub(super) async fn claim(
    cache: &dyn CacheStore,
    state: &str,
    now_unix: i64,
) -> Result<Transaction, ApiError> {
    if !valid_token(state) {
        return Err(denied());
    }
    let transaction: Transaction =
        serde_json::from_value(cache.get_json(&key(state)).await?.ok_or_else(denied)?)?;
    if transaction.expires_at_unix <= now_unix {
        return Err(denied());
    }
    if !cache
        .set_if_absent_json(
            &format!("{}:claimed", key(state)),
            serde_json::Value::Bool(true),
            Some(time::Duration::seconds(TTL_SECONDS * 2)),
        )
        .await?
    {
        return Err(denied());
    }
    cache.delete(&key(state)).await?;
    Ok(transaction)
}

pub(super) fn binding_matches(
    binding: &BindingIntent,
    session: &domain::SessionRecord,
    actor: &domain::ActorContext,
    now_unix: i64,
) -> bool {
    binding.actor_id == actor.user_id
        && binding.actor_id == session.user_id
        && binding.session_hash == digest(&session.session_id)
        && session.expires_at_unix > now_unix
}

#[cfg(test)]
#[path = "_tests/transaction_tests.rs"]
mod tests;
