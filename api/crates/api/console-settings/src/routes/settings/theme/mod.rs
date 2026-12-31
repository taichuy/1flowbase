use crate::extension_bus::{managed_projection, ConsoleAuthenticationCredential};
use crate::openapi_interface::json_contract::{self, JsonApiInput, JsonApiOutput};
use crate::routes::{
    console_interface::{
        self, ConsoleInterfaceDeclaration, ConsoleInterfaceFuture, ConsoleInterfacePort,
        ConsoleInterfaceTargetError,
    },
    console_route_assembly::{console_get, console_post, console_put, ConsoleRouteAssembly},
};
use crate::{app_state::ApiState, error_response::ApiError, response::ApiSuccess};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json,
};
use control_plane::system_theme::SystemThemeService;
use control_plane_contracts::ports::{
    ActiveSystemTheme, SystemThemePreset, SystemThemePresetInput,
};
use interface_runtime::{InterfaceContract, UserPrincipal};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::Arc;
use storage_durable_postgres::MainDurableStore;
use utoipa::ToSchema;

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThemeSurfaceTintModeSchema {
    Auto,
    Custom,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum ThemeButtonStyleSchema {
    Soft,
    Solid,
}

#[derive(Debug, Clone, Serialize, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct SystemThemePresetBody {
    /// Display name of the theme preset (non-empty).
    pub name: String,
    /// Optional summary description for the theme preset.
    #[serde(default)]
    pub description: String,
    /// Primary brand color in 6-digit hex format (e.g. #00ab73).
    pub primary_color: String,
    /// Interactive accent color in 6-digit hex format (e.g. #1677ff).
    pub accent_color: String,
    /// Page surface background mode: "auto" (derived from primary_color) or "custom" (requires bg_page).
    pub surface_tint_mode: ThemeSurfaceTintModeSchema,
    /// Custom light page background hex color (e.g. #f4f8f5); required when surface_tint_mode is "custom", null or omitted when "auto".
    #[serde(default)]
    pub bg_page: Option<String>,
    /// Primary button style: "soft" (tinted fill) or "solid" (solid brand fill).
    pub button_style: ThemeButtonStyleSchema,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct SystemThemePresetResponse {
    pub id: String,
    pub name: String,
    pub description: String,
    pub primary_color: String,
    pub accent_color: String,
    pub surface_tint_mode: ThemeSurfaceTintModeSchema,
    pub bg_page: Option<String>,
    pub button_style: ThemeButtonStyleSchema,
    pub is_builtin: bool,
    pub is_active: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ActiveSystemThemeResponse {
    pub id: String,
    pub name: String,
    pub is_builtin: bool,
    pub primary_color: String,
    pub accent_color: String,
    pub surface_tint_mode: ThemeSurfaceTintModeSchema,
    pub bg_page: Option<String>,
    pub button_style: ThemeButtonStyleSchema,
}

const LIST: &str = "http.console.system-theme.list.v1";
const CREATE: &str = "http.console.system-theme.create.v1";
const UPDATE: &str = "http.console.system-theme.update.v1";
const DELETE: &str = "http.console.system-theme.delete.v1";
const ACTIVATE: &str = "http.console.system-theme.activate.v1";

#[derive(serde::Serialize)]
#[serde(untagged)]
enum ThemeInput {
    List,
    #[serde(serialize_with = "json_contract::body")]
    Create(SystemThemePresetInput),
    Update {
        theme_id: String,
        body: SystemThemePresetInput,
    },
    Delete {
        theme_id: String,
    },
    Activate {
        theme_id: String,
    },
}

impl JsonApiInput for ThemeInput {}
impl InterfaceContract for ThemeInput {
    const CONTRACT_ID: &'static str = "system-theme-input";
    const CONTRACT_VERSION: &'static str = "1";

    fn managed_projection_schema() -> Option<Value> {
        Some(variant_schema(&[
            "list", "create", "update", "delete", "activate",
        ]))
    }

    fn project_for_managed_hook(&self) -> Option<Value> {
        let variant = match self {
            Self::List => "list",
            Self::Create(_) => "create",
            Self::Update { .. } => "update",
            Self::Delete { .. } => "delete",
            Self::Activate { .. } => "activate",
        };
        Some(json!({"variant": variant}))
    }
}

#[derive(serde::Serialize)]
#[serde(untagged)]
enum ThemeOutput {
    Presets(Vec<SystemThemePreset>),
    Preset(SystemThemePreset),
    Active(ActiveSystemTheme),
    Empty,
}

impl JsonApiOutput for ThemeOutput {}
impl InterfaceContract for ThemeOutput {
    const CONTRACT_ID: &'static str = "system-theme-output";
    const CONTRACT_VERSION: &'static str = "1";

    fn managed_projection_schema() -> Option<Value> {
        Some(variant_schema(&["presets", "preset", "active", "empty"]))
    }

    fn project_for_managed_hook(&self) -> Option<Value> {
        let variant = match self {
            Self::Presets(_) => "presets",
            Self::Preset(_) => "preset",
            Self::Active(_) => "active",
            Self::Empty => "empty",
        };
        Some(json!({"variant": variant}))
    }
}

fn variant_schema(variants: &[&str]) -> Value {
    managed_projection::union_schema(
        variants
            .iter()
            .map(|tag| {
                managed_projection::object_schema([(
                    "variant",
                    managed_projection::tag_schema(tag),
                )])
            })
            .collect(),
    )
}

struct ThemeAdapter(MainDurableStore);

impl ConsoleInterfacePort<ThemeInput, ThemeOutput> for ThemeAdapter {
    fn execute<'a>(
        &'a self,
        _principal: &'a UserPrincipal,
        input: ThemeInput,
    ) -> ConsoleInterfaceFuture<'a, ThemeOutput> {
        Box::pin(async move {
            let service = SystemThemeService::new(self.0.clone());
            match input {
                ThemeInput::List => service.list().await.map(ThemeOutput::Presets),
                ThemeInput::Create(body) => service.create(body).await.map(ThemeOutput::Preset),
                ThemeInput::Update { theme_id, body } => service
                    .update(&theme_id, body)
                    .await
                    .map(ThemeOutput::Preset),
                ThemeInput::Delete { theme_id } => {
                    service.delete(&theme_id).await.map(|()| ThemeOutput::Empty)
                }
                ThemeInput::Activate { theme_id } => {
                    service.activate(&theme_id).await.map(ThemeOutput::Active)
                }
            }
            .map_err(ApiError::from)
            .map_err(ConsoleInterfaceTargetError)
        })
    }
}

pub fn compile_registry(
    store: MainDurableStore,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.system-theme",
        "graph:system-theme-v1",
        &[
            ConsoleInterfaceDeclaration {
                interface_id: "system.theme.list",
                binding_id: LIST,
                method: "GET",
                path: "/api/console/settings/themes",
                mutating: false,
            },
            ConsoleInterfaceDeclaration {
                interface_id: "system.theme.create",
                binding_id: CREATE,
                method: "POST",
                path: "/api/console/settings/themes",
                mutating: true,
            },
            ConsoleInterfaceDeclaration {
                interface_id: "system.theme.update",
                binding_id: UPDATE,
                method: "PUT",
                path: "/api/console/settings/themes/:theme_id",
                mutating: true,
            },
            ConsoleInterfaceDeclaration {
                interface_id: "system.theme.delete",
                binding_id: DELETE,
                method: "DELETE",
                path: "/api/console/settings/themes/:theme_id",
                mutating: true,
            },
            ConsoleInterfaceDeclaration {
                interface_id: "system.theme.activate",
                binding_id: ACTIVATE,
                method: "POST",
                path: "/api/console/settings/themes/:theme_id/activate",
                mutating: true,
            },
        ],
        Arc::new(ThemeAdapter(store)),
    )
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    use access_control::ConsoleRouteOwnership::ConsoleOperation;
    ConsoleRouteAssembly::new()
        .route(
            "/settings/themes",
            console_get(
                list_system_theme_presets,
                ConsoleOperation("system.theme.list".into()),
            )
            .post(
                create_system_theme_preset,
                ConsoleOperation("system.theme.create".into()),
            ),
        )
        .route(
            "/settings/themes/:theme_id",
            console_put(
                update_system_theme_preset,
                ConsoleOperation("system.theme.update".into()),
            )
            .delete(
                delete_system_theme_preset,
                ConsoleOperation("system.theme.delete".into()),
            ),
        )
        .route(
            "/settings/themes/:theme_id/activate",
            console_post(
                activate_system_theme_preset,
                ConsoleOperation("system.theme.activate".into()),
            ),
        )
}

#[utoipa::path(
    get, path = "/api/console/settings/themes",
    summary = "List system theme presets",
    description = "Read the built-in default and all custom installation theme presets.",
    responses((status = 200, body = Vec<SystemThemePresetResponse>))
)]
pub async fn list_system_theme_presets(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<Value>>, ApiError> {
    let output: ThemeOutput = console_interface::invoke_non_create(
        Arc::clone(&state),
        LIST,
        ConsoleAuthenticationCredential::Protocol { state, headers },
        ThemeInput::List,
    )
    .await?;
    json_contract::response(&output)
}

#[utoipa::path(
    post, path = "/api/console/settings/themes",
    summary = "Create system theme preset",
    description = "Add an inactive custom preset to the installation.",
    request_body = SystemThemePresetBody,
    responses((status = 201, body = SystemThemePresetResponse))
)]
pub async fn create_system_theme_preset(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<SystemThemePresetInput>,
) -> Result<(StatusCode, Json<ApiSuccess<Value>>), ApiError> {
    let output: ThemeOutput = console_interface::invoke_non_create(
        Arc::clone(&state),
        CREATE,
        ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        ThemeInput::Create(body),
    )
    .await?;
    Ok((StatusCode::CREATED, json_contract::response(&output)?))
}

#[utoipa::path(
    put, path = "/api/console/settings/themes/{theme_id}",
    summary = "Update system theme preset",
    description = "Replace the editable name, description, colors and styles of a custom preset.",
    params(("theme_id" = String, Path, description = "Custom theme preset UUID (cannot be default)")),
    request_body = SystemThemePresetBody,
    responses((status = 200, body = SystemThemePresetResponse))
)]
pub async fn update_system_theme_preset(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(theme_id): Path<String>,
    Json(body): Json<SystemThemePresetInput>,
) -> Result<Json<ApiSuccess<Value>>, ApiError> {
    let output: ThemeOutput = console_interface::invoke_non_create(
        Arc::clone(&state),
        UPDATE,
        ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        ThemeInput::Update { theme_id, body },
    )
    .await?;
    json_contract::response(&output)
}

#[utoipa::path(
    delete, path = "/api/console/settings/themes/{theme_id}",
    summary = "Delete system theme preset",
    description = "Remove an inactive custom preset from the installation.",
    params(("theme_id" = String, Path, description = "Inactive custom theme preset UUID (cannot be default or active)")),
    responses((status = 204))
)]
pub async fn delete_system_theme_preset(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(theme_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let _: ThemeOutput = console_interface::invoke_non_create(
        Arc::clone(&state),
        DELETE,
        ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        ThemeInput::Delete { theme_id },
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    post, path = "/api/console/settings/themes/{theme_id}/activate",
    summary = "Activate system theme preset",
    description = "Switch the installation to a custom preset or back to the built-in default.",
    params(("theme_id" = String, Path, description = "Custom theme preset UUID or default")),
    responses((status = 200, body = ActiveSystemThemeResponse))
)]
pub async fn activate_system_theme_preset(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(theme_id): Path<String>,
) -> Result<Json<ApiSuccess<Value>>, ApiError> {
    let output: ThemeOutput = console_interface::invoke_non_create(
        Arc::clone(&state),
        ACTIVATE,
        ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        ThemeInput::Activate { theme_id },
    )
    .await?;
    json_contract::response(&output)
}
