use std::sync::Arc;

use axum::{
    extract::{rejection::JsonRejection, OriginalUri, Path, State},
    http::{
        header::{AUTHORIZATION, COOKIE},
        HeaderMap, StatusCode,
    },
    Json, Router,
};
use control_plane::mcp_management::McpManagementService;
use domain::mcp_management::McpInstanceStatus;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use interface_runtime::{InterfaceInvocationError, InterfaceInvocationKernel, InterfaceProtocol};

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    middleware::require_session::{with_server_delegated_request_context, RequestContext},
};
use interface_operation::{
    McpForwardHeader, McpInvocationInput, McpInvocationOutput, McpInvocationTargetError,
    McpToolCallPort, McpToolInvocationContext,
};

pub mod client_context;
mod input_schema;
mod interface_operation;
mod protocol_version;
pub mod resources;
pub mod result_delivery;
pub mod virtual_ui;

pub(crate) const JSON_RPC_RESPONSE_MAX_BYTES: usize = 256 * 1024;
pub const MCP_INVOCATION_BINDING_ID: &str = "mcp.user-api-key.invoke.v1";

pub struct McpToolArguments(Value);

impl McpToolArguments {
    fn from_protocol(value: Value) -> Result<Self, ()> {
        if serde_json::to_vec(&value).map_or(true, |bytes| bytes.len() > 2 * 1024 * 1024) {
            return Err(());
        }
        Ok(Self(value))
    }

    fn into_value(self) -> Value {
        self.0
    }
}

pub enum McpCallOutcome {
    Success(Value),
    Error {
        code: i32,
        message: &'static str,
        data: Option<Value>,
    },
}

#[derive(Deserialize)]
struct JsonRpcRequest {
    jsonrpc: String,
    id: Option<Value>,
    method: String,
    #[serde(default)]
    params: Value,
}

#[derive(Serialize)]
struct JsonRpcResponse {
    jsonrpc: &'static str,
    id: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<Value>,
    #[serde(skip_serializing_if = "Option::is_none")]
    error: Option<Value>,
}

pub fn router() -> Router<Arc<ApiState>> {
    route_assembly().into_router()
}

pub fn route_assembly() -> crate::external_route_assembly::ExternalRouteAssembly<Arc<ApiState>> {
    crate::external_route_assembly::ExternalRouteAssembly::new().route(
        "/mcp/:instance_id",
        crate::external_route_assembly::mcp_post(handle_mcp_request, MCP_INVOCATION_BINDING_ID),
    )
}

async fn handle_mcp_request(
    State(state): State<Arc<ApiState>>,
    Path(instance_id): Path<String>,
    OriginalUri(uri): OriginalUri,
    headers: HeaderMap,
    request: Result<Json<JsonRpcRequest>, JsonRejection>,
) -> Result<(StatusCode, Json<JsonRpcResponse>), ApiError> {
    if let Ok(Json(r)) = &request {
        api_host_kernel::request_observation::identify_mcp(&r.method, &r.params);
    }
    let mut origins = url::form_urlencoded::parse(uri.query().unwrap_or_default().as_bytes())
        .filter(|(name, _)| name == "origin");
    let explicit = origins
        .next()
        .map(|(_, value)| {
            api_host_kernel::routes::request_origin::explicit_origin(&value)
                .ok_or_else(control_plane::mcp_oauth::OAuthError::invalid)
        })
        .transpose()?;
    if origins.next().is_some() {
        return Err(control_plane::mcp_oauth::OAuthError::invalid().into());
    }
    let public_origin = explicit
        .as_ref()
        .map(|url| crate::routes::mcp_oauth::PublicOrigin {
            origin: url.origin().ascii_serialization(),
            explicit: true,
        });
    let boot_snapshot = state
        .extension_boot_snapshot
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("extension boot snapshot is unavailable"))?;
    let snapshot = boot_snapshot
        .interface_registry()
        .ok_or_else(|| anyhow::anyhow!("interface registry is unavailable"))?
        .snapshot();
    let binding_id = interface_runtime::BindingId::new(MCP_INVOCATION_BINDING_ID)
        .expect("static binding id is valid");
    let _activated_authentication = snapshot
        .authentication(&binding_id)
        .ok_or_else(|| anyhow::anyhow!("MCP authentication activation is unavailable"))?;
    let authenticated = boot_snapshot
        .authenticate_invocation::<_, interface_runtime::UserPrincipal>(
            Arc::clone(&snapshot),
            &binding_id,
            InterfaceProtocol::Mcp,
            crate::extension_bus::McpUserApiKeyAuthenticationCredential {
                instance_id: instance_id.clone(),
                state: Arc::clone(&state),
                headers: headers.clone(),
                public_origin,
            },
        )
        .await
        .map_err(|_| {
            if let Some(metadata_url) =
                crate::routes::mcp_oauth::request_public_origin(&headers, &uri)
                    .ok()
                    .and_then(|context| context.metadata(&instance_id).ok())
            {
                ApiError::from(crate::routes::mcp_oauth::McpAuthenticationRequired { metadata_url })
            } else {
                ApiError::from(control_plane::errors::ControlPlaneError::NotAuthenticated)
            }
        })?;
    let actor = authenticated.principal().actor().clone();
    // Discovery probes may omit Content-Type/body. Authenticate first so they
    // receive the OAuth challenge instead of an extractor rejection.
    let Json(request) = request.map_err(ApiError::from)?;
    let user = state
        .store
        .find_user_by_id(actor.user_id)
        .await?
        .ok_or(control_plane::errors::ControlPlaneError::NotAuthenticated)?;
    if request.jsonrpc != "2.0" {
        return Ok(jsonrpc_error(request.id, -32600, "Invalid Request"));
    }

    let protocol_version =
        match protocol_version::negotiate(&request.method, &request.params, &headers) {
            Ok(version) => version,
            Err(message) => {
                let (_, response) = jsonrpc_error(request.id, -32602, message);
                return Ok((StatusCode::BAD_REQUEST, response));
            }
        };

    let catalog = McpManagementService::new(state.store.clone())
        .read_catalog_for_actor(&actor)
        .await?;
    let instance = catalog
        .instances
        .iter()
        .find(|candidate| {
            candidate.instance_id == instance_id && candidate.status == McpInstanceStatus::Enabled
        })
        .ok_or(control_plane::errors::ControlPlaneError::NotFound(
            "mcp_instance",
        ))?;
    let scope = virtual_ui::VirtualMcpScope::single(instance_id);
    let mut input = match request.method.as_str() {
        "initialize" => McpInvocationInput::Initialize {
            instance_name: instance.name.clone(),
        },
        "notifications/initialized" => McpInvocationInput::InitializedNotification,
        "tools/list" => McpInvocationInput::ToolsList {
            path_regex_enabled: scope.path_regex_enabled(&catalog),
        },
        "tools/call" | "resources/read" | "resources/list" | "resources/templates/list" => {
            let (name, arguments) = match protocol_call(&request.method, &request.params) {
                Ok(call) => call,
                Err(message) => return Ok(jsonrpc_error(request.id, -32602, message)),
            };
            let Ok(arguments) = McpToolArguments::from_protocol(arguments) else {
                return Ok(jsonrpc_error(request.id, -32602, "Invalid arguments"));
            };
            McpInvocationInput::ToolCall {
                name: name.to_string(),
                arguments,
                context: McpToolInvocationContext {
                    headers: Vec::new(),
                    client_context: client_context::McpClientContext::from_protocol(
                        request.params.get("_meta"),
                        &headers,
                    ),
                    user: user.clone(),
                    actor: actor.clone(),
                    catalog: catalog.clone(),
                    scope: scope.clone(),
                },
            }
        }
        _ => return Ok(jsonrpc_error(request.id, -32601, "Method not found")),
    };
    let mut sanitized_headers = headers;
    sanitized_headers.remove(AUTHORIZATION);
    sanitized_headers.remove(COOKIE);
    sanitized_headers.remove("x-csrf-token");
    if let McpInvocationInput::ToolCall { context, .. } = &mut input {
        context.client_context.explicit_origin = explicit
            .as_ref()
            .map(|url| url.origin().ascii_serialization());
        context.headers = sanitized_headers
            .iter()
            .map(|(name, value)| McpForwardHeader {
                name: name.as_str().to_string(),
                value: value.as_bytes().to_vec(),
            })
            .collect();
    }
    let outcome =
        InterfaceInvocationKernel::new(Arc::new(interface_operation::McpInvocationAuthorization))
            .invoke::<McpInvocationInput, McpInvocationOutput, McpInvocationTargetError>(
                snapshot,
                authenticated.into_envelope(input),
            )
            .await
            .map_err(|failure| mcp_interface_error(failure.into_error()))?;
    let _receipt = outcome.receipt().clone().projected();
    match outcome.into_value() {
        McpInvocationOutput::Initialized { instance_name } => Ok(bounded_jsonrpc_response(
            StatusCode::OK,
            JsonRpcResponse {
                jsonrpc: "2.0",
                id: request.id,
                result: Some(
                    json!({"protocolVersion":protocol_version,"capabilities":resources::capabilities(),"serverInfo":{"name":instance_name,"version":env!("CARGO_PKG_VERSION")}}),
                ),
                error: None,
            },
        )),
        McpInvocationOutput::NotificationAccepted => Ok(bounded_jsonrpc_response(
            StatusCode::ACCEPTED,
            JsonRpcResponse {
                jsonrpc: "2.0",
                id: request.id,
                result: None,
                error: None,
            },
        )),
        McpInvocationOutput::ToolsListed { path_regex_enabled } => Ok(bounded_jsonrpc_response(
            StatusCode::OK,
            JsonRpcResponse {
                jsonrpc: "2.0",
                id: request.id,
                result: Some(protocol_version::project(
                    json!({"tools": virtual_ui::meta_tools(path_regex_enabled)}),
                    protocol_version,
                )),
                error: None,
            },
        )),
        McpInvocationOutput::ToolCalled(McpCallOutcome::Success(result)) => {
            Ok(bounded_jsonrpc_response(
                StatusCode::OK,
                JsonRpcResponse {
                    jsonrpc: "2.0",
                    id: request.id,
                    result: Some(protocol_version::project(result, protocol_version)),
                    error: None,
                },
            ))
        }
        McpInvocationOutput::ToolCalled(McpCallOutcome::Error {
            code,
            message,
            data,
        }) => Ok(match data {
            Some(data) => jsonrpc_error_data(request.id, code, message, data),
            None => jsonrpc_error(request.id, code, message),
        }),
    }
}

/// Project resources through the same typed ToolCall entry and invocation kernel.
fn protocol_call<'a>(method: &str, params: &'a Value) -> Result<(&'a str, Value), &'static str> {
    match method {
        "resources/read" => {
            let uri = params
                .get("uri")
                .and_then(Value::as_str)
                .ok_or("Invalid resource URI")?;
            Ok((resources::READ_TOOL, json!({"uri":uri})))
        }
        "resources/list" | "resources/templates/list" => {
            let mut arguments = json!({});
            if let Some(cursor) = params.get("cursor") {
                if !cursor.is_string() {
                    return Err("Invalid resource cursor");
                }
                arguments["cursor"] = cursor.clone();
            }
            Ok((
                if method == "resources/list" {
                    resources::LIST_TOOL
                } else {
                    resources::TEMPLATES_TOOL
                },
                arguments,
            ))
        }
        _ => {
            let name = params
                .get("name")
                .and_then(Value::as_str)
                .ok_or("Invalid name")?;
            Ok((
                name,
                params
                    .get("arguments")
                    .cloned()
                    .unwrap_or_else(|| json!({})),
            ))
        }
    }
}

pub struct McpToolCallDependencies {
    pub runtime_dependencies: virtual_ui::RuntimeInternalToolInvokerDependencies,
    pub interface_catalog:
        crate::routes::mcp_management::interface_catalog::McpInterfaceCatalogDependencies,
    pub interface_registry:
        Arc<dyn crate::routes::mcp_management::interface_catalog::McpInterfaceRegistrySnapshotPort>,
    pub interface_dispatch: Arc<dyn virtual_ui::McpInterfaceDispatchPort>,
}

struct McpToolCallAdapter(McpToolCallDependencies);

pub fn mcp_tool_call_port(dependencies: McpToolCallDependencies) -> Arc<dyn McpToolCallPort> {
    Arc::new(McpToolCallAdapter(dependencies))
}

impl McpToolCallPort for McpToolCallAdapter {
    fn call(
        &self,
        name: String,
        arguments: McpToolArguments,
        context: McpToolInvocationContext,
    ) -> interface_operation::McpCallFuture<'_> {
        Box::pin(async move {
            let mut headers = HeaderMap::new();
            for header in context.headers {
                let name = axum::http::HeaderName::from_bytes(header.name.as_bytes())?;
                let value = axum::http::HeaderValue::from_bytes(&header.value)?;
                headers.append(name, value);
            }
            let request_context =
                RequestContext::server_delegation(context.user, context.actor.clone());
            let catalog_dependencies = self
                .0
                .interface_catalog
                .with_interface_registry_snapshot(self.0.interface_registry.snapshot()?);
            let interface_catalog = virtual_ui::McpInterfaceCatalogSnapshot::new(
                crate::routes::mcp_management::interface_catalog::mcp_interface_catalog_entries_with(
                    &catalog_dependencies,
                    &context.actor,
                )
                .await?,
            );
            match client_context::with_client_context(
                context.client_context,
                with_server_delegated_request_context(
                    request_context,
                    virtual_ui::dispatch(
                        &self.0.runtime_dependencies,
                        &interface_catalog,
                        self.0.interface_dispatch.as_ref(),
                        &headers,
                        &context.actor,
                        &context.catalog,
                        &context.scope,
                        &name,
                        arguments.into_value(),
                        None,
                    ),
                ),
            )
            .await?
            {
                virtual_ui::VirtualToolOutcome::Success(value) => {
                    Ok(McpCallOutcome::Success(value))
                }
                virtual_ui::VirtualToolOutcome::Error {
                    code,
                    message,
                    data,
                } => Ok(McpCallOutcome::Error {
                    code,
                    message,
                    data,
                }),
            }
        })
    }
}

pub fn compile_mcp_interface_registry(
    port: Arc<dyn McpToolCallPort>,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    interface_operation::compile_registry(port)
}

fn mcp_interface_error(error: InterfaceInvocationError) -> ApiError {
    match error {
        InterfaceInvocationError::TargetFailed(error) => error
            .into_source::<McpInvocationTargetError>()
            .map(|error| error.0)
            .unwrap_or_else(|| anyhow::anyhow!("MCP interface target failed").into()),
        InterfaceInvocationError::AuthorizationRejected(_) => {
            control_plane::errors::ControlPlaneError::NotAuthenticated.into()
        }
        error => anyhow::anyhow!(error.to_string()).into(),
    }
}

fn jsonrpc_error(
    id: Option<Value>,
    code: i32,
    message: &'static str,
) -> (StatusCode, Json<JsonRpcResponse>) {
    bounded_jsonrpc_response(
        StatusCode::OK,
        JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(json!({"code":code,"message":message})),
        },
    )
}

fn jsonrpc_error_data(
    id: Option<Value>,
    code: i32,
    message: &'static str,
    data: Value,
) -> (StatusCode, Json<JsonRpcResponse>) {
    bounded_jsonrpc_response(
        StatusCode::OK,
        JsonRpcResponse {
            jsonrpc: "2.0",
            id,
            result: None,
            error: Some(json!({"code":code,"message":message,"data":data})),
        },
    )
}

fn bounded_jsonrpc_response(
    status: StatusCode,
    response: JsonRpcResponse,
) -> (StatusCode, Json<JsonRpcResponse>) {
    if response_envelope_bytes(&response).is_some_and(|bytes| bytes <= JSON_RPC_RESPONSE_MAX_BYTES)
    {
        if response.error.is_some()
            || response
                .result
                .as_ref()
                .and_then(|r| r.get("isError"))
                .and_then(Value::as_bool)
                == Some(true)
        {
            api_host_kernel::request_observation::fail_mcp();
        }
        return (status, Json(response));
    }
    api_host_kernel::request_observation::fail_mcp();
    (
        StatusCode::OK,
        Json(JsonRpcResponse {
            jsonrpc: "2.0",
            id: response.id,
            result: None,
            error: Some(json!({
                "code": -32603,
                "message": "Response exceeds server limit",
                "data": {
                    "category": "response_size_limit",
                    "max_bytes": JSON_RPC_RESPONSE_MAX_BYTES
                }
            })),
        }),
    )
}

// Count the serialized envelope without allocating a second copy of native media.
// Only validated standard binary fields are exempt; all other envelope fields count.
fn response_envelope_bytes(response: &JsonRpcResponse) -> Option<usize> {
    struct Counter(usize);
    impl std::io::Write for Counter {
        fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
            self.0 = self
                .0
                .checked_add(bytes.len())
                .ok_or_else(|| std::io::Error::other("response size overflow"))?;
            Ok(bytes.len())
        }
        fn flush(&mut self) -> std::io::Result<()> {
            Ok(())
        }
    }
    let mut counter = Counter(0);
    serde_json::to_writer(&mut counter, response).ok()?;
    let mut media_bytes = 0usize;
    if let Some(result) = &response.result {
        for (field, resource_contents) in [("content", false), ("contents", true)] {
            if let Some(content) = result.get(field).and_then(Value::as_array) {
                for item in content {
                    if let Some(bytes) =
                        result_delivery::media::binary_bytes(item, resource_contents)
                    {
                        media_bytes = media_bytes.checked_add(bytes)?;
                    }
                }
            }
        }
    }
    counter.0.checked_sub(media_bytes)
}

#[cfg(test)]
fn valid_image_base64(data: &str) -> bool {
    result_delivery::media::valid_base64(data, false)
}

#[cfg(test)]
#[path = "mcp_protocol/_tests/native_response.rs"]
mod native_response_tests;

#[cfg(test)]
mod issue_1246_tests {
    use super::*;

    #[test]
    fn issue_1246_ac_012_runtime_error_preserves_safe_diagnostic_data() {
        let (_, response) = jsonrpc_error_data(
            Some(json!("call-1")),
            -32603,
            "Upstream MCP tools/call failed",
            json!({"reason":"upstream protocol error: tool unavailable"}),
        );
        assert_eq!(
            response.0.error.unwrap()["data"]["reason"],
            json!("upstream protocol error: tool unavailable")
        );
    }

    #[test]
    fn interface_wrapper_errors_expose_only_stable_safe_classification() {
        for (field, code, category) in [
            ("mcp_arguments", -32602, "invalid_tool_arguments"),
            ("request_schema", -32602, "invalid_tool_arguments"),
            ("input_mapping", -32603, "invalid_tool_configuration"),
            ("response_schema", -32603, "invalid_tool_configuration"),
        ] {
            let error: anyhow::Error =
                control_plane::errors::ControlPlaneError::InvalidInput(field).into();
            let virtual_ui::VirtualToolOutcome::Error {
                code: actual, data, ..
            } = virtual_ui::interface_error(&error)
            else {
                panic!("interface failures must remain protocol errors");
            };
            let data = data.unwrap();
            assert_eq!(actual, code);
            assert_eq!(data["category"], json!(category));
            assert_eq!(data["field"], json!(field));
            assert!(!data.to_string().contains("secret-marker"));
        }
    }

    #[test]
    fn root_1569_ac_006_final_jsonrpc_response_has_a_hard_byte_limit() {
        let (_, response) = bounded_jsonrpc_response(
            StatusCode::OK,
            JsonRpcResponse {
                jsonrpc: "2.0",
                id: Some(json!("oversized")),
                result: Some(json!({
                    "content": "界".repeat(JSON_RPC_RESPONSE_MAX_BYTES)
                })),
                error: None,
            },
        );
        let bytes = serde_json::to_vec(&response.0).unwrap();
        assert!(bytes.len() <= JSON_RPC_RESPONSE_MAX_BYTES);
        assert_eq!(
            response.0.error.unwrap()["data"]["category"],
            json!("response_size_limit")
        );
    }

    #[test]
    fn root_1569_ac_007_dispatch_unknown_is_distinct_from_target_failure() {
        let virtual_ui::VirtualToolOutcome::Error { data, .. } =
            virtual_ui::interface_error(&anyhow::anyhow!("dispatch connection closed"))
        else {
            panic!("interface failures must remain protocol errors");
        };
        let data = data.unwrap();
        assert_eq!(data["category"], json!("interface_dispatch"));
        assert_eq!(data["outcome"], json!("unknown"));
        assert_eq!(data["retry_original"], json!(false));
    }
}
