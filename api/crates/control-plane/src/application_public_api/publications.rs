use std::sync::Arc;

use anyhow::Result;
use orchestration_runtime::compiler::FlowCompiler;
use serde_json::json;
use uuid::Uuid;

use super::mapping::{
    ensure_extension_registration_unchanged, validate_application_api_mapping,
    ApplicationApiMappingConfig, ApplicationApiMappingOutput,
};
use super::published_workflow_operation::{
    validate_published_workflow_contract, workflow_route_shapes_conflict,
};
use crate::{
    application::{authorize_application_operation, ApplicationOperation, ApplicationService},
    errors::ControlPlaneError,
    flow::FlowService,
    orchestration_runtime::inputs::{
        build_compiled_plan_input, flow_document_hash, flow_document_schema_version,
    },
    ports::{
        ApplicationApiMappingRepository, ApplicationCompileContextRepository,
        ApplicationCompiledPlanRepository, ApplicationJsDependencySelectionRepository,
        ApplicationPublicationRepository, ApplicationRepository, CacheStore,
        CreateApplicationPublicationVersionInput, DeactivateApplicationPublicationsInput,
        FlowRepository, SetApplicationApiEnabledInput,
    },
};

#[derive(Debug, Clone)]
pub struct PublishApplicationCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub mapping: ApplicationApiMappingConfig,
    pub api_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct LoadActiveApplicationPublicationCommand {
    pub application_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct SetApplicationApiEnabledCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub api_enabled: bool,
}

#[derive(Debug, Clone)]
pub struct UnpublishApplicationCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
}

pub use control_plane_contracts::application_public_api::{
    ApplicationPublicationJsDependencySnapshot, ApplicationPublicationVersionRecord,
};

pub struct ApplicationPublicationService<R> {
    repository: R,
    model_routing_cache_store: Option<Arc<dyn CacheStore>>,
}

impl<R> ApplicationPublicationService<R>
where
    R: ApplicationRepository,
{
    pub fn new(repository: R) -> Self {
        Self {
            repository,
            model_routing_cache_store: None,
        }
    }

    pub fn with_model_routing_cache_store(mut self, cache_store: Arc<dyn CacheStore>) -> Self {
        self.model_routing_cache_store = Some(cache_store);
        self
    }

    pub async fn publish_active_version(
        &self,
        command: PublishApplicationCommand,
    ) -> Result<ApplicationPublicationVersionRecord>
    where
        R: ApplicationPublicationRepository
            + ApplicationApiMappingRepository
            + ApplicationCompiledPlanRepository
            + ApplicationCompileContextRepository
            + ApplicationJsDependencySelectionRepository
            + FlowRepository
            + Clone,
    {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::PublishApplicationApi,
        )
        .await?;
        validate_application_api_mapping(&command.mapping)?;
        let output_selector = output_selector_snapshot(&command.mapping.output);
        let stored_draft = self
            .repository
            .get_application_api_mapping(application.id)
            .await?;
        // A default read projection is not a persisted extension registration.
        if let Some(current_draft) = stored_draft.as_ref() {
            ensure_extension_registration_unchanged(&current_draft.mapping, &command.mapping)?;
        }
        let extension_slug = command.mapping.extension_slug().map(ToOwned::to_owned);
        if let Some(slug) = extension_slug.as_deref() {
            if let Some(existing_publication) = self
                .repository
                .load_active_application_publication_by_extension_slug(slug)
                .await?
            {
                if existing_publication.application_id != application.id {
                    return Err(ControlPlaneError::Conflict("extension_slug").into());
                }
            }
            if let Some(existing_application_id) = self
                .repository
                .load_application_api_mapping_application_id_by_extension_slug(slug)
                .await?
            {
                if existing_application_id != application.id {
                    return Err(ControlPlaneError::Conflict("extension_slug").into());
                }
            }
        }
        let dependency_snapshot = self
            .repository
            .list_application_js_dependency_selections(application.workspace_id, application.id)
            .await?
            .into_iter()
            .map(ApplicationPublicationJsDependencySnapshot::from)
            .collect::<Vec<_>>();

        // Validate before freezing: rejected drafts must not append publication history.
        let preflight_document = self
            .repository
            .load_flow_draft_document(application.workspace_id, application.id)
            .await?
            .unwrap_or_else(|| {
                domain::default_flow_document_for_application(
                    application.application_type,
                    Uuid::nil(),
                )
            });
        crate::flow::validate_flow_draft_document(&preflight_document)?;
        let compile_context = self
            .repository
            .build_application_compile_context_with_cache(
                application.workspace_id,
                application.id,
                self.model_routing_cache_store.as_deref(),
            )
            .await?;
        orchestration_runtime::compiler::ensure_flow_analysis_valid(
            &orchestration_runtime::compiler::analyze_flow_document_for_application(
                &preflight_document,
                &compile_context,
                application.application_type,
            ),
        )?;
        let flow_service = FlowService::new(self.repository.clone());
        let publication_state = flow_service
            .freeze_current_draft_for_publication(&actor, &application)
            .await?;
        let publication_version = latest_flow_version(&publication_state)?;
        let document = publication_state.draft.document.clone();
        if let Some(extension) = command.mapping.extension.as_ref() {
            validate_published_workflow_contract(extension, &document)
                .map_err(|_| ControlPlaneError::InvalidInput("workflow_operation"))?;
            for existing in self
                .repository
                .list_enabled_extension_publications()
                .await?
            {
                let Some(existing_extension) = existing.mapping_snapshot.extension.as_ref() else {
                    continue;
                };
                if existing.application_id != application.id
                    && existing_extension.method == extension.method
                    && workflow_route_shapes_conflict(&existing_extension.slug, &extension.slug)
                {
                    return Err(ControlPlaneError::Conflict("workflow_route").into());
                }
            }
        }
        let compiled_plan = match application.application_type {
            domain::ApplicationType::AgentLogs => {
                return Err(ControlPlaneError::InvalidInput("application_type").into());
            }
            domain::ApplicationType::AgentFlow => FlowCompiler::compile(
                publication_state.flow.id,
                &publication_state.draft.id.to_string(),
                &document,
                &compile_context,
            )?,
            domain::ApplicationType::Workflow => FlowCompiler::compile_workflow(
                publication_state.flow.id,
                &publication_state.draft.id.to_string(),
                &document,
                &compile_context,
            )?,
        };
        crate::orchestration_runtime::compile_context::ensure_compiled_plan_runnable(
            &compiled_plan,
        )?;
        let compiled_plan = self
            .repository
            .upsert_application_compiled_plan(&build_compiled_plan_input(
                command.actor_user_id,
                &publication_state,
                &compiled_plan,
                &document,
            )?)
            .await?;

        self.repository
            .create_active_application_publication_version(
                &CreateApplicationPublicationVersionInput {
                    actor_user_id: command.actor_user_id,
                    application_id: application.id,
                    mapping_snapshot: command.mapping,
                    extension_slug,
                    api_enabled: command.api_enabled,
                    compiled_plan_id: compiled_plan.id,
                    flow_id: publication_state.flow.id,
                    flow_version_id: publication_version.id,
                    flow_schema_version: flow_document_schema_version(
                        &publication_state,
                        &document,
                    ),
                    document_hash: flow_document_hash(&document),
                    document_snapshot: document,
                    runtime_profile_snapshot: json!({}),
                    output_selector,
                    dependency_snapshot,
                },
            )
            .await
    }

    pub async fn get_publication_version(
        &self,
        publication_id: Uuid,
    ) -> Result<Option<ApplicationPublicationVersionRecord>>
    where
        R: ApplicationPublicationRepository,
    {
        self.repository
            .get_application_publication_version(publication_id)
            .await
    }

    pub async fn list_publication_versions(
        &self,
        application_id: Uuid,
    ) -> Result<Vec<ApplicationPublicationVersionRecord>>
    where
        R: ApplicationPublicationRepository,
    {
        self.repository
            .list_application_publication_versions(application_id)
            .await
    }

    /// Console publication detail. Docs and public protocols have distinct admission rules.
    pub async fn get_active_publication_for_actor(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
    ) -> Result<ApplicationPublicationVersionRecord>
    where
        R: ApplicationPublicationRepository + Clone,
    {
        ApplicationService::new(self.repository.clone())
            .load_application_for_operation_for_actor(
                actor,
                application_id,
                ApplicationOperation::GetApplicationApiPublication,
            )
            .await?;
        self.load_active_publication(LoadActiveApplicationPublicationCommand { application_id })
            .await
    }

    /// Read the active snapshot after the caller's own console or public admission check.
    pub async fn load_active_publication(
        &self,
        command: LoadActiveApplicationPublicationCommand,
    ) -> Result<ApplicationPublicationVersionRecord>
    where
        R: ApplicationPublicationRepository,
    {
        self.repository
            .load_active_application_publication(command.application_id)
            .await?
            .ok_or_else(|| ControlPlaneError::NotFound("application_not_published").into())
    }

    /// Return the authorized target type so the response can select its public URL without a second read.
    pub async fn set_api_enabled(
        &self,
        command: SetApplicationApiEnabledCommand,
    ) -> Result<domain::ApplicationType>
    where
        R: ApplicationPublicationRepository,
    {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::ApplicationsApiSetEnabled,
        )
        .await?;

        self.repository
            .set_application_api_enabled(&SetApplicationApiEnabledInput {
                actor_user_id: command.actor_user_id,
                application_id: application.id,
                api_enabled: command.api_enabled,
            })
            .await?;
        Ok(application.application_type)
    }

    /// Unpublishes the application: every publication version is deactivated so
    /// the derived publication status returns to draft. Public API calls,
    /// enabled extension registration, and schedule dispatch all read the
    /// active publication, so they stop together without touching trigger
    /// configuration.
    pub async fn unpublish(&self, command: UnpublishApplicationCommand) -> Result<()>
    where
        R: ApplicationPublicationRepository,
    {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::UnpublishApplicationApi,
        )
        .await?;
        self.repository
            .load_active_application_publication(application.id)
            .await?
            .ok_or(ControlPlaneError::NotFound("publication"))?;

        self.repository
            .deactivate_application_publication_versions(&DeactivateApplicationPublicationsInput {
                actor_user_id: command.actor_user_id,
                application_id: application.id,
            })
            .await
    }
}

fn latest_flow_version(
    editor_state: &domain::FlowEditorState,
) -> Result<domain::FlowVersionRecord> {
    editor_state
        .versions
        .iter()
        .max_by_key(|version| version.sequence)
        .cloned()
        .ok_or_else(|| ControlPlaneError::NotFound("flow_version").into())
}

fn output_selector_snapshot(output: &ApplicationApiMappingOutput) -> serde_json::Value {
    json!({
        "answer_selector": output.answer_selector,
        "usage_selector": output.usage_selector,
        "files_selector": output.files_selector,
        "error_selector": output.error_selector,
    })
}
