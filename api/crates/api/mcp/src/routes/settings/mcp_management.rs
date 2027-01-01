pub mod bundles;
pub mod bundles_interface;
pub mod debug_execute;
pub mod directory;
mod dto;
pub mod interface_catalog;
pub mod interface_catalog_routes;
pub mod interface_core;
pub mod interface_debug;
pub mod interface_tools;
pub use interface_catalog::mcp_interface_entry_from_capability;
mod projections;
pub mod upstream;
pub mod upstream_client;
pub mod upstream_interface;

pub use interface_catalog::*;
use projections::*;

use std::{
    collections::{BTreeSet, HashMap},
    sync::Arc,
};

#[cfg(test)]
use crate::openapi_docs::DocsCatalogOperation;

use axum::{
    body::Body,
    extract::{Path, Query, RawQuery, State},
    http::{HeaderMap, HeaderName, HeaderValue, StatusCode},
    response::{IntoResponse, Response},
    Json, Router,
};
use control_plane::mcp_management::{
    CopyMcpInstanceCommand, CreateMcpInstanceCommand, CreateMcpToolBindingCommand,
    CreateMcpToolCommand, McpManagementService, MoveMcpGroupCommand,
    RefreshMcpToolDescriptionCommand, SaveMcpClientCredentialCommand,
    UpdateMcpInstanceDiscoveryPolicyCommand, UpdateMcpProxyToolCommand,
    UpdateMcpToolBindingCommand, UpdateMcpToolCommand, UpsertMcpGroupCommand,
};
use domain::mcp_management::{McpParameterDescriptor, McpParameterType};
use serde::{Deserialize, Serialize};

#[cfg(test)]
use serde_json::Value;

use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    openapi_interface::{OpenApiCapabilityCatalogEntry, OpenApiParameterLocation},
    response::ApiSuccess,
    routes::console_route_assembly::{
        console_get, console_post, console_put, ConsoleRouteAssembly,
    },
};

pub use debug_execute::{
    McpDebugExecuteBody, McpDebugExecuteDetailsResponse, McpDebugResponseMode,
};

pub use dto::*;

// Only the unqualified GET for the literal "page" is ambiguous. "by-id" is
// still an ordinary ID unless the caller explicitly selects that reserved ID.
fn reserved_page_id(path_id: String, query: Option<&str>, key: &str) -> String {
    if path_id == "by-id"
        && query.is_some_and(|query| {
            let mut selectors =
                url::form_urlencoded::parse(query.as_bytes()).filter(|(name, _)| name == key);
            matches!((selectors.next(), selectors.next()), (Some((_, id)), None) if id == "page")
        })
    {
        "page".into()
    } else {
        path_id
    }
}

async fn invoke_core(
    state: Arc<ApiState>,
    headers: HeaderMap,
    binding_id: &'static str,
    input: interface_core::McpCoreInput,
    mutating: bool,
) -> Result<interface_core::McpCoreOutput, ApiError> {
    let snapshot_state = Arc::clone(&state);
    let credential = if mutating {
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers }
    } else {
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers }
    };
    crate::routes::console_interface::invoke_non_create(
        snapshot_state,
        binding_id,
        credential,
        input,
    )
    .await
}

async fn invoke_catalog(
    state: Arc<ApiState>,
    headers: HeaderMap,
    binding_id: &'static str,
    input: interface_catalog_routes::McpCatalogInput,
) -> Result<interface_catalog_routes::McpCatalogOutput, ApiError> {
    let snapshot_state = Arc::clone(&state);
    let credential =
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers };
    crate::routes::console_interface::invoke_non_create(
        snapshot_state,
        binding_id,
        credential,
        input,
    )
    .await
}

async fn invoke_tools(
    state: Arc<ApiState>,
    headers: HeaderMap,
    binding_id: &'static str,
    input: interface_tools::McpToolsInput,
    mutating: bool,
) -> Result<interface_tools::McpToolsOutput, ApiError> {
    let snapshot_state = Arc::clone(&state);
    let credential = if mutating {
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers }
    } else {
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers }
    };
    crate::routes::console_interface::invoke_non_create(
        snapshot_state,
        binding_id,
        credential,
        input,
    )
    .await
}

async fn invoke_debug(
    state: Arc<ApiState>,
    headers: HeaderMap,
    input: interface_debug::McpDebugInput,
) -> Result<interface_debug::McpDebugOutput, ApiError> {
    let snapshot_state = Arc::clone(&state);
    crate::routes::console_interface::invoke_non_create(
        snapshot_state,
        "http.console.mcp.debug.execute.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        input,
    )
    .await
}

pub fn router() -> Router<Arc<ApiState>> {
    route_assembly().into_router()
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    use access_control::ConsoleRouteOwnership::ConsoleOperation;

    let instances = console_put(
        update_mcp_instance,
        ConsoleOperation("mcp.instances.update".to_string()),
    )
    .delete(
        delete_mcp_instance,
        ConsoleOperation("mcp.instances.delete".to_string()),
    );
    let tools = console_get(get_mcp_tool, ConsoleOperation("mcp.tools.view".to_string()))
        .put(
            update_mcp_tool,
            ConsoleOperation("mcp.tools.update".to_string()),
        )
        .delete(
            delete_mcp_tool,
            ConsoleOperation("mcp.tools.delete".to_string()),
        );

    ConsoleRouteAssembly::new()
        .route(
            "/mcp/catalog",
            console_get(
                get_mcp_catalog,
                ConsoleOperation("mcp.catalog.view".to_string()),
            ),
        )
        .route(
            "/mcp/interface-capabilities",
            console_get(
                list_mcp_interface_capabilities,
                ConsoleOperation("mcp.catalog.view".to_string()),
            ),
        )
        .route(
            "/mcp/interface-capabilities/page",
            console_get(
                list_mcp_interface_capabilities_page,
                ConsoleOperation("mcp.catalog.view".to_string()),
            ),
        )
        .route(
            "/mcp/interface-capabilities/:interface_id",
            console_get(
                get_mcp_interface_capability,
                ConsoleOperation("mcp.catalog.view".to_string()),
            ),
        )
        .route(
            "/mcp/list",
            console_get(
                list_mcp_items,
                ConsoleOperation("mcp.catalog.view".to_string()),
            ),
        )
        .route(
            "/mcp/export",
            console_get(
                export_mcp_catalog,
                ConsoleOperation("mcp.catalog.export".to_string()),
            ),
        )
        .route(
            "/mcp/instances",
            console_get(
                list_mcp_instances,
                ConsoleOperation("mcp.instances.view".to_string()),
            )
            .post(
                create_mcp_instance,
                ConsoleOperation("mcp.instances.create".to_string()),
            ),
        )
        .route(
            "/mcp/instances/page",
            console_get(
                list_mcp_instances_page,
                ConsoleOperation("mcp.instances.view".to_string()),
            )
            .fallback_to_resource("/mcp/instances/:instance_id", &instances),
        )
        .route(
            "/mcp/instances/:instance_id/copy",
            console_post(
                copy_mcp_instance,
                ConsoleOperation("mcp.instances.copy".to_string()),
            ),
        )
        .route("/mcp/instances/:instance_id", instances)
        .route(
            "/mcp/instances/:instance_id/client-credential",
            console_get(
                get_mcp_client_credential,
                ConsoleOperation("mcp.client_credential.reveal".to_string()),
            )
            .put(
                save_mcp_client_credential,
                ConsoleOperation("mcp.client_credential.save".to_string()),
            )
            .delete(
                delete_mcp_client_credential,
                ConsoleOperation("mcp.client_credential.delete".to_string()),
            ),
        )
        .route(
            "/mcp/instances/:instance_id/directory",
            console_get(
                directory::get_instance_directory,
                ConsoleOperation("mcp.directory.view".to_string()),
            )
            .put(
                directory::replace_instance_directory,
                ConsoleOperation("mcp.directory.replace".to_string()),
            ),
        )
        .route(
            "/mcp/instances/:instance_id/groups",
            console_post(
                upsert_mcp_group,
                ConsoleOperation("mcp.groups.upsert".to_string()),
            )
            .delete(
                delete_mcp_group,
                ConsoleOperation("mcp.groups.delete".to_string()),
            ),
        )
        .route(
            "/mcp/instances/:instance_id/groups/move",
            console_post(
                move_mcp_group,
                ConsoleOperation("mcp.groups.move".to_string()),
            ),
        )
        .route(
            "/mcp/instances/:instance_id/tool-bindings",
            console_post(
                create_mcp_tool_binding,
                ConsoleOperation("mcp.tool_bindings.create".to_string()),
            ),
        )
        .route(
            "/mcp/tool-bindings/:binding_id",
            console_put(
                update_mcp_tool_binding,
                ConsoleOperation("mcp.tool_bindings.update".to_string()),
            )
            .delete(
                delete_mcp_tool_binding,
                ConsoleOperation("mcp.tool_bindings.delete".to_string()),
            ),
        )
        .route(
            "/mcp/tools",
            console_get(
                list_mcp_tools,
                ConsoleOperation("mcp.tools.view".to_string()),
            )
            .post(
                create_mcp_tool,
                ConsoleOperation("mcp.tools.create".to_string()),
            ),
        )
        .route(
            "/mcp/tools/page",
            console_get(
                list_mcp_tools_page,
                ConsoleOperation("mcp.tools.view".to_string()),
            )
            .fallback_to_resource("/mcp/tools/:tool_id", &tools),
        )
        .route("/mcp/tools/:tool_id", tools)
        .route(
            "/mcp/tools/:tool_id/description/refresh",
            console_post(
                refresh_mcp_tool_description,
                ConsoleOperation("mcp.tools.description.refresh".to_string()),
            ),
        )
        .route(
            "/mcp/tools/:tool_id/description-check",
            console_post(
                check_mcp_tool_description,
                ConsoleOperation("mcp.tools.description.check".to_string()),
            ),
        )
        .route(
            "/mcp/debug/execute",
            console_post(
                execute_mcp_debug,
                ConsoleOperation("mcp.debug.execute".to_string()),
            ),
        )
        .route(
            "/mcp/instances/:instance_id/discovery-policy",
            console_get(
                get_mcp_instance_discovery_policy,
                ConsoleOperation("mcp.discovery_policy.view".to_string()),
            )
            .put(
                update_mcp_instance_discovery_policy,
                ConsoleOperation("mcp.discovery_policy.update".to_string()),
            ),
        )
        .merge(bundles::route_assembly())
        .merge(upstream::route_assembly())
}

#[utoipa::path(
    get,
    path = "/api/console/mcp/instances/{instance_id}/client-credential",
    operation_id = "mcp.client_credential.reveal",
    summary = "Reveal MCP client credential",
    description = "Allow users to reveal MCP client credential",
    params(("instance_id" = String, Path, description = "MCP instance identifier")),
    responses((status = 200, body = McpClientCredentialResponse), (status = 400, body = crate::error_response::ErrorBody), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody), (status = 500, body = crate::error_response::ErrorBody))
)]
pub async fn get_mcp_client_credential(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
) -> Result<Json<ApiSuccess<McpClientCredentialResponse>>, ApiError> {
    let interface_core::McpCoreOutput::Credential(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.client-credential.get.v1",
        interface_core::McpCoreInput::GetCredential(instance_id),
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(
    put,
    path = "/api/console/mcp/instances/{instance_id}/client-credential",
    operation_id = "mcp.client_credential.save",
    summary = "Save MCP client credential",
    description = "Allow users to save MCP client credential",
    params(("instance_id" = String, Path, description = "MCP instance identifier")),
    request_body = SaveMcpClientCredentialBody,
    responses((status = 200, body = McpClientCredentialResponse), (status = 400, body = crate::error_response::ErrorBody), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody), (status = 500, body = crate::error_response::ErrorBody))
)]
pub async fn save_mcp_client_credential(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    Json(body): Json<SaveMcpClientCredentialBody>,
) -> Result<Json<ApiSuccess<McpClientCredentialResponse>>, ApiError> {
    let interface_core::McpCoreOutput::Credential(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.client-credential.put.v1",
        interface_core::McpCoreInput::SaveCredential(instance_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(
    delete,
    path = "/api/console/mcp/instances/{instance_id}/client-credential",
    operation_id = "mcp.client_credential.delete",
    summary = "Delete MCP client credential",
    description = "Allow users to delete MCP client credential",
    params(("instance_id" = String, Path, description = "MCP instance identifier")),
    responses((status = 204, description = "Client credential removed"), (status = 400, body = crate::error_response::ErrorBody), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody), (status = 500, body = crate::error_response::ErrorBody))
)]
pub async fn delete_mcp_client_credential(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let interface_core::McpCoreOutput::NoContent = invoke_core(
        state,
        headers,
        "http.console.mcp.client-credential.delete.v1",
        interface_core::McpCoreInput::DeleteCredential(instance_id),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/console/mcp/catalog",
    summary = "Get MCP catalog",
    description = "Read the MCP catalog exposed to the caller.", responses((status = 200, body = McpCatalogResponse)))]
pub async fn get_mcp_catalog(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<McpCatalogResponse>>, ApiError> {
    let interface_catalog_routes::McpCatalogOutput::Catalog(value) = invoke_catalog(
        state,
        headers,
        "http.console.mcp.catalog.get.v1",
        interface_catalog_routes::McpCatalogInput::Catalog,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(get, path = "/api/console/mcp/interface-capabilities",
    summary = "List MCP interface capabilities",
    description = "List interface capabilities available to MCP.", params(McpInterfaceCatalogQuery), responses((status = 200, body = [McpInterfaceCatalogEntryResponse])))]
pub async fn list_mcp_interface_capabilities(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<McpInterfaceCatalogQuery>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<Vec<McpInterfaceCatalogEntryResponse>>>, ApiError> {
    let interface_catalog_routes::McpCatalogOutput::Interfaces(value) = invoke_catalog(
        state,
        headers,
        "http.console.mcp.interfaces.get.v1",
        interface_catalog_routes::McpCatalogInput::Interfaces(query),
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(get, path = "/api/console/mcp/list",
    summary = "List MCP items",
    description = "List entries of the requested MCP item collection.", params(McpListQuery), responses((status = 200, body = [McpListItemSummaryResponse])))]
pub async fn list_mcp_items(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<McpListQuery>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<Vec<McpListItemSummaryResponse>>>, ApiError> {
    let interface_catalog_routes::McpCatalogOutput::List(value) = invoke_catalog(
        state,
        headers,
        "http.console.mcp.list.get.v1",
        interface_catalog_routes::McpCatalogInput::List(query),
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(get, path = "/api/console/mcp/export",
    summary = "Export MCP catalog",
    description = "Allow users to export MCP catalog", responses((status = 200, body = McpExportPackageResponse)))]
pub async fn export_mcp_catalog(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<McpExportPackageResponse>>, ApiError> {
    let interface_catalog_routes::McpCatalogOutput::Export(value) = invoke_catalog(
        state,
        headers,
        "http.console.mcp.export.get.v1",
        interface_catalog_routes::McpCatalogInput::Export,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(get, path = "/api/console/mcp/instances",
    summary = "View MCP instances",
    description = "Allow users to view MCP instances", params(McpInstancesQuery), responses((status = 200, body = [McpInstanceResponse])))]
pub async fn list_mcp_instances(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<McpInstancesQuery>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<Vec<McpInstanceResponse>>>, ApiError> {
    let interface_core::McpCoreOutput::Instances(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.instances.get.v1",
        interface_core::McpCoreInput::ListInstances(query),
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(post, path = "/api/console/mcp/instances",
    summary = "Create MCP instances",
    description = "Allow users to create MCP instances", request_body = CreateMcpInstanceBody, responses((status = 201, body = McpInstanceResponse)))]
pub async fn create_mcp_instance(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<CreateMcpInstanceBody>,
) -> Result<(StatusCode, Json<ApiSuccess<McpInstanceResponse>>), ApiError> {
    let interface_core::McpCoreOutput::Instance(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.instances.post.v1",
        interface_core::McpCoreInput::CreateInstance(body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok((StatusCode::CREATED, Json(ApiSuccess::new(*value))))
}

#[utoipa::path(post, path = "/api/console/mcp/instances/{instance_id}/copy",
    summary = "Copy MCP instances",
    description = "Allow users to copy MCP instances", request_body = CopyMcpInstanceBody, responses((status = 201, body = McpInstanceResponse)))]
pub async fn copy_mcp_instance(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(source_instance_id): Path<String>,
    Json(body): Json<CopyMcpInstanceBody>,
) -> Result<(StatusCode, Json<ApiSuccess<McpInstanceResponse>>), ApiError> {
    let interface_core::McpCoreOutput::Instance(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.instances.copy.v1",
        interface_core::McpCoreInput::CopyInstance(source_instance_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok((StatusCode::CREATED, Json(ApiSuccess::new(*value))))
}

#[utoipa::path(put, path = "/api/console/mcp/instances/{instance_id}",
    summary = "Update MCP instances",
    description = "Allow users to update MCP instances", request_body = CreateMcpInstanceBody, responses((status = 200, body = McpInstanceResponse)))]
pub async fn update_mcp_instance(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    Json(body): Json<CreateMcpInstanceBody>,
) -> Result<Json<ApiSuccess<McpInstanceResponse>>, ApiError> {
    let interface_core::McpCoreOutput::Instance(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.instances.put.v1",
        interface_core::McpCoreInput::UpdateInstance(instance_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(*value)))
}

#[utoipa::path(delete, path = "/api/console/mcp/instances/{instance_id}",
    summary = "Delete MCP instances",
    description = "Allow users to delete MCP instances", responses((status = 204)))]
pub async fn delete_mcp_instance(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let interface_core::McpCoreOutput::NoContent = invoke_core(
        state,
        headers,
        "http.console.mcp.instances.delete.v1",
        interface_core::McpCoreInput::DeleteInstance(instance_id),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/console/mcp/instances/{instance_id}/groups",
    summary = "Upsert MCP groups",
    description = "Allow users to save MCP groups", request_body = UpsertMcpGroupBody, responses((status = 200, body = McpGroupResponse)))]
pub async fn upsert_mcp_group(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    Json(body): Json<UpsertMcpGroupBody>,
) -> Result<Json<ApiSuccess<McpGroupResponse>>, ApiError> {
    let interface_core::McpCoreOutput::Group(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.groups.post.v1",
        interface_core::McpCoreInput::UpsertGroup(instance_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(
    operation_id = "mcp.groups.move",post, path = "/api/console/mcp/instances/{instance_id}/groups/move",
    description = "Allow users to move MCP groups", request_body = MoveMcpGroupBody, responses((status = 200, body = McpGroupResponse)))]
pub async fn move_mcp_group(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    Json(body): Json<MoveMcpGroupBody>,
) -> Result<Json<ApiSuccess<McpGroupResponse>>, ApiError> {
    let interface_core::McpCoreOutput::Group(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.groups.move.v1",
        interface_core::McpCoreInput::MoveGroup(instance_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(delete, path = "/api/console/mcp/instances/{instance_id}/groups",
    summary = "Delete MCP groups",
    description = "Allow users to delete MCP groups", params(DeleteMcpGroupQuery), responses((status = 204)))]
pub async fn delete_mcp_group(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    Query(query): Query<DeleteMcpGroupQuery>,
) -> Result<StatusCode, ApiError> {
    let interface_core::McpCoreOutput::NoContent = invoke_core(
        state,
        headers,
        "http.console.mcp.groups.delete.v1",
        interface_core::McpCoreInput::DeleteGroup(instance_id, query),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/console/mcp/tools",
    summary = "List MCP tools",
    description = "Retrieve the MCP tool collection.", responses((status = 200, body = [McpToolResponse])))]
pub async fn list_mcp_tools(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<Vec<McpToolResponse>>>, ApiError> {
    let interface_tools::McpToolsOutput::Tools(value) = invoke_tools(
        state,
        headers,
        "http.console.mcp.tools.get.v1",
        interface_tools::McpToolsInput::List,
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(post, path = "/api/console/mcp/tools",
    summary = "Create MCP tools",
    description = "Allow users to create MCP tools", request_body = CreateMcpToolBody, responses((status = 201, body = McpToolResponse)))]
pub async fn create_mcp_tool(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<CreateMcpToolBody>,
) -> Result<(StatusCode, Json<ApiSuccess<McpToolResponse>>), ApiError> {
    let interface_tools::McpToolsOutput::Tool(value) = invoke_tools(
        state,
        headers,
        "http.console.mcp.tools.post.v1",
        interface_tools::McpToolsInput::Create(body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok((StatusCode::CREATED, Json(ApiSuccess::new(value))))
}

#[utoipa::path(get, path = "/api/console/mcp/tools/{tool_id}",
    summary = "Get MCP tool",
    description = "Read the definition of a single MCP tool.", params(("tool_id" = String, Path, description = "Tool ID"), ("tool_id" = Option<String>, Query, description = "Only on tools/by-id: use page to read the tool whose ID is page.")), responses((status = 200, body = McpToolResponse)))]
pub async fn get_mcp_tool(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(tool_id): Path<String>,
    RawQuery(query): RawQuery,
) -> Result<Json<ApiSuccess<McpToolResponse>>, ApiError> {
    let tool_id = reserved_page_id(tool_id, query.as_deref(), "tool_id");
    let interface_tools::McpToolsOutput::Tool(value) = invoke_tools(
        state,
        headers,
        "http.console.mcp.tool.get.v1",
        interface_tools::McpToolsInput::Get(tool_id),
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(put, path = "/api/console/mcp/tools/{tool_id}",
    summary = "Update MCP tools",
    description = "Allow users to update MCP tools", request_body = UpdateMcpToolBody, responses((status = 200, body = McpToolResponse)))]
pub async fn update_mcp_tool(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(tool_id): Path<String>,
    Json(body): Json<UpdateMcpToolBody>,
) -> Result<Json<ApiSuccess<McpToolResponse>>, ApiError> {
    let interface_tools::McpToolsOutput::Tool(value) = invoke_tools(
        state,
        headers,
        "http.console.mcp.tool.put.v1",
        interface_tools::McpToolsInput::Update(tool_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(delete, path = "/api/console/mcp/tools/{tool_id}",
    summary = "Delete MCP tools",
    description = "Allow users to delete MCP tools", responses((status = 204)))]
pub async fn delete_mcp_tool(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(tool_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let interface_tools::McpToolsOutput::NoContent = invoke_tools(
        state,
        headers,
        "http.console.mcp.tool.delete.v1",
        interface_tools::McpToolsInput::Delete(tool_id),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/console/mcp/tools/{tool_id}/description/refresh",
    summary = "Refresh MCP tools description",
    description = "Allow users to refresh MCP tool descriptions", responses((status = 200, body = McpToolResponse)))]
pub async fn refresh_mcp_tool_description(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(tool_id): Path<String>,
) -> Result<Json<ApiSuccess<McpToolResponse>>, ApiError> {
    let interface_tools::McpToolsOutput::Tool(value) = invoke_tools(
        state,
        headers,
        "http.console.mcp.tool-description.refresh.v1",
        interface_tools::McpToolsInput::RefreshDescription(tool_id),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(post, path = "/api/console/mcp/tools/{tool_id}/description-check",
    summary = "Check MCP tools description",
    description = "Allow users to check MCP tool descriptions", request_body = McpDescriptionCheckBody, responses((status = 200, body = McpDescriptionCheckResponse)))]
pub async fn check_mcp_tool_description(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(tool_id): Path<String>,
    Json(body): Json<McpDescriptionCheckBody>,
) -> Result<Json<ApiSuccess<McpDescriptionCheckResponse>>, ApiError> {
    let interface_tools::McpToolsOutput::Check(value) = invoke_tools(
        state,
        headers,
        "http.console.mcp.tool-description.check.v1",
        interface_tools::McpToolsInput::CheckDescription(tool_id, body),
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(post, path = "/api/console/mcp/debug/execute",
    summary = "Execute MCP debug",
    description = "Allow users to execute MCP request", request_body = McpDebugExecuteBody, responses((status = 200, body = Value)))]
pub async fn execute_mcp_debug(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<McpDebugExecuteBody>,
) -> Result<Response, ApiError> {
    let forwarding = debug_dispatch_forwarding(&headers)?;
    match invoke_debug(
        state,
        headers,
        interface_debug::McpDebugInput { body, forwarding },
    )
    .await?
    {
        interface_debug::McpDebugOutput::Json(result) => {
            Ok(Json(ApiSuccess::new(result)).into_response())
        }
        interface_debug::McpDebugOutput::Target(response) => debug_target_response(response),
    }
}

fn debug_dispatch_forwarding(
    headers: &HeaderMap,
) -> Result<crate::openapi_interface::CallableDispatchForwarding, ApiError> {
    let callable_depth = headers
        .get("x-1flowbase-callable-depth")
        .map(|value| {
            value
                .to_str()
                .map_err(|_| {
                    control_plane::errors::ControlPlaneError::InvalidInput(
                        "callable_dispatch_depth",
                    )
                })?
                .parse::<u8>()
                .map_err(|_| {
                    control_plane::errors::ControlPlaneError::InvalidInput(
                        "callable_dispatch_depth",
                    )
                })
        })
        .transpose()?
        .unwrap_or(0);
    Ok(crate::openapi_interface::CallableDispatchForwarding {
        cookie: headers.get("cookie").map(|value| value.as_bytes().to_vec()),
        authorization: headers
            .get("authorization")
            .map(|value| value.as_bytes().to_vec()),
        accept_language: headers
            .get("accept-language")
            .map(|value| value.as_bytes().to_vec()),
        csrf_token: headers
            .get("x-csrf-token")
            .map(|value| value.as_bytes().to_vec()),
        callable_depth,
    })
}

fn debug_target_response(
    target: crate::openapi_interface::CallableDispatchHttpResponse,
) -> Result<Response, ApiError> {
    let mut response = Response::new(Body::from(target.body));
    *response.status_mut() = StatusCode::from_u16(target.status)
        .map_err(|_| control_plane::errors::ControlPlaneError::InvalidInput("callable_response"))?;
    for header in target.headers {
        response.headers_mut().insert(
            HeaderName::from_bytes(header.name.as_bytes()).map_err(|_| {
                control_plane::errors::ControlPlaneError::InvalidInput("callable_response")
            })?,
            HeaderValue::from_bytes(&header.value).map_err(|_| {
                control_plane::errors::ControlPlaneError::InvalidInput("callable_response")
            })?,
        );
    }
    Ok(response)
}

#[utoipa::path(post, path = "/api/console/mcp/instances/{instance_id}/tool-bindings",
    summary = "Create MCP tool bindings",
    description = "Allow users to create MCP tool bindings", request_body = CreateMcpToolBindingBody, responses((status = 201, body = McpToolBindingResponse)))]
pub async fn create_mcp_tool_binding(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(instance_id): Path<String>,
    Json(body): Json<CreateMcpToolBindingBody>,
) -> Result<(StatusCode, Json<ApiSuccess<McpToolBindingResponse>>), ApiError> {
    let interface_core::McpCoreOutput::Binding(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.bindings.post.v1",
        interface_core::McpCoreInput::CreateBinding(instance_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok((StatusCode::CREATED, Json(ApiSuccess::new(value))))
}

#[utoipa::path(put, path = "/api/console/mcp/tool-bindings/{binding_id}",
    summary = "Update MCP tool bindings",
    description = "Allow users to update MCP tool bindings", request_body = UpdateMcpToolBindingBody, responses((status = 200, body = McpToolBindingResponse)))]
pub async fn update_mcp_tool_binding(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(binding_id): Path<String>,
    Json(body): Json<UpdateMcpToolBindingBody>,
) -> Result<Json<ApiSuccess<McpToolBindingResponse>>, ApiError> {
    let interface_core::McpCoreOutput::Binding(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.bindings.put.v1",
        interface_core::McpCoreInput::UpdateBinding(binding_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(delete, path = "/api/console/mcp/tool-bindings/{binding_id}",
    summary = "Delete MCP tool bindings",
    description = "Allow users to delete MCP tool bindings", responses((status = 204)))]
pub async fn delete_mcp_tool_binding(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(binding_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let interface_core::McpCoreOutput::NoContent = invoke_core(
        state,
        headers,
        "http.console.mcp.bindings.delete.v1",
        interface_core::McpCoreInput::DeleteBinding(binding_id),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/console/mcp/instances/{instance_id}/discovery-policy",
    summary = "View MCP discovery policy",
    description = "Allow users to view MCP discovery policy", responses((status = 200, body = McpInstanceDiscoveryPolicyResponse)))]
pub async fn get_mcp_instance_discovery_policy(
    State(state): State<Arc<ApiState>>,
    Path(instance_id): Path<String>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<McpInstanceDiscoveryPolicyResponse>>, ApiError> {
    let interface_core::McpCoreOutput::DiscoveryPolicy(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.discovery-policy.get.v1",
        interface_core::McpCoreInput::GetDiscoveryPolicy(instance_id),
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(put, path = "/api/console/mcp/instances/{instance_id}/discovery-policy",
    summary = "Update MCP discovery policy",
    description = "Allow users to update MCP discovery policy", request_body = UpdateMcpInstanceDiscoveryPolicyBody, responses((status = 200, body = McpInstanceDiscoveryPolicyResponse)))]
pub async fn update_mcp_instance_discovery_policy(
    State(state): State<Arc<ApiState>>,
    Path(instance_id): Path<String>,
    headers: HeaderMap,
    Json(body): Json<UpdateMcpInstanceDiscoveryPolicyBody>,
) -> Result<Json<ApiSuccess<McpInstanceDiscoveryPolicyResponse>>, ApiError> {
    let interface_core::McpCoreOutput::DiscoveryPolicy(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.discovery-policy.put.v1",
        interface_core::McpCoreInput::UpdateDiscoveryPolicy(instance_id, body),
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

fn parse_uuid(raw: &str, field: &'static str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw)
        .map_err(|_| control_plane::errors::ControlPlaneError::InvalidInput(field).into())
}

fn interface_target_id(target: &McpToolExecutionTargetDto) -> Result<&str, ApiError> {
    match target {
        McpToolExecutionTargetDto::InterfaceWrapper { interface_id } => Ok(interface_id),
        McpToolExecutionTargetDto::McpProxy { .. } => {
            Err(control_plane::errors::ControlPlaneError::InvalidInput("execution_target").into())
        }
        McpToolExecutionTargetDto::AssistantClient { .. } => {
            Err(control_plane::errors::ControlPlaneError::InvalidInput("execution_target").into())
        }
    }
}

fn to_domain_execution_target(
    target: &McpToolExecutionTargetDto,
) -> Result<domain::McpToolExecutionTarget, ApiError> {
    Ok(match target {
        McpToolExecutionTargetDto::InterfaceWrapper { interface_id } => {
            domain::McpToolExecutionTarget::InterfaceWrapper {
                interface_id: interface_id.clone(),
            }
        }
        McpToolExecutionTargetDto::McpProxy {
            upstream_connection_id,
            remote_tool_name,
            source_schema_hash,
        } => domain::McpToolExecutionTarget::McpProxy {
            upstream_connection_id: parse_uuid(upstream_connection_id, "upstream_connection_id")?,
            remote_tool_name: remote_tool_name.clone(),
            source_schema_hash: source_schema_hash.clone(),
        },
        McpToolExecutionTargetDto::AssistantClient { capability_code } => {
            domain::McpToolExecutionTarget::AssistantClient {
                capability_code: capability_code.clone(),
            }
        }
    })
}

fn parse_instance_status(value: &str) -> Result<domain::McpInstanceStatus, ApiError> {
    match value {
        "draft" => Ok(domain::McpInstanceStatus::Draft),
        "enabled" => Ok(domain::McpInstanceStatus::Enabled),
        "disabled" => Ok(domain::McpInstanceStatus::Disabled),
        "archived" => Ok(domain::McpInstanceStatus::Archived),
        _ => Err(control_plane::errors::ControlPlaneError::InvalidInput("status").into()),
    }
}

fn parse_tool_status(value: &str) -> Result<domain::McpToolStatus, ApiError> {
    match value {
        "draft" => Ok(domain::McpToolStatus::Draft),
        "enabled" => Ok(domain::McpToolStatus::Enabled),
        "disabled" => Ok(domain::McpToolStatus::Disabled),
        "archived" => Ok(domain::McpToolStatus::Archived),
        _ => Err(control_plane::errors::ControlPlaneError::InvalidInput("status").into()),
    }
}

fn parse_risk_level(value: &str) -> Result<domain::McpRiskLevel, ApiError> {
    match value {
        "low" => Ok(domain::McpRiskLevel::Low),
        "medium" => Ok(domain::McpRiskLevel::Medium),
        "high" => Ok(domain::McpRiskLevel::High),
        "critical" => Ok(domain::McpRiskLevel::Critical),
        _ => Err(control_plane::errors::ControlPlaneError::InvalidInput("risk_level").into()),
    }
}

fn to_instance_command(
    actor_user_id: Uuid,
    body: CreateMcpInstanceBody,
) -> Result<CreateMcpInstanceCommand, ApiError> {
    Ok(CreateMcpInstanceCommand {
        actor_user_id,
        instance_id: body.instance_id,
        name: body.name,
        description_short: body.description_short,
        status: parse_instance_status(&body.status)?,
        default_entry_path: body.default_entry_path,
        webmcp_exposure: parse_webmcp_exposure(&body.webmcp_exposure)?,
    })
}

fn parse_webmcp_exposure(value: &str) -> Result<domain::WebMcpExposure, ApiError> {
    match value {
        "disabled" => Ok(domain::WebMcpExposure::Disabled),
        "authenticated_session" => Ok(domain::WebMcpExposure::AuthenticatedSession),
        _ => Err(control_plane::errors::ControlPlaneError::InvalidInput("webmcp_exposure").into()),
    }
}

fn to_create_tool_command(
    actor_user_id: Uuid,
    body: CreateMcpToolBody,
    interface_entry: domain::McpInterfaceCatalogEntry,
) -> Result<CreateMcpToolCommand, ApiError> {
    Ok(CreateMcpToolCommand {
        actor_user_id,
        tool_id: body.tool_id,
        des_id: body.des_id,
        name: body.name,
        short_description: body.short_description,
        full_description: body.full_description.unwrap_or_default(),
        interface_entry,
        input_mapping: body.input_mapping,
        output_mapping: body.output_mapping,
        max_inline_chars: body.max_inline_chars,
        response_fields: body.response_fields,
        status: parse_tool_status(&body.status)?,
    })
}

fn to_update_tool_command(
    actor_user_id: Uuid,
    tool_id: String,
    body: UpdateMcpToolBody,
    interface_entry: domain::McpInterfaceCatalogEntry,
) -> Result<UpdateMcpToolCommand, ApiError> {
    Ok(UpdateMcpToolCommand {
        actor_user_id,
        tool_id,
        des_id: body.des_id,
        name: body.name,
        short_description: body.short_description,
        full_description: body.full_description.unwrap_or_default(),
        interface_entry,
        input_mapping: body.input_mapping,
        output_mapping: body.output_mapping,
        max_inline_chars: body.max_inline_chars,
        response_fields: body.response_fields,
        status: parse_tool_status(&body.status)?,
    })
}

#[cfg(test)]
mod tests;

#[utoipa::path(get, path = "/api/console/mcp/interface-capabilities/page", summary = "List MCP interface capabilities page", description = "Returns a filtered page of MCP interface capabilities without their schemas.", params(McpInterfaceCapabilitiesPageQuery), responses((status = 200, body = McpInterfaceCapabilityPageResponse)))]
pub async fn list_mcp_interface_capabilities_page(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<McpInterfaceCapabilitiesPageQuery>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<McpInterfaceCapabilityPageResponse>>, ApiError> {
    let interface_catalog_routes::McpCatalogOutput::InterfacesPage(value) = invoke_catalog(
        state,
        headers,
        "http.console.mcp.interfaces.page.get.v1",
        interface_catalog_routes::McpCatalogInput::InterfacesPage(query),
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(get, path = "/api/console/mcp/interface-capabilities/{interface_id}", summary = "Get MCP interface capability", description = "Returns the full contract for a single visible MCP interface capability.", params(("interface_id" = String, Path, description = "Interface capability ID"), ("interface_id" = Option<String>, Query, description = "Only on interface-capabilities/by-id: use page to read the interface whose ID is page.")), responses((status = 200, body = McpInterfaceCatalogEntryResponse), (status = 404, description = "Interface capability not found")))]
pub async fn get_mcp_interface_capability(
    State(state): State<Arc<ApiState>>,
    Path(interface_id): Path<String>,
    RawQuery(query): RawQuery,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<McpInterfaceCatalogEntryResponse>>, ApiError> {
    let interface_id = reserved_page_id(interface_id, query.as_deref(), "interface_id");
    let interface_catalog_routes::McpCatalogOutput::Interface(value) = invoke_catalog(
        state,
        headers,
        "http.console.mcp.interfaces.detail.get.v1",
        interface_catalog_routes::McpCatalogInput::Interface(interface_id),
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(*value)))
}

#[utoipa::path(get, path = "/api/console/mcp/instances/page", summary = "List MCP instances page", description = "Returns a filtered page of MCP instances with group and tool binding counts.", params(McpInstancePageHttpQuery), responses((status = 200, body = McpInstancePageResponse)))]
pub async fn list_mcp_instances_page(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<McpInstancePageHttpQuery>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<McpInstancePageResponse>>, ApiError> {
    let interface_core::McpCoreOutput::InstancesPage(value) = invoke_core(
        state,
        headers,
        "http.console.mcp.instances.page.get.v1",
        interface_core::McpCoreInput::InstancesPage(query),
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}

#[utoipa::path(get, path = "/api/console/mcp/tools/page", summary = "List MCP tools page", description = "Returns a filtered page of MCP tools without schemas, mappings, or full descriptions.", params(McpToolPageHttpQuery), responses((status = 200, body = McpToolSummaryPageResponse)))]
pub async fn list_mcp_tools_page(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<McpToolPageHttpQuery>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<McpToolSummaryPageResponse>>, ApiError> {
    let interface_tools::McpToolsOutput::ToolsPage(value) = invoke_tools(
        state,
        headers,
        "http.console.mcp.tools.page.get.v1",
        interface_tools::McpToolsInput::ToolsPage(query),
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(value)))
}
