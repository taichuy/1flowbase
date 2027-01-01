use std::{collections::HashMap, sync::Arc};

use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json, Router,
};
use control_plane::auth::settings::{AuthCenterSettingsOverview, AUTH_CENTER_HOST_CONFIG_KEYS};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    response::ApiSuccess,
    routes::console_route_assembly::{
        console_delete, console_get, console_post, console_put, ConsoleRouteAssembly,
    },
};

#[derive(Debug, Clone, Deserialize, Serialize, ToSchema)]
pub struct AuthCenterConfigFieldResponse {
    pub key: String,
    pub label: String,
    pub r#type: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub control: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub read_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value_template: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub required: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub min: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub max: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub step: Option<f64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub precision: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub description: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_value: Option<Value>,
}

#[derive(Debug, Serialize, ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum AuthCenterContextVariableGroupResponse {
    Configuration,
    Runtime,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthCenterContextVariableResponse {
    pub group: AuthCenterContextVariableGroupResponse,
    pub label: String,
    pub member_path: String,
    #[schema(value_type = Object)]
    pub schema: Value,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthCenterLoginEntryResponse {
    pub id: Uuid,
    pub auth_type: String,
    pub title: String,
    pub enabled: bool,
    pub is_builtin: bool,
    pub sort_order: i32,
    pub public_ui_block: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub default_public_ui_block: Option<String>,
    pub interface_path_prefixes: Vec<String>,
    pub public_variables: Option<Map<String, Value>>,
    pub context_variables: Vec<AuthCenterContextVariableResponse>,
    pub config_schema: Vec<AuthCenterConfigFieldResponse>,
    pub config_values: Map<String, Value>,
    pub configured_secret_keys: Vec<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthCenterOverviewResponse {
    pub default_login_entry_id: Uuid,
    pub supported_auth_types: Vec<String>,
    pub login_entries: Vec<AuthCenterLoginEntryResponse>,
    pub authentication_provider_templates: Vec<AuthCenterProviderTemplateResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct AuthCenterProviderTemplateResponse {
    pub auth_type: String,
    pub display_name: String,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct CreateAuthCenterLoginEntryBody {
    pub auth_type: String,
    pub title: String,
    pub description: Option<String>,
    pub enabled: bool,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct CopyAuthCenterLoginEntryBody {
    pub title: String,
    pub sort_order: Option<i32>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct ReorderAuthCenterLoginEntriesBody {
    pub ids: Vec<Uuid>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct UpdateAuthCenterLoginEntryEnabledBody {
    pub enabled: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct UpdateAuthCenterLoginEntryConfigBody {
    pub title: String,
    pub enabled: bool,
    pub description: Option<Option<String>>,
    pub self_registration_enabled: bool,
    pub extension_config: Option<Map<String, Value>>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct UpdateAuthCenterLoginEntryPublicUiBlockBody {
    pub public_ui_block: String,
}

pub fn router() -> Router<Arc<ApiState>> {
    route_assembly().into_router()
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    use access_control::ConsoleRouteOwnership::ConsoleOperation;

    ConsoleRouteAssembly::new()
        .route(
            "/settings/auth-center/overview",
            console_get(
                get_auth_center_overview,
                ConsoleOperation("auth_center.overview.view".to_string()),
            ),
        )
        .route(
            "/settings/auth-center/login-entries",
            console_post(
                create_auth_center_authenticator,
                ConsoleOperation("auth_center.login_entries.create".to_string()),
            ),
        )
        .route(
            "/settings/auth-center/login-entries/order",
            console_put(
                reorder_auth_center_authenticators,
                ConsoleOperation("auth_center.login_entries.order".to_string()),
            ),
        )
        .route(
            "/settings/auth-center/login-entries/:id/enabled",
            console_put(
                update_auth_center_authenticator_enabled,
                ConsoleOperation("auth_center.login_entries.enabled.update".to_string()),
            ),
        )
        .route(
            "/settings/auth-center/login-entries/:id/copy",
            console_post(
                copy_auth_center_authenticator,
                ConsoleOperation("auth_center.login_entries.copy".to_string()),
            ),
        )
        .route(
            "/settings/auth-center/login-entries/:id/config",
            console_put(
                update_auth_center_authenticator_config,
                ConsoleOperation("auth_center.login_entries.update".to_string()),
            ),
        )
        .route(
            "/settings/auth-center/login-entries/:id/public-ui-block",
            console_put(
                update_auth_center_authenticator_public_ui_block,
                ConsoleOperation("auth_center.login_entries.update".to_string()),
            ),
        )
        .route(
            "/settings/auth-center/login-entries/:id",
            console_delete(
                delete_auth_center_authenticator,
                ConsoleOperation("auth_center.login_entries.delete".to_string()),
            ),
        )
}

fn config_field_type(value: &Value) -> String {
    match value {
        Value::Bool(_) => "boolean".to_string(),
        Value::Number(_) => "number".to_string(),
        _ => "string".to_string(),
    }
}

fn auth_center_extension_config(options: &Value) -> Map<String, Value> {
    options
        .get("extension_config")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn auth_center_config_schema(
    config_values: &Map<String, Value>,
) -> Vec<AuthCenterConfigFieldResponse> {
    let mut fields = config_values
        .iter()
        .map(|(key, value)| AuthCenterConfigFieldResponse {
            key: key.clone(),
            label: key.clone(),
            r#type: config_field_type(value),
            control: None,
            read_only: None,
            value_template: None,
            required: None,
            pattern: None,
            min: None,
            max: None,
            step: None,
            precision: None,
            description: None,
            default_value: None,
        })
        .collect::<Vec<_>>();
    fields.sort_by(|left, right| left.key.cmp(&right.key));
    fields
}

fn auth_center_config_schema_from_options(
    options: &Value,
    extension_config: &Map<String, Value>,
) -> Vec<AuthCenterConfigFieldResponse> {
    let provider_fields = options
        .get("config_form_schema")
        .cloned()
        .and_then(|value| serde_json::from_value(value).ok())
        .unwrap_or_else(|| auth_center_config_schema(extension_config));
    let mut fields: Vec<AuthCenterConfigFieldResponse> =
        serde_json::from_value(control_plane::auth::public_ui::auth_common_config_form_schema())
            .expect("core auth center config schema must be valid");
    for field in provider_fields
        .into_iter()
        .filter(|field| field.key != "public_ui_block")
    {
        if !fields.iter().any(|existing| existing.key == field.key) {
            fields.push(field);
        }
    }
    fields
}

fn auth_center_description(options: &Value) -> Option<String> {
    options
        .get("description")
        .and_then(Value::as_str)
        .map(str::to_string)
}

fn auth_center_config_response_values(
    authenticator: &domain::LoginEntryRecord,
    description: Option<String>,
    extension_config: Map<String, Value>,
    config_schema: &[AuthCenterConfigFieldResponse],
) -> Map<String, Value> {
    let writable_extension_config = extension_config
        .iter()
        .filter(|(key, _)| {
            !AUTH_CENTER_HOST_CONFIG_KEYS.contains(&key.as_str())
                && config_schema.iter().any(|field| {
                    field.key == key.as_str()
                        && field.read_only != Some(true)
                        && !matches!(field.r#type.as_str(), "secret" | "password")
                })
        })
        .map(|(key, value)| (key.clone(), value.clone()))
        .collect::<Map<_, _>>();
    let mut values = Map::new();
    values.insert(
        "title".to_string(),
        Value::String(authenticator.title.clone()),
    );
    values.insert("enabled".to_string(), Value::Bool(authenticator.enabled));
    values.insert(
        "description".to_string(),
        description.map(Value::String).unwrap_or(Value::Null),
    );
    values.insert(
        "self_registration_enabled".to_string(),
        extension_config
            .get("self_registration_enabled")
            .cloned()
            .unwrap_or(Value::Bool(false)),
    );
    values.insert(
        "extension_config".to_string(),
        Value::Object(writable_extension_config.clone()),
    );
    values.extend(writable_extension_config);
    values
}

pub(crate) fn to_auth_center_login_entry_response(
    authenticator: domain::LoginEntryRecord,
    registry: &control_plane::auth::AuthenticatorRegistry,
) -> AuthCenterLoginEntryResponse {
    let description = auth_center_description(&authenticator.options);
    let extension_config = auth_center_extension_config(&authenticator.options);
    let config_schema =
        auth_center_config_schema_from_options(&authenticator.options, &extension_config);
    let config_values = auth_center_config_response_values(
        &authenticator,
        description,
        extension_config,
        &config_schema,
    );
    let public_variables = registry.public_variables(&authenticator);
    let default_public_ui_block = registry
        .definition(&authenticator.auth_type)
        .map(|definition| definition.default_public_ui_block.clone());
    let context_variables = registry
        .context_variables(&authenticator.auth_type)
        .into_iter()
        .map(|variable| AuthCenterContextVariableResponse {
            group: match variable.group {
                control_plane::auth::AuthenticatorContextVariableGroup::Configuration => {
                    AuthCenterContextVariableGroupResponse::Configuration
                }
                control_plane::auth::AuthenticatorContextVariableGroup::Runtime => {
                    AuthCenterContextVariableGroupResponse::Runtime
                }
            },
            label: variable.label,
            member_path: variable.member_path,
            schema: variable.schema,
        })
        .collect();
    AuthCenterLoginEntryResponse {
        id: authenticator.id,
        auth_type: authenticator.auth_type,
        title: authenticator.title,
        enabled: authenticator.enabled,
        is_builtin: authenticator.is_builtin,
        sort_order: authenticator.sort_order,
        public_ui_block: authenticator.public_ui_block,
        default_public_ui_block,
        interface_path_prefixes: vec![crate::routes::PUBLIC_API_PATH_PREFIX.to_string()],
        public_variables,
        context_variables,
        config_schema,
        config_values,
        configured_secret_keys: authenticator
            .options
            .get("authentication_secret_keys")
            .and_then(Value::as_array)
            .map(|keys| {
                keys.iter()
                    .filter_map(Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default(),
    }
}

pub(crate) fn auth_center_overview_response(
    overview: AuthCenterSettingsOverview,
    registry: &control_plane::auth::AuthenticatorRegistry,
) -> AuthCenterOverviewResponse {
    let login_entries = overview
        .login_entries
        .into_iter()
        .map(|authenticator| to_auth_center_login_entry_response(authenticator, registry))
        .collect();

    AuthCenterOverviewResponse {
        default_login_entry_id: overview.default_login_entry_id,
        supported_auth_types: overview.supported_auth_types,
        login_entries,
        authentication_provider_templates: registry
            .templates()
            .into_iter()
            .map(
                |(auth_type, display_name)| AuthCenterProviderTemplateResponse {
                    auth_type,
                    display_name,
                },
            )
            .collect(),
    }
}

fn config_fields_by_key(schema: &Value) -> HashMap<&str, &Value> {
    schema
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|field| Some((field.get("key")?.as_str()?, field)))
        .collect()
}

pub(crate) async fn localize_login_entries_with(
    store: &storage_durable_postgres::MainDurableStore,
    bootstrap_workspace_id: Uuid,
    locale: &domain::CatalogLocale,
    registry: &control_plane::auth::AuthenticatorRegistry,
    entries: &mut [AuthCenterLoginEntryResponse],
) -> Result<(), ApiError> {
    let common_schema = control_plane::auth::public_ui::auth_common_config_form_schema();
    let common = config_fields_by_key(&common_schema);
    let mut providers = HashMap::new();
    let mut destinations: HashMap<&str, Vec<&mut String>> = HashMap::new();
    for response in entries {
        if response.id == domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID {
            response.title = crate::app_state::project_canonical_display_with(
                store,
                bootstrap_workspace_id,
                locale,
                "Password",
                &response.title,
            )
            .await?;
            response
                .config_values
                .insert("title".to_owned(), Value::String(response.title.clone()));
            if let Some(public_variables) = &mut response.public_variables {
                public_variables.insert("title".to_owned(), Value::String(response.title.clone()));
            }
        }
        // Membership and constraints belong to the instance snapshot; only display
        // text comes from the current Host/provider declaration, if still present.
        let provider = providers
            .entry(response.auth_type.as_str())
            .or_insert_with(|| {
                registry
                    .definition(&response.auth_type)
                    .map(|d| config_fields_by_key(&d.config_schema))
            });
        for field in &mut response.config_schema {
            let Some(source) = common
                .get(field.key.as_str())
                .or_else(|| provider.as_ref()?.get(field.key.as_str()))
            else {
                continue;
            };
            if let Some(label) = source.get("label").and_then(Value::as_str) {
                destinations
                    .entry(label)
                    .or_default()
                    .push(&mut field.label);
            }
            if let Some(description) = source.get("description").and_then(Value::as_str) {
                destinations
                    .entry(description)
                    .or_default()
                    .push(field.description.get_or_insert_with(String::new));
            }
        }
        for variable in &mut response.context_variables {
            let key = match variable.member_path.as_str() {
                "inputs.login_entry_id" => Some("Login entry ID"),
                "inputs.authenticator_selection_available" => {
                    Some("Login entry selection available")
                }
                "inputs.auth_event" => Some("Authentication event"),
                "api" => Some("API"),
                _ => None,
            };
            if let Some(key) = key {
                destinations
                    .entry(key)
                    .or_default()
                    .push(&mut variable.label);
            }
        }
    }
    let resolver =
        control_plane::i18n_catalog::CatalogResolver::new(store.clone(), bootstrap_workspace_id);
    for (source, fields) in destinations {
        // Legacy provider declarations can contain literal non-catalog text.
        let text = match domain::CatalogMessageIdentity::new(source) {
            Ok(key) => {
                resolver
                    .resolve(bootstrap_workspace_id, &key, locale)
                    .await?
                    .value
            }
            Err(_) => source.to_owned(),
        };
        for field in fields {
            field.clone_from(&text);
        }
    }
    Ok(())
}

#[utoipa::path(
    get,
    path = "/api/console/settings/auth-center/overview",
    summary = "View auth center overview",
    description = "Allow users to view authentication center overview",
    responses(
        (status = 200, body = AuthCenterOverviewResponse),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody)
    )
)]
pub async fn get_auth_center_overview(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<AuthCenterOverviewResponse>>, ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.auth-center.overview.view.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::Overview { locale },
    )
    .await?;
    let crate::routes::auth_center_interface::AuthCenterOutput::Overview(response) = output else {
        return Err(anyhow::anyhow!("auth center overview output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/auth-center/login-entries",
    summary = "Create auth center login entries",
    description = "Add a sign-in entry to the authentication center.",
    request_body = CreateAuthCenterLoginEntryBody,
    responses(
        (status = 201, body = AuthCenterLoginEntryResponse),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 409, body = crate::error_response::ErrorBody)
    )
)]
pub async fn create_auth_center_authenticator(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<CreateAuthCenterLoginEntryBody>,
) -> Result<(StatusCode, Json<ApiSuccess<AuthCenterLoginEntryResponse>>), ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.auth-center.login_entries.create.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::Create { locale, body },
    )
    .await?;
    let crate::routes::auth_center_interface::AuthCenterOutput::Authenticator(response) = output
    else {
        return Err(anyhow::anyhow!("auth center create output contract mismatch").into());
    };
    Ok((StatusCode::CREATED, Json(ApiSuccess::new(response))))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/auth-center/login-entries/{id}/copy",
    summary = "Copy auth center login entries",
    description = "Create a copy of the specified authentication entry.",
    request_body = CopyAuthCenterLoginEntryBody,
    responses(
        (status = 201, body = AuthCenterLoginEntryResponse),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody),
        (status = 409, body = crate::error_response::ErrorBody)
    )
)]
pub async fn copy_auth_center_authenticator(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<CopyAuthCenterLoginEntryBody>,
) -> Result<(StatusCode, Json<ApiSuccess<AuthCenterLoginEntryResponse>>), ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.auth-center.login_entries.copy.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::Copy { locale, id, body },
    )
    .await?;
    let crate::routes::auth_center_interface::AuthCenterOutput::Authenticator(response) = output
    else {
        return Err(anyhow::anyhow!("auth center copy output contract mismatch").into());
    };
    Ok((StatusCode::CREATED, Json(ApiSuccess::new(response))))
}

#[utoipa::path(
    delete,
    path = "/api/console/settings/auth-center/login-entries/{id}",
    summary = "Delete auth center login entries",
    description = "Remove the selected sign-in entry from the authentication center.",
    responses(
        (status = 204),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody),
        (status = 409, body = crate::error_response::ErrorBody)
    )
)]
pub async fn delete_auth_center_authenticator(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<StatusCode, ApiError> {
    crate::routes::console_interface::invoke_non_create::<
        _,
        crate::routes::auth_center_interface::AuthCenterOutput,
    >(
        Arc::clone(&state),
        "http.console.auth-center.login_entries.delete.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::Delete { id },
    )
    .await?;
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(
    put,
    path = "/api/console/settings/auth-center/login-entries/order",
    summary = "Auth center login entries order",
    description = "Set the order in which sign-in entries are presented.",
    request_body = ReorderAuthCenterLoginEntriesBody,
    responses(
        (status = 200, body = AuthCenterOverviewResponse),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody)
    )
)]
pub async fn reorder_auth_center_authenticators(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<ReorderAuthCenterLoginEntriesBody>,
) -> Result<Json<ApiSuccess<AuthCenterOverviewResponse>>, ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.auth-center.login_entries.order.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::Reorder { locale, body },
    )
    .await?;
    let crate::routes::auth_center_interface::AuthCenterOutput::Overview(response) = output else {
        return Err(anyhow::anyhow!("auth center reorder output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(
    put,
    path = "/api/console/settings/auth-center/login-entries/{id}/enabled",
    summary = "Update auth center login entries enabled",
    description = "Enable or disable the selected authentication entry.",
    request_body = UpdateAuthCenterLoginEntryEnabledBody,
    responses(
        (status = 200, body = AuthCenterLoginEntryResponse),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody)
    )
)]
pub async fn update_auth_center_authenticator_enabled(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<UpdateAuthCenterLoginEntryEnabledBody>,
) -> Result<Json<ApiSuccess<AuthCenterLoginEntryResponse>>, ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.auth-center.login_entries.enabled.update.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::UpdateEnabled { locale, id, body },
    )
    .await?;
    let crate::routes::auth_center_interface::AuthCenterOutput::Authenticator(response) = output
    else {
        return Err(anyhow::anyhow!("auth center enabled update output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(
    put,
    path = "/api/console/settings/auth-center/login-entries/{id}/config",
    summary = "Update auth center authenticator config",
    description = "Update authenticator configuration for the selected sign-in entry.",
    request_body = UpdateAuthCenterLoginEntryConfigBody,
    responses(
        (status = 200, body = AuthCenterLoginEntryResponse),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody)
    )
)]
pub async fn update_auth_center_authenticator_config(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<UpdateAuthCenterLoginEntryConfigBody>,
) -> Result<Json<ApiSuccess<AuthCenterLoginEntryResponse>>, ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.auth-center.login_entries.update.config.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::UpdateConfig { locale, id, body },
    )
    .await?;
    let crate::routes::auth_center_interface::AuthCenterOutput::Authenticator(response) = output
    else {
        return Err(anyhow::anyhow!("auth center update output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(
    put,
    path = "/api/console/settings/auth-center/login-entries/{id}/public-ui-block",
    summary = "Update auth center authenticator public UI block",
    description = "Set the public UI block for a sign-in entry.",
    request_body = UpdateAuthCenterLoginEntryPublicUiBlockBody,
    responses(
        (status = 200, body = AuthCenterLoginEntryResponse),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody),
        (status = 404, body = crate::error_response::ErrorBody)
    )
)]
pub async fn update_auth_center_authenticator_public_ui_block(
    State(state): State<Arc<ApiState>>,
    Path(id): Path<Uuid>,
    headers: HeaderMap,
    Json(body): Json<UpdateAuthCenterLoginEntryPublicUiBlockBody>,
) -> Result<Json<ApiSuccess<AuthCenterLoginEntryResponse>>, ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.auth-center.login_entries.update.public-ui-block.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
            state: Arc::clone(&state),
            headers,
        },
        crate::routes::auth_center_interface::AuthCenterInput::UpdatePublicUiBlock {
            locale,
            id,
            body,
        },
    )
    .await?;
    let crate::routes::auth_center_interface::AuthCenterOutput::Authenticator(response) = output
    else {
        return Err(anyhow::anyhow!("auth center public UI output contract mismatch").into());
    };
    Ok(Json(ApiSuccess::new(response)))
}
