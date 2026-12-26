use std::sync::Arc;

use control_plane::{
    application::{
        ApplicationService, CreateApplicationCommand, CreateApplicationTagCommand,
        DeleteApplicationCommand, ReplaceApplicationEnvironmentVariablesCommand,
        UpdateApplicationCommand,
    },
    errors::ControlPlaneError,
    js_dependency::{
        ApplicationJsDependencyService, ReplaceApplicationJsDependencySelectionCommand,
    },
    ports::{ApplicationEnvironmentVariableInput, CreateWorkflowTriggerConfig},
};
use interface_runtime::{InterfaceContract, UserPrincipal};
use storage_durable_postgres::MainDurableStore;
use uuid::Uuid;

use super::{
    ApplicationCatalogResponse, ApplicationCollectorResponse, ApplicationDetailResponse,
    ApplicationEnvironmentVariableResponse, ApplicationJsDependencySelectionResponse,
    ApplicationKindOptionResponse, ApplicationSummaryResponse, ApplicationTagCatalogResponse,
    ApplicationTypeDto, ApplicationTypeOptionResponse, CreateApplicationBody,
    CreateApplicationTagBody, CreateWorkflowTriggerConfigBody, PatchApplicationBody,
    ReplaceApplicationEnvironmentVariablesBody, ReplaceApplicationJsDependencySelectionBody,
    WorkflowTriggerTypeDto, WorkflowTriggerTypeOptionResponse,
};
use crate::routes::application_api::{
    WorkflowExtensionHttpMethodBody, WorkflowExtensionResponseModeBody,
};
use crate::{
    app_state::resolve_request_text_with,
    error_response::ApiError,
    routes::console_interface::{
        self, ConsoleInterfaceFuture, ConsoleInterfacePort, ConsoleInterfaceTargetError,
        ConsoleLocaleHints,
    },
};

mod event_projection;
mod managed_projection;
mod openapi_contract;

pub(crate) use openapi_contract::DECLARATIONS;

pub enum ApplicationsInput {
    SetSharing {
        application_id: Uuid,
        body: super::ApplicationSharing,
    },
    List,
    Catalog {
        locale: ConsoleLocaleHints,
        scope: Option<super::ApplicationCatalogScope>,
    },
    Create(CreateApplicationBody),
    CreateTag(CreateApplicationTagBody),
    Get {
        application_id: Uuid,
    },
    Patch {
        application_id: Uuid,
        body: PatchApplicationBody,
    },
    StopDeletion {
        application_id: Uuid,
    },
    ResumeDeletion {
        application_id: Uuid,
    },
    Delete {
        application_id: Uuid,
    },
    ListEnvironmentVariables {
        application_id: Uuid,
    },
    ReplaceEnvironmentVariables {
        application_id: Uuid,
        body: ReplaceApplicationEnvironmentVariablesBody,
    },
    ListJsDependencies {
        application_id: Uuid,
    },
    ReplaceJsDependency {
        application_id: Uuid,
        body: ReplaceApplicationJsDependencySelectionBody,
    },
}

impl InterfaceContract for ApplicationsInput {
    fn event_projection_schema() -> Option<serde_json::Value> {
        Some(event_projection::input_schema())
    }
    fn project_for_event(&self) -> Option<serde_json::Value> {
        event_projection::input(self)
    }
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(managed_projection::input_schema())
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        managed_projection::project_input(self)
    }

    const CONTRACT_ID: &'static str = "console-applications-input";
    const CONTRACT_VERSION: &'static str = "1";
}

#[expect(
    clippy::large_enum_variant,
    reason = "the typed application output is projected immediately into the console response"
)]
pub enum ApplicationsOutput {
    Sharing(super::ApplicationSharing),
    Applications(Vec<ApplicationSummaryResponse>),
    Catalog(ApplicationCatalogResponse),
    Application(ApplicationDetailResponse),
    Tag(ApplicationTagCatalogResponse),
    EnvironmentVariables(Vec<ApplicationEnvironmentVariableResponse>),
    JsDependencies(Vec<ApplicationJsDependencySelectionResponse>),
    JsDependency(ApplicationJsDependencySelectionResponse),
    DeletionStatus(super::ApplicationDeletionStatusResponse),
    NoContent,
}

impl InterfaceContract for ApplicationsOutput {
    fn event_projection_schema() -> Option<serde_json::Value> {
        Some(event_projection::output_schema())
    }
    fn project_for_event(&self) -> Option<serde_json::Value> {
        event_projection::output(self)
    }
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(managed_projection::output_schema())
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        managed_projection::project_output(self)
    }

    const CONTRACT_ID: &'static str = "console-applications-output";
    const CONTRACT_VERSION: &'static str = "1";
}

fn project_application_detail(
    application: domain::ApplicationRecord,
) -> Result<ApplicationsOutput, ApiError> {
    super::to_application_detail(application).map(ApplicationsOutput::Application)
}

fn affects_event_subscriptions(input: &ApplicationsInput) -> bool {
    match input {
        ApplicationsInput::Create(_) | ApplicationsInput::Delete { .. } => true,
        // PatchApplicationBody edits metadata only; trigger type has no mutation field here.
        ApplicationsInput::List
        | ApplicationsInput::Catalog { .. }
        | ApplicationsInput::CreateTag(_)
        | ApplicationsInput::Get { .. }
        | ApplicationsInput::StopDeletion { .. }
        | ApplicationsInput::ResumeDeletion { .. }
        | ApplicationsInput::SetSharing { .. }
        | ApplicationsInput::Patch { .. }
        | ApplicationsInput::ListEnvironmentVariables { .. }
        | ApplicationsInput::ReplaceEnvironmentVariables { .. }
        | ApplicationsInput::ListJsDependencies { .. }
        | ApplicationsInput::ReplaceJsDependency { .. } => false,
    }
}

struct ApplicationsAdapter {
    collector: super::collectors::CollectorCatalogDependencies,
    store: MainDurableStore,
    bootstrap_workspace_id: Uuid,
}

pub fn applications_port(
    store: MainDurableStore,
    bootstrap_workspace_id: Uuid,
    collector: super::collectors::CollectorCatalogDependencies,
    changes: Arc<tokio::sync::Notify>,
) -> Arc<dyn ConsoleInterfacePort<ApplicationsInput, ApplicationsOutput>> {
    crate::workers::event_workflow::refresh::after_success(
        Arc::new(ApplicationsAdapter {
            collector,
            store,
            bootstrap_workspace_id,
        }),
        changes,
        affects_event_subscriptions,
    )
}

impl ApplicationsAdapter {
    async fn catalog(
        &self,
        principal: &UserPrincipal,
        hints: ConsoleLocaleHints,
        scope: Option<super::ApplicationCatalogScope>,
    ) -> Result<ApplicationCatalogResponse, ApiError> {
        let preferred_locale = self
            .store
            .find_user_by_id(principal.actor().user_id)
            .await?
            .ok_or(ControlPlaneError::NotAuthenticated)?
            .preferred_locale;
        let locale = hints.resolve(preferred_locale);
        let mut catalog = ApplicationCatalogResponse::default();
        if scope != Some(super::ApplicationCatalogScope::Collectors) {
            catalog.kinds = application_kind_catalog(&locale);
            catalog.tags = ApplicationService::new(self.store.for_actor(principal.actor().clone()))
                .list_application_tags(principal.actor().user_id)
                .await?
                .into_iter()
                .map(super::to_application_tag_catalog_entry)
                .collect();
            catalog.types =
                application_type_catalog(&self.store, self.bootstrap_workspace_id, &locale).await?;
            catalog.workflow_triggers =
                workflow_trigger_type_catalog(&self.store, self.bootstrap_workspace_id, &locale)
                    .await?;
        }
        if scope != Some(super::ApplicationCatalogScope::Basic) {
            catalog.collectors = super::collectors::catalog(
                &self.store,
                &self.collector,
                principal.actor(),
                &locale,
            )
            .await?;
        }
        Ok(catalog)
    }

    async fn execute_inner(
        &self,
        principal: &UserPrincipal,
        input: ApplicationsInput,
    ) -> Result<ApplicationsOutput, ApiError> {
        let actor = principal.actor();
        let service = ApplicationService::new(self.store.for_actor(actor.clone()));
        match input {
            ApplicationsInput::List => Ok(ApplicationsOutput::Applications(
                service
                    .list_applications_with_sharing(actor.user_id)
                    .await?
                    .into_iter()
                    .map(|(app, shared)| super::to_application_summary(shared, app))
                    .collect::<Result<Vec<_>, _>>()?,
            )),
            ApplicationsInput::Catalog { locale, scope } => Ok(ApplicationsOutput::Catalog(
                self.catalog(principal, locale, scope).await?,
            )),
            ApplicationsInput::Create(body) => {
                let application_type = body.application_type.into_domain();
                let workflow_trigger_type =
                    parse_workflow_trigger_type(application_type, body.workflow_trigger_type)?;
                let created = service
                    .create_application(CreateApplicationCommand {
                        actor_user_id: actor.user_id,
                        application_type,
                        workflow_trigger_type,
                        workflow_trigger_config: parse_create_workflow_trigger_config(
                            workflow_trigger_type,
                            body.workflow_trigger_config,
                        )?,
                        name: body.name,
                        description: body.description,
                        icon: body.icon,
                        icon_type: body.icon_type,
                        icon_background: body.icon_background,
                    })
                    .await?;
                project_application_detail(created)
            }
            ApplicationsInput::CreateTag(body) => {
                let created = service
                    .create_application_tag(CreateApplicationTagCommand {
                        actor_user_id: actor.user_id,
                        name: body.name,
                    })
                    .await?;
                Ok(ApplicationsOutput::Tag(
                    super::to_application_tag_catalog_entry(created),
                ))
            }
            ApplicationsInput::Get { application_id } => {
                let application = service
                    .get_application(actor.user_id, application_id)
                    .await?;
                project_application_detail(application)
            }
            ApplicationsInput::SetSharing {
                application_id,
                body,
            } => {
                service
                    .set_application_sharing(actor.user_id, application_id, body.shared)
                    .await?;
                Ok(ApplicationsOutput::Sharing(body))
            }
            ApplicationsInput::Patch {
                application_id,
                body,
            } => {
                let tag_ids = body
                    .tag_ids
                    .into_iter()
                    .map(|value| {
                        value
                            .parse::<Uuid>()
                            .map_err(|_| ControlPlaneError::InvalidInput("tag_ids"))
                    })
                    .collect::<Result<Vec<_>, _>>()?;
                let updated = service
                    .update_application(UpdateApplicationCommand {
                        actor_user_id: actor.user_id,
                        application_id,
                        name: body.name,
                        description: body.description,
                        tag_ids,
                        icon: body.icon,
                        icon_type: body.icon_type,
                        icon_background: body.icon_background,
                    })
                    .await?;
                project_application_detail(updated)
            }
            ApplicationsInput::StopDeletion { application_id }
            | ApplicationsInput::ResumeDeletion { application_id } => {
                let paused = matches!(input, ApplicationsInput::StopDeletion { .. });
                let (lifecycle_state, deletion_total_units, deletion_completed_units) = service
                    .set_application_deletion_paused(actor.user_id, application_id, paused)
                    .await?;
                Ok(ApplicationsOutput::DeletionStatus(
                    super::ApplicationDeletionStatusResponse {
                        lifecycle_state,
                        deletion_total_units,
                        deletion_completed_units,
                    },
                ))
            }
            ApplicationsInput::Delete { application_id } => {
                service
                    .delete_application(DeleteApplicationCommand {
                        actor_user_id: actor.user_id,
                        application_id,
                    })
                    .await?;
                Ok(ApplicationsOutput::NoContent)
            }
            ApplicationsInput::ListEnvironmentVariables { application_id } => {
                Ok(ApplicationsOutput::EnvironmentVariables(
                    service
                        .list_application_environment_variables(actor.user_id, application_id)
                        .await?
                        .into_iter()
                        .map(super::to_application_environment_variable)
                        .collect::<Result<Vec<_>, _>>()?,
                ))
            }
            ApplicationsInput::ReplaceEnvironmentVariables {
                application_id,
                body,
            } => {
                let variables = body
                    .variables
                    .into_iter()
                    .map(|variable| ApplicationEnvironmentVariableInput {
                        name: variable.name,
                        value_type: variable.value_type,
                        value: variable.value,
                        description: variable.description,
                    })
                    .collect();
                let replaced = service
                    .replace_application_environment_variables(
                        ReplaceApplicationEnvironmentVariablesCommand {
                            actor_user_id: actor.user_id,
                            application_id,
                            variables,
                        },
                    )
                    .await?;
                Ok(ApplicationsOutput::EnvironmentVariables(
                    replaced
                        .into_iter()
                        .map(super::to_application_environment_variable)
                        .collect::<Result<Vec<_>, _>>()?,
                ))
            }
            ApplicationsInput::ListJsDependencies { application_id } => {
                Ok(ApplicationsOutput::JsDependencies(
                    ApplicationJsDependencyService::new(self.store.for_actor(actor.clone()))
                        .list_application_js_dependency_selections(actor.user_id, application_id)
                        .await?
                        .into_iter()
                        .map(super::to_application_js_dependency_selection)
                        .collect(),
                ))
            }
            ApplicationsInput::ReplaceJsDependency {
                application_id,
                body,
            } => {
                let installation_id = body
                    .installation_id
                    .parse::<Uuid>()
                    .map_err(|_| ControlPlaneError::InvalidInput("installation_id"))?;
                let selection =
                    ApplicationJsDependencyService::new(self.store.for_actor(actor.clone()))
                        .replace_application_js_dependency_selection(
                            ReplaceApplicationJsDependencySelectionCommand {
                                actor_user_id: actor.user_id,
                                application_id,
                                installation_id,
                                alias: body.alias,
                                target: body.target,
                            },
                        )
                        .await?;
                Ok(ApplicationsOutput::JsDependency(
                    super::to_application_js_dependency_selection(selection),
                ))
            }
        }
    }
}

impl ConsoleInterfacePort<ApplicationsInput, ApplicationsOutput> for ApplicationsAdapter {
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: ApplicationsInput,
    ) -> ConsoleInterfaceFuture<'a, ApplicationsOutput> {
        Box::pin(async move {
            self.execute_inner(principal, input)
                .await
                .map_err(ConsoleInterfaceTargetError)
        })
    }
}

pub fn compile_registry(
    port: Arc<dyn ConsoleInterfacePort<ApplicationsInput, ApplicationsOutput>>,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry_with_event_observation(
        "api-server.console-applications",
        "graph:console-applications-v1",
        DECLARATIONS,
        port,
        event_projection::OPERATIONS,
    )
}

fn application_kind_catalog(locale: &domain::CatalogLocale) -> Vec<ApplicationKindOptionResponse> {
    domain::ApplicationKind::CATALOG
        .into_iter()
        .map(|value| ApplicationKindOptionResponse {
            value,
            label: value.catalog_label(locale.as_str()).to_owned(),
            application_type: value.application_type().into(),
            workflow_trigger_type: value.workflow_trigger_type().map(Into::into),
        })
        .collect()
}

async fn application_type_catalog(
    store: &MainDurableStore,
    bootstrap_workspace_id: Uuid,
    locale: &domain::CatalogLocale,
) -> Result<Vec<ApplicationTypeOptionResponse>, ApiError> {
    let mut nodes: Vec<_> = domain::APPLICATION_KIND_TREE.iter().collect();
    nodes.sort_by_key(|node| node.catalog_order);
    let mut options = Vec::new();
    for node in nodes {
        options.push(ApplicationTypeOptionResponse {
            value: node.application_type.into(),
            label: resolve_request_text_with(
                store,
                bootstrap_workspace_id,
                locale,
                node.catalog_message(),
            )
            .await?,
        });
    }
    Ok(options)
}

async fn workflow_trigger_type_catalog(
    store: &MainDurableStore,
    bootstrap_workspace_id: Uuid,
    locale: &domain::CatalogLocale,
) -> Result<Vec<WorkflowTriggerTypeOptionResponse>, ApiError> {
    let mut triggers: Vec<_> = domain::APPLICATION_KIND_TREE
        .iter()
        .flat_map(|root| root.children)
        .filter_map(|node| Some((node.workflow_trigger_type?, node)))
        .collect();
    triggers.sort_by_key(|(_, node)| node.catalog_order);
    let mut options = Vec::new();
    for (trigger, node) in triggers {
        options.push(WorkflowTriggerTypeOptionResponse {
            value: trigger.into(),
            label: resolve_request_text_with(
                store,
                bootstrap_workspace_id,
                locale,
                node.catalog_message(),
            )
            .await?,
        });
    }
    Ok(options)
}

fn parse_create_workflow_trigger_config(
    trigger_type: Option<domain::WorkflowTriggerType>,
    config: Option<CreateWorkflowTriggerConfigBody>,
) -> Result<Option<CreateWorkflowTriggerConfig>, ApiError> {
    match (trigger_type, config) {
        (None, None) => Ok(None),
        (None, Some(_)) => Err(ControlPlaneError::InvalidInput("workflow_trigger_config").into()),
        (Some(domain::WorkflowTriggerType::Schedule), Some(config)) => {
            let cron = config
                .cron
                .filter(|value| !value.trim().is_empty())
                .ok_or(ControlPlaneError::InvalidInput("cron"))?;
            let timezone = config.timezone.unwrap_or_default().trim().to_owned();
            Ok(Some(CreateWorkflowTriggerConfig::Schedule {
                cron,
                timezone,
                input_payload: config
                    .input_payload
                    .unwrap_or_else(|| serde_json::json!({})),
            }))
        }
        (Some(domain::WorkflowTriggerType::Extension), Some(config)) => {
            let subpath = config
                .subpath
                .filter(|value| !value.trim().is_empty())
                .ok_or(ControlPlaneError::InvalidInput("subpath"))?;
            let http_method = match config
                .http_method
                .unwrap_or(WorkflowExtensionHttpMethodBody::Post)
            {
                WorkflowExtensionHttpMethodBody::Get => "GET",
                WorkflowExtensionHttpMethodBody::Post => "POST",
                WorkflowExtensionHttpMethodBody::Put => "PUT",
                WorkflowExtensionHttpMethodBody::Patch => "PATCH",
                WorkflowExtensionHttpMethodBody::Delete => "DELETE",
                WorkflowExtensionHttpMethodBody::Head => "HEAD",
                WorkflowExtensionHttpMethodBody::Options => "OPTIONS",
            }
            .to_string();
            let response_mode = match config
                .response_mode
                .unwrap_or(WorkflowExtensionResponseModeBody::Sync)
            {
                WorkflowExtensionResponseModeBody::Sync => "sync",
                WorkflowExtensionResponseModeBody::Async => "async",
            }
            .to_string();
            Ok(Some(CreateWorkflowTriggerConfig::Extension {
                subpath,
                http_method,
                response_mode,
            }))
        }
        (Some(domain::WorkflowTriggerType::Event), Some(_)) => {
            Err(ControlPlaneError::InvalidInput("workflow_trigger_config").into())
        }
        (Some(_), None) => Ok(None),
    }
}

fn parse_workflow_trigger_type(
    application_type: domain::ApplicationType,
    value: Option<WorkflowTriggerTypeDto>,
) -> Result<Option<domain::WorkflowTriggerType>, ApiError> {
    match application_type {
        domain::ApplicationType::AgentFlow | domain::ApplicationType::AgentLogs
            if value.is_none() =>
        {
            Ok(None)
        }
        domain::ApplicationType::AgentFlow | domain::ApplicationType::AgentLogs => {
            Err(ControlPlaneError::InvalidInput("workflow_trigger_type").into())
        }
        domain::ApplicationType::Workflow => Ok(Some(
            value
                .unwrap_or(WorkflowTriggerTypeDto::Extension)
                .into_domain(),
        )),
    }
}

#[cfg(test)]
#[path = "interface/_tests/managed_projection.rs"]
mod tests;

#[cfg(test)]
#[path = "_tests/collectors.rs"]
mod collector_tests;

#[cfg(test)]
#[path = "interface/_tests/event_projection.rs"]
mod event_projection_tests;
