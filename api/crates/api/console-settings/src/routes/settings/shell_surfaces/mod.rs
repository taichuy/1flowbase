use crate::{
    app_state::ApiState,
    error_response::ApiError,
    response::ApiSuccess,
    routes::{
        console_interface,
        console_route_assembly::{console_get, ConsoleRouteAssembly},
    },
};
use access_control::ConsoleRouteOwnership::Authenticated;
use axum::{
    extract::{Query, State},
    http::HeaderMap,
    response::Response,
    Json,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use utoipa::ToSchema;
mod interface;
mod template_target;
pub use interface::compile_registry;
use interface::{Input, Output};
use template_target::{TemplateTarget, TemplateTargetQuery};

const LIST_SUMMARY: &str = "List visible shell surfaces";
const LIST_DESCRIPTION: &str =
    "Lists active system shell surfaces available to the authenticated actor.";
const DOCUMENT_SUMMARY: &str = "Read a shell surface document";
const DOCUMENT_DESCRIPTION: &str =
    "Returns the registered source and code modules for an active, visible surface.";
const ASSET_SUMMARY: &str = "Read a shell surface module asset";
const ASSET_DESCRIPTION:&str="Returns digest-verified bytes declared by an active, visible shell surface at the requested version.";
const TARGET_SUMMARY: &str = "Resolve an installed template navigation target";
const TARGET_DESCRIPTION: &str =
    "Resolves a template page and optional block visible to the actor in the current workspace.";
pub fn metadata(interface_id: &str) -> Option<(&'static str, &'static str)> {
    match interface_id {
        "console.shell_surfaces.list" => Some((LIST_SUMMARY, LIST_DESCRIPTION)),
        "console.shell_surfaces.document" => Some((DOCUMENT_SUMMARY, DOCUMENT_DESCRIPTION)),
        "console.shell_surfaces.module_asset" => Some((ASSET_SUMMARY, ASSET_DESCRIPTION)),
        "console.shell_surfaces.template_target" => Some((TARGET_SUMMARY, TARGET_DESCRIPTION)),
        _ => None,
    }
}

#[derive(Serialize, ToSchema)]
pub struct ShellSurfaceSummary {
    pub surface_id: String,
    pub plugin_code: String,
    pub plugin_version: String,
    pub contribution_code: String,
    pub slot: String,
    pub title: String,
    pub title_zh: Option<String>,
    pub menu_entry: Option<ShellSurfaceMenuEntry>,
    pub source_sha256: String,
}
#[derive(Serialize, ToSchema)]
pub struct ShellSurfaceMenuEntry {
    pub slot: String,
    pub label: String,
    pub label_zh: Option<String>,
    pub icon: Option<String>,
}
#[derive(Serialize, ToSchema)]
pub struct ShellSurfaceList {
    pub items: Vec<ShellSurfaceSummary>,
}
#[derive(Serialize, ToSchema)]
pub struct ShellSurfaceDocument {
    #[serde(flatten)]
    pub summary: ShellSurfaceSummary,
    pub source: String,
    pub language: String,
    #[schema(value_type=Vec<Object>)]
    pub code_modules: Vec<plugin_framework::FrontendBlockCodeModuleManifest>,
}
#[derive(Deserialize, Serialize)]
pub struct DocumentQuery {
    pub surface_id: String,
}
#[derive(Deserialize, Serialize)]
pub struct AssetQuery {
    pub surface_id: String,
    pub plugin_version: String,
    pub sha256: String,
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    ConsoleRouteAssembly::new()
        .route(
            "/shell-surfaces/template-target",
            console_get(resolve_shell_template_target, Authenticated),
        )
        .route(
            "/shell-surfaces",
            console_get(list_shell_surfaces, Authenticated),
        )
        .route(
            "/shell-surfaces/document",
            console_get(get_shell_surface_document, Authenticated),
        )
        .route(
            "/shell-surfaces/module-asset",
            console_get(get_shell_surface_module_asset, Authenticated),
        )
}
async fn invoke(
    state: Arc<ApiState>,
    headers: HeaderMap,
    binding: &'static str,
    input: Input,
) -> Result<Output, ApiError> {
    console_interface::invoke_non_create(
        state.clone(),
        binding,
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        input,
    )
    .await
}
#[utoipa::path(get,path="/api/console/shell-surfaces",operation_id="console.shell_surfaces.list",summary=LIST_SUMMARY,description=LIST_DESCRIPTION,responses((status=200,body=ShellSurfaceList),(status=401,body=crate::error_response::ErrorBody)))]
pub async fn list_shell_surfaces(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<ShellSurfaceList>>, ApiError> {
    let Output::List(value) = invoke(state, headers, interface::LIST, Input::List {}).await? else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}
#[utoipa::path(get,path="/api/console/shell-surfaces/document",operation_id="console.shell_surfaces.document",summary=DOCUMENT_SUMMARY,description=DOCUMENT_DESCRIPTION,params(("surface_id"=String,Query)),responses((status=200,body=ShellSurfaceDocument),(status=404,body=crate::error_response::ErrorBody)))]
pub async fn get_shell_surface_document(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(query): Query<DocumentQuery>,
) -> Result<Json<ApiSuccess<ShellSurfaceDocument>>, ApiError> {
    let Output::Document(value) =
        invoke(state, headers, interface::DOCUMENT, Input::Document(query)).await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(*value)))
}
#[utoipa::path(get,path="/api/console/shell-surfaces/module-asset",operation_id="console.shell_surfaces.module_asset",summary=ASSET_SUMMARY,description=ASSET_DESCRIPTION,params(("surface_id"=String,Query),("plugin_version"=String,Query),("sha256"=String,Query)),responses((status=200,description="Verified module asset bytes",body=crate::openapi::OpenApiBinaryBody,content_type="*/*"),(status=404,body=crate::error_response::ErrorBody),(status=409,body=crate::error_response::ErrorBody)))]
pub async fn get_shell_surface_module_asset(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(query): Query<AssetQuery>,
) -> Result<Response, ApiError> {
    let Output::Asset { media_type, bytes } =
        invoke(state, headers, interface::ASSET, Input::Asset(query)).await?
    else {
        unreachable!()
    };
    Ok(super::ui_management::module_asset_response(
        media_type, bytes,
    ))
}

#[utoipa::path(get,path="/api/console/shell-surfaces/template-target",operation_id="console.shell_surfaces.template_target",summary=TARGET_SUMMARY,description=TARGET_DESCRIPTION,params(TemplateTargetQuery),responses((status=200,body=TemplateTarget),(status=404,body=crate::error_response::ErrorBody)))]
pub async fn resolve_shell_template_target(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(query): Query<TemplateTargetQuery>,
) -> Result<Json<ApiSuccess<TemplateTarget>>, ApiError> {
    let Output::TemplateTarget(value) = invoke(
        state,
        headers,
        interface::TARGET,
        Input::TemplateTarget(query),
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}
