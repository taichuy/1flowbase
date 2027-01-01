use std::sync::Arc;

use argon2::{password_hash::PasswordHasher, Argon2};
use axum::{
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    Json, Router,
};
use control_plane::member::AssignableRoleOption;
use serde::{Deserialize, Serialize};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    response::ApiSuccess,
    routes::console_route_assembly::{
        console_get, console_patch, console_post, console_put, ConsoleRouteAssembly,
    },
};

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateMemberBody {
    pub account: String,
    pub email: String,
    pub phone: Option<String>,
    pub password: String,
    pub name: String,
    pub nickname: String,
    pub introduction: String,
    pub email_login_enabled: bool,
    pub phone_login_enabled: bool,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct UpdateMemberBody {
    pub email: String,
    pub phone: Option<String>,
    pub name: String,
    pub nickname: String,
    pub introduction: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct ResetMemberPasswordBody {
    pub new_password: String,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct ReplaceMemberRolesBody {
    pub role_codes: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemberRoleOptionResponse {
    pub code: String,
    pub name: String,
}

impl From<AssignableRoleOption> for MemberRoleOptionResponse {
    fn from(option: AssignableRoleOption) -> Self {
        Self {
            code: option.code,
            name: option.name,
        }
    }
}

#[derive(Debug, Serialize, ToSchema)]
pub struct MemberResponse {
    pub id: String,
    pub account: String,
    pub email: String,
    pub phone: Option<String>,
    pub name: String,
    pub nickname: String,
    pub introduction: String,
    pub default_display_role: Option<String>,
    pub email_login_enabled: bool,
    pub phone_login_enabled: bool,
    pub status: String,
    pub role_codes: Vec<String>,
    pub inherited_role_codes: Vec<String>,
    pub department_ids: Vec<String>,
    pub primary_department_id: Option<String>,
}

#[derive(Debug, Default, Deserialize, ToSchema)]
pub struct ListMembersQuery {
    pub department_id: Option<String>,
}

pub(crate) fn hash_password(password: &str) -> Result<String, ApiError> {
    Ok(Argon2::default()
        .hash_password(password.as_bytes())
        .map_err(|err| anyhow::anyhow!("failed to hash password: {err}"))?
        .to_string())
}

pub(crate) fn to_member_response(user: domain::UserRecord, workspace_id: Uuid) -> MemberResponse {
    let resolved_display_role = user.resolved_display_role(workspace_id).map(str::to_owned);
    let domain::UserRecord {
        id,
        account,
        email,
        phone,
        name,
        nickname,
        introduction,
        email_login_enabled,
        phone_login_enabled,
        status,
        roles,
        department_roles,
        ..
    } = user;
    let mut role_codes = roles.into_iter().map(|role| role.code).collect::<Vec<_>>();
    role_codes.sort();
    role_codes.dedup();
    let mut inherited_role_codes: Vec<_> = department_roles
        .into_iter()
        .filter(|role| role.workspace_id == Some(workspace_id))
        .map(|role| role.code)
        .collect();
    inherited_role_codes.sort();
    inherited_role_codes.dedup();

    MemberResponse {
        id: id.to_string(),
        account,
        email,
        phone,
        name,
        nickname,
        introduction,
        default_display_role: resolved_display_role,
        email_login_enabled,
        phone_login_enabled,
        status: match status {
            domain::UserStatus::Active => "active".to_string(),
            domain::UserStatus::Disabled => "disabled".to_string(),
        },
        role_codes,
        inherited_role_codes,
        department_ids: vec![],
        primary_department_id: None,
    }
}

pub fn router() -> Router<Arc<ApiState>> {
    route_assembly().into_router()
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    use access_control::ConsoleRouteOwnership::ConsoleOperation;

    ConsoleRouteAssembly::new()
        .route(
            "/settings/members",
            console_get(list_members, ConsoleOperation("members.list".to_string())).post(
                create_member,
                ConsoleOperation("members.create".to_string()),
            ),
        )
        .route(
            "/settings/members/role-options",
            console_get(
                list_member_role_options,
                ConsoleOperation("members.role_options.list".to_string()),
            ),
        )
        .route(
            "/settings/members/:id",
            console_patch(
                update_member,
                ConsoleOperation("members.update".to_string()),
            )
            .delete(
                delete_member,
                ConsoleOperation("members.delete".to_string()),
            ),
        )
        .route(
            "/settings/members/:id/disable",
            console_post(
                disable_member,
                ConsoleOperation("members.disable".to_string()),
            ),
        )
        .route(
            "/settings/members/:id/enable",
            console_post(
                enable_member,
                ConsoleOperation("members.enable".to_string()),
            ),
        )
        .route(
            "/settings/members/:id/reset-password",
            console_post(
                reset_member,
                ConsoleOperation("members.password.reset".to_string()),
            ),
        )
        .route(
            "/settings/members/:id/roles",
            console_put(
                replace_member_roles,
                ConsoleOperation("members.roles.replace".to_string()),
            ),
        )
}

#[utoipa::path(
    get,
    path = "/api/console/settings/members/role-options",
    summary = "List members role options",
    description = "Allow users to list member role options",
    operation_id = "members.role_options.list",
    security(("sessionCookie" = []), ("patBearer" = [])),
    responses(
        (status = 200, body = [MemberRoleOptionResponse]),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody)
    )
)]
pub async fn list_member_role_options(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<Vec<MemberRoleOptionResponse>>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.members.role-options.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::ListMemberRoleOptions,
    )
    .await?;
    let crate::routes::membership_interface::MembershipOutput::MemberRoleOptions(items) = output
    else {
        return Err(anyhow::anyhow!("member role options output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(items)))
}

#[utoipa::path(
    get,
    path = "/api/console/settings/members",
    summary = "List members",
    description = "Allow users to list members",
    params(("department_id" = Option<String>, Query, description = "Department id, including descendants")),
    responses((status = 200, body = [MemberResponse]), (status = 401, body = crate::error_response::ErrorBody))
)]
pub async fn list_members(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(query): Query<ListMembersQuery>,
) -> Result<Json<ApiSuccess<Vec<MemberResponse>>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.members.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::ListMembers {
            department_id: query.department_id,
        },
    )
    .await?;
    let crate::routes::membership_interface::MembershipOutput::Members(items) = output else {
        return Err(anyhow::anyhow!("members output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(items)))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/members",
    summary = "Create members",
    description = "Allow users to create members",
    request_body = CreateMemberBody,
    responses((status = 201, body = MemberResponse), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn create_member(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<CreateMemberBody>,
) -> Result<(StatusCode, Json<ApiSuccess<MemberResponse>>), ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.members.create.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::CreateMember(body),
    )
    .await?;
    let crate::routes::membership_interface::MembershipOutput::Member(member) = output else {
        return Err(anyhow::anyhow!("member create output contract mismatch").into());
    };
    Ok((StatusCode::CREATED, Json(ApiSuccess::new(*member))))
}

#[utoipa::path(
    patch,
    path = "/api/console/settings/members/{id}",
    summary = "Update members",
    description = "Allow users to update members",
    request_body = UpdateMemberBody,
    params(("id" = String, Path, description = "Member user id")),
    responses((status = 200, body = MemberResponse), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn update_member(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(member_id): Path<String>,
    Json(body): Json<UpdateMemberBody>,
) -> Result<Json<ApiSuccess<MemberResponse>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.members.update.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::UpdateMember { member_id, body },
    )
    .await?;
    let crate::routes::membership_interface::MembershipOutput::Member(member) = output else {
        return Err(anyhow::anyhow!("member update output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(*member)))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/members/{id}/disable",
    summary = "Disable members",
    description = "Allow users to disable members",
    params(("id" = String, Path, description = "Member user id")),
    responses((status = 204), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn disable_member(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(member_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    crate::routes::console_interface::invoke_non_create::<
        _,
        crate::routes::membership_interface::MembershipOutput,
    >(
        Arc::clone(&state),
        "http.console.members.disable.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::DisableMember { member_id },
    )
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/console/settings/members/{id}/enable",
    summary = "Enable members",
    description = "Allow users to enable members",
    params(("id" = String, Path, description = "Member user id")),
    responses((status = 204), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn enable_member(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(member_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    crate::routes::console_interface::invoke_non_create::<
        _,
        crate::routes::membership_interface::MembershipOutput,
    >(
        Arc::clone(&state),
        "http.console.members.enable.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::EnableMember { member_id },
    )
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    delete,
    path = "/api/console/settings/members/{id}",
    summary = "Delete members",
    description = "Allow users to delete members",
    params(("id" = String, Path, description = "Member user id")),
    responses((status = 204), (status = 403, body = crate::error_response::ErrorBody), (status = 409, body = crate::error_response::ErrorBody))
)]
pub async fn delete_member(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(member_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    crate::routes::console_interface::invoke_non_create::<
        _,
        crate::routes::membership_interface::MembershipOutput,
    >(
        Arc::clone(&state),
        "http.console.members.delete.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::DeleteMember { member_id },
    )
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post,
    path = "/api/console/settings/members/{id}/reset-password",
    summary = "Reset members password",
    description = "Allow users to reset member passwords",
    request_body = ResetMemberPasswordBody,
    params(("id" = String, Path, description = "Member user id")),
    responses((status = 204), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn reset_member(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(member_id): Path<String>,
    Json(body): Json<ResetMemberPasswordBody>,
) -> Result<StatusCode, ApiError> {
    crate::routes::console_interface::invoke_non_create::<
        _,
        crate::routes::membership_interface::MembershipOutput,
    >(
        Arc::clone(&state),
        "http.console.members.password.reset.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::ResetMember { member_id, body },
    )
    .await?;

    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/api/console/settings/members/{id}/roles",
    summary = "Replace members roles",
    description = "Allow users to replace member roles",
    request_body = ReplaceMemberRolesBody,
    params(("id" = String, Path, description = "Member user id")),
    responses((status = 204), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn replace_member_roles(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(member_id): Path<String>,
    Json(body): Json<ReplaceMemberRolesBody>,
) -> Result<StatusCode, ApiError> {
    crate::routes::console_interface::invoke_non_create::<
        _,
        crate::routes::membership_interface::MembershipOutput,
    >(
        Arc::clone(&state),
        "http.console.members.roles.replace.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::membership_interface::MembershipInput::ReplaceMemberRoles {
            member_id,
            body,
        },
    )
    .await?;

    Ok(StatusCode::NO_CONTENT)
}
