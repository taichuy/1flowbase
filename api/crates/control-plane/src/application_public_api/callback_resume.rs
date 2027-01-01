mod anthropic_successor;
mod inference_recovery;
mod prepared;
mod reservation;
pub(crate) use inference_recovery::recovery_key;
pub use inference_recovery::NativeInferenceRecoveryGrant;
pub use prepared::{
    PendingNativeWaitingReceipt, PreparedPublishedCallback, PreparedPublishedCallbackExecution,
};
pub use reservation::{PublishedCallbackReservation, PublishedCallbackReservationReceipt};

use std::{sync::Arc, time::Duration};

use anyhow::Result;
use async_trait::async_trait;
use serde_json::{json, Value};
use time::OffsetDateTime;
use tokio::time::timeout;
use uuid::Uuid;

pub use control_plane_contracts::application_public_runtime::ApplicationPublishedCallbackAttemptRepository;

use super::{
    api_keys::ApplicationApiKeyService,
    native::{durable_metadata_from_flow_run, NativeRunResult},
    run_service::{
        ApplicationPublishedFlowRunRepository, ApplicationPublishedRunControlRepository,
    },
};
use crate::{
    errors::ControlPlaneError,
    orchestration_runtime::{CompleteCallbackTaskCommand, OrchestrationRuntimeService},
    ports::{
        ApiKeyRepository, ApplicationRepository, AuthRepository, CacheStore,
        FinishFlowRunCallbackResumeAttemptInput, OrchestrationRuntimeRepository,
        ProviderRuntimePort, RecordFlowRunCallbackResumeAttemptInput,
    },
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PublishedCallbackResumeSource {
    NativeAgent,
    OpenAiChat,
    OpenAiResponses,
    AnthropicMessages,
}

impl PublishedCallbackResumeSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::NativeAgent => "native_agent",
            Self::OpenAiChat => "openai_chat",
            Self::OpenAiResponses => "openai_responses",
            Self::AnthropicMessages => "anthropic_messages",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PublishedCallbackResumeTarget {
    FlowRun {
        flow_run_id: Uuid,
        callback_task_id: Uuid,
    },
    CallbackTask {
        callback_task_id: Uuid,
    },
}

#[derive(Debug, Clone)]
pub struct ResumePublishedCallbackCommand {
    pub anthropic_continuation: Option<
        crate::application_public_api::anthropic_continuation::VerifiedAnthropicContinuation,
    >,
    pub responses_continuation: Option<super::native_tool_resume::VerifiedResponsesContinuation>,
    /// Host-only transport ownership; never accepted from callback JSON.
    pub transport_connection_scope: Option<String>,
    pub observation_context: Option<control_plane_contracts::ports::WorkflowObservationContext>,
    pub reserved_attempt_id: Option<Uuid>,
    pub native_transport: Option<crate::ports::ProviderTransportPayload>,
    pub bearer_token: String,
    pub target: PublishedCallbackResumeTarget,
    pub source: PublishedCallbackResumeSource,
    pub response_payload: Value,
    pub response_mode: Option<String>,
}

impl ResumePublishedCallbackCommand {
    pub fn has_chat_tool_policy(&self) -> bool {
        // Semantic Responses carries the same next-turn policy as Chat, but
        // only through a verified grant. Both must prove forced tool ownership
        // against the waiting checkpoint before reserving an attempt.
        self.response_payload.get("chat_tool_policy").is_some()
            && (self.source == PublishedCallbackResumeSource::OpenAiChat
                || (self.source == PublishedCallbackResumeSource::OpenAiResponses
                    && self.responses_continuation.is_some()))
    }

    pub fn has_explicit_continuation(&self) -> bool {
        self.responses_continuation.is_some()
            || self.anthropic_continuation.is_some()
            || self.has_chat_tool_policy()
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct CompletePublishedCallbackInput {
    pub anthropic_continuation: Option<
        crate::application_public_api::anthropic_continuation::VerifiedAnthropicContinuation,
    >,
    pub responses_continuation: Option<super::native_tool_resume::VerifiedResponsesContinuation>,
    pub transport_connection_scope: Option<String>,
    pub observation_context: Option<control_plane_contracts::ports::WorkflowObservationContext>,
    pub native_transport: Option<crate::ports::ProviderTransportPayload>,
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub callback_task_id: Uuid,
    pub response_payload: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ResumePublishedCallbackResult {
    pub run: NativeRunResult,
    pub attempt: domain::FlowRunCallbackResumeAttemptRecord,
}

#[derive(Debug, Clone, PartialEq)]
pub enum PreparedPublishedCallbackResume {
    /// Read classification only; the reservation CAS still grants admission.
    NativeToolResume {
        initial_run: Box<NativeRunResult>,
    },
    Resume {
        initial_run: Box<NativeRunResult>,
    },
    Attach {
        initial_run: Box<NativeRunResult>,
    },
    StartNewTurnFromHistory,
    RecoverInference {
        grant: Box<NativeInferenceRecoveryGrant>,
    },
}

/// The root and the selected waiting execution share this continuation. Other
/// container rounds are independent and must keep their admitted inputs.
pub(super) fn refresh_owned_pools(
    snapshot: &mut orchestration_runtime::execution_state::CheckpointSnapshot,
    execution_id: Option<Uuid>,
    scope_error: &'static str,
    refresh_pool: impl Fn(&mut serde_json::Map<String, Value>),
) -> Result<()> {
    refresh_pool(&mut snapshot.variable_pool);
    if let Some(state) = &mut snapshot.container_state {
        refresh_pool(&mut state.root_variable_pool);
        if let Some(execution_id) = execution_id {
            if !state
                .root_nodes
                .values()
                .any(|node| node.identity.execution_id == execution_id)
            {
                let round = state
                    .frames
                    .values_mut()
                    .flat_map(|frame| frame.rounds.values_mut())
                    .find(|round| {
                        round
                            .nodes
                            .values()
                            .any(|node| node.identity.execution_id == execution_id)
                    })
                    .ok_or(ControlPlaneError::Conflict(scope_error))?;
                refresh_pool(&mut round.variable_pool);
            }
        }
    }
    Ok(())
}

pub(crate) fn refresh_chat_tool_context(
    snapshot: &mut orchestration_runtime::execution_state::CheckpointSnapshot,
    start_node_ids: &[String],
    execution_id: Option<Uuid>,
    policy: &Value,
) -> Result<()> {
    use plugin_framework::provider_contract::NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY as KEY;
    refresh_owned_pools(
        snapshot,
        execution_id,
        "chat_continuation_scope_missing",
        |pool| {
            // Replacing the list drops an old forced choice; a choice alone
            // (including a verified Responses cursor) leaves tools intact.
            let mut context = pool
                .remove(KEY)
                .and_then(|v| match v {
                    Value::Object(m) => Some(m),
                    _ => None,
                })
                .unwrap_or_default();
            context.insert("chat_tool_policy".into(), Value::Bool(true));
            if let Some(tools) = policy.get("tools") {
                context.insert("replace_client_tools".into(), Value::Bool(true));
                context.insert("tools".into(), tools.clone());
                context.remove("tool_choice");
            }
            if let Some(choice) = policy.get("tool_choice") {
                context.insert("tool_choice".into(), choice.clone());
            }
            for id in start_node_ids {
                if let Some(start) = pool.get_mut(id).and_then(Value::as_object_mut) {
                    if let Some(tools) = policy.get("tools") {
                        start.insert("tools".into(), tools.clone());
                        start.remove("tool_choice");
                    }
                    if let Some(choice) = policy.get("tool_choice") {
                        start.insert("tool_choice".into(), choice.clone());
                    }
                }
            }
            pool.insert(KEY.into(), Value::Object(context));
        },
    )
}

struct PublishedCallbackResumeContext {
    actor: super::api_keys::ApplicationApiKeyActor,
    callback_task: domain::CallbackTaskRecord,
    flow_run: domain::FlowRunRecord,
}

const RESPONSES_PREDECESSOR_WAIT: Duration = Duration::from_secs(240);
const RESPONSES_PREDECESSOR_POLL_START: Duration = Duration::from_millis(100);
const RESPONSES_PREDECESSOR_POLL_MAX: Duration = Duration::from_secs(1);

fn is_responses_reclaim_candidate(
    context: &PublishedCallbackResumeContext,
    attempt: &domain::FlowRunCallbackResumeAttemptRecord,
    command: &ResumePublishedCallbackCommand,
) -> bool {
    command.source == PublishedCallbackResumeSource::OpenAiResponses
        && command.responses_continuation.is_none()
        && command.native_transport.is_some()
        && context.callback_task.callback_kind == "llm_tool_calls"
        && (context.callback_task.status == domain::CallbackTaskStatus::Completed
            || (context.callback_task.status == domain::CallbackTaskStatus::Pending
                && attempt.status == domain::FlowRunCallbackResumeAttemptStatus::Received))
        && context.flow_run.status == domain::FlowRunStatus::WaitingCallback
        && (attempt.status == domain::FlowRunCallbackResumeAttemptStatus::Received
            || (attempt.status == domain::FlowRunCallbackResumeAttemptStatus::Processing
                && attempt.updated_at + time::Duration::minutes(5) <= OffsetDateTime::now_utc()))
}

pub struct ApplicationPublishedCallbackResumeService<R, C> {
    repository: R,
    consumer: C,
    last_used_cache: Option<Arc<dyn CacheStore>>,
}

impl<R, C> ApplicationPublishedCallbackResumeService<R, C>
where
    R: ApplicationRepository
        + ApiKeyRepository
        + AuthRepository
        + ApplicationPublishedFlowRunRepository
        + ApplicationPublishedRunControlRepository
        + ApplicationPublishedCallbackAttemptRepository
        + Clone,
    C: ApplicationPublishedCallbackConsumer,
{
    pub fn new(repository: R, consumer: C) -> Self {
        Self {
            repository,
            consumer,
            last_used_cache: None,
        }
    }

    pub fn with_last_used_cache(mut self, cache: Arc<dyn CacheStore>) -> Self {
        self.last_used_cache = Some(cache);
        self
    }

    pub async fn prepare_callback_resume(
        &self,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<PreparedPublishedCallbackResume> {
        let actor = self
            .api_key_service()
            .authenticate_bearer_token(&command.bearer_token)
            .await?;
        self.prepare_callback_resume_for_actor(actor, command).await
    }

    pub async fn prepare_callback_resume_for_actor(
        &self,
        actor: super::api_keys::ApplicationApiKeyActor,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<PreparedPublishedCallbackResume> {
        let started = OffsetDateTime::now_utc();
        let mut context = self
            .resolve_resume_context_for_actor(actor.clone(), command)
            .await?;
        let mut existing = self
            .repository
            .get_published_callback_resume_attempt(context.callback_task.id)
            .await?;
        // A parked Native tool round accepts another partial delivery through
        // the existing fenced inbox owner, not the settled replay matcher.
        if command.source == PublishedCallbackResumeSource::NativeAgent
            && context.callback_task.callback_kind == "llm_tool_calls"
            && context.callback_task.status == domain::CallbackTaskStatus::Pending
            && context.flow_run.status == domain::FlowRunStatus::WaitingCallback
            && existing.as_ref().is_none_or(|attempt| {
                attempt.source == command.source.as_str()
                    && attempt.status == domain::FlowRunCallbackResumeAttemptStatus::Received
            })
        {
            return Ok(PreparedPublishedCallbackResume::NativeToolResume {
                initial_run: Box::new(self.native_result_for_flow_run(&context.flow_run).await?),
            });
        }
        let expired_predecessor = match existing.as_ref() {
            Some(attempt) => {
                self.is_reclaimable_responses_predecessor(&context, attempt, command)
                    .await?
            }
            None => false,
        };
        if let Some(processing) = existing.as_ref().filter(|attempt| {
            command.source == PublishedCallbackResumeSource::OpenAiResponses
                && command.responses_continuation.is_none()
                && command.native_transport.is_some()
                && context.callback_task.callback_kind == "llm_tool_calls"
                && attempt.status == domain::FlowRunCallbackResumeAttemptStatus::Processing
                && !expired_predecessor
        }) {
            if context.callback_task.status == domain::CallbackTaskStatus::Completed
                && self
                    .is_identical_active_native_retry(&context, processing, command)
                    .await?
            {
                return Ok(PreparedPublishedCallbackResume::Attach {
                    initial_run: Box::new(
                        self.native_result_for_flow_run(&context.flow_run).await?,
                    ),
                });
            }
            self.wait_for_responses_predecessor(processing, command)
                .await?;
            // The previous invocation may have completed its callback and opened
            // another round while this request waited. Classify from fresh facts.
            context = self
                .resolve_resume_context_for_actor(actor, command)
                .await?;
            existing = self
                .repository
                .get_published_callback_resume_attempt(context.callback_task.id)
                .await?;
        }
        if let Some(existing) = existing {
            if command
                .responses_continuation
                .as_ref()
                .is_some_and(|verified| {
                    context.callback_task.status == domain::CallbackTaskStatus::Completed
                        && matches!(
                            context.flow_run.status,
                            domain::FlowRunStatus::Succeeded
                                | domain::FlowRunStatus::Failed
                                | domain::FlowRunStatus::Incomplete
                        )
                        && existing.source == command.source.as_str()
                        && existing.status == domain::FlowRunCallbackResumeAttemptStatus::Succeeded
                        && verified.extends_with_user_input(&existing.response_payload)
                })
                || anthropic_successor::is_new_user_turn(&context, &existing, command)?
            {
                return Ok(PreparedPublishedCallbackResume::StartNewTurnFromHistory);
            }
            if self
                .is_reclaimable_responses_predecessor(&context, &existing, command)
                .await?
            {
                if !domain::orchestration::callback_resume_payloads_match(
                    &existing.response_payload,
                    &command.response_payload,
                ) {
                    return Err(
                        ControlPlaneError::Conflict("callback_resume_payload_conflict").into(),
                    );
                }
                if existing.source != command.source.as_str() {
                    return Err(
                        ControlPlaneError::Conflict("callback_resume_source_conflict").into(),
                    );
                }
                let initial_run = self.native_result_for_flow_run(&context.flow_run).await?;
                return Ok(PreparedPublishedCallbackResume::Resume {
                    initial_run: Box::new(initial_run),
                });
            }
            if command.has_explicit_continuation()
                && matches!(
                    existing.status,
                    domain::FlowRunCallbackResumeAttemptStatus::Processing
                        | domain::FlowRunCallbackResumeAttemptStatus::Received
                )
            {
                if !domain::orchestration::callback_resume_payloads_match(
                    &existing.response_payload,
                    &command.response_payload,
                ) {
                    return Err(
                        ControlPlaneError::Conflict("callback_resume_payload_conflict").into(),
                    );
                }
                if existing.source != command.source.as_str() {
                    return Err(
                        ControlPlaneError::Conflict("callback_resume_source_conflict").into(),
                    );
                }
                let initial_run =
                    Box::new(self.native_result_for_flow_run(&context.flow_run).await?);
                return Ok(
                    if existing.status == domain::FlowRunCallbackResumeAttemptStatus::Processing {
                        PreparedPublishedCallbackResume::Attach { initial_run }
                    } else {
                        PreparedPublishedCallbackResume::Resume { initial_run }
                    },
                );
            }
            ensure_existing_callback_resume_matches(&context.callback_task, &existing, command)?;
            if command.responses_continuation.is_some()
                && context.flow_run.status == domain::FlowRunStatus::Failed
                && existing.status == domain::FlowRunCallbackResumeAttemptStatus::Succeeded
            {
                let mut grant = inference_recovery::qualify(
                    &context.flow_run,
                    &context.callback_task,
                    command,
                    (started.unix_timestamp_nanos() / 1_000_000) as i64,
                )
                .ok();
                // One successor per failed inference across transports. Walking
                // prior failures is read-only: a create can start at most one run.
                let mut key = recovery_key(context.callback_task.id, None);
                while let Some(successor) = self
                    .repository
                    .find_published_flow_run_by_idempotency_key(
                        context.actor.application_id,
                        Some(context.actor.api_key_id),
                        &key,
                    )
                    .await?
                {
                    if let Some(grant) = grant.as_mut() {
                        if grant.advance_after_failure(&successor, started) {
                            key = grant.idempotency_key();
                            continue;
                        }
                    }
                    let mut replay = self.native_result_for_flow_run(&successor).await?;
                    replay.metadata["native_inference_recovery_replay"] = json!(true);
                    replay.metadata["response_round_id"] = json!(successor.id);
                    // This run has its own stream and never reserves the original tool again.
                    return Ok(PreparedPublishedCallbackResume::Attach {
                        initial_run: Box::new(replay),
                    });
                }
                if let Some(grant) = grant {
                    return Ok(PreparedPublishedCallbackResume::RecoverInference {
                        grant: Box::new(grant),
                    });
                }
                // Without a trusted precommit receipt preserve the original terminal.
            }
            if command.responses_continuation.is_none()
                && command.source == PublishedCallbackResumeSource::OpenAiResponses
                && (command.native_transport.is_some()
                    || matches!(
                        context.flow_run.status,
                        domain::FlowRunStatus::Failed | domain::FlowRunStatus::Incomplete
                    ))
            {
                if context.callback_task.status != domain::CallbackTaskStatus::Completed
                    || context.callback_task.callback_kind != "llm_tool_calls"
                {
                    return Err(ControlPlaneError::Conflict(
                        "native_recovery_not_failed_inference",
                    )
                    .into());
                }
                let recovery_callback = inference_recovery::load_owned_evidence(
                    &self.repository,
                    &context.actor,
                    &context.callback_task,
                )
                .await?;
                if inference_recovery::is_full_context_continuation(
                    &context.flow_run,
                    &recovery_callback,
                    command,
                )? {
                    return Ok(PreparedPublishedCallbackResume::StartNewTurnFromHistory);
                }
                if context.flow_run.status != domain::FlowRunStatus::Failed {
                    let initial_run = self.native_result_for_flow_run(&context.flow_run).await?;
                    return Ok(PreparedPublishedCallbackResume::Resume {
                        initial_run: Box::new(initial_run),
                    });
                }
                if let Some(successor) = self
                    .repository
                    .find_published_flow_run_by_idempotency_key(
                        context.actor.application_id,
                        Some(context.actor.api_key_id),
                        &recovery_key(context.callback_task.id, None),
                    )
                    .await?
                {
                    inference_recovery::validate_reissue_context(
                        &context.flow_run,
                        &recovery_callback,
                        command,
                    )?;
                    if successor.status == domain::FlowRunStatus::Failed {
                        // The internal successor has its own terminal lifecycle.
                        // Do not pin a later client create to that failed result.
                        return Ok(PreparedPublishedCallbackResume::StartNewTurnFromHistory);
                    }
                    let mut replay = self.native_result_for_flow_run(&successor).await?;
                    replay.metadata["native_inference_recovery_replay"] = json!(true);
                    replay.metadata["response_round_id"] = json!(successor.id);
                    return Ok(PreparedPublishedCallbackResume::Resume {
                        initial_run: Box::new(replay),
                    });
                }
                match inference_recovery::qualify(
                    &context.flow_run,
                    &recovery_callback,
                    command,
                    (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64,
                ) {
                    Ok(grant) => {
                        return Ok(PreparedPublishedCallbackResume::RecoverInference {
                            grant: Box::new(grant),
                        });
                    }
                    Err(recovery_error) => {
                        // No internal replay grant is available. A proven new
                        // Responses request may still sample from the accepted
                        // input; it never reopens or splices the failed stream.
                        if inference_recovery::is_failed_response_reissue(
                            &context.flow_run,
                            &recovery_callback,
                            command,
                        )? {
                            return Ok(PreparedPublishedCallbackResume::StartNewTurnFromHistory);
                        }
                        return Err(recovery_error);
                    }
                }
            }
            if command.source != PublishedCallbackResumeSource::OpenAiResponses
                && command.source != PublishedCallbackResumeSource::OpenAiChat
                && callback_failure_allows_new_turn(&context.flow_run)
            {
                return Ok(PreparedPublishedCallbackResume::StartNewTurnFromHistory);
            }
        }
        let initial_run = self.native_result_for_flow_run(&context.flow_run).await?;
        Ok(PreparedPublishedCallbackResume::Resume {
            initial_run: Box::new(initial_run),
        })
    }

    async fn is_reclaimable_responses_predecessor(
        &self,
        context: &PublishedCallbackResumeContext,
        attempt: &domain::FlowRunCallbackResumeAttemptRecord,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<bool> {
        if !is_responses_reclaim_candidate(context, attempt, command) {
            return Ok(false);
        }
        // Received admissions were explicitly parked/released, including before
        // a pending callback acquired execution. They need no age grace; the
        // existing reservation CAS still selects the next owner. Processing
        // admissions keep their grace and respect the renewable execution lease.
        Ok(!self
            .repository
            .has_active_published_callback_resume_claim(context.callback_task.id)
            .await?)
    }

    async fn is_identical_active_native_retry(
        &self,
        context: &PublishedCallbackResumeContext,
        processing: &domain::FlowRunCallbackResumeAttemptRecord,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<bool> {
        if !domain::orchestration::callback_resume_payloads_match(
            &processing.response_payload,
            &command.response_payload,
        ) {
            return Err(ControlPlaneError::Conflict("callback_resume_payload_conflict").into());
        }
        if processing.source != command.source.as_str() {
            return Err(ControlPlaneError::Conflict("callback_resume_source_conflict").into());
        }
        let transport = command
            .native_transport
            .as_ref()
            .ok_or(ControlPlaneError::Conflict(
                "native_tool_output_round_invalid",
            ))?;
        let Some((correlated, tool_results)) =
            super::native_tool_resume::correlate_native_responses_callback(
                &self.repository,
                &context.actor,
                transport.wire_body(),
            )
            .await?
        else {
            return Err(ControlPlaneError::Conflict("native_tool_output_round_invalid").into());
        };
        if correlated.id != context.callback_task.id || tool_results != command.response_payload {
            return Err(ControlPlaneError::Conflict("callback_resume_payload_conflict").into());
        }
        let evidence = inference_recovery::load_owned_evidence(
            &self.repository,
            &context.actor,
            &context.callback_task,
        )
        .await?;
        let input = &transport.wire_body()["input"];
        let output_count = input.as_array().map_or(0, |items| {
            items
                .iter()
                .filter(|item| {
                    matches!(
                        item["type"].as_str(),
                        Some("function_call_output" | "custom_tool_call_output")
                    ) && !super::compat::openai::is_standalone_function_output(item)
                })
                .count()
        });
        if transport.wire_body().get("previous_response_id").is_none()
            && input
                .as_array()
                .is_some_and(|items| items.len() > output_count)
        {
            if let Err(error) =
                inference_recovery::validate_context(&context.flow_run, &evidence, command)
            {
                if inference_recovery::is_full_context_continuation(
                    &context.flow_run,
                    &evidence,
                    command,
                )? {
                    return Ok(false);
                }
                return Err(error);
            }
        }
        Ok(true)
    }

    async fn wait_for_responses_predecessor(
        &self,
        processing: &domain::FlowRunCallbackResumeAttemptRecord,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<()> {
        if !domain::orchestration::callback_resume_payloads_match(
            &processing.response_payload,
            &command.response_payload,
        ) {
            return Err(ControlPlaneError::Conflict("callback_resume_payload_conflict").into());
        }
        if processing.source != command.source.as_str() {
            return Err(ControlPlaneError::Conflict("callback_resume_source_conflict").into());
        }
        timeout(RESPONSES_PREDECESSOR_WAIT, async {
            let mut poll_delay = RESPONSES_PREDECESSOR_POLL_START;
            loop {
                tokio::time::sleep(poll_delay).await;
                let current = self
                    .repository
                    .get_published_callback_resume_attempt(processing.callback_task_id)
                    .await?
                    .ok_or(ControlPlaneError::Conflict(
                        "callback_resume_reservation_missing",
                    ))?;
                if current.id != processing.id {
                    return Err(ControlPlaneError::Conflict(
                        "callback_resume_reservation_mismatch",
                    )
                    .into());
                }
                if current.status != domain::FlowRunCallbackResumeAttemptStatus::Processing
                    || (current.updated_at + time::Duration::minutes(5)
                        <= OffsetDateTime::now_utc()
                        && !self
                            .repository
                            .has_active_published_callback_resume_claim(current.callback_task_id)
                            .await?)
                {
                    // Status alone cannot prove ownership: a renewed execution lease
                    // may expire while this follower waits. Reclassify fresh facts.
                    return Ok(());
                }
                poll_delay = poll_delay
                    .saturating_mul(2)
                    .min(RESPONSES_PREDECESSOR_POLL_MAX);
            }
        })
        .await
        .map_err(|_| {
            ControlPlaneError::UpstreamUnavailable("callback_resume_predecessor_timeout")
        })?
    }

    pub async fn resume_callback(
        &self,
        command: ResumePublishedCallbackCommand,
    ) -> Result<ResumePublishedCallbackResult> {
        let actor = self
            .api_key_service()
            .authenticate_bearer_token(&command.bearer_token)
            .await?;
        self.resume_callback_for_actor(actor, command).await
    }

    pub async fn resume_callback_for_actor(
        &self,
        actor: super::api_keys::ApplicationApiKeyActor,
        mut command: ResumePublishedCallbackCommand,
    ) -> Result<ResumePublishedCallbackResult> {
        if (command.responses_continuation.is_some() || command.has_chat_tool_policy())
            && command.reserved_attempt_id.is_none()
        {
            command.reserved_attempt_id = Some(
                self.reserve_native_callback_for_actor(actor.clone(), &command)
                    .await?,
            );
        }
        let context = self
            .resolve_resume_context_for_actor(actor, &command)
            .await?;
        let actor = context.actor;
        let callback_task = context.callback_task;
        let flow_run = context.flow_run;
        let is_tool_round = callback_task.callback_kind == "llm_tool_calls";

        let existing = self
            .repository
            .get_published_callback_resume_attempt(callback_task.id)
            .await?;
        let attempt = if let Some(reserved_id) = command.reserved_attempt_id {
            let existing = existing.ok_or(ControlPlaneError::Conflict(
                "callback_resume_reservation_missing",
            ))?;
            // The processing attempt carries the payload of the delivery that
            // owns it, for tool rounds too (refreshed on every re-acquire).
            if existing.id != reserved_id
                || !domain::orchestration::callback_resume_payloads_match(
                    &existing.response_payload,
                    &command.response_payload,
                )
                || existing.source != command.source.as_str()
            {
                return Err(
                    ControlPlaneError::Conflict("callback_resume_reservation_mismatch").into(),
                );
            }
            // A settled attempt (or a completed tool round) is an exact
            // replay: return the recorded outcome without a second consumer call.
            if existing.status != domain::FlowRunCallbackResumeAttemptStatus::Processing
                && (!is_tool_round || callback_task.status == domain::CallbackTaskStatus::Completed)
            {
                return self
                    .resume_existing_attempt(&actor, &callback_task, existing, &command)
                    .await;
            }
            if !is_tool_round {
                ensure_callback_is_consumable(
                    &flow_run,
                    &callback_task,
                    &command.response_payload,
                )?;
            }
            existing
        } else {
            if let Some(existing) = existing {
                if !is_tool_round {
                    return self
                        .resume_existing_attempt(&actor, &callback_task, existing, &command)
                        .await;
                }
                if existing.source != command.source.as_str() {
                    return Err(
                        ControlPlaneError::Conflict("callback_resume_source_conflict").into(),
                    );
                }
                if callback_task.status == domain::CallbackTaskStatus::Completed {
                    return self
                        .resume_existing_attempt(&actor, &callback_task, existing, &command)
                        .await;
                }
                let claimed_id = self
                    .claim_parked_tool_round_attempt(&existing, &command.response_payload)
                    .await?;
                self.repository
                    .get_published_callback_resume_attempt(callback_task.id)
                    .await?
                    .filter(|attempt| attempt.id == claimed_id)
                    .ok_or(ControlPlaneError::Conflict(
                        "callback_resume_reservation_missing",
                    ))?
            } else {
                ensure_callback_is_consumable(
                    &flow_run,
                    &callback_task,
                    &command.response_payload,
                )?;
                let recorded = self
                    .repository
                    .record_published_callback_resume_attempt(
                        &RecordFlowRunCallbackResumeAttemptInput {
                            flow_run_id: flow_run.id,
                            callback_task_id: callback_task.id,
                            source: command.source.as_str().to_string(),
                            response_payload: command.response_payload.clone(),
                            idempotency_key: format!("callback_task:{}", callback_task.id),
                        },
                    )
                    .await?;
                if !recorded.inserted && !is_tool_round {
                    return self
                        .resume_existing_attempt(&actor, &callback_task, recorded.attempt, &command)
                        .await;
                }
                recorded.attempt
            }
        };

        self.append_resume_event(
            flow_run.id,
            Some(callback_task.node_run_id),
            "public_run_resume_requested",
            json!({
                "callback_task_id": callback_task.id,
                "resume_attempt_id": attempt.id,
                "source": command.source.as_str(),
                "response_mode": command.response_mode,
                "response_payload": command.response_payload,
            }),
        )
        .await?;

        let result = self
            .consumer
            .complete_published_callback(CompletePublishedCallbackInput {
                anthropic_continuation: command.anthropic_continuation.clone(),
                responses_continuation: command.responses_continuation.clone(),
                transport_connection_scope: command.transport_connection_scope.clone(),
                observation_context: command.observation_context.clone(),
                native_transport: command.native_transport.clone(),
                actor_user_id: actor.creator_user_id,
                application_id: actor.application_id,
                callback_task_id: callback_task.id,
                response_payload: if is_tool_round {
                    command.response_payload.clone()
                } else {
                    attempt.response_payload.clone()
                },
            })
            .await;

        self.finish_callback_resume_result(flow_run, callback_task, attempt, &command, result)
            .await
    }

    async fn finish_callback_resume_result(
        &self,
        flow_run: domain::FlowRunRecord,
        callback_task: domain::CallbackTaskRecord,
        attempt: domain::FlowRunCallbackResumeAttemptRecord,
        command: &ResumePublishedCallbackCommand,
        result: Result<domain::FlowRunRecord>,
    ) -> Result<ResumePublishedCallbackResult> {
        let is_tool_round = callback_task.callback_kind == "llm_tool_calls";
        match result {
            Ok(flow_run) => {
                if is_tool_round {
                    let callback_task = self
                        .repository
                        .get_published_callback_task(callback_task.id)
                        .await?
                        .ok_or(ControlPlaneError::NotFound("callback_task"))?;
                    if callback_task.status == domain::CallbackTaskStatus::Pending {
                        // The round is not complete: park the attempt so the
                        // next partial delivery can re-acquire it.
                        let attempt = self.park_tool_round_attempt(attempt).await?;
                        let run = self.native_result_for_flow_run(&flow_run).await?;
                        return Ok(ResumePublishedCallbackResult { run, attempt });
                    }
                    if attempt.status != domain::FlowRunCallbackResumeAttemptStatus::Processing {
                        let run = self.native_result_for_flow_run(&flow_run).await?;
                        return Ok(ResumePublishedCallbackResult { run, attempt });
                    }
                }
                let finished = self
                    .repository
                    .finish_published_callback_resume_attempt(
                        &FinishFlowRunCallbackResumeAttemptInput {
                            attempt_id: attempt.id,
                            status: domain::FlowRunCallbackResumeAttemptStatus::Succeeded,
                            error_payload: None,
                            completed_at: OffsetDateTime::now_utc(),
                        },
                    )
                    .await?;
                // The attempt is already settled. When this callback completed
                // the run, the run is terminal and its event log is sealed;
                // the audit event is then informational, not a failure of the
                // resume that already succeeded.
                if let Err(error) = self
                    .append_resume_event(
                        flow_run.id,
                        Some(callback_task.node_run_id),
                        "public_run_resume_succeeded",
                        json!({
                            "callback_task_id": callback_task.id,
                            "resume_attempt_id": finished.id,
                            "source": command.source.as_str(),
                        }),
                    )
                    .await
                {
                    if !flow_run.status.is_terminal() {
                        return Err(error);
                    }
                    tracing::debug!(
                        flow_run_id = %flow_run.id,
                        resume_attempt_id = %finished.id,
                        error = %error,
                        "resume audit event skipped on a sealed terminal run"
                    );
                }
                let run = self.native_result_for_flow_run(&flow_run).await?;
                Ok(ResumePublishedCallbackResult {
                    run,
                    attempt: finished,
                })
            }
            Err(error) => {
                if is_tool_round
                    && error
                        .downcast_ref::<ControlPlaneError>()
                        .is_some_and(|error| {
                            matches!(
                                error,
                                ControlPlaneError::Conflict(_)
                                    | ControlPlaneError::InvalidInput("tool_results")
                            )
                        })
                {
                    // A rejected tool result must not consume the round: park
                    // the attempt so a corrected delivery can re-acquire it.
                    if command.responses_continuation.is_none() {
                        let resume_attempt_id = attempt.id;
                        if let Err(park_error) = self.park_tool_round_attempt(attempt).await {
                            tracing::warn!(
                                flow_run_id = %flow_run.id,
                                callback_task_id = %callback_task.id,
                                resume_attempt_id = %resume_attempt_id,
                                error = %park_error,
                                "failed to park tool round callback resume attempt after rejected tool result"
                            );
                        }
                    }
                    return Err(error);
                }
                let error_payload = json!({ "message": error.to_string() });
                if let Err(fail_error) = self
                    .repository
                    .fail_waiting_callback_published_run(
                        flow_run.id,
                        error_payload.clone(),
                        OffsetDateTime::now_utc(),
                    )
                    .await
                {
                    tracing::warn!(
                        flow_run_id = %flow_run.id,
                        callback_task_id = %callback_task.id,
                        resume_attempt_id = %attempt.id,
                        error = %fail_error,
                        "failed to mark waiting callback published run as failed during callback resume recovery"
                    );
                }
                let finished = self
                    .repository
                    .finish_published_callback_resume_attempt(
                        &FinishFlowRunCallbackResumeAttemptInput {
                            attempt_id: attempt.id,
                            status: domain::FlowRunCallbackResumeAttemptStatus::Failed,
                            error_payload: Some(error_payload.clone()),
                            completed_at: OffsetDateTime::now_utc(),
                        },
                    )
                    .await?;
                self.append_resume_event(
                    flow_run.id,
                    Some(callback_task.node_run_id),
                    "public_run_resume_failed",
                    json!({
                        "callback_task_id": callback_task.id,
                        "resume_attempt_id": finished.id,
                        "source": command.source.as_str(),
                        "error": error_payload,
                    }),
                )
                .await?;
                Err(error)
            }
        }
    }

    /// One durable attempt per tool round; `received` is the parked state
    /// between partial deliveries and `processing` is held by exactly one
    /// in-flight delivery.
    async fn claim_parked_tool_round_attempt(
        &self,
        existing: &domain::FlowRunCallbackResumeAttemptRecord,
        response_payload: &Value,
    ) -> Result<Uuid> {
        match existing.status {
            domain::FlowRunCallbackResumeAttemptStatus::Received => self
                .repository
                .claim_published_callback_resume_attempt(existing.id, response_payload.clone())
                .await?
                .map(|attempt| attempt.id)
                .ok_or_else(|| {
                    ControlPlaneError::Conflict("callback_resume_already_admitted").into()
                }),
            domain::FlowRunCallbackResumeAttemptStatus::Processing => {
                Err(ControlPlaneError::Conflict("callback_resume_already_admitted").into())
            }
            domain::FlowRunCallbackResumeAttemptStatus::Succeeded
            | domain::FlowRunCallbackResumeAttemptStatus::Failed
            | domain::FlowRunCallbackResumeAttemptStatus::Cancelled => {
                Err(ControlPlaneError::Conflict("callback_resume_not_completed").into())
            }
        }
    }

    async fn park_tool_round_attempt(
        &self,
        attempt: domain::FlowRunCallbackResumeAttemptRecord,
    ) -> Result<domain::FlowRunCallbackResumeAttemptRecord> {
        Ok(self
            .repository
            .park_published_callback_resume_attempt(attempt.id)
            .await?
            .unwrap_or(attempt))
    }

    async fn resume_existing_attempt(
        &self,
        actor: &super::api_keys::ApplicationApiKeyActor,
        callback_task: &domain::CallbackTaskRecord,
        attempt: domain::FlowRunCallbackResumeAttemptRecord,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<ResumePublishedCallbackResult> {
        ensure_existing_callback_resume_matches(callback_task, &attempt, command)?;
        let flow_run = self
            .repository
            .get_published_flow_run(attempt.flow_run_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("flow_run"))?;
        if !published_run_belongs_to_actor(&flow_run, actor.application_id, actor.api_key_id)
            || flow_run.created_by != actor.creator_user_id
        {
            return Err(
                ControlPlaneError::PermissionDenied("application_public_callback_resume").into(),
            );
        }
        let successor = if command.source == PublishedCallbackResumeSource::OpenAiResponses {
            self.repository
                .find_published_flow_run_by_idempotency_key(
                    actor.application_id,
                    Some(actor.api_key_id),
                    &recovery_key(callback_task.id, None),
                )
                .await?
        } else {
            None
        };
        if successor.is_some() {
            let recovery_callback =
                inference_recovery::load_owned_evidence(&self.repository, actor, callback_task)
                    .await?;
            inference_recovery::validate_reissue_context(&flow_run, &recovery_callback, command)?;
        }
        // This is the callback duplicate result, not a new Responses admission.
        // If an attached successor fails meanwhile, retain its terminal result;
        // the next create is classified by prepare_callback_resume_for_actor.
        let mut run = self
            .native_result_for_flow_run(successor.as_ref().unwrap_or(&flow_run))
            .await?;
        if successor.is_some() {
            run.metadata["native_inference_recovery_replay"] = json!(true);
            run.metadata["response_round_id"] = json!(run.id);
        }
        Ok(ResumePublishedCallbackResult { run, attempt })
    }

    async fn resolve_resume_context_for_actor(
        &self,
        actor: super::api_keys::ApplicationApiKeyActor,
        command: &ResumePublishedCallbackCommand,
    ) -> Result<PublishedCallbackResumeContext> {
        let callback_task_id = match &command.target {
            PublishedCallbackResumeTarget::FlowRun {
                callback_task_id, ..
            }
            | PublishedCallbackResumeTarget::CallbackTask { callback_task_id } => *callback_task_id,
        };
        let callback_task = self
            .repository
            .get_published_callback_task(callback_task_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("callback_task"))?;
        if let PublishedCallbackResumeTarget::FlowRun { flow_run_id, .. } = &command.target {
            if callback_task.flow_run_id != *flow_run_id {
                return Err(ControlPlaneError::PermissionDenied("callback_task_flow_run").into());
            }
        }
        let flow_run = self
            .repository
            .get_published_flow_run(callback_task.flow_run_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("flow_run"))?;
        if !published_run_belongs_to_actor(&flow_run, actor.application_id, actor.api_key_id)
            || flow_run.created_by != actor.creator_user_id
        {
            return Err(
                ControlPlaneError::PermissionDenied("application_public_callback_resume").into(),
            );
        }
        // Responses must bind the policy to the exact grant payload and owner below.
        if command.response_payload.get("chat_tool_policy").is_some() {
            if !command.has_chat_tool_policy() || command.native_transport.is_some() {
                return Err(ControlPlaneError::PermissionDenied(
                    "chat_tool_policy_requires_chat_ingress",
                )
                .into());
            }
            super::callback_tool_ids::verify_external_tool_round(
                &callback_task,
                &command.response_payload["tool_results"],
                "chat_callback_round_invalid",
                "chat_callback_call_set_mismatch",
            )?;
        }
        if let Some(grant) = &command.anthropic_continuation {
            if command.source != PublishedCallbackResumeSource::AnthropicMessages
                || command.native_transport.is_some()
                || command.responses_continuation.is_some()
            {
                return Err(ControlPlaneError::Conflict(
                    "anthropic_continuation_transport_mismatch",
                )
                .into());
            }
            grant.validate(
                actor.application_id,
                actor.creator_user_id,
                callback_task.id,
                &command.response_payload,
            )?;
            grant.validate_api_key(actor.api_key_id)?;
        } else if command
            .response_payload
            .get("anthropic_continuation")
            .is_some()
        {
            return Err(ControlPlaneError::PermissionDenied(
                "anthropic_continuation_requires_verified_ingress",
            )
            .into());
        }
        if let Some(grant) = &command.responses_continuation {
            if command.source != PublishedCallbackResumeSource::OpenAiResponses
                || command.native_transport.is_some()
            {
                return Err(ControlPlaneError::Conflict(
                    "responses_continuation_transport_mismatch",
                )
                .into());
            }
            grant.validate(
                actor.application_id,
                actor.creator_user_id,
                callback_task.id,
                &command.response_payload,
            )?;
            grant.validate_api_key(actor.api_key_id)?;
        } else if command
            .response_payload
            .get("responses_continuation")
            .is_some()
        {
            return Err(ControlPlaneError::PermissionDenied(
                "responses_continuation_requires_verified_ingress",
            )
            .into());
        }
        Ok(PublishedCallbackResumeContext {
            actor,
            callback_task,
            flow_run,
        })
    }

    async fn native_result_for_flow_run(
        &self,
        flow_run: &domain::FlowRunRecord,
    ) -> Result<NativeRunResult> {
        let initial_run = super::run_service::native_result_from_flow_run(
            flow_run,
            durable_metadata_from_flow_run(flow_run),
        );
        let Some(stream_state) = self
            .repository
            .get_published_run_stream_state(flow_run.application_id, flow_run.id)
            .await?
        else {
            return Ok(initial_run);
        };
        Ok(super::run_service::native_result_from_run_stream_state(
            &initial_run,
            &stream_state,
        ))
    }

    async fn append_resume_event(
        &self,
        flow_run_id: Uuid,
        node_run_id: Option<Uuid>,
        event_type: &str,
        payload: Value,
    ) -> Result<()> {
        self.repository
            .append_published_run_event(&crate::ports::AppendRunEventInput {
                flow_run_id,
                node_run_id,
                event_type: event_type.to_string(),
                payload,
            })
            .await?;
        Ok(())
    }

    fn api_key_service(&self) -> ApplicationApiKeyService<R> {
        let service = ApplicationApiKeyService::new(self.repository.clone());
        match &self.last_used_cache {
            Some(cache) => service.with_last_used_cache(cache.clone()),
            None => service,
        }
    }
}

fn ensure_existing_callback_resume_matches(
    callback_task: &domain::CallbackTaskRecord,
    attempt: &domain::FlowRunCallbackResumeAttemptRecord,
    command: &ResumePublishedCallbackCommand,
) -> Result<()> {
    if !domain::orchestration::callback_resume_payloads_match(
        &attempt.response_payload,
        &command.response_payload,
    ) {
        return Err(ControlPlaneError::Conflict("callback_resume_payload_conflict").into());
    }
    if attempt.source != command.source.as_str() {
        return Err(ControlPlaneError::Conflict("callback_resume_source_conflict").into());
    }
    if command.has_explicit_continuation()
        && matches!(
            attempt.status,
            domain::FlowRunCallbackResumeAttemptStatus::Processing
                | domain::FlowRunCallbackResumeAttemptStatus::Received
        )
    {
        return Ok(());
    }
    let replayable_terminal = matches!(
        attempt.status,
        domain::FlowRunCallbackResumeAttemptStatus::Succeeded
            | domain::FlowRunCallbackResumeAttemptStatus::Failed
            | domain::FlowRunCallbackResumeAttemptStatus::Cancelled
    );
    if !replayable_terminal {
        return Err(ControlPlaneError::Conflict("callback_resume_not_completed").into());
    }
    if callback_task.status != domain::CallbackTaskStatus::Completed {
        return Err(ControlPlaneError::Conflict("callback_task_not_completed").into());
    }
    Ok(())
}

fn callback_failure_allows_new_turn(flow_run: &domain::FlowRunRecord) -> bool {
    if flow_run.status != domain::FlowRunStatus::Failed {
        return false;
    }
    let Some(error) = flow_run.error_payload.as_ref() else {
        return false;
    };
    if error
        .get("failed_after_first_token")
        .and_then(Value::as_bool)
        != Some(false)
    {
        return false;
    }
    let error_code = error
        .get("error_code")
        .or_else(|| error.get("code"))
        .and_then(Value::as_str)
        .unwrap_or("runtime_error");
    if matches!(
        error_code,
        "auth_failed"
            | "model_not_found"
            | "provider_affinity_mismatch"
            | "provider_transport_unavailable"
    ) {
        return false;
    }
    if matches!(error_code, "rate_limited" | "endpoint_unreachable") {
        return true;
    }
    provider_failure_status(error).is_some_and(|status| status == 429 || status >= 500)
}

fn provider_failure_status(error: &Value) -> Option<u16> {
    error
        .get("status_code")
        .and_then(Value::as_u64)
        .or_else(|| {
            error
                .get("provider_details")
                .and_then(|details| details.get("status"))
                .and_then(Value::as_u64)
        })
        .and_then(|status| u16::try_from(status).ok())
        .filter(|status| (100..=599).contains(status))
}

#[async_trait]
pub trait ApplicationPublishedCallbackConsumer: Send + Sync {
    /// Only a consumer with access to the waiting checkpoint can verify the effective choice.
    async fn verify_chat_tool_choice(
        &self,
        _application_id: Uuid,
        _task_id: Uuid,
        _policy: &Value,
    ) -> Result<()> {
        Err(ControlPlaneError::InvalidInput("tool_choice").into())
    }

    async fn complete_published_callback(
        &self,
        input: CompletePublishedCallbackInput,
    ) -> Result<domain::FlowRunRecord>;
}

#[async_trait]
impl<R, H> ApplicationPublishedCallbackConsumer for OrchestrationRuntimeService<R, H>
where
    R: crate::ports::BillingRepository
        + ApplicationRepository
        + crate::ports::FileManagementRepository
        + crate::ports::FlowRepository
        + OrchestrationRuntimeRepository
        + crate::ports::ModelDefinitionRepository
        + crate::ports::ModelProviderRepository
        + crate::ports::NodeContributionRepository
        + crate::ports::PluginRepository
        + Clone
        + Send
        + Sync
        + 'static,
    H: ProviderRuntimePort + crate::capability_plugin_runtime::CapabilityPluginRuntimePort + Clone,
{
    async fn verify_chat_tool_choice(
        &self,
        application_id: Uuid,
        task_id: Uuid,
        policy: &Value,
    ) -> Result<()> {
        self.check_waiting_chat_choice(application_id, task_id, policy)
            .await
    }

    async fn complete_published_callback(
        &self,
        input: CompletePublishedCallbackInput,
    ) -> Result<domain::FlowRunRecord> {
        self.complete_callback_task_run(CompleteCallbackTaskCommand {
            anthropic_continuation: input.anthropic_continuation,
            responses_continuation: input.responses_continuation,
            transport_connection_scope: input.transport_connection_scope,
            observation_context: input.observation_context,
            native_transport: input.native_transport,
            actor_user_id: input.actor_user_id,
            application_id: input.application_id,
            callback_task_id: input.callback_task_id,
            response_payload: input.response_payload,
        })
        .await
    }
}

fn ensure_callback_is_consumable(
    flow_run: &domain::FlowRunRecord,
    callback_task: &domain::CallbackTaskRecord,
    response_payload: &Value,
) -> Result<()> {
    if flow_run.status != domain::FlowRunStatus::WaitingCallback {
        return Err(ControlPlaneError::Conflict("flow_run_not_waiting_callback").into());
    }
    if callback_task.status != domain::CallbackTaskStatus::Pending {
        return Err(ControlPlaneError::Conflict("callback_task_not_pending").into());
    }
    let _ = response_payload;
    Ok(())
}

fn published_run_belongs_to_actor(
    flow_run: &domain::FlowRunRecord,
    application_id: Uuid,
    api_key_id: Uuid,
) -> bool {
    flow_run.run_mode == domain::FlowRunMode::PublishedApiRun
        && flow_run.application_id == application_id
        && flow_run.api_key_id == Some(api_key_id)
}
