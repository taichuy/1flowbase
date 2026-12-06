//! Instance-scoped public authentication and host-issued security intents.
pub mod interface;
test_support_item! { pub(crate), []
mod transaction;
}

use crate::{app_state::ApiState, error_response::ApiError, response::ApiSuccess};
use axum::{
    extract::State,
    http::{header, HeaderMap},
    response::{IntoResponse, Redirect, Response},
    Json,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use control_plane::ports::AuthRepository;
use domain::{LoginEntryRecord, VerifiedExternalIdentity};
use extension_contracts::{AuthenticationRequest, AuthenticationResponse};
use interface::{PublicInput, PublicOutput};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, sync::Arc};
use transaction::{BindingIntent, Transaction};
use uuid::Uuid;

test_support_item! { , [/// Finite UI vocabulary. Neither plugin reason text nor error strings can become
/// a query parameter; every redirect target below is a host-owned constant.
]
fn failure_redirect(error: &ApiError) -> &'static str {
    use control_plane::auth::WorkspacePolicyRejection;
    use control_plane::errors::ControlPlaneError as E;
    let policy = error
        .0
        .downcast_ref::<WorkspacePolicyRejection>()
        .and_then(|rejection| match rejection.code.as_str() {
            "registration_rejected" | "self_registration_disabled" => Some("registration_disabled"),
            "invitation_required" => Some("invitation_required"),
            "invitation_invalid" => Some("invitation_invalid"),
            "invitation_expired" => Some("invitation_expired"),
            "invitation_exhausted" | "invitation_max_uses_reached" => {
                Some("invitation_exhausted")
            }
            "invitation_revoked" => Some("invitation_revoked"),
            "invitation_email_mismatch" => Some("invitation_email_mismatch"),
            _ => None,
        });
    let code = policy.or_else(|| match error.0.downcast_ref::<E>() {
        Some(E::PermissionDenied("self_registration_disabled" | "registration_rejected")) => Some("registration_disabled"),
        Some(E::PermissionDenied("external_registration_ineligible")) => {
            Some("registration_ineligible")
        }
        Some(E::PermissionDenied("invitation_unsupported")) => Some("registration_disabled"),
        Some(E::InvalidInput("external_registration_email_required")) => Some("email_required"),
        Some(E::Conflict(
            "external_identity_already_bound" | "external_registration_identity_exists",
        )) => Some("identity_exists"),
        Some(E::PermissionDenied("external_identity_unlinked")) => Some("identity_unlinked"),
        Some(E::PermissionDenied("external_auth_invalid_state")) => Some("invalid_state"),
        Some(E::PermissionDenied("login_entry_disabled")) => Some("entry_unavailable"),
        Some(E::PermissionDenied("user_disabled")) => Some("user_disabled"),
        Some(E::NotAuthenticated) => Some("session_expired"),
        Some(
            E::PluginUnavailable
            | E::NotFound("auth_provider")
            | E::PermissionDenied("authentication_provider_changed"),
        ) => Some("provider_unavailable"),
        _ => None,
    });
    match code {
        Some("registration_disabled") => "/sign-in?auth_error=registration_disabled",
        Some("account_too_new") => "/sign-in?auth_error=account_too_new",
        Some("email_required") => "/sign-in?auth_error=email_required",
        Some("identity_exists") => "/sign-in?auth_error=identity_exists",
        Some("identity_unlinked") => "/sign-in?auth_error=identity_unlinked",
        Some("registration_ineligible") => "/sign-in?auth_error=registration_ineligible",
        Some("cancelled") => "/sign-in?auth_error=cancelled",
        Some("invalid_state") => "/sign-in?auth_error=invalid_state",
        Some("entry_unavailable") => "/sign-in?auth_error=entry_unavailable",
        Some("provider_unavailable") => "/sign-in?auth_error=provider_unavailable",
        Some("session_expired") => "/sign-in?auth_error=session_expired",
        Some("user_disabled") => "/sign-in?auth_error=user_disabled",
        Some("invitation_required") => "/sign-in?auth_error=invitation_required",
        Some("invitation_invalid") => "/sign-in?auth_error=invitation_invalid",
        Some("invitation_expired") => "/sign-in?auth_error=invitation_expired",
        Some("invitation_exhausted") => "/sign-in?auth_error=invitation_exhausted",
        Some("invitation_revoked") => "/sign-in?auth_error=invitation_revoked",
        Some("invitation_email_mismatch") => "/sign-in?auth_error=invitation_email_mismatch",
        _ => "/sign-in?auth_error=external_auth_failed",
    }
}
}

fn security_failure_redirect(error: &ApiError) -> &'static str {
    match failure_redirect(error) {
        "/sign-in?auth_error=identity_exists" => "/me/security?auth_error=identity_exists",
        "/sign-in?auth_error=provider_unavailable" => {
            "/me/security?auth_error=provider_unavailable"
        }
        "/sign-in?auth_error=invalid_state" => "/me/security?auth_error=invalid_state",
        "/sign-in?auth_error=session_expired" => "/me/security?auth_error=session_expired",
        "/sign-in?auth_error=cancelled" => "/me/security?auth_error=cancelled",
        _ => "/me/security?auth_error=verification_failed",
    }
}

pub fn console_route_assembly(
) -> crate::routes::console_route_assembly::ConsoleRouteAssembly<Arc<ApiState>> {
    crate::routes::console_route_assembly::ConsoleRouteAssembly::new().route(
        "/me/external-identities/authorize",
        crate::routes::console_route_assembly::console_post(
            authorize,
            access_control::ConsoleRouteOwnership::Authenticated,
        ),
    )
}

#[derive(Deserialize, Serialize, utoipa::ToSchema)]
#[serde(deny_unknown_fields)]
pub struct AuthorizeBody {
    pub login_entry_id: Uuid,
}
#[derive(Serialize, utoipa::ToSchema)]
pub struct AuthorizeResponse {
    pub authorization_url: String,
}

test_support_item! { pub(super), []
fn validate_entry(entry: &LoginEntryRecord) -> Result<(), ApiError> {
    if !entry.enabled {
        return Err(control_plane::errors::ControlPlaneError::PermissionDenied(
            "login_entry_disabled",
        )
        .into());
    }
    if entry.is_builtin
        || entry.auth_type == "password-local"
        || entry.connection_id == domain::PASSWORD_LOCAL_CONNECTION_ID
    {
        return Err(transaction::denied());
    }
    Ok(())
}
}

pub(crate) fn fingerprint<T: Serialize>(value: &T) -> Result<String, ApiError> {
    Ok(transaction::digest(&serde_json::to_string(value)?))
}

test_support_item! { , []
fn unique_query(raw: Option<&str>) -> Result<BTreeMap<String, String>, ApiError> {
    let mut query = BTreeMap::new();
    for (key, value) in url::form_urlencoded::parse(raw.unwrap_or_default().as_bytes()) {
        if query.insert(key.into_owned(), value.into_owned()).is_some() {
            return Err(transaction::denied());
        }
    }
    Ok(query)
}
}

fn no_store(response: &mut Response) {
    response.headers_mut().insert(
        header::CACHE_CONTROL,
        header::HeaderValue::from_static("no-store"),
    );
    response.headers_mut().insert(
        header::REFERRER_POLICY,
        header::HeaderValue::from_static("no-referrer"),
    );
}

/// Authorize an external identity binding.
///
/// Create an external authentication transaction bound to the current cookie session and return its authorization URL.
#[utoipa::path(post, path = "/api/console/me/external-identities/authorize", operation_id = "console.identity.external-authorize", request_body = AuthorizeBody, responses((status = 200, body = AuthorizeResponse), (status = 401), (status = 403)))]
pub async fn authorize(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<AuthorizeBody>,
) -> Result<Response, ApiError> {
    let prepared = interface::invoke_authorize(&state, headers, body.login_entry_id).await?;
    let mut response = (
        prepared.cookies,
        Json(ApiSuccess::new(AuthorizeResponse {
            authorization_url: prepared.authorization_url,
        })),
    )
        .into_response();
    no_store(&mut response);
    Ok(response)
}

test_support_item! { pub(crate), [/// Resources for starting external authentication and issuing session-bound proofs.
#[derive(Clone)]
]
struct ExternalAuthentication {
    pub(crate) runtime: crate::authentication_runtime::AuthenticationRuntime,
    pub(crate) workspace_policy: api_host_kernel::workspace_policy_runtime::WorkspacePolicyRuntime,
    pub(crate) cache: Arc<dyn control_plane::ports::CacheStore>,
    cookie_secure: bool,
}
}

impl ExternalAuthentication {
    test_support_item! { pub(crate), []
        fn from_state(state: &ApiState) -> Self {
            Self {
                runtime: crate::authentication_runtime::AuthenticationRuntime::from_state(state),
                workspace_policy: api_host_kernel::workspace_policy_runtime::WorkspacePolicyRuntime::from_state(state),
                cache: state.infrastructure.cache_store(),
                cookie_secure: state.cookie_secure,
            }
        }
    }
}

pub(crate) async fn begin_for_purpose(
    api_state: Arc<ApiState>,
    headers: HeaderMap,
    entry: LoginEntryRecord,
    binding: BindingIntent,
    purpose: transaction::Purpose,
) -> Result<(CookieJar, String), ApiError> {
    let state = ExternalAuthentication::from_state(&api_state);
    let (provider, snapshot) = exchange::snapshot(&state.runtime, &entry).await?;
    let ticket = transaction::random_token();
    transaction::store(
        state.cache.as_ref(),
        &ticket,
        &Transaction {
            snapshot: snapshot.clone(),
            binding,
            purpose,
            expires_at_unix: time::OffsetDateTime::now_utc().unix_timestamp()
                + transaction::TTL_SECONDS,
        },
    )
    .await?;
    let request = AuthenticationRequest {
        login_entry_id: entry.id.to_string(),
        method: "GET".into(),
        action: "start".into(),
        query: [("intent_ticket".into(), ticket.clone())].into(),
        cookies: gateway::plugin_cookies(&headers),
        content_type: None,
        body_base64: None,
    };
    let id = entry.id;
    match exchange::invoke(
        api_state,
        headers,
        &state.runtime,
        entry,
        provider,
        snapshot,
        request,
        Some(ticket),
    )
    .await?
    .response
    {
        AuthenticationResponse::Redirect {
            location,
            set_cookies,
        } => Ok((
            gateway::cookies(id, state.cookie_secure, set_cookies)?,
            gateway::location(location)?,
        )),
        _ => Err(transaction::denied()),
    }
}
mod exchange;
mod gateway;
pub use gateway::{__path_entry_get, __path_entry_post, entry_get, entry_post};
