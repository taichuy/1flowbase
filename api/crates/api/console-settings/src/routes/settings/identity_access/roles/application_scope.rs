use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use control_plane::{
    ports::RoleApplicationScopeView,
    role::{ROLE_APPLICATION_SCOPE_REPLACE, ROLE_APPLICATION_SCOPE_VIEW},
};
use domain::{ApplicationType, RoleApplicationScopeMode, WorkflowTriggerType};
use serde::{Deserialize, Serialize};
use utoipa::{
    openapi::schema::{Object, ObjectBuilder, SchemaType, Type},
    ToSchema,
};
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    extension_bus::ConsoleAuthenticationCredential,
    response::ApiSuccess,
    routes::{
        console_interface::invoke_non_create,
        role_access_interface::{RoleAccessInput, RoleAccessOutput},
    },
};

// Keep the wire codec in the domain; the HTTP owner supplies the corresponding OpenAPI enum.
fn mode_schema() -> Object {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .enum_values(Some([
            RoleApplicationScopeMode::Unrestricted.as_str(),
            RoleApplicationScopeMode::Allowlist.as_str(),
        ]))
        .build()
}

fn application_type_schema() -> Object {
    ObjectBuilder::new()
        .schema_type(Type::String)
        .enum_values(Some([
            ApplicationType::AgentFlow.as_str(),
            ApplicationType::Workflow.as_str(),
            ApplicationType::AgentLogs.as_str(),
        ]))
        .build()
}

fn workflow_trigger_schema() -> Object {
    ObjectBuilder::new()
        .schema_type(SchemaType::from_iter([Type::String, Type::Null]))
        .enum_values(Some([
            Some(WorkflowTriggerType::Extension.as_str()),
            Some(WorkflowTriggerType::Schedule.as_str()),
            Some(WorkflowTriggerType::Event.as_str()),
            None,
        ]))
        .build()
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplaceRoleApplicationScopeBody {
    #[schema(required = true, schema_with = mode_schema)]
    pub mode: RoleApplicationScopeMode,
    pub application_ids: Vec<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleApplicationScopeResponse {
    pub role_code: String,
    #[schema(required = true, schema_with = mode_schema)]
    pub mode: RoleApplicationScopeMode,
    pub application_ids: Vec<Uuid>,
    pub applications: Vec<RoleApplicationScopeItemResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleApplicationScopeItemResponse {
    pub id: Uuid,
    pub name: String,
    pub description: String,
    #[schema(required = true, schema_with = application_type_schema)]
    pub application_type: &'static str,
    /// Always present; null for a non-workflow application.
    #[schema(required = true, schema_with = workflow_trigger_schema)]
    pub workflow_trigger_type: Option<&'static str>,
}

impl From<RoleApplicationScopeView> for RoleApplicationScopeResponse {
    fn from(view: RoleApplicationScopeView) -> Self {
        Self {
            role_code: view.role_code,
            mode: view.mode,
            application_ids: view.application_ids,
            applications: view
                .applications
                .into_iter()
                .map(|item| RoleApplicationScopeItemResponse {
                    id: item.id,
                    name: item.name,
                    description: item.description,
                    application_type: item.application_type.as_str(),
                    workflow_trigger_type: item
                        .workflow_trigger_type
                        .map(WorkflowTriggerType::as_str),
                })
                .collect(),
        }
    }
}

fn scope_response(
    output: RoleAccessOutput,
) -> Result<Json<ApiSuccess<RoleApplicationScopeResponse>>, ApiError> {
    let RoleAccessOutput::RoleApplicationScope(scope) = output else {
        return Err(anyhow::anyhow!("role application scope output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(scope)))
}

#[utoipa::path(
    get,
    path = "/api/console/settings/roles/{id}/application-scope",
    operation_id = "roles.application_scope.view",
    tag = "Settings",
    summary = "View role application scope",
    description = "Read the role's application scope mode, selected application IDs and application details in the current workspace.",
    security(("sessionCookie" = []), ("patBearer" = [])),
    params(("id" = String, Path, description = "Role code")),
    responses(
        (status = 200, body = RoleApplicationScopeResponse),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody)
    )
)]
pub async fn get_role_application_scope(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(role_code): Path<String>,
) -> Result<Json<ApiSuccess<RoleApplicationScopeResponse>>, ApiError> {
    let output = invoke_non_create(
        Arc::clone(&state),
        "http.console.roles.application-scope.view.v1",
        ConsoleAuthenticationCredential::Protocol { state, headers },
        RoleAccessInput::GetRoleApplicationScope { role_code },
    )
    .await?;
    scope_response(output)
}

#[utoipa::path(
    put,
    path = "/api/console/settings/roles/{id}/application-scope",
    operation_id = "roles.application_scope.replace",
    tag = "Settings",
    summary = "Replace role application scope",
    description = "Replace an editable role's application scope in the current workspace and return the saved policy and application details.",
    security(("sessionCookie" = [], "csrfHeader" = []), ("patBearer" = [])),
    params(("id" = String, Path, description = "Role code")),
    request_body = ReplaceRoleApplicationScopeBody,
    responses(
        (status = 200, body = RoleApplicationScopeResponse),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody),
        (status = 422, description = "Malformed application scope fields")
    )
)]
pub async fn replace_role_application_scope(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(role_code): Path<String>,
    Json(body): Json<ReplaceRoleApplicationScopeBody>,
) -> Result<Json<ApiSuccess<RoleApplicationScopeResponse>>, ApiError> {
    let output = invoke_non_create(
        Arc::clone(&state),
        "http.console.roles.application-scope.replace.v1",
        ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        RoleAccessInput::ReplaceRoleApplicationScope { role_code, body },
    )
    .await?;
    scope_response(output)
}

/// The role catalog localizes the same API-owned English text as OpenAPI.
pub fn metadata(interface_id: &str) -> Option<(String, String)> {
    let operation = match interface_id {
        ROLE_APPLICATION_SCOPE_VIEW => {
            <__path_get_role_application_scope as utoipa::Path>::operation()
        }
        ROLE_APPLICATION_SCOPE_REPLACE => {
            <__path_replace_role_application_scope as utoipa::Path>::operation()
        }
        _ => return None,
    };
    Some((operation.summary?, operation.description?))
}
