use std::sync::Arc;

use extension_contracts::provider_contract::CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    api_keys::{ApplicationApiKeyActor, ApplicationApiKeyService},
    callback_resume::ApplicationPublishedCallbackAttemptRepository,
    conversations::{
        ApplicationPublicConversationRepository, BindApplicationPublicConversationInput,
        ListApplicationPublicConversationMessagesInput,
    },
    native::{
        CreateNativeRunCommand, NativeInputMapper, NativeRunError, NativeRunRequest,
        NativeRunResult, NativeRunValidationError,
    },
    protocol_translation::TranslationProtocol,
    publications::ApplicationPublicationVersionRecord,
    published_plan::load_published_plan,
    published_publication::load_active_publication,
};
mod client_session_log;
mod conversation_history;
mod native_results;
mod repository_contracts;
mod run_input;

#[cfg(test)]
#[path = "run_service/_tests/input_ownership.rs"]
mod input_ownership;

use crate::{
    audit::audit_log,
    flow_run_title::build_flow_run_title,
    ports::{
        ApiKeyRepository, ApplicationCompiledPlanRepository, ApplicationPublicationRepository,
        ApplicationRepository, AuthRepository, CacheStore, CreateFlowRunInput, PublishedPlanCache,
        PublishedPublicationCache,
    },
    state_transition::ensure_flow_run_transition,
};
use control_plane_contracts::application_public_runtime::EMBEDDED_ASSISTANT_USER_MESSAGE_PAYLOAD_KEY;
pub use control_plane_contracts::application_public_runtime::{
    embedded_assistant_user_message, AssistantPageReference, AssistantUserMessage,
    ASSISTANT_PAGE_REFERENCE_MAX_BYTES, ASSISTANT_PAGE_REFERENCE_MAX_COUNT,
    ASSISTANT_PAGE_REFERENCE_MAX_TOTAL_BYTES,
};
use conversation_history::application_public_conversation_messages_to_native_history;
pub use conversation_history::assistant_conversation_native_history_to_values;
pub use native_results::{
    native_result_from_flow_run, native_result_from_run_detail, native_result_from_run_stream_state,
};
pub use repository_contracts::{
    ApplicationPublishedFlowRunRepository, ApplicationPublishedRunControlRepository,
    AssistantConversationMessage, AssistantConversationNativeMessage, AssistantConversationPage,
    AssistantConversationRecord, AssistantConversationSummary, CancelPublishedFlowRunInput,
    CreateAssistantConversationInput, CreatePublishedFlowRunResult,
    ListAssistantConversationsInput, ListWaitingCallbackPublishedRunsInput, PublishedRunNodeUsage,
    PublishedRunPendingCallback, PublishedRunStreamState,
};
pub(crate) use run_input::{
    compiled_plan_start_node_id as public_compiled_plan_start_node_id,
    freeze_workflow_run_input_environment as public_freeze_workflow_run_input_environment,
    WorkflowRunTriggerContext,
};
use run_input::{freeze_run_input_environment, generate_external_conversation_id};

const PUBLIC_RUN_IDEMPOTENCY_FINGERPRINT: &str = "public_run_idempotency_fingerprint";
const PUBLIC_PROVIDER_TRANSPORT_SUMMARY: &str = "public_provider_transport";
const PUBLISHED_RUN_CANCELLED_ERROR_CODE: &str = "cancelled";
const PUBLISHED_RUN_CANCELLED_ERROR_MESSAGE: &str = "published run cancelled";
/// Starts a published Agent Flow on behalf of the authenticated console user.
/// This deliberately has no API-key field: embedded assistant runs are session-principal runs.
pub struct CreateAssistantRunCommand {
    pub actor_user_id: Uuid,
    pub workspace_id: Uuid,
    pub application_id: Uuid,
    pub assistant_conversation_id: Option<Uuid>,
    pub page_references: Vec<AssistantPageReference>,
    pub request: NativeRunRequest,
}

#[derive(Clone, Copy)]
enum ConsoleRunPrompt {
    Assistant,
    Communication,
}

/// Only the insert winner owns initial execution, even while the run is still queued.
pub enum NativeRunAdmission {
    Created(NativeRunResult),
    Replayed(NativeRunResult),
}

pub struct ApplicationPublishedRunService<R> {
    repository: R,
    last_used_cache: Option<Arc<dyn CacheStore>>,
    published_plan_cache: Option<Arc<dyn PublishedPlanCache>>,
    published_publication_cache: Option<Arc<dyn PublishedPublicationCache>>,
}

impl<R> ApplicationPublishedRunService<R>
where
    R: ApplicationRepository
        + ApiKeyRepository
        + AuthRepository
        + ApplicationPublicationRepository
        + ApplicationCompiledPlanRepository
        + ApplicationPublishedFlowRunRepository
        + ApplicationPublishedRunControlRepository
        + ApplicationPublishedCallbackAttemptRepository
        + ApplicationPublicConversationRepository
        + Clone
        + 'static,
{
    pub fn new(repository: R) -> Self {
        Self {
            repository,
            last_used_cache: None,
            published_plan_cache: None,
            published_publication_cache: None,
        }
    }

    pub fn with_last_used_cache(mut self, cache: Arc<dyn CacheStore>) -> Self {
        self.last_used_cache = Some(cache);
        self
    }

    pub fn with_published_plan_cache(mut self, cache: Arc<dyn PublishedPlanCache>) -> Self {
        self.published_plan_cache = Some(cache);
        self
    }

    pub fn with_published_publication_cache(
        mut self,
        cache: Arc<dyn PublishedPublicationCache>,
    ) -> Self {
        self.published_publication_cache = Some(cache);
        self
    }

    pub async fn start_native_run(
        &self,
        command: CreateNativeRunCommand,
    ) -> std::result::Result<NativeRunResult, NativeRunError> {
        let mut api_key_service = ApplicationApiKeyService::new(self.repository.clone());
        if let Some(cache) = &self.last_used_cache {
            api_key_service = api_key_service.with_last_used_cache(cache.clone());
        }
        let actor = api_key_service
            .authenticate_bearer_token(&command.bearer_token)
            .await
            .map_err(NativeRunError::Service)?;
        self.start_native_run_for_actor(actor, command.request, command.protocol)
            .await
    }

    pub async fn start_native_run_for_actor(
        &self,
        actor: ApplicationApiKeyActor,
        request: NativeRunRequest,
        protocol: TranslationProtocol,
    ) -> std::result::Result<NativeRunResult, NativeRunError> {
        match self
            .admit_native_run_for_actor(actor, request, protocol)
            .await?
        {
            NativeRunAdmission::Created(run) | NativeRunAdmission::Replayed(run) => Ok(run),
        }
    }

    pub async fn create_assistant_run(
        &self,
        command: CreateAssistantRunCommand,
    ) -> std::result::Result<domain::FlowRunRecord, NativeRunError> {
        self.create_console_run(command, ConsoleRunPrompt::Assistant)
            .await
    }

    /// Host-owned receive input has exactly one stable session system message and no replay.
    /// Public Native/embedded assistant requests retain their existing normalization rules.
    pub async fn create_communication_run(
        &self,
        command: CreateAssistantRunCommand,
    ) -> std::result::Result<domain::FlowRunRecord, NativeRunError> {
        self.create_console_run(command, ConsoleRunPrompt::Communication)
            .await
    }

    async fn create_console_run(
        &self,
        mut command: CreateAssistantRunCommand,
        prompt: ConsoleRunPrompt,
    ) -> std::result::Result<domain::FlowRunRecord, NativeRunError> {
        let application = self
            .repository
            .get_application(command.workspace_id, command.application_id)
            .await
            .map_err(NativeRunError::Service)?
            .filter(|application| {
                application.application_type == domain::ApplicationType::AgentFlow
            })
            .ok_or(NativeRunValidationError::ApplicationNotPublished)?;
        let publication = load_active_publication(
            &self.repository,
            self.published_publication_cache.as_ref(),
            command.application_id,
        )
        .await
        .map_err(NativeRunError::Service)?
        .ok_or(NativeRunValidationError::ApplicationNotPublished)?
        .snapshot;
        let compiled_plan = load_published_plan(
            &self.repository,
            self.published_plan_cache.as_ref(),
            publication.compiled_plan_id,
        )
        .await
        .map_err(NativeRunError::Service)?
        .ok_or(NativeRunValidationError::ApplicationNotPublished)?;
        let user_message =
            AssistantUserMessage::new(command.request.query.clone(), command.page_references);
        command.request.query = user_message
            .model_content()
            .map_err(|_| NativeRunValidationError::InvalidMapping)?;
        let requested_model_id = command.request.model.clone();
        let mapped = match prompt {
            ConsoleRunPrompt::Assistant => {
                NativeInputMapper::map(&command.request, &publication.mapping_snapshot)
            }
            ConsoleRunPrompt::Communication => NativeInputMapper::map_communication(
                &command.request,
                &publication.mapping_snapshot,
            ),
        }
        .map_err(|_| NativeRunValidationError::InvalidMapping)?;
        let environment_variables = self
            .repository
            .list_application_environment_variables(command.workspace_id, command.application_id)
            .await
            .map_err(NativeRunError::Service)?;
        let started_at = OffsetDateTime::now_utc();
        let mut input_payload = freeze_run_input_environment(
            mapped.node_input_payload,
            &environment_variables,
            requested_model_id.as_deref(),
            command.request.execution.model_parameters(),
            None,
        );
        input_payload
            .as_object_mut()
            .ok_or(NativeRunValidationError::InvalidMapping)?
            .insert(
                EMBEDDED_ASSISTANT_USER_MESSAGE_PAYLOAD_KEY.to_string(),
                serde_json::to_value(&user_message)
                    .map_err(|_| NativeRunValidationError::InvalidMapping)?,
            );
        let created = self
            .repository
            .create_published_flow_run(&CreateFlowRunInput {
                application_run_log_context: None,
                actor_user_id: command.actor_user_id,
                application_id: command.application_id,
                flow_id: publication.flow_id,
                flow_draft_id: compiled_plan.draft_id,
                compiled_plan_id: publication.compiled_plan_id,
                debug_session_id: String::new(),
                flow_schema_version: publication.flow_schema_version.clone(),
                document_hash: publication.document_hash.clone(),
                run_mode: domain::FlowRunMode::AssistantExecution,
                target_node_id: None,
                title: build_flow_run_title(
                    command.request.title.as_deref(),
                    user_message.content(),
                ),
                status: domain::FlowRunStatus::Queued,
                input_payload,
                started_at,
                api_key_id: None,
                publication_version_id: Some(publication.id),
                assistant_conversation_id: command.assistant_conversation_id,
                external_user: None,
                external_conversation_id: None,
                external_trace_id: None,
                compatibility_mode: Some(
                    match prompt {
                        ConsoleRunPrompt::Assistant => "embedded_assistant",
                        ConsoleRunPrompt::Communication => "communication",
                    }
                    .to_string(),
                ),
                idempotency_key: None,
            })
            .await
            .map_err(NativeRunError::Service)?;
        let flow_run = created.flow_run;
        let _ = ApplicationRepository::append_audit_log(
            &self.repository,
            &audit_log(
                Some(application.workspace_id),
                Some(command.actor_user_id),
                "embedded_assistant_run",
                Some(flow_run.id),
                "embedded_assistant.run_started",
                json!({
                    "application_id": command.application_id,
                    "publication_version_id": publication.id,
                    "actor_user_id": command.actor_user_id,
                }),
            ),
        )
        .await;
        Ok(flow_run)
    }

    pub async fn admit_native_run_for_actor(
        &self,
        actor: ApplicationApiKeyActor,
        client_request: NativeRunRequest,
        protocol: TranslationProtocol,
    ) -> std::result::Result<NativeRunAdmission, NativeRunError> {
        self.ensure_application_exists(&actor).await?;

        let publication = self.load_enabled_publication(&actor).await?;
        // Public capability admission and listing share the active publication.
        // This public alias is not the LLM node's provider-model selection.
        let model_admission = super::model_catalog::admit_published_model_parameters(
            &publication.document_snapshot,
            client_request.model.as_deref(),
            client_request.execution.model_parameters(),
        )?;
        let requested_model_id = client_request.model.clone();
        let recovery = client_request.metadata.inference_recovery().cloned();
        if let Some(grant) = &recovery {
            if publication.id != grant.publication_version_id
                || (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
                    >= grant.absolute_deadline_unix_ms
            {
                return Err(NativeRunValidationError::InvalidState.into());
            }
        }
        let idempotency_key = recovery
            .as_ref()
            .map(|grant| format!("native-inference-recovery:{}", grant.callback_task_id))
            .or_else(|| {
                client_request
                    .execution
                    .idempotency_key()
                    .map(ToOwned::to_owned)
            });
        // This namespace is host-only, so a public idempotency key cannot forge a successor.
        if recovery.is_none()
            && idempotency_key
                .as_deref()
                .is_some_and(|key| key.starts_with("native-inference-recovery:"))
        {
            return Err(NativeRunValidationError::IdempotencyConflict.into());
        }
        let mut application_run_log_context = client_request
            .metadata
            .application_run_log_context()
            .cloned();
        if let (Some(context), Some(envelope)) = (
            &mut application_run_log_context,
            &client_request.client_protocol_envelope,
        ) {
            super::compat::openai::log_context::reconcile_client_log_headers(
                context,
                &envelope.headers,
            );
        }

        if application_run_log_context.is_none() && recovery.is_none() {
            application_run_log_context = client_session_log::capture(&client_request, protocol);
        }

        let mut client_request = client_request;
        client_request.client_protocol_envelope = client_request
            .client_protocol_envelope
            .and_then(super::client_protocol_envelope::provider_envelope);
        let idempotency_fingerprint = idempotency_key
            .as_ref()
            .map(|_| public_run_idempotency_fingerprint(&client_request, protocol))
            .transpose()?;
        let responses_configuration_digest = client_request
            .metadata
            .responses_configuration_digest()
            .map(str::to_owned);
        let responses_input_history = client_request.metadata.responses_input_history().cloned();
        let provider_transport_summary = client_request.metadata.provider_transport_summary_value();
        let supersedes_callback_predecessors = matches!(
            client_request.execution.execution_operation(),
            domain::AiNativeOperation::Generate(domain::AiNativeGenerateProfile::LocalSummary)
        );
        let request = self
            .bind_conversation(actor.application_id, actor.api_key_id, client_request)
            .await?;

        let compiled_plan = load_published_plan(
            &self.repository,
            self.published_plan_cache.as_ref(),
            publication.compiled_plan_id,
        )
        .await
        .map_err(NativeRunError::Service)?
        .ok_or(NativeRunValidationError::ApplicationNotPublished)?;
        if let Some(grant) = &recovery {
            let plan: orchestration_runtime::compiled_plan::CompiledPlan =
                serde_json::from_value(compiled_plan.plan.clone())
                    .map_err(|_| NativeRunValidationError::InvalidState)?;
            orchestration_runtime::execution_engine::validate_native_inference_recovery_scope(
                &plan,
                &grant.node_id,
            )
            .map_err(|_| NativeRunValidationError::InvalidState)?;
        }
        let mapped = NativeInputMapper::map(&request, &publication.mapping_snapshot)
            .map_err(|_| NativeRunValidationError::InvalidMapping)?;
        let metadata = mapped.metadata;

        if let Some(idempotency_key) = idempotency_key.as_deref() {
            if let Some(flow_run) = self
                .repository
                .find_published_flow_run_by_idempotency_key(
                    actor.application_id,
                    Some(actor.api_key_id),
                    idempotency_key,
                )
                .await
                .map_err(NativeRunError::Service)?
            {
                if recovery.is_some() {
                    // The create winner alone may stage/open/execute a recovery stream.
                    return Err(NativeRunValidationError::IdempotencyConflict.into());
                }
                ensure_idempotency_fingerprint_matches(
                    &flow_run,
                    idempotency_fingerprint.as_deref(),
                )?;
                return Ok(NativeRunAdmission::Replayed(native_result_from_flow_run(
                    &flow_run, metadata,
                )));
            }
        }

        let started_at = OffsetDateTime::now_utc();
        let input_payload = if let Some(grant) = &recovery {
            let mut frozen_input = grant.frozen_input_payload.clone();
            let frozen_object = frozen_input
                .as_object_mut()
                .ok_or(NativeRunValidationError::InvalidMapping)?;
            // The successor stages the current ingress context, while business inputs stay frozen.
            match mapped
                .node_input_payload
                .get(CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY)
            {
                Some(locator) => {
                    frozen_object
                        .insert(CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY.into(), locator.clone());
                }
                None => {
                    frozen_object.remove(CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY);
                }
            }
            frozen_input
        } else {
            let environment_variables = self
                .repository
                .list_application_environment_variables(actor.workspace_id, actor.application_id)
                .await
                .map_err(NativeRunError::Service)?;
            freeze_run_input_environment(
                mapped.node_input_payload,
                &environment_variables,
                requested_model_id.as_deref(),
                model_admission.parameters.as_ref(),
                model_admission.defaulted_effort.as_deref(),
            )
        };
        let input_payload = with_public_run_idempotency_fingerprint(
            input_payload,
            idempotency_fingerprint.as_deref(),
        );
        let mut input_payload =
            with_public_provider_transport_summary(input_payload, provider_transport_summary);
        // Minted by the mapper's sealed metadata, never inherited from mapped public input.
        if let Some(sys) = input_payload.get_mut("sys").and_then(Value::as_object_mut) {
            sys.remove("responses_input_history");
            sys.remove("responses_configuration_digest");
        }
        if (responses_configuration_digest.is_some() || responses_input_history.is_some())
            && !input_payload["sys"].is_object()
        {
            input_payload["sys"] = json!({});
        }
        if let Some(digest) = responses_configuration_digest {
            input_payload["sys"]["responses_configuration_digest"] = json!(digest);
        }
        if let Some(history) = responses_input_history {
            input_payload["sys"]["responses_input_history"] = history;
        }
        if let Some(grant) = &recovery {
            if !input_payload["sys"].is_object() {
                input_payload["sys"] = json!({});
            }
            input_payload["sys"]["native_inference_recovery"] = grant.durable_value();
        } else if let Some(sys) = input_payload.get_mut("sys").and_then(Value::as_object_mut) {
            sys.remove("native_inference_recovery");
        }
        let create_input = CreateFlowRunInput {
            application_run_log_context,
            actor_user_id: actor.creator_user_id,
            application_id: actor.application_id,
            flow_id: publication.flow_id,
            flow_draft_id: compiled_plan.draft_id,
            compiled_plan_id: publication.compiled_plan_id,
            debug_session_id: String::new(),
            flow_schema_version: publication.flow_schema_version.clone(),
            document_hash: publication.document_hash.clone(),
            run_mode: domain::FlowRunMode::PublishedApiRun,
            target_node_id: None,
            title: build_flow_run_title(request.title.as_deref(), &request.query),
            status: domain::FlowRunStatus::Queued,
            input_payload,
            started_at,
            api_key_id: Some(actor.api_key_id),
            publication_version_id: Some(publication.id),
            assistant_conversation_id: None,
            external_user: metadata
                .get("external_user")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            external_conversation_id: metadata
                .get("external_conversation_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            external_trace_id: metadata
                .get("external_trace_id")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
            compatibility_mode: Some(protocol.compatibility_mode().to_string()),
            idempotency_key,
        };
        let created = if supersedes_callback_predecessors {
            self.repository
                .create_published_flow_run_superseding_callback_predecessors(&create_input)
                .await
        } else {
            self.repository
                .create_published_flow_run(&create_input)
                .await
        }
        .map_err(NativeRunError::Service)?;
        let flow_run = created.flow_run;
        if !created.created {
            if recovery.is_some() {
                return Err(NativeRunValidationError::IdempotencyConflict.into());
            }
            ensure_idempotency_fingerprint_matches(&flow_run, idempotency_fingerprint.as_deref())?;
            return Ok(NativeRunAdmission::Replayed(native_result_from_flow_run(
                &flow_run, metadata,
            )));
        }

        self.append_started_audit(&actor, &publication, &flow_run, &metadata)
            .await;

        Ok(NativeRunAdmission::Created(native_result_from_flow_run(
            &flow_run, metadata,
        )))
    }

    pub async fn cancel_published_run(
        &self,
        actor: &ApplicationApiKeyActor,
        flow_run: &domain::FlowRunRecord,
    ) -> std::result::Result<domain::FlowRunRecord, NativeRunError> {
        ensure_flow_run_transition(
            flow_run.status,
            domain::FlowRunStatus::Cancelled,
            "cancel_published_api_run",
        )
        .map_err(|_| NativeRunValidationError::InvalidState)?;
        let terminal_event =
            crate::orchestration_runtime::debug_stream_events::flow_cancelled(flow_run.id);
        let cancelled = self
            .repository
            .cancel_published_flow_run(&CancelPublishedFlowRunInput {
                flow_run_id: flow_run.id,
                from_status: flow_run.status,
                // Cancellation changes the terminal status, not the canonical content already
                // produced by the run. The public projection keeps this partial output and still
                // terminates honestly as cancelled.
                output_payload: flow_run.output_payload.clone(),
                error_payload: Some(json!({
                    "code": PUBLISHED_RUN_CANCELLED_ERROR_CODE,
                    "message": PUBLISHED_RUN_CANCELLED_ERROR_MESSAGE,
                })),
                flow_run_event_payload: json!({
                    "code": PUBLISHED_RUN_CANCELLED_ERROR_CODE,
                    "message": PUBLISHED_RUN_CANCELLED_ERROR_MESSAGE,
                }),
                terminal_event_payload: terminal_event.payload,
                finished_at: OffsetDateTime::now_utc(),
            })
            .await
            .map_err(NativeRunError::Service)?;
        let (cancelled, cancellation_won) = match cancelled {
            crate::ports::CommitFlowRunTerminalReceipt::Winner(cancelled) => (cancelled, true),
            crate::ports::CommitFlowRunTerminalReceipt::WinnerWithPostCommitProjectionWarning(
                cancelled,
            ) => {
                tracing::warn!(
                    flow_run_id = %cancelled.id,
                    application_id = %cancelled.application_id,
                    "published cancellation committed with a post-commit projection warning"
                );
                (cancelled, true)
            }
            crate::ports::CommitFlowRunTerminalReceipt::Loser => (
                self.repository
                    .get_published_flow_run(flow_run.id)
                    .await
                    .map_err(NativeRunError::Service)?
                    .ok_or(NativeRunValidationError::InvalidState)?,
                false,
            ),
        };

        if cancellation_won {
            self.append_cancelled_audit(actor, &cancelled).await;
        }

        Ok(cancelled)
    }

    async fn ensure_application_exists(
        &self,
        actor: &ApplicationApiKeyActor,
    ) -> std::result::Result<(), NativeRunError> {
        self.repository
            .get_application(actor.workspace_id, actor.application_id)
            .await
            .map_err(NativeRunError::Service)?
            .filter(|application| {
                application.application_type == domain::ApplicationType::AgentFlow
            })
            .ok_or(NativeRunValidationError::ApplicationNotPublished)?;
        Ok(())
    }

    async fn load_enabled_publication(
        &self,
        actor: &ApplicationApiKeyActor,
    ) -> std::result::Result<Arc<ApplicationPublicationVersionRecord>, NativeRunError> {
        let publication = load_active_publication(
            &self.repository,
            self.published_publication_cache.as_ref(),
            actor.application_id,
        )
        .await
        .map_err(NativeRunError::Service)?;
        let Some(publication) = publication.filter(|publication| publication.api_enabled) else {
            self.append_denied_audit(actor, "application_not_published")
                .await;
            return Err(NativeRunValidationError::ApplicationNotPublished.into());
        };
        Ok(publication.snapshot)
    }

    async fn append_denied_audit(&self, actor: &ApplicationApiKeyActor, reason: &str) {
        let _ = ApplicationRepository::append_audit_log(
            &self.repository,
            &audit_log(
                Some(actor.workspace_id),
                Some(actor.creator_user_id),
                "application_public_api_run",
                None,
                "application_public_api.run_denied",
                json!({
                    "api_key_id": actor.api_key_id,
                    "application_id": actor.application_id,
                    "creator_user_id": actor.creator_user_id,
                    "reason": reason,
                }),
            ),
        )
        .await;
    }

    async fn append_started_audit(
        &self,
        actor: &ApplicationApiKeyActor,
        publication: &ApplicationPublicationVersionRecord,
        flow_run: &domain::FlowRunRecord,
        metadata: &Value,
    ) {
        let admission =
            crate::orchestration_runtime::scheduler_admission::derive_scheduler_admission_metadata(
                flow_run,
            );
        let payload = json!({
            "api_key_id": actor.api_key_id,
            "application_id": actor.application_id,
            "publication_version_id": publication.id,
            "creator_user_id": actor.creator_user_id,
            "external_user": flow_run.external_user,
            "external_conversation_id": flow_run.external_conversation_id,
            "external_trace_id": flow_run.external_trace_id,
            "response_mode": metadata
                .get("request")
                .and_then(|request| request.get("response_mode"))
                .cloned()
                .unwrap_or(Value::Null),
            "admission": admission,
        });

        let _ = self
            .repository
            .append_published_run_event(&crate::ports::AppendRunEventInput {
                flow_run_id: flow_run.id,
                node_run_id: None,
                event_type: "public_run_started".to_string(),
                payload: payload.clone(),
            })
            .await;
        let _ = ApplicationRepository::append_audit_log(
            &self.repository,
            &audit_log(
                Some(actor.workspace_id),
                Some(actor.creator_user_id),
                "application_public_api_run",
                Some(flow_run.id),
                "application_public_api.run_started",
                payload,
            ),
        )
        .await;
    }

    async fn append_cancelled_audit(
        &self,
        actor: &ApplicationApiKeyActor,
        flow_run: &domain::FlowRunRecord,
    ) {
        let payload = json!({
            "api_key_id": actor.api_key_id,
            "application_id": actor.application_id,
            "publication_version_id": flow_run.publication_version_id,
            "creator_user_id": actor.creator_user_id,
            "external_user": flow_run.external_user,
            "external_conversation_id": flow_run.external_conversation_id,
            "external_trace_id": flow_run.external_trace_id,
            "reason": "manual_stop",
        });
        let _ = self
            .repository
            .append_published_run_event(&crate::ports::AppendRunEventInput {
                flow_run_id: flow_run.id,
                node_run_id: None,
                event_type: "public_run_cancelled".to_string(),
                payload: payload.clone(),
            })
            .await;
        let _ = ApplicationRepository::append_audit_log(
            &self.repository,
            &audit_log(
                Some(actor.workspace_id),
                Some(actor.creator_user_id),
                "application_public_api_run",
                Some(flow_run.id),
                "application_public_api.run_cancelled",
                payload,
            ),
        )
        .await;
    }

    async fn bind_conversation(
        &self,
        application_id: Uuid,
        api_key_id: Uuid,
        mut request: NativeRunRequest,
    ) -> std::result::Result<NativeRunRequest, NativeRunError> {
        let Some(external_user) = request
            .expand_id
            .clone()
            .or_else(|| request.conversation.string("user"))
        else {
            return Ok(request);
        };
        request
            .conversation
            .insert_string("user", external_user.clone());
        let external_conversation_id = request
            .conversation
            .string("id")
            .unwrap_or_else(generate_external_conversation_id);
        request
            .conversation
            .insert_string("id", external_conversation_id.clone());
        self.repository
            .bind_application_public_conversation(&BindApplicationPublicConversationInput {
                application_id,
                api_key_id,
                external_user: external_user.clone(),
                external_conversation_id: external_conversation_id.clone(),
            })
            .await
            .map_err(NativeRunError::Service)?;
        if request.history.is_empty() {
            let messages = self
                .repository
                .list_application_public_conversation_messages(
                    &ListApplicationPublicConversationMessagesInput {
                        application_id,
                        api_key_id,
                        external_user,
                        external_conversation_id,
                        limit: i64::MAX,
                    },
                )
                .await
                .map_err(NativeRunError::Service)?;
            request.history = application_public_conversation_messages_to_native_history(messages);
        }
        Ok(request)
    }
}

fn public_run_idempotency_fingerprint(
    request: &NativeRunRequest,
    protocol: TranslationProtocol,
) -> std::result::Result<String, NativeRunValidationError> {
    let mut value =
        serde_json::to_value(request).map_err(|_| NativeRunValidationError::InvalidMapping)?;
    if let Some(object) = value.as_object_mut() {
        object.insert(
            "compatibility_mode".to_string(),
            Value::String(protocol.compatibility_mode().to_string()),
        );
        object.insert(
            "execution".to_string(),
            request.execution.fingerprint_value(),
        );
        if let Some(summary) = request.metadata.provider_transport_summary_value() {
            object.insert("provider_transport".to_string(), summary);
        }
    }
    let mut canonical = Vec::new();
    write_canonical_json(&value, &mut canonical)
        .map_err(|_| NativeRunValidationError::InvalidMapping)?;
    let hash = Sha256::digest(canonical);
    Ok(format!("sha256:{}", hex_lower(&hash)))
}

fn with_public_provider_transport_summary(
    mut input_payload: Value,
    summary: Option<Value>,
) -> Value {
    let Some(summary) = summary else {
        return input_payload;
    };
    let payload = input_payload
        .as_object_mut()
        .expect("frozen run input payload");
    let sys = payload.entry("sys").or_insert_with(|| json!({}));
    if !sys.is_object() {
        *sys = json!({});
    }
    sys.as_object_mut()
        .expect("sys payload")
        .insert(PUBLIC_PROVIDER_TRANSPORT_SUMMARY.to_string(), summary);
    input_payload
}

fn write_canonical_json(value: &Value, out: &mut Vec<u8>) -> serde_json::Result<()> {
    match value {
        Value::Object(object) => {
            out.push(b'{');
            let mut keys = object.keys().collect::<Vec<_>>();
            keys.sort_unstable();
            for (index, key) in keys.into_iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                serde_json::to_writer(&mut *out, key)?;
                out.push(b':');
                write_canonical_json(&object[key], out)?;
            }
            out.push(b'}');
            Ok(())
        }
        Value::Array(values) => {
            out.push(b'[');
            for (index, item) in values.iter().enumerate() {
                if index > 0 {
                    out.push(b',');
                }
                write_canonical_json(item, out)?;
            }
            out.push(b']');
            Ok(())
        }
        _ => serde_json::to_writer(out, value),
    }
}

fn hex_lower(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn with_public_run_idempotency_fingerprint(
    mut input_payload: Value,
    fingerprint: Option<&str>,
) -> Value {
    let Some(fingerprint) = fingerprint else {
        return input_payload;
    };
    let payload = input_payload
        .as_object_mut()
        .expect("frozen run input payload");
    let sys = payload.entry("sys").or_insert_with(|| json!({}));
    if !sys.is_object() {
        *sys = json!({});
    }
    sys.as_object_mut().expect("sys payload").insert(
        PUBLIC_RUN_IDEMPOTENCY_FINGERPRINT.to_string(),
        Value::String(fingerprint.to_string()),
    );
    input_payload
}

fn ensure_idempotency_fingerprint_matches(
    flow_run: &domain::FlowRunRecord,
    expected: Option<&str>,
) -> std::result::Result<(), NativeRunValidationError> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let stored = flow_run
        .input_payload
        .get("sys")
        .and_then(Value::as_object)
        .and_then(|sys| sys.get(PUBLIC_RUN_IDEMPOTENCY_FINGERPRINT))
        .and_then(Value::as_str);
    if stored == Some(expected) {
        return Ok(());
    }
    Err(NativeRunValidationError::IdempotencyConflict)
}

#[cfg(test)]
mod tests {
    use super::super::conversations::ApplicationPublicConversationMessageRecord;
    use super::*;
    use serde_json::json;
    use time::OffsetDateTime;
    use uuid::Uuid;

    #[test]
    fn increment_frozen_default_clears_forged_sys_values_on_every_path() {
        for model in [None, Some("public-model")] {
            for default in [None, Some("medium")] {
                let frozen = freeze_run_input_environment(
                    json!({"sys":{"published_reasoning_default_effort":"forged", "other":"preserved"}}),
                    &[],
                    model,
                    None,
                    default,
                );
                assert_eq!(
                    frozen["sys"]["published_reasoning_default_effort"].as_str(),
                    default
                );
                assert_eq!(frozen["sys"]["other"], "preserved");
            }
        }
    }

    #[test]
    fn assistant_page_reference_accepts_a_complete_non_div_element() {
        let reference = AssistantPageReference::try_new(
            "http://console.test/page".to_string(),
            "页面".to_string(),
            "<span data-field=\"status\">失败</span>".to_string(),
        );

        assert!(reference.is_some());
    }

    #[test]
    fn native_result_from_run_detail_aggregates_node_usage_when_flow_output_has_none() {
        let detail = domain::ApplicationRunDetail {
            native_messages: Vec::new(),
            flow_run: test_flow_run(json!({ "answer": "ok" })),
            node_runs: vec![
                test_node_run(
                    "node-llm",
                    json!({
                        "input_tokens": 47,
                        "output_tokens": 59,
                        "total_tokens": 106,
                        "input_cache_hit_tokens": 4,
                        "cache_write_tokens": 2
                    }),
                ),
                test_node_run(
                    "node-llm-1",
                    json!({
                        "input_tokens": 196,
                        "output_tokens": 1120,
                        "total_tokens": 1316,
                        "reasoning_tokens": 1063,
                        "cache_read_tokens": 8
                    }),
                ),
            ],
            checkpoints: Vec::new(),
            callback_tasks: Vec::new(),
            events: Vec::new(),
            stitched_trace: Vec::new(),
            subagent_traces: Vec::new(),

            task_rounds: Vec::new(),

            child_task_traces: Vec::new(),
        };

        let run = native_result_from_run_detail(&detail, json!({}));
        let usage = run.usage.expect("node usage should be projected");

        assert_eq!(usage.prompt_tokens, Some(243));
        assert_eq!(usage.completion_tokens, Some(1179));
        assert_eq!(usage.total_tokens, Some(1422));
        assert_eq!(usage.reasoning_tokens, Some(1063));
        assert_eq!(usage.input_cache_hit_tokens, Some(4));
        assert_eq!(usage.cache_read_tokens, Some(8));
        assert_eq!(usage.cache_write_tokens, Some(2));
    }

    #[test]
    fn native_result_from_run_detail_prefers_flow_output_usage_selector() {
        let detail = domain::ApplicationRunDetail {
            native_messages: Vec::new(),
            flow_run: test_flow_run(json!({
                "answer": "ok",
                "usage": {
                    "prompt_tokens": 11,
                    "completion_tokens": 7,
                    "total_tokens": 18
                }
            })),
            node_runs: vec![test_node_run(
                "node-llm",
                json!({
                    "input_tokens": 100,
                    "output_tokens": 200,
                    "total_tokens": 300
                }),
            )],
            checkpoints: Vec::new(),
            callback_tasks: Vec::new(),
            events: Vec::new(),
            stitched_trace: Vec::new(),
            subagent_traces: Vec::new(),

            task_rounds: Vec::new(),

            child_task_traces: Vec::new(),
        };

        let run = native_result_from_run_detail(&detail, json!({}));
        let usage = run.usage.expect("flow usage should be projected");

        assert_eq!(usage.prompt_tokens, Some(11));
        assert_eq!(usage.completion_tokens, Some(7));
        assert_eq!(usage.total_tokens, Some(18));
    }

    #[test]
    fn native_result_from_run_detail_projects_structured_answer_segments() {
        let detail = domain::ApplicationRunDetail {
            native_messages: Vec::new(),
            flow_run: test_flow_run(json!({
                "answer": "<think>旧思考</think>旧回答",
                "answer_segments": [
                    { "kind": "reasoning", "text": "结构化思考" },
                    { "kind": "message", "text": "结构化回答" }
                ]
            })),
            node_runs: Vec::new(),
            checkpoints: Vec::new(),
            callback_tasks: Vec::new(),
            events: Vec::new(),
            stitched_trace: Vec::new(),
            subagent_traces: Vec::new(),

            task_rounds: Vec::new(),

            child_task_traces: Vec::new(),
        };

        let run = native_result_from_run_detail(&detail, json!({}));

        assert_eq!(run.answer, Some("<think>旧思考</think>旧回答".to_string()));
        assert_eq!(
            serde_json::to_value(run.answer_segments.expect("segments should be projected"))
                .expect("segments should serialize"),
            json!([
                { "kind": "reasoning", "text": "结构化思考" },
                { "kind": "message", "text": "结构化回答" }
            ])
        );
    }

    #[test]
    fn conversation_history_rehydration_preserves_canonical_order_and_marker_like_text() {
        let messages = vec![
            conversation_message(
                "user",
                "<system-reminder>internal skills</system-reminder>\n\nhi ?",
                1,
            ),
            conversation_message(
                "assistant",
                "<think>private reasoning</think>嗨，有什么需要我帮忙的？",
                2,
            ),
            conversation_message("user", "Describe image", 3),
            conversation_message(
                "assistant",
                "<think>need file</think><tool_call>read image</tool_call>Reading image",
                4,
            ),
            conversation_message("user", "Describe image", 5),
            conversation_message(
                "assistant",
                "<think>done</think>The diagram is an Agent scheduler.",
                6,
            ),
            conversation_message("user", "Find related code", 7),
            conversation_message(
                "assistant",
                "<think>search</think>Raw preface<tool_call>grep</tool_call>\n\n---\n\n下面是美化后内容\n\nFinal visible answer",
                8,
            ),
        ];

        let history = application_public_conversation_messages_to_native_history(messages);

        assert_eq!(
            history,
            vec![
                json!({"role": "user", "content": "<system-reminder>internal skills</system-reminder>\n\nhi ?"}),
                json!({"role": "assistant", "content": "<think>private reasoning</think>嗨，有什么需要我帮忙的？"}),
                json!({"role": "user", "content": "Describe image"}),
                json!({"role": "assistant", "content": "<think>need file</think><tool_call>read image</tool_call>Reading image"}),
                json!({"role": "user", "content": "Describe image"}),
                json!({"role": "assistant", "content": "<think>done</think>The diagram is an Agent scheduler."}),
                json!({"role": "user", "content": "Find related code"}),
                json!({"role": "assistant", "content": "<think>search</think>Raw preface<tool_call>grep</tool_call>\n\n---\n\n下面是美化后内容\n\nFinal visible answer"}),
            ]
        );
    }

    fn test_flow_run(output_payload: Value) -> domain::FlowRunRecord {
        let created_at = OffsetDateTime::UNIX_EPOCH;
        domain::FlowRunRecord {
            id: Uuid::from_u128(0x11111111111111111111111111111111),
            application_id: Uuid::from_u128(0x22222222222222222222222222222222),
            flow_id: Uuid::from_u128(0x33333333333333333333333333333333),
            draft_id: Uuid::from_u128(0x44444444444444444444444444444444),
            compiled_plan_id: Some(Uuid::from_u128(0x55555555555555555555555555555555)),
            debug_session_id: String::new(),
            flow_schema_version: "1flowbase.flow/v2".to_string(),
            document_hash: "hash".to_string(),
            run_mode: domain::FlowRunMode::PublishedApiRun,
            target_node_id: None,
            title: "test".to_string(),
            status: domain::FlowRunStatus::Succeeded,
            input_payload: json!({}),
            output_payload,
            error_payload: None,
            created_by: Uuid::from_u128(0x66666666666666666666666666666666),
            authorized_account: None,
            api_key_id: Some(Uuid::from_u128(0x77777777777777777777777777777777)),
            publication_version_id: Some(Uuid::from_u128(0x88888888888888888888888888888888)),
            external_user: None,
            external_conversation_id: None,
            external_trace_id: None,
            compatibility_mode: Some("anthropic-messages-v1".to_string()),
            idempotency_key: None,
            started_at: created_at,
            finished_at: Some(created_at),
            created_at,
            updated_at: created_at,
        }
    }

    fn test_node_run(node_id: &str, usage: Value) -> domain::NodeRunRecord {
        let created_at = OffsetDateTime::UNIX_EPOCH;
        domain::NodeRunRecord {
            execution_identity: None,
            id: Uuid::now_v7(),
            flow_run_id: Uuid::from_u128(0x11111111111111111111111111111111),
            node_id: node_id.to_string(),
            node_type: "llm".to_string(),
            node_alias: node_id.to_string(),
            status: domain::NodeRunStatus::Succeeded,
            input_payload: json!({}),
            output_payload: json!({ "usage": usage.clone() }),
            error_payload: None,
            metrics_payload: json!({ "usage": usage }),
            debug_payload: json!({}),
            started_at: created_at,
            finished_at: Some(created_at),
        }
    }

    fn conversation_message(
        role: &str,
        content: &str,
        sequence: i64,
    ) -> ApplicationPublicConversationMessageRecord {
        ApplicationPublicConversationMessageRecord {
            role: role.to_string(),
            content: content.to_string(),
            sequence,
        }
    }
}
