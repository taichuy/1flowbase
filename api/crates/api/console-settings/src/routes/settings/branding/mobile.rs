use super::*;
use crate::extension_bus::managed_projection as mp;
use control_plane::mobile_navigation::MobileNavigationService;
use control_plane_contracts::ports::MobileNavigation;

#[derive(serde::Serialize)]
#[serde(untagged)]
enum Input {
    Read,
    #[serde(serialize_with = "json_contract::body")]
    Save(MobileNavigation),
}
impl JsonApiInput for Input {}
impl InterfaceContract for Input {
    const CONTRACT_ID: &'static str = "workspace-mobile-navigation-input";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(
            serde_json::json!({"type":"object","additionalProperties":false,"properties":{"action":{"type":"string","maxLength":4,"enum":["read","save"]}},"required":["action"]}),
        )
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(
            serde_json::json!({"action": match self { Self::Read => "read", Self::Save(_) => "save" }}),
        )
    }
}
#[derive(serde::Serialize)]
#[serde(transparent)]
struct Output(MobileNavigation);
impl JsonApiOutput for Output {}
impl InterfaceContract for Output {
    const CONTRACT_ID: &'static str = "workspace-mobile-navigation-output";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(mp::object_schema([("shortcut_count", mp::count_schema())]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({"shortcut_count": self.0.shortcuts.len()}))
    }
}
struct Adapter(storage_durable_postgres::MainDurableStore);
impl ConsoleInterfacePort<Input, Output> for Adapter {
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: Input,
    ) -> ConsoleInterfaceFuture<'a, Output> {
        Box::pin(async move {
            let replacement = match input {
                Input::Read => None,
                Input::Save(value) => Some(value),
            };
            MobileNavigationService(self.0.clone())
                .resolve(principal.actor(), replacement)
                .await
                .map(Output)
                .map_err(ApiError::from)
                .map_err(ConsoleInterfaceTargetError)
        })
    }
}
const GET: &str = "http.console.mobile-navigation.get.v1";
const PUT: &str = "http.console.mobile-navigation.put.v1";
pub fn compile_registry(
    store: storage_durable_postgres::MainDurableStore,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.mobile-navigation",
        "graph:mobile-navigation-v1",
        &[
            ConsoleInterfaceDeclaration {
                interface_id: "console.mobile_navigation.get",
                binding_id: GET,
                method: "GET",
                path: "/api/console/settings/mobile-navigation",
                mutating: false,
            },
            ConsoleInterfaceDeclaration {
                interface_id: "system.mobile_navigation.save",
                binding_id: PUT,
                method: "PUT",
                path: "/api/console/settings/mobile-navigation",
                mutating: true,
            },
        ],
        Arc::new(Adapter(store)),
    )
}

#[utoipa::path(
    get, path = "/api/console/settings/mobile-navigation",
    summary = "Read visible mobile navigation",
    description = "Read visible mobile shortcuts and the default home page for this workspace.",
    responses((status = 200, body = serde_json::Value))
)]
pub async fn get_mobile_navigation(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<MobileNavigation>>, ApiError> {
    let output: Output = console_interface::invoke_non_create(
        Arc::clone(&state),
        GET,
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        Input::Read,
    )
    .await?;
    Ok(Json(ApiSuccess::new(output.0)))
}
#[utoipa::path(
    put, path = "/api/console/settings/mobile-navigation",
    summary = "Save workspace mobile navigation",
    description = "Replace the mobile home page, home icon and ordered shortcut references in the current workspace.",
    request_body = serde_json::Value,
    responses((status = 200, body = serde_json::Value))
)]
pub async fn save_mobile_navigation(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(value): Json<MobileNavigation>,
) -> Result<Json<ApiSuccess<MobileNavigation>>, ApiError> {
    let output: Output = console_interface::invoke_non_create(
        Arc::clone(&state),
        PUT,
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        Input::Save(value),
    )
    .await?;
    Ok(Json(ApiSuccess::new(output.0)))
}
