use crate::openapi_interface::json_contract::{self, JsonApiInput, JsonApiOutput};
use std::sync::Arc;

use access_control::{
    FILE_TABLES_CREATE_OPERATION_ID, FILE_TABLES_DELETE_OPERATION_ID,
    FILE_TABLES_LIST_OPERATION_ID, FILE_TABLES_STORAGE_BIND_OPERATION_ID,
};
use axum::{
    extract::{Path, State},
    http::{HeaderMap, StatusCode},
    Json, Router,
};
use control_plane::errors::ControlPlaneError;
use control_plane::file_management::{
    project_builtin_file_table_title, BindFileTableStorageCommand, CreateFileTableCommand,
    DeleteFileTableCommand, FileTableService, FileTableWithStorageTitle,
};
use control_plane::i18n_catalog::CatalogResolver;
use control_plane::ports::RuntimeRegistrySync;
use interface_runtime::{InterfaceContract, UserPrincipal};
use serde::{Deserialize, Serialize};
use storage_durable_postgres::MainDurableStore;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    response::ApiSuccess,
    routes::{
        console_interface::{
            self, ConsoleInterfaceDeclaration, ConsoleInterfaceFuture, ConsoleInterfacePort,
            ConsoleInterfaceTargetError, ConsoleLocaleHints,
        },
        console_route_assembly::{console_delete, console_get, console_put, ConsoleRouteAssembly},
    },
};

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct CreateFileTableBody {
    pub bound_storage_id: Option<Uuid>,
    pub code: String,
    pub title: String,
}

#[derive(Serialize)]
#[serde(untagged)]
enum FileTablesInput {
    List {
        #[serde(skip_serializing)]
        locale: ConsoleLocaleHints,
    },
    #[serde(serialize_with = "json_contract::body")]
    Create(CreateFileTableBody),
    Bind {
        #[serde(rename = "id")]
        file_table_id: String,
        body: BindFileTableStorageBody,
    },
    Delete {
        #[serde(rename = "id")]
        file_table_id: String,
    },
}

impl JsonApiInput for FileTablesInput {}

impl InterfaceContract for FileTablesInput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::union_schema(vec![
            mp::object_schema([("variant", mp::tag_schema("List"))]),
            mp::object_schema([
                ("variant", mp::tag_schema("Create")),
                (
                    "0",
                    mp::object_schema([
                        ("bound_storage_id", nullable_storage_id_schema()),
                        ("code", mp::text_schema()),
                        (
                            "title",
                            mp::object_schema([("byte_count", mp::count_schema())]),
                        ),
                    ]),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("Bind")),
                ("file_table_id", mp::text_schema()),
                (
                    "body",
                    mp::object_schema([("bound_storage_id", nullable_storage_id_schema())]),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("Delete")),
                ("file_table_id", mp::text_schema()),
            ]),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(match self {
            Self::List { .. } => {
                mp::object_value([("variant", serde_json::Value::String("List".to_owned()))])
            }
            Self::Create(_field_0) => mp::object_value([
                ("variant", serde_json::Value::String("Create".to_owned())),
                (
                    "0",
                    mp::object_value([
                        (
                            "bound_storage_id",
                            storage_id_projection(&(_field_0).bound_storage_id)?,
                        ),
                        ("code", mp::text(&(_field_0).code)?),
                        (
                            "title",
                            mp::object_value([(
                                "byte_count",
                                serde_json::json!((_field_0).title.len()),
                            )]),
                        ),
                    ]),
                ),
            ]),
            Self::Bind {
                file_table_id: _field_file_table_id,
                body: _field_body,
                ..
            } => mp::object_value([
                ("variant", serde_json::Value::String("Bind".to_owned())),
                ("file_table_id", mp::text(_field_file_table_id)?),
                (
                    "body",
                    mp::object_value([(
                        "bound_storage_id",
                        storage_id_projection(&(_field_body).bound_storage_id)?,
                    )]),
                ),
            ]),
            Self::Delete {
                file_table_id: _field_file_table_id,
                ..
            } => mp::object_value([
                ("variant", serde_json::Value::String("Delete".to_owned())),
                ("file_table_id", mp::text(_field_file_table_id)?),
            ]),
        })
    }

    const CONTRACT_ID: &'static str = "console-file-tables-input";
    const CONTRACT_VERSION: &'static str = "1";
}

#[derive(Serialize)]
#[serde(untagged)]
enum FileTablesOutput {
    List(Vec<FileTableResponse>),
    Item(FileTableResponse),
    Deleted,
}

impl JsonApiOutput for FileTablesOutput {}

impl InterfaceContract for FileTablesOutput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::union_schema(vec![
            mp::object_schema([
                ("variant", mp::tag_schema("List")),
                (
                    "0",
                    serde_json::json!({"type":"array","maxItems":32,"items":mp::object_schema([("id",mp::text_schema()), ("code",mp::text_schema()), ("title",mp::object_schema([("byte_count",mp::count_schema())])), ("scope_kind",mp::object_schema([("byte_count",mp::count_schema())])), ("scope_id",mp::text_schema()), ("model_definition_id",mp::text_schema()), ("bound_storage_id",nullable_storage_id_schema()), ("bound_storage_title",serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]})), ("is_builtin",serde_json::json!({"type":"boolean"})), ("is_default",serde_json::json!({"type":"boolean"})), ("status",mp::text_schema())])}),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("Item")),
                (
                    "0",
                    mp::object_schema([
                        ("id", mp::text_schema()),
                        ("code", mp::text_schema()),
                        (
                            "title",
                            mp::object_schema([("byte_count", mp::count_schema())]),
                        ),
                        (
                            "scope_kind",
                            mp::object_schema([("byte_count", mp::count_schema())]),
                        ),
                        ("scope_id", mp::text_schema()),
                        ("model_definition_id", mp::text_schema()),
                        ("bound_storage_id", nullable_storage_id_schema()),
                        (
                            "bound_storage_title",
                            serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]}),
                        ),
                        ("is_builtin", serde_json::json!({"type":"boolean"})),
                        ("is_default", serde_json::json!({"type":"boolean"})),
                        ("status", mp::text_schema()),
                    ]),
                ),
            ]),
            mp::object_schema([("variant", mp::tag_schema("Deleted"))]),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(match self {
            Self::List(_field_0) => mp::object_value([
                ("variant", serde_json::Value::String("List".to_owned())),
                ("0", {
                    if (_field_0).len() > 32 {
                        return None;
                    }
                    serde_json::Value::Array(
                        (_field_0)
                            .iter()
                            .map(|item| {
                                Some(mp::object_value([
                                    ("id", mp::text(&(item).id)?),
                                    ("code", mp::text(&(item).code)?),
                                    (
                                        "title",
                                        mp::object_value([(
                                            "byte_count",
                                            serde_json::json!((item).title.len()),
                                        )]),
                                    ),
                                    (
                                        "scope_kind",
                                        mp::object_value([(
                                            "byte_count",
                                            serde_json::json!((item).scope_kind.len()),
                                        )]),
                                    ),
                                    ("scope_id", mp::text(&(item).scope_id)?),
                                    (
                                        "model_definition_id",
                                        mp::text(&(item).model_definition_id)?,
                                    ),
                                    (
                                        "bound_storage_id",
                                        storage_id_projection(&(item).bound_storage_id)?,
                                    ),
                                    (
                                        "bound_storage_title",
                                        match (item).bound_storage_title.as_ref() {
                                            Some(item) => mp::object_value([(
                                                "byte_count",
                                                serde_json::json!((item).len()),
                                            )]),
                                            None => serde_json::Value::Null,
                                        },
                                    ),
                                    ("is_builtin", serde_json::Value::Bool((item).is_builtin)),
                                    ("is_default", serde_json::Value::Bool((item).is_default)),
                                    ("status", mp::text(&(item).status)?),
                                ]))
                            })
                            .collect::<Option<Vec<_>>>()?,
                    )
                }),
            ]),
            Self::Item(_field_0) => mp::object_value([
                ("variant", serde_json::Value::String("Item".to_owned())),
                (
                    "0",
                    mp::object_value([
                        ("id", mp::text(&(_field_0).id)?),
                        ("code", mp::text(&(_field_0).code)?),
                        (
                            "title",
                            mp::object_value([(
                                "byte_count",
                                serde_json::json!((_field_0).title.len()),
                            )]),
                        ),
                        (
                            "scope_kind",
                            mp::object_value([(
                                "byte_count",
                                serde_json::json!((_field_0).scope_kind.len()),
                            )]),
                        ),
                        ("scope_id", mp::text(&(_field_0).scope_id)?),
                        (
                            "model_definition_id",
                            mp::text(&(_field_0).model_definition_id)?,
                        ),
                        (
                            "bound_storage_id",
                            storage_id_projection(&(_field_0).bound_storage_id)?,
                        ),
                        (
                            "bound_storage_title",
                            match (_field_0).bound_storage_title.as_ref() {
                                Some(item) => mp::object_value([(
                                    "byte_count",
                                    serde_json::json!((item).len()),
                                )]),
                                None => serde_json::Value::Null,
                            },
                        ),
                        ("is_builtin", serde_json::Value::Bool((_field_0).is_builtin)),
                        ("is_default", serde_json::Value::Bool((_field_0).is_default)),
                        ("status", mp::text(&(_field_0).status)?),
                    ]),
                ),
            ]),
            Self::Deleted => {
                mp::object_value([("variant", serde_json::Value::String("Deleted".to_owned()))])
            }
        })
    }

    const CONTRACT_ID: &'static str = "console-file-tables-output";
    const CONTRACT_VERSION: &'static str = "1";
}

struct FileTablesAdapter {
    store: MainDurableStore,
    bootstrap_workspace_id: Uuid,
    runtime_registry_sync: Arc<dyn RuntimeRegistrySync>,
}

impl FileTablesAdapter {
    async fn response_for_actor(
        &self,
        actor: &domain::ActorContext,
        table: FileTableWithStorageTitle,
    ) -> Result<FileTableResponse, ApiError> {
        use runtime_core::runtime_acl::RuntimeDataAction;
        let models = control_plane::model_definition::ModelDefinitionService::new(
            self.store.for_actor(actor.clone()),
        );
        let model_id = table.table.model_definition_id;
        let mut permissions = FileRecordPermissionsResponse {
            can_create: false,
            can_update: false,
            can_delete: false,
            can_share: false,
        };
        for (action, allowed) in [
            (RuntimeDataAction::Create, &mut permissions.can_create),
            (RuntimeDataAction::Update, &mut permissions.can_update),
            (RuntimeDataAction::Delete, &mut permissions.can_delete),
        ] {
            *allowed = models
                .load_runtime_scope_grant(actor, model_id, action)
                .await?
                .is_some_and(|grant| grant.enabled);
        }
        permissions.can_share = actor.has_permission("files.access_links.create")
            && models
                .load_runtime_scope_grant(actor, model_id, RuntimeDataAction::View)
                .await?
                .is_some_and(|grant| grant.enabled);
        Ok(to_response(table, permissions))
    }

    async fn execute_inner(
        &self,
        principal: &UserPrincipal,
        input: FileTablesInput,
    ) -> Result<FileTablesOutput, ApiError> {
        let actor = principal.actor();
        match input {
            FileTablesInput::List { locale } => {
                let mut tables = FileTableService::new(self.store.for_actor(actor.clone()))
                    .list_tables(actor.user_id)
                    .await?;
                let preferred_locale = self
                    .store
                    .find_user_by_id(actor.user_id)
                    .await?
                    .ok_or(control_plane::errors::ControlPlaneError::NotAuthenticated)?
                    .preferred_locale;
                let locale = locale.resolve(preferred_locale);
                let resolver =
                    CatalogResolver::new(self.store.clone(), self.bootstrap_workspace_id);
                for result in &mut tables {
                    project_builtin_file_table_title(
                        &resolver,
                        self.bootstrap_workspace_id,
                        &locale,
                        &mut result.table,
                    )
                    .await?;
                }
                let mut responses = Vec::with_capacity(tables.len());
                for table in tables {
                    responses.push(self.response_for_actor(actor, table).await?);
                }
                Ok(FileTablesOutput::List(responses))
            }
            FileTablesInput::Create(body) => {
                // Creating a table is workspace-local; choosing a host storage explicitly is not.
                if body.bound_storage_id.is_some()
                    && actor.current_workspace_id != self.bootstrap_workspace_id
                {
                    return Err(ControlPlaneError::PermissionDenied("permission_denied").into());
                }
                let created = FileTableService::new(self.store.for_actor(actor.clone()))
                    .create_table(CreateFileTableCommand {
                        bound_storage_id: body.bound_storage_id,
                        actor_user_id: actor.user_id,
                        code: body.code,
                        title: body.title,
                    })
                    .await?;
                self.runtime_registry_sync.rebuild().await?;
                Ok(FileTablesOutput::Item(
                    self.response_for_actor(actor, created).await?,
                ))
            }
            FileTablesInput::Bind {
                file_table_id,
                body,
            } => {
                if actor.current_workspace_id != self.bootstrap_workspace_id {
                    return Err(ControlPlaneError::PermissionDenied("permission_denied").into());
                }
                let updated = FileTableService::new(self.store.for_actor(actor.clone()))
                    .bind_storage(BindFileTableStorageCommand {
                        actor_user_id: actor.user_id,
                        file_table_id: parse_uuid(&file_table_id, "file_table_id")?,
                        bound_storage_id: body.bound_storage_id,
                    })
                    .await?;
                Ok(FileTablesOutput::Item(
                    self.response_for_actor(actor, updated).await?,
                ))
            }
            FileTablesInput::Delete { file_table_id } => {
                FileTableService::new(self.store.for_actor(actor.clone()))
                    .delete_table(DeleteFileTableCommand {
                        actor_user_id: actor.user_id,
                        file_table_id: parse_uuid(&file_table_id, "file_table_id")?,
                    })
                    .await?;
                self.runtime_registry_sync.rebuild().await?;
                Ok(FileTablesOutput::Deleted)
            }
        }
    }
}

impl ConsoleInterfacePort<FileTablesInput, FileTablesOutput> for FileTablesAdapter {
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: FileTablesInput,
    ) -> ConsoleInterfaceFuture<'a, FileTablesOutput> {
        Box::pin(async move {
            self.execute_inner(principal, input)
                .await
                .map_err(ConsoleInterfaceTargetError)
        })
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
pub struct BindFileTableStorageBody {
    pub bound_storage_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct FileTableResponse {
    pub id: String,
    pub code: String,
    pub title: String,
    pub scope_kind: String,
    pub scope_id: String,
    pub model_definition_id: String,
    pub bound_storage_id: Option<String>,
    pub bound_storage_title: Option<String>,
    pub is_builtin: bool,
    pub is_default: bool,
    pub status: String,
    pub record_permissions: FileRecordPermissionsResponse,
}

/// Model-level action eligibility. Runtime row/field ACLs still authorize each record.
#[derive(Debug, Serialize, ToSchema)]
pub struct FileRecordPermissionsResponse {
    pub can_create: bool,
    pub can_update: bool,
    pub can_delete: bool,
    pub can_share: bool,
}

fn parse_uuid(raw: &str, field: &'static str) -> Result<Uuid, ApiError> {
    Uuid::parse_str(raw)
        .map_err(|_| control_plane::errors::ControlPlaneError::InvalidInput(field).into())
}

fn to_response(
    result: FileTableWithStorageTitle,
    record_permissions: FileRecordPermissionsResponse,
) -> FileTableResponse {
    let record = result.table;
    FileTableResponse {
        id: record.id.to_string(),
        code: record.code,
        title: record.title,
        scope_kind: match record.scope_kind {
            domain::FileTableScopeKind::System => "system".into(),
            domain::FileTableScopeKind::Workspace => "workspace".into(),
        },
        scope_id: record.scope_id.to_string(),
        model_definition_id: record.model_definition_id.to_string(),
        bound_storage_id: record.bound_storage_id.map(|value| value.to_string()),
        bound_storage_title: result.bound_storage_title,
        is_builtin: record.is_builtin,
        is_default: record.is_default,
        status: record.status,
        record_permissions,
    }
}

pub fn router() -> Router<Arc<ApiState>> {
    route_assembly().into_router()
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    use access_control::ConsoleRouteOwnership::ConsoleOperation;

    ConsoleRouteAssembly::new()
        .route(
            "/settings/files/tables",
            console_get(
                list_file_tables,
                ConsoleOperation(FILE_TABLES_LIST_OPERATION_ID.to_string()),
            )
            .post(
                create_file_table,
                ConsoleOperation(FILE_TABLES_CREATE_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/settings/files/tables/:id",
            console_delete(
                delete_file_table,
                ConsoleOperation(FILE_TABLES_DELETE_OPERATION_ID.to_string()),
            ),
        )
        .route(
            "/settings/files/tables/:id/binding",
            console_put(
                bind_file_table_storage,
                ConsoleOperation(FILE_TABLES_STORAGE_BIND_OPERATION_ID.to_string()),
            ),
        )
}

const DECLARATIONS: &[ConsoleInterfaceDeclaration] = &[
    ConsoleInterfaceDeclaration {
        interface_id: "file_tables.list",
        binding_id: "http.console.settings.file-tables.list.v1",
        method: "GET",
        path: "/api/console/settings/files/tables",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "file_tables.create",
        binding_id: "http.console.settings.file-tables.create.v1",
        method: "POST",
        path: "/api/console/settings/files/tables",
        mutating: true,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "file_tables.delete",
        binding_id: "http.console.settings.file-tables.delete.v1",
        method: "DELETE",
        path: "/api/console/settings/files/tables/:id",
        mutating: true,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "file_tables.storage.bind",
        binding_id: "http.console.settings.file-tables.storage.bind.v1",
        method: "PUT",
        path: "/api/console/settings/files/tables/:id/binding",
        mutating: true,
    },
];

pub fn compile_registry(
    store: MainDurableStore,
    bootstrap_workspace_id: Uuid,
    runtime_registry_sync: Arc<dyn RuntimeRegistrySync>,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.console-file-tables",
        "graph:console-file-tables-v1",
        DECLARATIONS,
        Arc::new(FileTablesAdapter {
            store,
            bootstrap_workspace_id,
            runtime_registry_sync,
        }),
    )
}

#[utoipa::path(
    get,
    path = "/api/console/settings/files/tables",
    summary = "List file tables",
    description = "List the configured file tables available in file settings.",
    responses((status = 200, body = [FileTableResponse]), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn list_file_tables(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<serde_json::Value>>, ApiError> {
    let locale = ConsoleLocaleHints::from_headers(&headers);
    let output = console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.settings.file-tables.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        FileTablesInput::List { locale },
    )
    .await?;
    let FileTablesOutput::List(_) = &output else {
        unreachable!("file tables list binding returned a different output")
    };
    json_contract::response(&output)
}

#[utoipa::path(
    post,
    path = "/api/console/settings/files/tables",
    summary = "Create file tables",
    description = "Create a file table",
    request_body = CreateFileTableBody,
    responses((status = 201, body = FileTableResponse), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody))
)]
pub async fn create_file_table(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<CreateFileTableBody>,
) -> Result<(StatusCode, Json<ApiSuccess<serde_json::Value>>), ApiError> {
    let output = console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.settings.file-tables.create.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        FileTablesInput::Create(body),
    )
    .await?;
    let FileTablesOutput::Item(_) = &output else {
        unreachable!("file table create binding returned a different output")
    };
    Ok((StatusCode::CREATED, json_contract::response(&output)?))
}

#[utoipa::path(
    put,
    path = "/api/console/settings/files/tables/{id}/binding",
    summary = "Bind file tables storage",
    description = "Bind a file table to file storage",
    request_body = BindFileTableStorageBody,
    params(("id" = String, Path, description = "File table id")),
    responses((status = 200, body = FileTableResponse), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody))
)]
pub async fn bind_file_table_storage(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(file_table_id): Path<String>,
    Json(body): Json<BindFileTableStorageBody>,
) -> Result<Json<ApiSuccess<serde_json::Value>>, ApiError> {
    let output = console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.settings.file-tables.storage.bind.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        FileTablesInput::Bind {
            file_table_id,
            body,
        },
    )
    .await?;
    let FileTablesOutput::Item(_) = &output else {
        unreachable!("file table bind binding returned a different output")
    };
    json_contract::response(&output)
}

#[utoipa::path(
    operation_id = "file_tables.delete",
    delete,
    path = "/api/console/settings/files/tables/{id}",
    description = "Delete a file table",
    params(("id" = String, Path, description = "File table id")),
    responses((status = 204), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody))
)]
pub async fn delete_file_table(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(file_table_id): Path<String>,
) -> Result<StatusCode, ApiError> {
    let output = console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.settings.file-tables.delete.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        FileTablesInput::Delete { file_table_id },
    )
    .await?;
    let FileTablesOutput::Deleted = output else {
        unreachable!("file table delete binding returned a different output")
    };
    Ok(StatusCode::NO_CONTENT)
}

fn nullable_storage_id_schema() -> serde_json::Value {
    serde_json::json!({"anyOf": [crate::extension_bus::managed_projection::text_schema(), {"type":"null"}]})
}

fn storage_id_projection<T: ToString>(value: &Option<T>) -> Option<serde_json::Value> {
    Some(match value {
        Some(value) => crate::extension_bus::managed_projection::text(&value.to_string())?,
        None => serde_json::Value::Null,
    })
}
