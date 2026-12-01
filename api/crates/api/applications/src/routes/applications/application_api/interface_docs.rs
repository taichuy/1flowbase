use std::sync::Arc;

use control_plane::{
    application::{ApplicationOperation, ApplicationService},
    application_public_api::publications::{
        ApplicationPublicationService, LoadActiveApplicationPublicationCommand,
    },
    ports::ApplicationRepository,
};
use interface_runtime::{InterfaceContract, UserPrincipal};
use serde_json::Value;
use storage_durable_postgres::MainDurableStore;
use uuid::Uuid;

use super::ApplicationApiDocsQuery;
use crate::{
    application_public_docs::{ApplicationPublicDocsContext, ApplicationPublicDocsPort},
    error_response::ApiError,
    openapi_docs::{
        filter_category_operations, paginate_category_operations, ApiDocsRegistry, DocsCatalog,
        DocsCatalogCategoryOperationsPage,
    },
    routes::console_interface::{
        self, ConsoleInterfaceDeclaration, ConsoleInterfaceFuture, ConsoleInterfacePort,
        ConsoleInterfaceTargetError, ConsoleLocaleHints,
    },
};

pub enum ApplicationDocsInput {
    Catalog {
        application_id: Uuid,
        query_locale: Option<String>,
        locale: ConsoleLocaleHints,
    },
    CategoryOperations {
        application_id: Uuid,
        category_id: String,
        query: ApplicationApiDocsQuery,
        locale: ConsoleLocaleHints,
    },
    CategoryOpenApi {
        application_id: Uuid,
        category_id: String,
        query_locale: Option<String>,
        locale: ConsoleLocaleHints,
    },
    OperationOpenApi {
        application_id: Uuid,
        operation_id: String,
        query_locale: Option<String>,
        locale: ConsoleLocaleHints,
    },
}

impl ApplicationDocsInput {
    async fn authorized_application<R: ApplicationRepository>(
        &self,
        repository: R,
        actor: &domain::ActorContext,
    ) -> anyhow::Result<domain::ApplicationRecord> {
        let (application_id, operation) = match self {
            Self::Catalog { application_id, .. } => (
                *application_id,
                ApplicationOperation::GetApplicationApiDocsCatalog,
            ),
            Self::CategoryOperations { application_id, .. } => (
                *application_id,
                ApplicationOperation::GetApplicationApiDocsCategoryOperations,
            ),
            Self::CategoryOpenApi { application_id, .. } => (
                *application_id,
                ApplicationOperation::GetApplicationApiDocsCategoryOpenapi,
            ),
            Self::OperationOpenApi { application_id, .. } => (
                *application_id,
                ApplicationOperation::GetApplicationApiDocsOperationOpenapi,
            ),
        };
        ApplicationService::new(repository)
            .load_application_for_operation_for_actor(actor, application_id, operation)
            .await
    }
}

impl InterfaceContract for ApplicationDocsInput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::union_schema(vec![
            mp::object_schema([
                ("variant", mp::tag_schema("Catalog")),
                ("application_id", mp::text_schema()),
                (
                    "query_locale",
                    serde_json::json!({"anyOf": [mp::text_schema(), {"type":"null"}]}),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("CategoryOperations")),
                ("application_id", mp::text_schema()),
                ("category_id", mp::text_schema()),
                (
                    "query",
                    mp::object_schema([
                        (
                            "locale",
                            serde_json::json!({"anyOf": [mp::text_schema(), {"type":"null"}]}),
                        ),
                        (
                            "offset",
                            serde_json::json!({"anyOf": [serde_json::json!({"type":"integer"}), {"type":"null"}]}),
                        ),
                        (
                            "limit",
                            serde_json::json!({"anyOf": [serde_json::json!({"type":"integer"}), {"type":"null"}]}),
                        ),
                        (
                            "q",
                            serde_json::json!({"anyOf": [mp::object_schema([("byte_count",mp::count_schema())]), {"type":"null"}]}),
                        ),
                    ]),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("CategoryOpenApi")),
                ("application_id", mp::text_schema()),
                ("category_id", mp::text_schema()),
                (
                    "query_locale",
                    serde_json::json!({"anyOf": [mp::text_schema(), {"type":"null"}]}),
                ),
            ]),
            mp::object_schema([
                ("variant", mp::tag_schema("OperationOpenApi")),
                ("application_id", mp::text_schema()),
                ("operation_id", mp::text_schema()),
                (
                    "query_locale",
                    serde_json::json!({"anyOf": [mp::text_schema(), {"type":"null"}]}),
                ),
            ]),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(match self {
            Self::Catalog {
                application_id: _field_application_id,
                query_locale: _field_query_locale,
                ..
            } => mp::object_value([
                ("variant", serde_json::Value::String("Catalog".to_owned())),
                (
                    "application_id",
                    serde_json::Value::String((_field_application_id).to_string()),
                ),
                (
                    "query_locale",
                    match (_field_query_locale).as_ref() {
                        Some(item) => mp::text(item)?,
                        None => serde_json::Value::Null,
                    },
                ),
            ]),
            Self::CategoryOperations {
                application_id: _field_application_id,
                category_id: _field_category_id,
                query: _field_query,
                ..
            } => mp::object_value([
                (
                    "variant",
                    serde_json::Value::String("CategoryOperations".to_owned()),
                ),
                (
                    "application_id",
                    serde_json::Value::String((_field_application_id).to_string()),
                ),
                ("category_id", mp::text(_field_category_id)?),
                (
                    "query",
                    mp::object_value([
                        (
                            "locale",
                            match (_field_query).locale.as_ref() {
                                Some(item) => mp::text(item)?,
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "offset",
                            match (_field_query).offset.as_ref() {
                                Some(item) => serde_json::json!(*(item)),
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "limit",
                            match (_field_query).limit.as_ref() {
                                Some(item) => serde_json::json!(*(item)),
                                None => serde_json::Value::Null,
                            },
                        ),
                        (
                            "q",
                            match (_field_query).q.as_ref() {
                                Some(item) => mp::object_value([(
                                    "byte_count",
                                    serde_json::json!((item).len()),
                                )]),
                                None => serde_json::Value::Null,
                            },
                        ),
                    ]),
                ),
            ]),
            Self::CategoryOpenApi {
                application_id: _field_application_id,
                category_id: _field_category_id,
                query_locale: _field_query_locale,
                ..
            } => mp::object_value([
                (
                    "variant",
                    serde_json::Value::String("CategoryOpenApi".to_owned()),
                ),
                (
                    "application_id",
                    serde_json::Value::String((_field_application_id).to_string()),
                ),
                ("category_id", mp::text(_field_category_id)?),
                (
                    "query_locale",
                    match (_field_query_locale).as_ref() {
                        Some(item) => mp::text(item)?,
                        None => serde_json::Value::Null,
                    },
                ),
            ]),
            Self::OperationOpenApi {
                application_id: _field_application_id,
                operation_id: _field_operation_id,
                query_locale: _field_query_locale,
                ..
            } => mp::object_value([
                (
                    "variant",
                    serde_json::Value::String("OperationOpenApi".to_owned()),
                ),
                (
                    "application_id",
                    serde_json::Value::String((_field_application_id).to_string()),
                ),
                ("operation_id", mp::text(_field_operation_id)?),
                (
                    "query_locale",
                    match (_field_query_locale).as_ref() {
                        Some(item) => mp::text(item)?,
                        None => serde_json::Value::Null,
                    },
                ),
            ]),
        })
    }

    const CONTRACT_ID: &'static str = "console-application-docs-input";
    const CONTRACT_VERSION: &'static str = "1";
}

pub enum ApplicationDocsOutput {
    Catalog(DocsCatalog),
    CategoryOperations(DocsCatalogCategoryOperationsPage),
    OpenApi(Value),
}

impl ApplicationDocsOutput {
    pub(super) fn into_catalog(self) -> Result<DocsCatalog, ApiError> {
        match self {
            Self::Catalog(value) => Ok(value),
            _ => Err(output_error()),
        }
    }

    pub(super) fn into_category_operations(
        self,
    ) -> Result<DocsCatalogCategoryOperationsPage, ApiError> {
        match self {
            Self::CategoryOperations(value) => Ok(value),
            _ => Err(output_error()),
        }
    }

    pub(super) fn into_openapi(self) -> Result<Value, ApiError> {
        match self {
            Self::OpenApi(value) => Ok(value),
            _ => Err(output_error()),
        }
    }
}

fn output_error() -> ApiError {
    control_plane::errors::ControlPlaneError::InvalidInput("application_docs_output").into()
}

impl InterfaceContract for ApplicationDocsOutput {
    fn managed_projection_schema() -> Option<Value> {
        crate::openapi_docs::managed_projection::DocsOutputProjection::managed_projection_schema()
    }

    fn project_for_managed_hook(&self) -> Option<Value> {
        use crate::openapi_docs::managed_projection::DocsOutputProjection;
        match self {
            Self::Catalog(value) => DocsOutputProjection::Catalog(value),
            Self::CategoryOperations(value) => DocsOutputProjection::CategoryOperations(value),
            Self::OpenApi(value) => DocsOutputProjection::OpenApi(value),
        }
        .project_for_managed_hook()
    }

    const CONTRACT_ID: &'static str = "console-application-docs-output";
    const CONTRACT_VERSION: &'static str = "1";
}

struct ApplicationDocsAdapter {
    store: MainDurableStore,
    api_docs: Arc<ApiDocsRegistry>,
    public_docs: Arc<dyn ApplicationPublicDocsPort>,
}

pub fn port(
    store: MainDurableStore,
    api_docs: Arc<ApiDocsRegistry>,
    public_docs: Arc<dyn ApplicationPublicDocsPort>,
) -> Arc<dyn ConsoleInterfacePort<ApplicationDocsInput, ApplicationDocsOutput>> {
    Arc::new(ApplicationDocsAdapter {
        store,
        api_docs,
        public_docs,
    })
}

impl ApplicationDocsAdapter {
    async fn context(
        &self,
        principal: &UserPrincipal,
        input: &ApplicationDocsInput,
    ) -> Result<ApplicationPublicDocsContext, ApiError> {
        let actor = principal.actor();
        let actor_store = self.store.for_actor(actor.clone());
        let application = input
            .authorized_application(actor_store.clone(), actor)
            .await?;
        let preferred_locale = self
            .store
            .find_user_by_id(actor.user_id)
            .await?
            .ok_or(control_plane::errors::ControlPlaneError::NotAuthenticated)?
            .preferred_locale;
        let (query_locale, locale) = match input {
            ApplicationDocsInput::Catalog {
                query_locale,
                locale,
                ..
            }
            | ApplicationDocsInput::CategoryOpenApi {
                query_locale,
                locale,
                ..
            }
            | ApplicationDocsInput::OperationOpenApi {
                query_locale,
                locale,
                ..
            } => (query_locale, locale),
            ApplicationDocsInput::CategoryOperations { query, locale, .. } => {
                (&query.locale, locale)
            }
        };
        let locale = locale.resolve_with_query(query_locale.clone(), preferred_locale);
        let log_collection = application.application_type == domain::ApplicationType::AgentLogs;
        let active_publication = if log_collection {
            None
        } else {
            ApplicationPublicationService::new(actor_store)
                .load_active_publication(LoadActiveApplicationPublicationCommand {
                    application_id: application.id,
                })
                .await
                .ok()
        };
        let mut assistant_operations = Vec::new();
        if !log_collection {
            for operation_id in [
                "assistant_start_run_stream",
                "assistant_create_websocket_ticket",
                "assistant_runs_websocket",
            ] {
                let Some(operation) = self.api_docs.operation(operation_id) else {
                    continue;
                };
                if self.api_docs.operation_spec_view(operation_id).is_none() {
                    continue;
                };
                assistant_operations.push(operation);
            }
        }
        Ok(ApplicationPublicDocsContext {
            application,
            active_publication,
            locale: locale.as_str().to_string(),
            assistant_operations,
            api_docs: Arc::clone(&self.api_docs),
        })
    }
}

impl ConsoleInterfacePort<ApplicationDocsInput, ApplicationDocsOutput> for ApplicationDocsAdapter {
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: ApplicationDocsInput,
    ) -> ConsoleInterfaceFuture<'a, ApplicationDocsOutput> {
        Box::pin(async move {
            let result: Result<ApplicationDocsOutput, ApiError> = async {
                let context = self.context(principal, &input).await?;
                let output = match input {
                    ApplicationDocsInput::Catalog { .. } => {
                        ApplicationDocsOutput::Catalog(self.public_docs.catalog(&context))
                    }
                    ApplicationDocsInput::CategoryOperations {
                        category_id, query, ..
                    } => {
                        let operations = self
                            .public_docs
                            .category_operations(&context, &category_id)
                            .ok_or(control_plane::errors::ControlPlaneError::NotFound(
                                "application_api_docs_category",
                            ))?;
                        let filtered =
                            filter_category_operations(&operations, query.search_query());
                        ApplicationDocsOutput::CategoryOperations(paginate_category_operations(
                            &filtered,
                            query.offset(),
                            query.limit(),
                        ))
                    }
                    ApplicationDocsInput::CategoryOpenApi { category_id, .. } => {
                        ApplicationDocsOutput::OpenApi(
                            self.public_docs
                                .category_spec(&context, &category_id)
                                .ok_or(control_plane::errors::ControlPlaneError::NotFound(
                                    "application_api_docs_category",
                                ))?,
                        )
                    }
                    ApplicationDocsInput::OperationOpenApi { operation_id, .. } => {
                        ApplicationDocsOutput::OpenApi(
                            self.public_docs
                                .operation_spec(&context, &operation_id)
                                .ok_or(control_plane::errors::ControlPlaneError::NotFound(
                                    "application_api_docs_operation",
                                ))?,
                        )
                    }
                };
                Ok(output)
            }
            .await;
            result.map_err(ConsoleInterfaceTargetError)
        })
    }
}

pub(crate) const DECLARATIONS: &[ConsoleInterfaceDeclaration] = &[
    ConsoleInterfaceDeclaration {
        interface_id: "applications.api-docs.catalog",
        binding_id: "http.console.applications.api-docs.catalog.v1",
        method: "GET",
        path: "/api/console/applications/:application_id/api-docs/catalog",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.api-docs.category-operations",
        binding_id: "http.console.applications.api-docs.category-operations.v1",
        method: "GET",
        path: "/api/console/applications/:application_id/api-docs/categories/:category_id/operations",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.api-docs.category-openapi",
        binding_id: "http.console.applications.api-docs.category-openapi.v1",
        method: "GET",
        path: "/api/console/applications/:application_id/api-docs/categories/:category_id/openapi.json",
        mutating: false,
    },
    ConsoleInterfaceDeclaration {
        interface_id: "applications.api-docs.operation-openapi",
        binding_id: "http.console.applications.api-docs.operation-openapi.v1",
        method: "GET",
        path: "/api/console/applications/:application_id/api-docs/operations/:operation_id/openapi.json",
        mutating: false,
    },
];

pub fn compile_registry(
    port: Arc<dyn ConsoleInterfacePort<ApplicationDocsInput, ApplicationDocsOutput>>,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.console-application-docs",
        "api-server.console-application-docs.graph.v1",
        DECLARATIONS,
        port,
    )
}

impl crate::openapi_interface::contract::ApiInput for ApplicationDocsInput {
    fn project_document_input(
        &self,
        operation: &crate::openapi_interface::contract::ApiOperationContext,
    ) -> Result<serde_json::Value, std::sync::Arc<str>> {
        Ok(match self {
            Self::Catalog {
                application_id,
                query_locale,
                ..
            } => crate::routes::applications_group::event_projection::request(
                operation,
                serde_json::json!({"application_id":application_id}),
                serde_json::json!({"locale":query_locale}),
                serde_json::Value::Null,
            ),
            Self::CategoryOperations {
                application_id,
                category_id,
                query,
                ..
            } => crate::routes::applications_group::event_projection::request(
                operation,
                serde_json::json!({"application_id":application_id,"category_id":category_id}),
                if operation.method == "POST" {
                    serde_json::json!({})
                } else {
                    crate::openapi_interface::contract::to_value(query)?
                },
                if operation.method == "POST" {
                    crate::openapi_interface::contract::to_value(query)?
                } else {
                    serde_json::Value::Null
                },
            ),
            Self::CategoryOpenApi {
                application_id,
                category_id,
                query_locale,
                ..
            } => crate::routes::applications_group::event_projection::request(
                operation,
                serde_json::json!({"application_id":application_id,"category_id":category_id}),
                serde_json::json!({"locale":query_locale}),
                serde_json::Value::Null,
            ),
            Self::OperationOpenApi {
                application_id,
                operation_id,
                query_locale,
                ..
            } => crate::routes::applications_group::event_projection::request(
                operation,
                serde_json::json!({"application_id":application_id,"operation_id":operation_id}),
                serde_json::json!({"locale":query_locale}),
                serde_json::Value::Null,
            ),
        })
    }
}

impl crate::openapi_interface::contract::ApiOutput for ApplicationDocsOutput {
    fn project_document_output(
        &self,
        _operation: &crate::openapi_interface::contract::ApiOperationContext,
    ) -> Result<serde_json::Value, std::sync::Arc<str>> {
        match self {
            Self::Catalog(value) => crate::openapi_interface::contract::to_value(value),
            Self::CategoryOperations(value) => crate::openapi_interface::contract::to_value(value),
            Self::OpenApi(value) => crate::openapi_interface::contract::to_value(value),
        }
    }
}

#[cfg(test)]
#[path = "_tests/docs_authorization.rs"]
mod docs_authorization;
