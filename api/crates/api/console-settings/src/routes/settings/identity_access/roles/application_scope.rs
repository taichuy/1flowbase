use std::sync::Arc;

use axum::{
    extract::{Path, Query, State},
    http::HeaderMap,
    Json,
};
use control_plane::{
    ports::{
        ReplaceRoleApplicationKindScopeRule, RoleApplicationScopeApplicationsPage,
        RoleApplicationScopeKind, RoleApplicationScopePageQuery, RoleApplicationScopeView,
    },
    role::{
        ROLE_APPLICATION_SCOPE_APPLICATIONS_LIST, ROLE_APPLICATION_SCOPE_REPLACE,
        ROLE_APPLICATION_SCOPE_VIEW,
    },
};
use domain::{ApplicationKind, ApplicationType, RoleApplicationScopeMode, WorkflowTriggerType};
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

#[derive(Debug, Clone, Copy, Deserialize, Serialize, ToSchema)]
pub enum ApplicationScopeLocale {
    #[serde(rename = "en_US")]
    EnUs,
    #[serde(rename = "zh_Hans")]
    ZhHans,
}
#[derive(Debug, Default, Deserialize, Serialize)]
pub struct RoleApplicationScopeQuery {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub locale: Option<ApplicationScopeLocale>,
}
impl RoleApplicationScopeQuery {
    pub fn locale(&self) -> &'static str {
        match self.locale {
            Some(ApplicationScopeLocale::ZhHans) => "zh_Hans",
            _ => "en_US",
        }
    }
}

#[derive(Debug, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct RoleApplicationScopeRule {
    pub kind: ApplicationKind,
    pub mode: RoleApplicationScopeMode,
    /// Include workspace-shared applications for use, not management. Ignored for unrestricted access.
    #[serde(default)]
    pub include_shared: bool,
    pub application_ids: Vec<Uuid>,
}
impl From<RoleApplicationScopeRule> for ReplaceRoleApplicationKindScopeRule {
    fn from(rule: RoleApplicationScopeRule) -> Self {
        Self {
            kind: rule.kind,
            mode: rule.mode,
            include_shared: rule.include_shared,
            application_ids: rule.application_ids,
        }
    }
}
#[derive(Debug, Deserialize, Serialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct ReplaceRoleApplicationScopeBody {
    pub rules: Vec<RoleApplicationScopeRule>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleApplicationScopeKindResponse {
    pub key: &'static str,
    #[schema(required = true)]
    pub kind: Option<ApplicationKind>,
    #[schema(no_recursion)]
    pub children: Vec<RoleApplicationScopeKindResponse>,
    #[schema(required = true, schema_with = application_type_schema)]
    pub application_type: &'static str,
    #[schema(required = true, schema_with = workflow_trigger_schema)]
    pub workflow_trigger_type: Option<&'static str>,
    pub label: &'static str,
}
#[derive(Debug, Serialize, ToSchema)]
pub struct RoleApplicationScopeResponse {
    pub role_code: String,
    pub kind_tree: Vec<RoleApplicationScopeKindResponse>,
    pub rules: Vec<RoleApplicationScopeRule>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleApplicationScopeApplicationsPageResponse {
    pub role_code: String,
    pub kind: ApplicationKind,
    pub page: u32,
    pub page_size: u32,
    pub has_more: bool,
    pub items: Vec<RoleApplicationScopeItemResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RoleApplicationScopeItemResponse {
    /// Explicit role grant, independent of workspace sharing.
    pub selected: bool,
    pub shared: bool,
    #[serde(with = "time::serde::rfc3339")]
    #[schema(value_type = String, format = DateTime)]
    pub updated_at: time::OffsetDateTime,
    pub id: Uuid,
    pub kind: ApplicationKind,
    pub api_enabled: bool,
    #[schema(required = true)]
    pub extension_method: Option<String>,
    #[schema(required = true)]
    pub extension_slug: Option<String>,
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
            kind_tree: view.kind_tree.into_iter().map(Into::into).collect(),
            rules: view
                .rules
                .into_iter()
                .map(|r| RoleApplicationScopeRule {
                    kind: r.kind,
                    mode: r.mode,
                    include_shared: r.include_shared,
                    application_ids: r.application_ids,
                })
                .collect(),
        }
    }
}

impl From<RoleApplicationScopeKind> for RoleApplicationScopeKindResponse {
    fn from(node: RoleApplicationScopeKind) -> Self {
        Self {
            key: node.key,
            kind: node.kind,
            application_type: node.application_type.as_str(),
            workflow_trigger_type: node.workflow_trigger_type.map(WorkflowTriggerType::as_str),
            label: node.label,
            children: node.children.into_iter().map(Into::into).collect(),
        }
    }
}

impl From<RoleApplicationScopeApplicationsPage> for RoleApplicationScopeApplicationsPageResponse {
    fn from(page: RoleApplicationScopeApplicationsPage) -> Self {
        Self {
            role_code: page.role_code,
            kind: page.kind,
            page: page.page,
            page_size: page.page_size,
            has_more: page.has_more,
            items: page
                .items
                .into_iter()
                .map(|item| RoleApplicationScopeItemResponse {
                    selected: item.selected,
                    shared: item.shared,
                    updated_at: item.updated_at,
                    id: item.id,
                    kind: item.kind,
                    api_enabled: item.api_enabled,
                    extension_method: item.extension_method,
                    extension_slug: item.extension_slug,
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
    description = "Read the role's per-kind application scope rules and registered kind tree in the current workspace.",
    security(("sessionCookie" = []), ("patBearer" = [])),
    params(("id" = String, Path, description = "Role code"), ("locale" = Option<ApplicationScopeLocale>, Query, description = "Kind label locale (default en_US)")),
    responses(
        (status = 200, body = ApiSuccess<RoleApplicationScopeResponse>),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody)
    )
)]
pub async fn get_role_application_scope(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(role_code): Path<String>,
    Query(query): Query<RoleApplicationScopeQuery>,
) -> Result<Json<ApiSuccess<RoleApplicationScopeResponse>>, ApiError> {
    let output = invoke_non_create(
        Arc::clone(&state),
        "http.console.roles.application-scope.view.v1",
        ConsoleAuthenticationCredential::Protocol { state, headers },
        RoleAccessInput::GetRoleApplicationScope { role_code, query },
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
    description = "Replace an editable role's application scope in the current workspace and return the saved rules and registered kind tree.",
    security(("sessionCookie" = [], "csrfHeader" = []), ("patBearer" = [])),
    params(("id" = String, Path, description = "Role code"), ("locale" = Option<ApplicationScopeLocale>, Query, description = "Kind label locale (default en_US)")),
    request_body = ReplaceRoleApplicationScopeBody,
    responses(
        (status = 200, body = ApiSuccess<RoleApplicationScopeResponse>),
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
    Query(query): Query<RoleApplicationScopeQuery>,
    Json(body): Json<ReplaceRoleApplicationScopeBody>,
) -> Result<Json<ApiSuccess<RoleApplicationScopeResponse>>, ApiError> {
    let output = invoke_non_create(
        Arc::clone(&state),
        "http.console.roles.application-scope.replace.v1",
        ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        RoleAccessInput::ReplaceRoleApplicationScope {
            role_code,
            query,
            body,
        },
    )
    .await?;
    scope_response(output)
}

#[utoipa::path(
    get,
    path = "/api/console/settings/roles/{id}/application-scope/applications",
    operation_id = "roles.application_scope.applications.list",
    tag = "Settings",
    summary = "List role scope applications",
    description = "Page through applications of one kind for role allowlist selection. Requires role application scope view access.",
    security(("sessionCookie" = []), ("patBearer" = [])),
    params(
        ("id" = String, Path, description = "Role code"),
        ("kind" = ApplicationKind, Query),
        ("q" = Option<String>, Query, description = "Case-insensitive substring of name, description, or active extension slug"),
        ("selected_only" = Option<bool>, Query, description = "Limit to selected applications (default false)"),
        ("include_shared" = Option<bool>, Query, description = "Also show shared applications when filtering selections. Preview only; does not change role grants."),
        ("page" = Option<u32>, Query, description = "One-based page (default and minimum 1)"),
        ("page_size" = Option<u32>, Query, description = "Rows per page (default 10, clamped to 1–50)")
    ),
    responses(
        (status = 200, body = ApiSuccess<RoleApplicationScopeApplicationsPageResponse>),
        (status = 400, description = "Invalid query"),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody)
    )
)]
pub async fn list_role_application_scope_applications(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(role_code): Path<String>,
    Query(query): Query<RoleApplicationScopePageQuery>,
) -> Result<Json<ApiSuccess<RoleApplicationScopeApplicationsPageResponse>>, ApiError> {
    let output = invoke_non_create(
        Arc::clone(&state),
        "http.console.roles.application-scope.applications.list.v1",
        ConsoleAuthenticationCredential::Protocol { state, headers },
        RoleAccessInput::ListRoleApplicationScopeApplications { role_code, query },
    )
    .await?;
    let RoleAccessOutput::RoleApplicationScopeApplicationsPage(page) = output else {
        return Err(anyhow::anyhow!("role application page output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(page)))
}

/// The role catalog localizes the same API-owned English text as OpenAPI.
pub fn metadata(interface_id: &str) -> Option<(String, String)> {
    let operation = match interface_id {
        ROLE_APPLICATION_SCOPE_APPLICATIONS_LIST => {
            <__path_list_role_application_scope_applications as utoipa::Path>::operation()
        }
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
