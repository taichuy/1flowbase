use std::sync::Arc;

use axum::{
    extract::State,
    http::{HeaderMap, StatusCode},
    Json, Router,
};
use axum_extra::extract::cookie::{Cookie, CookieJar, SameSite};
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    response::ApiSuccess,
    routes::console_route_assembly::{console_get, console_post, ConsoleRouteAssembly},
};

#[derive(Debug, Serialize, ToSchema)]
pub struct SessionResponse {
    pub actor: serde_json::Value,
    pub session: serde_json::Value,
    pub available_roles: Vec<AvailableRoleResponse>,
    pub policy_fingerprint: String,
    pub csrf_token: String,
    pub cookie_name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AvailableRoleResponse {
    pub code: String,
    pub name: String,
    pub scope_kind: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SwitchWorkspaceBody {
    pub workspace_id: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct SwitchActiveRoleBody {
    pub role_code: String,
}

pub(crate) fn to_session_response(
    user: &domain::UserRecord,
    actor: &domain::ActorContext,
    session: &domain::SessionRecord,
    cookie_name: &str,
) -> SessionResponse {
    let available_roles = user
        .effective_roles_in_workspace(session.current_workspace_id)
        .into_iter()
        .map(|role| AvailableRoleResponse {
            code: role.code.clone(),
            name: role.name.clone(),
            scope_kind: match role.scope_kind {
                domain::RoleScopeKind::System => "system",
                domain::RoleScopeKind::Workspace => "workspace",
            }
            .to_string(),
        })
        .collect::<Vec<_>>();
    SessionResponse {
        actor: serde_json::json!({
            "id": actor.user_id,
            "account": user.account,
            "is_root": actor.is_root,
            "effective_display_role": actor.effective_display_role,
            "current_workspace_id": actor.current_workspace_id,
        }),
        session: serde_json::json!({
            "id": session.session_id,
            "user_id": session.user_id,
            "tenant_id": session.tenant_id,
            "current_workspace_id": session.current_workspace_id,
            "active_role_code": session.active_role_code,
        }),
        available_roles,
        policy_fingerprint:
            api_host_kernel::middleware::console_policy_projection::policy_fingerprint(actor),
        csrf_token: session.csrf_token.clone(),
        cookie_name: cookie_name.to_string(),
    }
}

pub(crate) fn expired_session_cookie(cookie_name: &str, cookie_secure: bool) -> Cookie<'static> {
    Cookie::build((cookie_name.to_string(), String::new()))
        .http_only(true)
        .same_site(SameSite::Lax)
        .secure(cookie_secure)
        .path("/")
        .build()
}

pub fn router() -> Router<Arc<ApiState>> {
    route_assembly().into_router()
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    use access_control::ConsoleRouteOwnership::Authenticated;

    ConsoleRouteAssembly::new()
        .route(
            "/session",
            console_get(get_session, Authenticated).delete(delete_session, Authenticated),
        )
        .route(
            "/session/actions/revoke-all",
            console_post(revoke_all_sessions, Authenticated),
        )
        .route(
            "/workspaces/invitations/redeem",
            console_post(redeem_invitation, Authenticated),
        )
        .route(
            "/session/actions/switch-workspace",
            console_post(switch_workspace, Authenticated),
        )
        .route(
            "/session/actions/switch-role",
            console_post(switch_active_role, Authenticated),
        )
}

#[utoipa::path(
    get,
    path = "/api/console/session",
    summary = "Get session",
    description = "Read the current console session and its active context.",
    responses((status = 200, body = SessionResponse), (status = 401, body = crate::error_response::ErrorBody))
)]
pub async fn get_session(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<SessionResponse>>, ApiError> {
    let output = super::console_identity_interface::invoke(
        Arc::clone(&state),
        "http.console.identity.session.get.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol {
            state: Arc::clone(&state),
            headers,
        },
        super::console_identity_interface::ConsoleIdentityInput::GetSession,
    )
    .await?;
    let super::console_identity_interface::ConsoleIdentityOutput::Session(response) = output else {
        return Err(anyhow::anyhow!("console session output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(
    delete,
    path = "/api/console/session",
    summary = "Delete session",
    description = "End the current console session.",
    responses((status = 204), (status = 401, body = crate::error_response::ErrorBody))
)]
pub async fn delete_session(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<(CookieJar, StatusCode), ApiError> {
    super::console_identity_interface::invoke(
        Arc::clone(&state),
        "http.console.identity.session.delete.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        super::console_identity_interface::ConsoleIdentityInput::DeleteSession,
    )
    .await?;

    Ok((
        CookieJar::new().remove(expired_session_cookie(
            &state.cookie_name,
            state.cookie_secure,
        )),
        StatusCode::NO_CONTENT,
    ))
}

#[utoipa::path(
    post,
    path = "/api/console/session/actions/revoke-all",
    summary = "Revoke all sessions",
    description = "Revoke all sessions for the currently authenticated user.",
    responses((status = 204), (status = 401, body = crate::error_response::ErrorBody))
)]
pub async fn revoke_all_sessions(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<(CookieJar, StatusCode), ApiError> {
    super::console_identity_interface::invoke(
        Arc::clone(&state),
        "http.console.identity.session.revoke-all.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        super::console_identity_interface::ConsoleIdentityInput::RevokeAllSessions,
    )
    .await?;

    Ok((
        CookieJar::new().remove(expired_session_cookie(
            &state.cookie_name,
            state.cookie_secure,
        )),
        StatusCode::NO_CONTENT,
    ))
}

#[derive(Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RedeemWorkspaceInvitationBody {
    pub invitation_token: String,
}

#[utoipa::path(
    post,
    path = "/api/console/workspaces/invitations/redeem",
    summary = "Redeem a workspace invitation",
    description = "Join the workspace named by the invitation and switch the current session to it.",
    request_body = RedeemWorkspaceInvitationBody,
    responses((status = 200, body = SessionResponse), (status = 403, body = crate::error_response::ErrorBody), (status = 409, body = crate::error_response::ErrorBody))
)]
pub async fn redeem_invitation(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<RedeemWorkspaceInvitationBody>,
) -> Result<Json<ApiSuccess<SessionResponse>>, ApiError> {
    use super::console_identity_interface::{invoke, ConsoleIdentityInput, ConsoleIdentityOutput};
    let output = invoke(
        Arc::clone(&state),
        "http.console.workspaces.invitations.redeem.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        ConsoleIdentityInput::RedeemWorkspaceInvitation {
            invitation_token: body.invitation_token,
        },
    )
    .await?;
    let ConsoleIdentityOutput::Session(response) = output else {
        return Err(anyhow::anyhow!("workspace invitation output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(
    post,
    path = "/api/console/session/actions/switch-workspace",
    summary = "Switch workspace",
    description = "Change the workspace selected by the console session.",
    request_body = SwitchWorkspaceBody,
    responses(
        (status = 200, body = SessionResponse),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody)
    )
)]
pub async fn switch_workspace(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<SwitchWorkspaceBody>,
) -> Result<Json<ApiSuccess<SessionResponse>>, ApiError> {
    let output = super::console_identity_interface::invoke(
        Arc::clone(&state),
        "http.console.identity.session.switch-workspace.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        super::console_identity_interface::ConsoleIdentityInput::SwitchWorkspace {
            workspace_id: body.workspace_id,
        },
    )
    .await?;
    let super::console_identity_interface::ConsoleIdentityOutput::Session(response) = output else {
        return Err(anyhow::anyhow!("console session output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(
    post,
    path = "/api/console/session/actions/switch-role",
    summary = "Switch active role",
    description = "Select the active role for the console session.",
    request_body = SwitchActiveRoleBody,
    responses(
        (status = 200, body = SessionResponse),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody)
    )
)]
pub async fn switch_active_role(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<SwitchActiveRoleBody>,
) -> Result<Json<ApiSuccess<SessionResponse>>, ApiError> {
    let output = super::console_identity_interface::invoke(
        Arc::clone(&state),
        "http.console.identity.session.switch-role.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        super::console_identity_interface::ConsoleIdentityInput::SwitchRole {
            role_code: body.role_code,
        },
    )
    .await?;
    let super::console_identity_interface::ConsoleIdentityOutput::Session(response) = output else {
        return Err(anyhow::anyhow!("console session output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}
