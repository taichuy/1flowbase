use super::*;

pub(crate) enum PreparedCallbackTask {
    Execution(Box<PreparedCallbackExecution>),
    NoExecution(Box<domain::FlowRunRecord>),
}

/// Frozen callback execution inputs. Claim acquisition is complete; execution never reclaims.
pub(crate) struct PreparedCallbackExecution {
    command: CompleteCallbackTaskCommand,
    responses_round: Option<(Uuid, Value)>,
    actor: domain::ActorContext,
    application: domain::ApplicationRecord,
    callback_task: domain::CallbackTaskRecord,
    checkpoint: domain::CheckpointRecord,
    flow_run: domain::FlowRunRecord,
    waiting_node: CallbackResumeWaitingNode,
    base_started_at: OffsetDateTime,
    compiled_plan: orchestration_runtime::compiled_plan::CompiledPlan,
    claim: ResumeClaimRecord,
}

impl PreparedCallbackExecution {
    pub(crate) fn claim(&self) -> &ResumeClaimRecord {
        &self.claim
    }
    pub(crate) fn renew_input(&self) -> RenewResumeClaimInput {
        RenewResumeClaimInput {
            claim_id: self.claim.id,
            claim_token: self.claim.claim_token,
            expected_generation: self.claim.generation,
        }
    }
}

impl<R, H> OrchestrationRuntimeService<R, H>
where
    R: ApplicationRepository
        + FlowRepository
        + OrchestrationRuntimeRepository
        + ModelDefinitionRepository
        + ModelProviderRepository
        + NodeContributionRepository
        + PluginRepository
        + Clone
        + Send
        + Sync
        + 'static,
    H: ProviderRuntimePort + CapabilityPluginRuntimePort + Clone,
{
    pub async fn complete_callback_task(
        &self,
        command: CompleteCallbackTaskCommand,
    ) -> Result<domain::ApplicationRunDetail>
    where
        R: crate::ports::BillingRepository + crate::ports::FileManagementRepository,
    {
        let application_id = command.application_id;
        let flow_run = self
            .complete_callback_for_entry(
                command,
                RunEntry::Console(ApplicationOperation::CompleteCallbackTask),
            )
            .await?;
        self.repository
            .get_application_run_detail(application_id, flow_run.id)
            .await?
            .ok_or_else(|| anyhow!("flow run detail not found"))
    }

    pub(crate) async fn complete_callback_task_run(
        &self,
        command: CompleteCallbackTaskCommand,
    ) -> Result<domain::FlowRunRecord>
    where
        R: crate::ports::BillingRepository + crate::ports::FileManagementRepository,
    {
        self.complete_callback_for_entry(command, RunEntry::PublishedCallback)
            .await
    }

    async fn complete_callback_for_entry(
        &self,
        command: CompleteCallbackTaskCommand,
        entry: RunEntry,
    ) -> Result<domain::FlowRunRecord>
    where
        R: crate::ports::BillingRepository + crate::ports::FileManagementRepository,
    {
        match self
            .prepare_callback_for_entry(command, None, entry)
            .await?
        {
            PreparedCallbackTask::NoExecution(run) => Ok(*run),
            PreparedCallbackTask::Execution(prepared) => {
                let renew = prepared.renew_input();
                run_with_resume_claim_heartbeat(
                    // Keep the execution state out of the heartbeat and its callers'
                    // inline futures; Console resumes run on ordinary Tokio worker stacks.
                    Box::pin(self.execute_prepared_callback_task(*prepared)),
                    || self.repository.renew_resume_claim(&renew),
                    std::time::Duration::from_secs(60),
                )
                .await
            }
        }
    }

    pub(crate) async fn prepare_callback_task_execution(
        &self,
        command: CompleteCallbackTaskCommand,
        admission: Option<&crate::ports::CallbackResumeAdmissionFence>,
    ) -> Result<PreparedCallbackTask>
    where
        R: crate::ports::BillingRepository + crate::ports::FileManagementRepository,
    {
        self.prepare_callback_for_entry(command, admission, RunEntry::PublishedCallback)
            .await
    }

    async fn prepare_callback_for_entry(
        &self,
        mut command: CompleteCallbackTaskCommand,
        admission: Option<&crate::ports::CallbackResumeAdmissionFence>,
        entry: RunEntry,
    ) -> Result<PreparedCallbackTask>
    where
        R: crate::ports::BillingRepository + crate::ports::FileManagementRepository,
    {
        // Only the host's reserved Chat ingress can attach a policy. The reservation
        // checked source, actor, task and the complete payload before reaching us.
        let chat_tool_policy = command.response_payload.get("chat_tool_policy");
        if chat_tool_policy.is_some() && admission.is_none() {
            return Err(ControlPlaneError::PermissionDenied(
                "chat_tool_policy_requires_chat_ingress",
            )
            .into());
        }
        if let Some(grant) = &command.anthropic_continuation {
            grant.validate(
                command.application_id,
                command.actor_user_id,
                command.callback_task_id,
                &command.response_payload,
            )?;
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
            grant.validate(
                command.application_id,
                command.actor_user_id,
                command.callback_task_id,
                &command.response_payload,
            )?;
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
        let responses_round = command
            .responses_continuation
            .as_ref()
            .map(|grant| (command.callback_task_id, grant.input_history().clone()));
        let context = self
            .load_application_run_context(command.actor_user_id, command.application_id, entry)
            .await?;
        let ApplicationRunContext { actor, application } = context;
        let resume_context = self
            .repository
            .get_callback_resume_context(command.application_id, command.callback_task_id)
            .await?;
        let resume_context = match resume_context {
            Some(context) => context,
            None => {
                if self
                    .repository
                    .get_callback_task(command.callback_task_id)
                    .await?
                    .is_some()
                {
                    return Err(anyhow!("flow run not found for callback task"));
                }
                return Err(ControlPlaneError::NotFound("callback_task").into());
            }
        };
        let pending_callback_task = &resume_context.callback_task;
        if pending_callback_task.callback_kind != "llm_tool_calls"
            && pending_callback_task.status != domain::CallbackTaskStatus::Pending
        {
            return Err(ControlPlaneError::Conflict("callback_task_not_pending").into());
        }
        if pending_callback_task.callback_kind == "data_model_side_effect_confirmation" {
            let confirmation_payload = pending_callback_task
                .external_ref_payload
                .as_ref()
                .unwrap_or(&pending_callback_task.request_payload);
            ensure_data_model_side_effect_confirmation_approved(&command.response_payload)?;
            ensure_data_model_side_effect_confirmation_metadata(&actor, confirmation_payload)?;
        }
        let checkpoint = resume_context.checkpoint;
        let flow_run = resume_context.flow_run;
        let waiting_node = resume_context.waiting_node;
        let base_started_at = resume_context.next_node_started_at;
        let prepared_plan = if admission.is_some() {
            Some(
                self.prepare_callback_compiled_plan(&flow_run, &waiting_node)
                    .await?,
            )
        } else {
            None
        };
        if admission.is_some() && pending_callback_task.callback_kind != "llm_tool_calls" {
            return Err(ControlPlaneError::InvalidInput("prepared_callback_kind").into());
        }
        let committed_tool_round = if pending_callback_task.callback_kind == "llm_tool_calls" {
            let results = command
                .response_payload
                .get("tool_results")
                .and_then(Value::as_array)
                .ok_or(ControlPlaneError::InvalidInput("tool_results"))?
                .iter()
                .cloned()
                .map(|payload| {
                    ToolCallbackResultInput::from_payload(payload)
                        .map_err(|_| ControlPlaneError::InvalidInput("tool_results"))
                })
                .collect::<std::result::Result<Vec<_>, _>>()?;
            if results.is_empty() {
                return Err(ControlPlaneError::InvalidInput("tool_results").into());
            }
            let input = CommitToolCallbackResultsInput {
                chat_tool_policy: chat_tool_policy.cloned(),
                anthropic_continuation: command
                    .anthropic_continuation
                    .as_ref()
                    .map(|grant| grant.continuation().clone()),
                responses_continuation: command
                    .responses_continuation
                    .as_ref()
                    .map(|grant| {
                        serde_json::from_value(grant.payload()["responses_continuation"].clone())
                    })
                    .transpose()?,
                scope_id: application.workspace_id,
                application_id: command.application_id,
                flow_run_id: flow_run.id,
                checkpoint_id: checkpoint.id,
                callback_task_id: command.callback_task_id,
                results,
            };
            let committed = match admission {
                Some(fence) => {
                    self.repository
                        .commit_tool_callback_results_with_admission(&input, fence)
                        .await?
                }
                None => self.repository.commit_tool_callback_results(&input).await?,
            };
            let committed = if committed.disposition == ToolCallbackRoundDisposition::Completed
                && (chat_tool_policy.is_some()
                    || command.responses_continuation.is_some()
                    || command.anthropic_continuation.is_some()
                    || command.native_transport.is_some())
            {
                let stored = committed
                    .callback_task
                    .response_payload
                    .clone()
                    .ok_or_else(|| anyhow!("tool callback receipt missing"))?;
                let input = AcquireResumeClaimInput {
                    scope_id: application.workspace_id,
                    application_id: command.application_id,
                    flow_run_id: flow_run.id,
                    checkpoint_id: committed
                        .claim
                        .as_ref()
                        .ok_or_else(|| anyhow!("tool callback claim missing"))?
                        .checkpoint_id,
                    callback_task_id: Some(command.callback_task_id),
                    kind: ResumeClaimKind::Callback,
                    request_payload: stored,
                };
                let acquired = match admission {
                    Some(fence) => {
                        self.repository
                            .acquire_resume_claim_with_admission(&input, fence)
                            .await?
                    }
                    None => self.repository.acquire_resume_claim(&input).await?,
                };
                match acquired.disposition {
                    ResumeClaimDisposition::Completed => {
                        return Ok(PreparedCallbackTask::NoExecution(Box::new(flow_run)));
                    }
                    ResumeClaimDisposition::InProgress => {
                        return Err(ControlPlaneError::Conflict(
                            "callback_resume_already_admitted",
                        )
                        .into());
                    }
                    ResumeClaimDisposition::Acquired => CommitToolCallbackResultsOutput {
                        callback_task: committed.callback_task,
                        claim: Some(acquired.claim),
                        disposition: ToolCallbackRoundDisposition::Acquired,
                    },
                }
            } else {
                committed
            };
            if committed.disposition != ToolCallbackRoundDisposition::Acquired {
                return Ok(PreparedCallbackTask::NoExecution(Box::new(flow_run)));
            }
            let claim = committed
                .claim
                .ok_or_else(|| anyhow!("acquired tool callback round is missing resume claim"))?;
            let response_payload = committed
                .callback_task
                .response_payload
                .clone()
                .ok_or_else(|| anyhow!("completed tool callback round is missing response"))?;
            Some((committed.callback_task, claim, response_payload))
        } else {
            None
        };
        let compiled_plan = match prepared_plan {
            Some(plan) => plan,
            None => {
                self.prepare_callback_compiled_plan(&flow_run, &waiting_node)
                    .await?
            }
        };
        let (callback_task, claim) =
            if let Some((callback_task, claim, response_payload)) = committed_tool_round {
                command.response_payload = response_payload;
                (callback_task, claim)
            } else {
                let claim = self
                    .repository
                    .acquire_resume_claim(&AcquireResumeClaimInput {
                        scope_id: application.workspace_id,
                        application_id: command.application_id,
                        flow_run_id: flow_run.id,
                        checkpoint_id: checkpoint.id,
                        callback_task_id: Some(command.callback_task_id),
                        kind: ResumeClaimKind::Callback,
                        request_payload: command.response_payload.clone(),
                    })
                    .await?;
                if claim.disposition != ResumeClaimDisposition::Acquired {
                    return Ok(PreparedCallbackTask::NoExecution(Box::new(flow_run)));
                }
                let callback_task = self
                    .repository
                    .complete_callback_task(&CompleteCallbackTaskInput {
                        callback_task_id: command.callback_task_id,
                        response_payload: command.response_payload.clone(),
                        completed_at: OffsetDateTime::now_utc(),
                    })
                    .await?;
                (callback_task, claim.claim)
            };
        Ok(PreparedCallbackTask::Execution(Box::new(
            PreparedCallbackExecution {
                command,
                responses_round,
                actor,
                application,
                callback_task,
                checkpoint,
                flow_run,
                waiting_node,
                base_started_at,
                compiled_plan,
                claim,
            },
        )))
    }

    pub(crate) async fn check_waiting_chat_choice(
        &self,
        application_id: Uuid,
        task_id: Uuid,
        name: Option<&str>,
    ) -> Result<()> {
        let context = self
            .repository
            .get_callback_resume_context(application_id, task_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("callback_task"))?;
        let plan = self
            .prepare_callback_compiled_plan(&context.flow_run, &context.waiting_node)
            .await?;
        let node_id = checkpoint_node_id(&context.checkpoint)?;
        let node = plan
            .nodes
            .get(&node_id)
            .ok_or(ControlPlaneError::Conflict("chat_callback_round_invalid"))?;
        let snapshot = checkpoint_snapshot_from_record_with_context(
            &self.repository,
            &context.checkpoint,
            context.flow_run.id,
        )
        .await?;
        let scope = live_debug_run::container::waiting_execution_id(
            &self.repository,
            context.flow_run.id,
            &snapshot,
            &node_id,
            Some(context.callback_task.node_run_id),
        )
        .await?;
        let pool = live_debug_run::container::waiting_variable_pool(&snapshot, scope)?;
        if !orchestration_runtime::execution_engine::inherited_chat_choice_allowed(
            &plan, node, pool, name,
        ) {
            return Err(ControlPlaneError::InvalidInput("tool_choice").into());
        }
        Ok(())
    }

    async fn prepare_callback_compiled_plan(
        &self,
        flow_run: &domain::FlowRunRecord,
        waiting_node: &CallbackResumeWaitingNode,
    ) -> Result<orchestration_runtime::compiled_plan::CompiledPlan> {
        let compiled_plan_id = flow_run
            .compiled_plan_id
            .ok_or_else(|| anyhow!("flow run compiled plan is not attached"))?;
        let compiled_record = self
            .load_frozen_compiled_plan(compiled_plan_id)
            .await?
            .ok_or_else(|| anyhow!("compiled plan not found"))?;
        let compiled_plan: orchestration_runtime::compiled_plan::CompiledPlan =
            serde_json::from_value(compiled_record.plan.clone())?;
        ensure_compiled_plan_runnable(&compiled_plan)?;
        ensure_flow_run_transition(
            flow_run.status,
            domain::FlowRunStatus::WaitingCallback,
            "complete_callback_task",
        )?;
        ensure_node_run_transition(
            waiting_node.status,
            domain::NodeRunStatus::WaitingCallback,
            "complete_callback_task",
        )?;
        Ok(compiled_plan)
    }

    pub(crate) async fn execute_prepared_callback_task(
        &self,
        prepared: PreparedCallbackExecution,
    ) -> Result<domain::FlowRunRecord>
    where
        R: crate::ports::BillingRepository + crate::ports::FileManagementRepository,
    {
        let renew_input = prepared.renew_input();
        let PreparedCallbackExecution {
            command,
            responses_round,
            actor,
            application,
            callback_task,
            checkpoint,
            flow_run,
            waiting_node,
            base_started_at,
            compiled_plan,
            claim,
        } = prepared;
        // Preparation already selected the exclusive resume claim; losing requests must
        // never open or close the winning producer's generation.
        let mut communication_events = None;
        let result = async {
            communication_events = self
                .begin_communication_events(&flow_run, Some(application.workspace_id))
                .await?;
            if callback_task.callback_kind == "data_model_side_effect_confirmation" {
                self.complete_data_model_side_effect_callback(
                    command,
                    &actor,
                    &callback_task,
                    &waiting_node,
                    base_started_at,
                    &application,
                    &checkpoint,
                    &flow_run,
                    &compiled_plan,
                    &claim,
                )
                .await
            } else {
                async {
                    let snapshot = checkpoint_snapshot_from_record_with_context(
                        &self.repository,
                        &checkpoint,
                        flow_run.id,
                    )
                    .await?;
                    let waiting_node_id = checkpoint_node_id(&checkpoint)?;
                    let execution = Box::pin(
                        self.resume_execution_segment(ResumeExecutionSegmentInput {
                            transport_connection_scope: command.transport_connection_scope.clone(),
                            observation_context: command.observation_context.clone(),
                            resumed_node_run: command
                                .native_transport
                                .as_ref()
                                .map(|_| waiting_node.clone()),
                            native_transport: command.native_transport.clone(),
                            response_round_id: Some(callback_task.id),
                            resume_claim_id: claim.id,
                            resume_claim_owner: Some(renew_input.clone()),
                            actor: &actor,
                            application: &application,
                            flow_run: &flow_run,
                            compiled_plan: &compiled_plan,
                            snapshot: &snapshot,
                            waiting_node_id: &waiting_node_id,
                            waiting_node_run_id: Some(callback_task.node_run_id),
                            // Read the committed Chat policy, never arbitrary human or node payloads.
                            tool_context: if let Some(grant) = &command.anthropic_continuation {
                                Some(AdmittedToolContext::Anthropic(grant.continuation()))
                            } else if callback_task.callback_kind == "llm_tool_calls" {
                                command
                                    .response_payload
                                    .get("chat_tool_policy")
                                    .map(AdmittedToolContext::Chat)
                            } else {
                                None
                            },
                            resume_payload: &command.response_payload,
                        }),
                    )
                    .await?;
                    let waiting_node_output_payload =
                        if callback_task.callback_kind == "llm_tool_calls" {
                            waiting_node.output_payload.clone()
                        } else {
                            callback_task.response_payload.clone().ok_or_else(|| {
                                anyhow!("completed callback task is missing response payload")
                            })?
                        };

                    self.persist_flow_debug_outcome_record(PersistFlowDebugOutcomeInput {
                        responses_round: responses_round.clone(),
                        scope_id: application.workspace_id,
                        application_name: &application.name,
                        task_queue: self.provider_request_log_queue.as_ref(),
                        application_id: command.application_id,
                        flow_run: &flow_run,
                        compiled_plan: Some(&compiled_plan),
                        outcome: &execution.outcome,
                        prepared_node_runs: Some(&execution.prepared_node_runs),
                        answer_presentation: execution.answer_presentation.as_ref(),
                        trigger_event_type: "flow_run_resumed",
                        trigger_event_payload: json!({
                            "callback_task_id": callback_task.id,
                            "response_payload": command.response_payload,
                        }),
                        base_started_at,
                        waiting_node_resume: command.native_transport.is_none().then(|| {
                            WaitingNodeResumeUpdate {
                                node_run_id: callback_task.node_run_id,
                                from_status: waiting_node.status,
                                output_payload: waiting_node_output_payload,
                                metrics_payload: json!({
                                    "resumed": true,
                                    "callback_kind": callback_task.callback_kind,
                                }),
                                debug_payload: json!({
                                    "callback_task_id": callback_task.id,
                                    "callback_kind": callback_task.callback_kind,
                                }),
                            }
                        }),
                        resume_claim_id: Some(claim.id),
                        resume_claim_token: Some(claim.claim_token),
                        tool_delivery_events: execution.tool_delivery_events.clone(),
                    })
                    .await
                }
                .await
            }
        }
        .await;
        self.repository
            .finish_resume_claim(&FinishResumeClaimInput {
                claim_id: claim.id,
                claim_token: claim.claim_token,
                expected_generation: claim.generation,
                status: if result.is_ok() {
                    ResumeClaimStatus::Succeeded
                } else {
                    ResumeClaimStatus::Failed
                },
                error_payload: result
                    .as_ref()
                    .err()
                    .map(|error| json!({ "message": error.to_string() })),
                completed_at: OffsetDateTime::now_utc(),
            })
            .await?;
        if result.is_ok() {
            if let Err(error) = self
                .provider_transport_store
                .delete_continuation(crate::ports::ProviderContinuationSlotId::for_resume_claim(
                    flow_run.id,
                    claim.id,
                ))
                .await
            {
                tracing::warn!(flow_run_id = %flow_run.id, error = %error, "resume claim continuation cleanup failed");
            }
        }
        if let Some(events) = communication_events {
            events.finish().await;
        }
        result
    }

    #[allow(clippy::too_many_arguments)]
    async fn complete_data_model_side_effect_callback(
        &self,
        command: CompleteCallbackTaskCommand,
        actor: &domain::ActorContext,
        callback_task: &domain::CallbackTaskRecord,
        waiting_node: &CallbackResumeWaitingNode,
        base_started_at: OffsetDateTime,
        application: &domain::ApplicationRecord,
        checkpoint: &domain::CheckpointRecord,
        flow_run: &domain::FlowRunRecord,
        compiled_plan: &orchestration_runtime::compiled_plan::CompiledPlan,
        resume_claim: &ResumeClaimRecord,
    ) -> Result<domain::FlowRunRecord>
    where
        R: crate::ports::BillingRepository + crate::ports::FileManagementRepository,
    {
        let waiting_node_id = checkpoint_node_id(checkpoint)?;
        let node = compiled_plan
            .nodes
            .get(&waiting_node_id)
            .ok_or_else(|| anyhow!("waiting data_model node not found in compiled plan"))?;
        let confirmation_payload = callback_task
            .external_ref_payload
            .as_ref()
            .unwrap_or(&callback_task.request_payload);
        let execution = data_model_runtime::execute_confirmed_data_model_side_effect(
            self.repository.clone(),
            self.runtime_engine.clone(),
            actor,
            node,
            &data_model_runtime::DataModelRunContext {
                workspace_id: application.workspace_id,
                application_id: command.application_id,
                draft_id: flow_run.draft_id,
                flow_run_id: flow_run.id,
                node_run_id: callback_task.node_run_id,
            },
            confirmation_payload,
        )
        .await;

        if let Some(error_payload) = execution.error_payload.clone() {
            ensure_node_run_transition(
                waiting_node.status,
                domain::NodeRunStatus::Failed,
                "complete_data_model_side_effect_callback",
            )?;
            self.repository
                .update_node_run(&UpdateNodeRunInput {
                    node_run_id: callback_task.node_run_id,
                    status: domain::NodeRunStatus::Failed,
                    output_payload: json!({}),
                    error_payload: Some(error_payload.clone()),
                    metrics_payload: execution.metrics_payload,
                    debug_payload: json!({
                        "callback_task_id": callback_task.id,
                        "callback_kind": callback_task.callback_kind,
                    }),
                    finished_at: Some(OffsetDateTime::now_utc()),
                })
                .await?;
            ensure_flow_run_transition(
                flow_run.status,
                domain::FlowRunStatus::Failed,
                "complete_data_model_side_effect_callback",
            )?;
            let terminal_event =
                debug_stream_events::flow_failed(flow_run.id, error_payload.clone());
            let receipt = self
                .repository
                .commit_flow_run_terminal(&CommitFlowRunTerminalInput {
                    flow_run_id: flow_run.id,
                    expected_status: flow_run.status,
                    require_initial_execution: false,
                    tool_delivery_events: Vec::new(),
                    result: CommitFlowRunTerminalResult::Failed {
                        output_payload: flow_run.output_payload.clone(),
                        error_payload: error_payload.clone(),
                    },
                    flow_run_event_payload: error_payload,
                    terminal_event_payload: terminal_event.payload,
                    finished_at: OffsetDateTime::now_utc(),
                })
                .await?;
            let failed_flow_run = match stream_terminal_recovery::resolve_terminal_commit(
                &self.repository,
                command.application_id,
                flow_run.id,
                receipt,
            )
            .await?
            {
                stream_terminal_recovery::TerminalCommitResolution::Winner(flow_run)
                | stream_terminal_recovery::TerminalCommitResolution::Loser(flow_run) => flow_run,
            };
            live_debug_run::project_committed_terminal(self, &failed_flow_run).await;
            return Ok(failed_flow_run);
        }

        let snapshot =
            checkpoint_snapshot_from_record_with_context(&self.repository, checkpoint, flow_run.id)
                .await?;
        let resumed_execution = self
            .resume_execution_segment(ResumeExecutionSegmentInput {
                transport_connection_scope: command.transport_connection_scope.clone(),
                observation_context: command.observation_context.clone(),
                resumed_node_run: command
                    .native_transport
                    .as_ref()
                    .map(|_| waiting_node.clone()),
                native_transport: command.native_transport.clone(),
                response_round_id: Some(callback_task.id),
                resume_claim_id: resume_claim.id,
                resume_claim_owner: Some(RenewResumeClaimInput {
                    claim_id: resume_claim.id,
                    claim_token: resume_claim.claim_token,
                    expected_generation: resume_claim.generation,
                }),
                actor,
                application,
                flow_run,
                compiled_plan,
                snapshot: &snapshot,
                waiting_node_id: &waiting_node_id,
                waiting_node_run_id: Some(callback_task.node_run_id),
                tool_context: None,
                resume_payload: &execution.output_payload,
            })
            .await?;
        let side_effect_receipt = execution
            .metrics_payload
            .get("side_effect_receipt")
            .cloned()
            .unwrap_or(Value::Null);

        self.persist_flow_debug_outcome_record(PersistFlowDebugOutcomeInput {
            responses_round: None,
            scope_id: application.workspace_id,
            application_name: &application.name,
            task_queue: self.provider_request_log_queue.as_ref(),
            application_id: command.application_id,
            flow_run,
            compiled_plan: Some(compiled_plan),
            outcome: &resumed_execution.outcome,
            prepared_node_runs: Some(&resumed_execution.prepared_node_runs),
            answer_presentation: resumed_execution.answer_presentation.as_ref(),
            trigger_event_type: "data_model_side_effect_confirmed",
            trigger_event_payload: json!({
                "callback_task_id": callback_task.id,
                "response_payload": command.response_payload,
                "side_effect_receipt": side_effect_receipt,
            }),
            base_started_at,
            waiting_node_resume: Some(WaitingNodeResumeUpdate {
                node_run_id: callback_task.node_run_id,
                from_status: waiting_node.status,
                output_payload: persisted_node_output_payload(
                    &execution.output_payload,
                    &execution.metrics_payload,
                    None,
                    &json!({
                        "callback_task_id": callback_task.id,
                        "callback_kind": callback_task.callback_kind,
                        "confirmed": true,
                    }),
                ),
                metrics_payload: execution.metrics_payload,
                debug_payload: json!({
                    "callback_task_id": callback_task.id,
                    "callback_kind": callback_task.callback_kind,
                    "confirmed": true,
                }),
            }),
            resume_claim_id: Some(resume_claim.id),
            resume_claim_token: Some(resume_claim.claim_token),
            tool_delivery_events: Vec::new(),
        })
        .await
    }
}

pub(super) async fn run_with_resume_claim_heartbeat<T, E, R, F>(
    execution: E,
    mut renew: R,
    period: std::time::Duration,
) -> Result<T>
where
    E: Future<Output = Result<T>>,
    R: FnMut() -> F,
    F: Future<Output = Result<bool>>,
{
    let heartbeat = async {
        let mut ticks = tokio::time::interval(period);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            ticks.tick().await;
            if !renew().await? {
                return Err(ControlPlaneError::Conflict("resume_claim_not_owned").into());
            }
        }
    };
    tokio::pin!(execution, heartbeat);
    tokio::select! {
        biased;
        result = &mut execution => result,
        lease = &mut heartbeat => lease,
    }
}

#[cfg(test)]
mod resume_claim_heartbeat_tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    #[tokio::test]
    async fn active_resume_renews_until_execution_finishes() {
        let renewals = Arc::new(AtomicUsize::new(0));
        let observed = renewals.clone();
        let operation = async {
            tokio::time::timeout(std::time::Duration::from_secs(1), async {
                while observed.load(Ordering::SeqCst) < 3 {
                    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
                }
            })
            .await?;
            Ok(())
        };
        run_with_resume_claim_heartbeat(
            operation,
            || {
                let renewals = renewals.clone();
                async move {
                    renewals.fetch_add(1, Ordering::SeqCst);
                    Ok(true)
                }
            },
            std::time::Duration::from_millis(10),
        )
        .await
        .unwrap();
        assert!(renewals.load(Ordering::SeqCst) >= 3);
    }

    #[tokio::test]
    async fn lost_resume_claim_stops_its_execution() {
        let error = run_with_resume_claim_heartbeat(
            std::future::pending::<Result<()>>(),
            || async { Ok(false) },
            std::time::Duration::from_millis(10),
        )
        .await
        .unwrap_err();
        assert!(error.to_string().contains("resume_claim_not_owned"));
    }

    #[tokio::test]
    async fn blocked_renewal_does_not_block_execution_completion() {
        tokio::time::timeout(
            std::time::Duration::from_millis(100),
            run_with_resume_claim_heartbeat(
                async {
                    tokio::time::sleep(std::time::Duration::from_millis(10)).await;
                    Ok(())
                },
                std::future::pending::<Result<bool>>,
                std::time::Duration::from_millis(10),
            ),
        )
        .await
        .expect("execution must remain polled while renewal waits")
        .unwrap();
    }
}
