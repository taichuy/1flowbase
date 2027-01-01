use std::sync::Arc;

use axum::extract::State;
use axum::http::HeaderMap;
use axum::Json;
use control_plane::errors::ControlPlaneError;
use control_plane::frontstage::{FrontstagePageService, GetFrontstagePageDetailCommand};
use control_plane::model_definition::ModelDefinitionService;
use control_plane::resource_action::{ActionDefinition, ResourceActionKernel};
use control_plane::resource_crud::parse_resource_filter_expr;
use interface_runtime::{InterfaceContract, UserPrincipal};
use runtime_core::runtime_acl::RuntimeDataAction;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use utoipa::ToSchema;

use crate::{app_state::ApiState, error_response::ApiError, response::ApiSuccess};

use super::FrontstageCapabilityInput;

pub const FRONTSTAGE_DATA_MODEL_QUERY_IDS: [&str; 2] = [
    "frontstage.data_model.record.list",
    "frontstage.data_model.record.get",
];

pub const FRONTSTAGE_DATA_MODEL_ACTION_IDS: [&str; 3] = [
    "frontstage.data_model.record.create",
    "frontstage.data_model.record.update",
    "frontstage.data_model.record.delete",
];

#[derive(Debug, Deserialize)]
struct DataModelCapabilityParams {
    model: String,
    #[serde(default)]
    record_id: Option<String>,
    #[serde(default)]
    values: Option<Value>,
    #[serde(default)]
    filter: Option<Value>,
    #[serde(default)]
    sort: Option<Value>,
    #[serde(default)]
    page: Option<i64>,
    #[serde(default)]
    cursor: Option<String>,
    page_size: Option<i64>,
}

fn parse_capability_params(params: Value) -> Result<DataModelCapabilityParams, anyhow::Error> {
    serde_json::from_value(params)
        .map_err(|_| ControlPlaneError::InvalidInput("frontstage_data_capability_params").into())
}

fn require_record_id(params: &DataModelCapabilityParams) -> Result<String, anyhow::Error> {
    params
        .record_id
        .clone()
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| ControlPlaneError::InvalidInput("record_id").into())
}

fn require_values(params: &DataModelCapabilityParams) -> Result<Value, anyhow::Error> {
    match &params.values {
        Some(values) if values.is_object() => Ok(values.clone()),
        _ => Err(ControlPlaneError::InvalidInput("values").into()),
    }
}

fn parse_capability_filter(
    filter: Option<&Value>,
) -> Result<domain::ResourceFilterExpr, anyhow::Error> {
    match filter {
        None | Some(Value::Null) => Ok(domain::ResourceFilterExpr::All(vec![])),
        Some(filter) => parse_resource_filter_expr(filter)
            .map_err(|_| ControlPlaneError::InvalidInput("filter").into()),
    }
}

fn parse_capability_sorts(
    sort: Option<&Value>,
) -> Result<Vec<runtime_core::runtime_engine::RuntimeSortInput>, anyhow::Error> {
    let Some(sort) = sort else {
        return Ok(vec![]);
    };
    match sort {
        Value::Null => Ok(vec![]),
        Value::Object(entry) => {
            let field = entry
                .get("field")
                .and_then(Value::as_str)
                .filter(|value| !value.trim().is_empty())
                .ok_or(ControlPlaneError::InvalidInput("sort"))?;
            let direction = match entry.get("direction").and_then(Value::as_str) {
                None | Some("asc") => "asc",
                Some("desc") => "desc",
                Some(_) => return Err(ControlPlaneError::InvalidInput("sort").into()),
            };
            Ok(vec![runtime_core::runtime_engine::RuntimeSortInput {
                field_code: field.to_string(),
                direction: direction.to_string(),
            }])
        }
        _ => Err(ControlPlaneError::InvalidInput("sort").into()),
    }
}

struct DataCapabilityContext {
    actor: domain::ActorContext,
    params: DataModelCapabilityParams,
}

#[derive(Clone)]
pub(crate) struct FrontstageDataExecutionDependencies {
    pub(crate) privacy: Arc<control_plane::privacy_masking::PrivacyMaskingKernel>,
    pub(crate) store: storage_durable_postgres::MainDurableStore,
    pub(crate) runtime_engine: Arc<runtime_core::runtime_engine::RuntimeEngine>,
}

impl FrontstageDataExecutionDependencies {
    async fn record_output(
        &self,
        workspace_id: uuid::Uuid,
        model: String,
        record: impl Serialize,
    ) -> anyhow::Result<Value> {
        let mut value = serde_json::to_value(record)?;
        self.privacy
            .redact_output(workspace_id, "", Some((&model, &[])), &mut value)
            .await?;
        Ok(json!({"model":model,"record":value}))
    }
}

async fn resolve_data_capability_context(
    dependencies: &FrontstageDataExecutionDependencies,
    input: FrontstageCapabilityInput,
) -> Result<DataCapabilityContext, anyhow::Error> {
    // Re-check tab visibility on every dispatch: the tab is the capability scope.
    FrontstagePageService::for_actor(dependencies.store.clone(), input.actor.clone())
        .get_page_detail(GetFrontstagePageDetailCommand {
            actor_user_id: input.actor_user_id,
            workspace_id: input.workspace_id,
            page_id: input.page_id,
            tab_reference: input.tab_id.to_string(),
        })
        .await?;
    let actor = input.actor;
    Ok(DataCapabilityContext {
        actor,
        params: parse_capability_params(input.params)?,
    })
}

async fn load_scope_grant(
    dependencies: &FrontstageDataExecutionDependencies,
    actor: &domain::ActorContext,
    model_code: &str,
    action: RuntimeDataAction,
) -> Result<Option<runtime_core::runtime_acl::RuntimeScopeGrant>, anyhow::Error> {
    let model = dependencies
        .runtime_engine
        .registry()
        .get(
            domain::DataModelScopeKind::Workspace,
            actor.current_workspace_id,
            model_code,
        )
        .or_else(|| {
            dependencies.runtime_engine.registry().get(
                domain::DataModelScopeKind::System,
                domain::SYSTEM_SCOPE_ID,
                model_code,
            )
        });
    let Some(model) = model else {
        return Ok(None);
    };
    ModelDefinitionService::new(dependencies.store.clone())
        .load_runtime_scope_grant(actor, model.model_id, action)
        .await
}

pub(crate) fn register_data_model_query_capabilities(
    registry: &mut control_plane::resource_action::ResourceActionRegistry,
    resource_code: &'static str,
) -> Result<(), anyhow::Error> {
    for query_id in FRONTSTAGE_DATA_MODEL_QUERY_IDS {
        registry.register_action(ActionDefinition::core(resource_code, query_id))?;
    }
    Ok(())
}

pub(crate) fn register_data_model_action_capabilities(
    registry: &mut control_plane::resource_action::ResourceActionRegistry,
    resource_code: &'static str,
) -> Result<(), anyhow::Error> {
    for action_id in FRONTSTAGE_DATA_MODEL_ACTION_IDS {
        registry.register_action(ActionDefinition::core(resource_code, action_id))?;
    }
    Ok(())
}

pub(crate) fn register_data_model_query_handlers(
    kernel: &mut ResourceActionKernel,
    resource_code: &'static str,
    dependencies: FrontstageDataExecutionDependencies,
) -> Result<(), anyhow::Error> {
    let list_dependencies = dependencies.clone();
    kernel.register_json_handler(
        resource_code,
        "frontstage.data_model.record.list",
        move |input| {
            let dependencies = list_dependencies.clone();
            async move {
                let input: FrontstageCapabilityInput = serde_json::from_value(input)
                    .map_err(|_| ControlPlaneError::InvalidInput("frontstage_capability_input"))?;
                let context = resolve_data_capability_context(&dependencies, input).await?;
                let workspace_id = context.actor.current_workspace_id;
                let scope_grant = load_scope_grant(
                    &dependencies,
                    &context.actor,
                    &context.params.model,
                    RuntimeDataAction::View,
                )
                .await?;
                let result = dependencies
                    .runtime_engine
                    .list_records(runtime_core::runtime_engine::RuntimeListInput {
                        cursor: context.params.cursor,
                        actor: context.actor,
                        model_code: context.params.model.clone(),
                        scope_grant,
                        filter: parse_capability_filter(context.params.filter.as_ref())?,
                        sorts: parse_capability_sorts(context.params.sort.as_ref())?,
                        expand_relations: vec![],
                        page: context.params.page.unwrap_or(1),
                        page_size: context.params.page_size.unwrap_or(20),
                    })
                    .await
                    .map_err(map_engine_error)?;
                let mut output = json!({
                    "model": context.params.model,
                    "items": result.items,
                    "total": result.total,
                    "has_more": result.has_more,
                    "next_cursor": result.next_cursor,
                });
                dependencies
                    .privacy
                    .redact_output(
                        workspace_id,
                        "",
                        Some((
                            &context.params.model,
                            &[
                                extension_contracts::PrivacyMaskingPathStep::Key("items".into()),
                                extension_contracts::PrivacyMaskingPathStep::Each,
                            ],
                        )),
                        &mut output,
                    )
                    .await?;
                Ok(output)
            }
        },
    )?;

    let get_dependencies = dependencies;
    kernel.register_json_handler(
        resource_code,
        "frontstage.data_model.record.get",
        move |input| {
            let dependencies = get_dependencies.clone();
            async move {
                let input: FrontstageCapabilityInput = serde_json::from_value(input)
                    .map_err(|_| ControlPlaneError::InvalidInput("frontstage_capability_input"))?;
                let context = resolve_data_capability_context(&dependencies, input).await?;
                let workspace_id = context.actor.current_workspace_id;
                let record_id = require_record_id(&context.params)?;
                let scope_grant = load_scope_grant(
                    &dependencies,
                    &context.actor,
                    &context.params.model,
                    RuntimeDataAction::View,
                )
                .await?;
                let record = dependencies
                    .runtime_engine
                    .get_record(runtime_core::runtime_engine::RuntimeGetInput {
                        actor: context.actor,
                        model_code: context.params.model.clone(),
                        record_id,
                        scope_grant,
                    })
                    .await
                    .map_err(map_engine_error)?
                    .ok_or(ControlPlaneError::NotFound("runtime_record"))?;
                dependencies
                    .record_output(workspace_id, context.params.model, record)
                    .await
            }
        },
    )?;
    Ok(())
}

pub(crate) fn register_data_model_action_handlers(
    kernel: &mut ResourceActionKernel,
    resource_code: &'static str,
    dependencies: FrontstageDataExecutionDependencies,
) -> Result<(), anyhow::Error> {
    let create_dependencies = dependencies.clone();
    kernel.register_json_handler(
        resource_code,
        "frontstage.data_model.record.create",
        move |input| {
            let dependencies = create_dependencies.clone();
            async move {
                let input: FrontstageCapabilityInput = serde_json::from_value(input)
                    .map_err(|_| ControlPlaneError::InvalidInput("frontstage_capability_input"))?;
                let context = resolve_data_capability_context(&dependencies, input).await?;
                let workspace_id = context.actor.current_workspace_id;
                let values = require_values(&context.params)?;
                let scope_grant = load_scope_grant(
                    &dependencies,
                    &context.actor,
                    &context.params.model,
                    RuntimeDataAction::Create,
                )
                .await?;
                let record = dependencies
                    .runtime_engine
                    .create_record(runtime_core::runtime_engine::RuntimeCreateInput {
                        actor: context.actor,
                        model_code: context.params.model.clone(),
                        payload: values,
                        scope_grant,
                    })
                    .await
                    .map_err(map_engine_error)?;
                dependencies
                    .record_output(workspace_id, context.params.model, record)
                    .await
            }
        },
    )?;

    let update_dependencies = dependencies.clone();
    kernel.register_json_handler(
        resource_code,
        "frontstage.data_model.record.update",
        move |input| {
            let dependencies = update_dependencies.clone();
            async move {
                let input: FrontstageCapabilityInput = serde_json::from_value(input)
                    .map_err(|_| ControlPlaneError::InvalidInput("frontstage_capability_input"))?;
                let context = resolve_data_capability_context(&dependencies, input).await?;
                let workspace_id = context.actor.current_workspace_id;
                let record_id = require_record_id(&context.params)?;
                let values = require_values(&context.params)?;
                let scope_grant = load_scope_grant(
                    &dependencies,
                    &context.actor,
                    &context.params.model,
                    RuntimeDataAction::Update,
                )
                .await?;
                let record = dependencies
                    .runtime_engine
                    .update_record(runtime_core::runtime_engine::RuntimeUpdateInput {
                        actor: context.actor,
                        model_code: context.params.model.clone(),
                        record_id,
                        payload: values,
                        scope_grant,
                    })
                    .await
                    .map_err(map_engine_error)?;
                dependencies
                    .record_output(workspace_id, context.params.model, record)
                    .await
            }
        },
    )?;

    let delete_dependencies = dependencies;
    kernel.register_json_handler(
        resource_code,
        "frontstage.data_model.record.delete",
        move |input| {
            let dependencies = delete_dependencies.clone();
            async move {
                let input: FrontstageCapabilityInput = serde_json::from_value(input)
                    .map_err(|_| ControlPlaneError::InvalidInput("frontstage_capability_input"))?;
                let context = resolve_data_capability_context(&dependencies, input).await?;
                let workspace_id = context.actor.current_workspace_id;
                let record_id = require_record_id(&context.params)?;
                let scope_grant = load_scope_grant(
                    &dependencies,
                    &context.actor,
                    &context.params.model,
                    RuntimeDataAction::Delete,
                )
                .await?;
                let record = dependencies
                    .runtime_engine
                    .delete_record(runtime_core::runtime_engine::RuntimeDeleteInput {
                        actor: context.actor,
                        model_code: context.params.model.clone(),
                        record_id,
                        scope_grant,
                    })
                    .await
                    .map_err(map_engine_error)?;
                dependencies
                    .record_output(workspace_id, context.params.model, record)
                    .await
            }
        },
    )?;
    Ok(())
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FrontstageDataCapabilityFieldResponse {
    pub code: String,
    pub title: String,
    pub field_kind: String,
    pub is_required: bool,
    pub is_writable: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FrontstageDataCapabilityModelResponse {
    pub code: String,
    pub scope_kind: String,
    pub fields: Vec<FrontstageDataCapabilityFieldResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FrontstageDataCapabilityDescriptorResponse {
    pub id: String,
    pub kind: String,
    pub params_schema: Value,
    pub result_schema: Value,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FrontstageDataCapabilitiesResponse {
    pub queries: Vec<FrontstageDataCapabilityDescriptorResponse>,
    pub actions: Vec<FrontstageDataCapabilityDescriptorResponse>,
    pub models: Vec<FrontstageDataCapabilityModelResponse>,
}

fn model_param_schema(extra: Value) -> Value {
    let mut schema = json!({
        "type": "object",
        "required": ["model"],
        "properties": {
            "model": { "type": "string", "description": "Data model code" }
        }
    });
    if let (Some(base), Some(extra)) = (schema["properties"].as_object_mut(), extra.as_object()) {
        for (key, value) in extra {
            base.insert(key.clone(), value.clone());
        }
    }
    schema
}

fn record_result_schema() -> Value {
    json!({
        "type": "object",
        "properties": {
            "model": { "type": "string" },
            "record": { "type": "object" }
        }
    })
}

fn capability_descriptors() -> (
    Vec<FrontstageDataCapabilityDescriptorResponse>,
    Vec<FrontstageDataCapabilityDescriptorResponse>,
) {
    let queries = vec![
        FrontstageDataCapabilityDescriptorResponse {
            id: "frontstage.data_model.record.list".to_string(),
            kind: "query".to_string(),
            params_schema: model_param_schema(json!({
                "filter": { "type": "object" },
                "sort": {
                    "type": "object",
                    "properties": {
                        "field": { "type": "string" },
                        "direction": { "type": "string", "enum": ["asc", "desc"] }
                    }
                },
                "page": { "type": "integer", "minimum": 1 },
                "cursor": { "type": "string" },
                "page_size": { "type": "integer", "minimum": 1 }
            })),
            result_schema: json!({
                "type": "object",
                "required": ["model", "items", "total", "has_more", "next_cursor"],
                "properties": {
                    "model": { "type": "string" },
                    "items": { "type": "array", "items": { "type": "object" } },
                    "total": { "type": ["integer", "null"], "format": "int64" },
                    "has_more": { "type": "boolean" },
                    "next_cursor": { "type": ["string", "null"] }
                }
            }),
        },
        FrontstageDataCapabilityDescriptorResponse {
            id: "frontstage.data_model.record.get".to_string(),
            kind: "query".to_string(),
            params_schema: model_param_schema(json!({
                "record_id": { "type": "string" }
            })),
            result_schema: record_result_schema(),
        },
    ];
    let actions = vec![
        FrontstageDataCapabilityDescriptorResponse {
            id: "frontstage.data_model.record.create".to_string(),
            kind: "action".to_string(),
            params_schema: model_param_schema(json!({
                "values": { "type": "object" }
            })),
            result_schema: record_result_schema(),
        },
        FrontstageDataCapabilityDescriptorResponse {
            id: "frontstage.data_model.record.update".to_string(),
            kind: "action".to_string(),
            params_schema: model_param_schema(json!({
                "record_id": { "type": "string" },
                "values": { "type": "object" }
            })),
            result_schema: record_result_schema(),
        },
        FrontstageDataCapabilityDescriptorResponse {
            id: "frontstage.data_model.record.delete".to_string(),
            kind: "action".to_string(),
            params_schema: model_param_schema(json!({
                "record_id": { "type": "string" }
            })),
            result_schema: record_result_schema(),
        },
    ];
    (queries, actions)
}

#[utoipa::path(
    get,
    path = "/api/console/frontstage/data-capabilities",
    summary = "View frontstage data capabilities",
    description = "Read the data capabilities exposed to Frontstage.",
    responses(
        (status = 200, body = FrontstageDataCapabilitiesResponse),
        (status = 400, body = crate::error_response::ErrorBody),
        (status = 401, body = crate::error_response::ErrorBody),
        (status = 403, body = crate::error_response::ErrorBody)
    )
)]
pub async fn list_frontstage_data_capabilities(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<FrontstageDataCapabilitiesResponse>>, ApiError> {
    let snapshot_state = Arc::clone(&state);
    let output: FrontstageDataCapabilitiesOutput = crate::routes::console_interface::invoke(
        snapshot_state,
        "http.console.frontstage.data-capabilities.get.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        FrontstageDataCapabilitiesInput,
    )
    .await?;
    Ok(Json(ApiSuccess::new(output.0)))
}

pub(crate) struct FrontstageDataCapabilitiesInput;
impl InterfaceContract for FrontstageDataCapabilitiesInput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_schema([(
            "kind",
            mp::tag_schema("FrontstageDataCapabilitiesInput"),
        )]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_value([(
            "kind",
            serde_json::Value::String("FrontstageDataCapabilitiesInput".to_owned()),
        )]))
    }

    const CONTRACT_ID: &'static str = "console-frontstage-data-capabilities-input";
    const CONTRACT_VERSION: &'static str = "1";
}

pub(crate) struct FrontstageDataCapabilitiesOutput(FrontstageDataCapabilitiesResponse);
impl InterfaceContract for FrontstageDataCapabilitiesOutput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_schema([(
            "0",
            mp::object_schema([
                (
                    "queries",
                    serde_json::json!({"type":"array","maxItems":32,"items":mp::object_schema([("id",mp::text_schema()), ("kind",mp::text_schema()), ("params_schema",mp::json_summary_schema()), ("result_schema",mp::json_summary_schema())])}),
                ),
                (
                    "actions",
                    serde_json::json!({"type":"array","maxItems":32,"items":mp::object_schema([("id",mp::text_schema()), ("kind",mp::text_schema()), ("params_schema",mp::json_summary_schema()), ("result_schema",mp::json_summary_schema())])}),
                ),
                (
                    "models",
                    serde_json::json!({"type":"array","maxItems":32,"items":mp::object_schema([("code",mp::text_schema()), ("scope_kind",mp::object_schema([("byte_count",mp::count_schema())])), ("fields",mp::object_schema([("item_count",mp::count_schema())]))])}),
                ),
            ]),
        )]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_value([(
            "0",
            mp::object_value([
                ("queries", {
                    if (self).0.queries.len() > 32 {
                        return None;
                    }
                    serde_json::Value::Array(
                        (self)
                            .0
                            .queries
                            .iter()
                            .map(|item| {
                                Some(mp::object_value([
                                    ("id", mp::text(&(item).id)?),
                                    ("kind", mp::text(&(item).kind)?),
                                    ("params_schema", mp::json_summary(&(item).params_schema)),
                                    ("result_schema", mp::json_summary(&(item).result_schema)),
                                ]))
                            })
                            .collect::<Option<Vec<_>>>()?,
                    )
                }),
                ("actions", {
                    if (self).0.actions.len() > 32 {
                        return None;
                    }
                    serde_json::Value::Array(
                        (self)
                            .0
                            .actions
                            .iter()
                            .map(|item| {
                                Some(mp::object_value([
                                    ("id", mp::text(&(item).id)?),
                                    ("kind", mp::text(&(item).kind)?),
                                    ("params_schema", mp::json_summary(&(item).params_schema)),
                                    ("result_schema", mp::json_summary(&(item).result_schema)),
                                ]))
                            })
                            .collect::<Option<Vec<_>>>()?,
                    )
                }),
                ("models", {
                    if (self).0.models.len() > 32 {
                        return None;
                    }
                    serde_json::Value::Array(
                        (self)
                            .0
                            .models
                            .iter()
                            .map(|item| {
                                Some(mp::object_value([
                                    ("code", mp::text(&(item).code)?),
                                    (
                                        "scope_kind",
                                        mp::object_value([(
                                            "byte_count",
                                            serde_json::json!((item).scope_kind.len()),
                                        )]),
                                    ),
                                    (
                                        "fields",
                                        mp::object_value([(
                                            "item_count",
                                            serde_json::json!((item).fields.len()),
                                        )]),
                                    ),
                                ]))
                            })
                            .collect::<Option<Vec<_>>>()?,
                    )
                }),
            ]),
        )]))
    }

    const CONTRACT_ID: &'static str = "console-frontstage-data-capabilities-output";
    const CONTRACT_VERSION: &'static str = "1";
}

struct FrontstageDataCapabilitiesAdapter(
    runtime_core::runtime_model_registry::RuntimeModelRegistry,
);

impl
    crate::routes::console_interface::ConsoleInterfacePort<
        FrontstageDataCapabilitiesInput,
        FrontstageDataCapabilitiesOutput,
    > for FrontstageDataCapabilitiesAdapter
{
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        _input: FrontstageDataCapabilitiesInput,
    ) -> crate::routes::console_interface::ConsoleInterfaceFuture<
        'a,
        FrontstageDataCapabilitiesOutput,
    > {
        Box::pin(async move {
            let models = self
                .0
                .list_available_for_workspace(principal.actor().current_workspace_id)
                .into_iter()
                .map(|model| FrontstageDataCapabilityModelResponse {
                    code: model.model_code,
                    scope_kind: model.scope_kind.as_str().to_string(),
                    fields: model
                        .fields
                        .iter()
                        .map(|field| FrontstageDataCapabilityFieldResponse {
                            code: field.code.clone(),
                            title: field.title.clone(),
                            field_kind: field.field_kind.as_str().to_string(),
                            is_required: field.is_required,
                            is_writable: field.is_writable,
                        })
                        .collect(),
                })
                .collect();
            let (queries, actions) = capability_descriptors();
            Ok(FrontstageDataCapabilitiesOutput(
                FrontstageDataCapabilitiesResponse {
                    queries,
                    actions,
                    models,
                },
            ))
        })
    }
}

pub fn compile_catalog_registry(
    registry: runtime_core::runtime_model_registry::RuntimeModelRegistry,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    crate::routes::console_interface::compile_registry(
        "api-server.console-frontstage-data-capabilities",
        "graph:console-frontstage-data-capabilities-v1",
        &[
            crate::routes::console_interface::ConsoleInterfaceDeclaration {
                interface_id: "frontstage.data_capabilities.view",
                binding_id: "http.console.frontstage.data-capabilities.get.v1",
                method: "GET",
                path: "/api/console/frontstage/data-capabilities",
                mutating: false,
            },
        ],
        Arc::new(FrontstageDataCapabilitiesAdapter(registry)),
    )
}

fn map_engine_error(error: anyhow::Error) -> anyhow::Error {
    if error.is::<domain::PaginationError>() {
        return ControlPlaneError::InvalidInput("pagination").into();
    }
    if error
        .downcast_ref::<runtime_core::runtime_acl::RuntimeAclError>()
        .is_some()
    {
        if let Some(runtime_core::runtime_acl::RuntimeAclError::PermissionDenied(reason)) =
            error.downcast_ref::<runtime_core::runtime_acl::RuntimeAclError>()
        {
            return ControlPlaneError::PermissionDenied(reason).into();
        }
    }

    if error.to_string().contains("runtime record not found") {
        return ControlPlaneError::NotFound("runtime_record").into();
    }

    if let Some(model_error) =
        error.downcast_ref::<runtime_core::runtime_engine::RuntimeModelError>()
    {
        let code = match model_error {
            runtime_core::runtime_engine::RuntimeModelError::Unavailable(_) => {
                "runtime_model_unavailable"
            }
            runtime_core::runtime_engine::RuntimeModelError::NotPublished(_) => {
                "model_not_published"
            }
            runtime_core::runtime_engine::RuntimeModelError::Disabled(_) => "model_disabled",
            runtime_core::runtime_engine::RuntimeModelError::Broken(_) => "model_broken",
            runtime_core::runtime_engine::RuntimeModelError::RecordActionNotAllowed { .. } => {
                "runtime_model_record_action_not_allowed"
            }
            runtime_core::runtime_engine::RuntimeModelError::MissingCreateRequiredFields {
                ..
            } => {
                return ControlPlaneError::InvalidInput("api_required").into();
            }
            runtime_core::runtime_engine::RuntimeModelError::InvalidOperationInput(_)
            | runtime_core::runtime_engine::RuntimeModelError::InvalidOperationField(_) => {
                return ControlPlaneError::InvalidInput("runtime_operation_input").into();
            }
            runtime_core::runtime_engine::RuntimeModelError::OrderedTreeUnavailable => {
                "ordered_tree_unavailable"
            }
        };
        return ControlPlaneError::Conflict(code).into();
    }

    error
}

impl crate::openapi_interface::contract::ApiInput for FrontstageDataCapabilitiesInput {
    fn project_document_input(
        &self,
        _operation: &crate::openapi_interface::contract::ApiOperationContext,
    ) -> Result<serde_json::Value, std::sync::Arc<str>> {
        Ok(crate::routes::frontstage::event_projection::empty())
    }
}
impl crate::openapi_interface::contract::ApiOutput for FrontstageDataCapabilitiesOutput {
    fn project_document_output(
        &self,
        _operation: &crate::openapi_interface::contract::ApiOperationContext,
    ) -> Result<serde_json::Value, std::sync::Arc<str>> {
        crate::openapi_interface::contract::to_value(&self.0)
    }
}
