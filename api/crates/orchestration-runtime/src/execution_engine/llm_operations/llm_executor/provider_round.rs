use super::*;

// A transport failure needs an affirmative ledger decision. Lack of a first
// token is not proof that the provider never accepted the request.
fn is_transport_failure(error: &ProviderRuntimeError) -> bool {
    matches!(
        error.kind,
        ProviderRuntimeErrorKind::ProviderTransportUnavailable
            | ProviderRuntimeErrorKind::EndpointUnreachable
    )
}

// A bare invocation error (including a timeout) has no evidence of rejection.
// A returned upstream HTTP failure is distinct from a lost transport receipt.
fn known_upstream_failure(error: &ProviderRuntimeError) -> bool {
    error.kind == ProviderRuntimeErrorKind::ProviderUpstreamError
        && error
            .provider_details
            .as_ref()
            .and_then(|details| details.get("status_code").or_else(|| details.get("status")))
            .and_then(Value::as_u64)
            .is_some_and(|status| (500..=599).contains(&status))
}

// No envelope: no host billing, or the reservation was released before
// returning the error. With an envelope, require a completed observation
// without any settlement. This veto also applies to typed replay grants.
fn billing_allows_replay(fee: Option<&Value>, allow_missing_usage: bool) -> bool {
    let Some(fee) = fee else { return true };
    fee["charge_skipped"] == true
        && fee.get("billing_session_id") == Some(&Value::Null)
        && fee["usage_ledger_id"].is_string()
        && fee["cost_ledger_id"].is_string()
        && (fee["billing_status"] == "settled"
            || (allow_missing_usage
                && fee["billing_status"] == "reconciliation_failed"
                && fee["billing_error_code"] == "provider_usage_unavailable"))
}

// The host may have recorded an uncharged attempt without provider usage.
// Only a validated, lifecycle-only WebSocket retry can use that observation;
// a missing ledger, live reservation or failed settlement still vetoes replay.
fn precommit_ws_retry(receipt: &extension_contracts::ProviderRecoveryReceipt) -> bool {
    use extension_contracts::{
        CommitLevel, RecoveryDisposition, RecoveryReason, RecoveryTransport,
    };
    receipt.transport == RecoveryTransport::AiNativeWebSocket
        && receipt.commit_level == CommitLevel::LifecycleOnly
        && receipt.disposition == RecoveryDisposition::LogicalInvocationRetry
        && matches!(
            receipt.reason,
            RecoveryReason::BudgetExhausted | RecoveryReason::TransportDisconnected
        )
}

fn permits_missing_ws_usage(receipt: &AiNativeRecoveryReceipt) -> bool {
    receipt.decision == OuterReplayDecision::Retry
        && receipt
            .provider_inner_receipt
            .as_ref()
            .is_some_and(precommit_ws_retry)
}

#[derive(Clone)]
struct SelectedLlmInvocation {
    invocation: BuiltProviderInvocation,
    input_mode: RecoveryInputMode,
    // These projections belong to the first canonical input, before native selection may
    // remove canonical fields. Replaying must not derive them from a cleared native view.
    tool_prompt_transcript: LlmToolPromptTranscript,
    invocation_tools: Vec<Value>,
}

struct AutomaticTransportReplay {
    resolved: llm_route_preflight::ResolvedLlmRequestRuntime,
    selected: SelectedLlmInvocation,
}

impl SelectedLlmInvocation {
    fn rebuild_semantic(
        &mut self,
        state: &Map<String, Value>,
        route: &ResolvedProviderRoute,
    ) -> Option<ProviderGenerateTranslationReceipt> {
        if self.input_mode != RecoveryInputMode::SemanticMapped
            || state.get("history")?.as_array()? != &self.tool_prompt_transcript.messages
            || self.invocation.input.system != self.tool_prompt_transcript.system
        {
            return None;
        }
        let full = semantic_replay::materialize(
            &self.invocation.input,
            self.invocation.debug_context.pipeline(),
            state,
        )?;
        let projection = llm_route_preflight::preflight_llm_route_candidate(
            &route.runtime_capabilities,
            &full.required_capabilities,
            Some(&full),
        )
        .ok()??;
        self.invocation.debug_context.record_rebuild(&full);
        self.invocation.input = full;
        Some(projection.receipt)
    }
}

struct NativeReplayRecovery<'a, I: ProviderInvoker + ?Sized> {
    ledger: &'a mut AiNativeRecoveryLedger,
    callback: Option<&'a Map<String, Value>>,
    billing: Option<&'a Value>,
    invoker: &'a I,
    replay: &'a mut AutomaticTransportReplay,
    rebuild_attempted: &'a mut bool,
}

impl<I: ProviderInvoker + ?Sized> NativeReplayRecovery<'_, I> {
    // Both returned and streamed failures use the same receipt/budget/materialization gate.
    async fn decide(
        self,
        receipt: &std::result::Result<Option<extension_contracts::ProviderRecoveryReceipt>, String>,
        partition: ai_native_recovery::ProviderRetryPartition,
        now: i64,
        outer_attempt: u16,
        failed: bool,
    ) -> (ai_native_recovery::AiNativeRecoveryReceipt, bool) {
        let Self {
            ledger,
            callback,
            billing,
            invoker,
            replay,
            rebuild_attempted,
        } = self;
        let Ok(receipt) = receipt else {
            return (ledger.reject_invalid_receipt(outer_attempt), false);
        };
        let owner_loss = receipt.as_ref().is_some_and(|receipt| {
            receipt.reason == extension_contracts::RecoveryReason::ContinuationOwnerUnavailable
        });
        let materializable = failed
            && owner_loss
            && !*rebuild_attempted
            && replay.selected.input_mode == RecoveryInputMode::NativeOpaque
            && replay
                .selected
                .invocation
                .input
                .native_transport
                .as_ref()
                .is_some_and(|native| {
                    native.protocol == "openai_responses"
                        && native
                            .wire_body
                            .get("previous_response_id")
                            .is_some_and(|id| !id.is_null())
                });
        // Authorize precisely one transformation. Even a rejected replay must
        // leave configured retries unable to rebuild a new request from the cursor.
        let has_cursor = replay
            .selected
            .invocation
            .input
            .previous_response_id
            .is_some();
        let semantic = failed
            && !*rebuild_attempted
            && replay.selected.input_mode == RecoveryInputMode::SemanticMapped
            && !ledger.semantic_replay_blocked()
            && receipt.as_ref().is_some_and(|receipt| {
                // A local owner miss can prepare the first send. A disconnect or
                // inner exhaustion always consumes the node's existing budget.
                (precommit_ws_retry(receipt)
                    || (owner_loss
                        && receipt.transport
                            == extension_contracts::RecoveryTransport::AiNativeWebSocket))
                    && receipt
                        .validate_against(&ledger.provider_directive())
                        .is_ok()
                    && billing_allows_replay(billing, !owner_loss)
            });
        let rebuilt_projection = if semantic && has_cursor {
            callback.and_then(|state| {
                replay
                    .selected
                    .rebuild_semantic(state, replay.resolved.route.as_ref().ok()?)
            })
        } else {
            None
        };
        if rebuilt_projection.is_some() {
            ledger.select_input_representation(RecoveryInputMode::SemanticMapped, true);
        } else if owner_loss && !materializable {
            // A repeated owner failure cannot reopen generic opaque reconstruction.
            ledger.select_input_representation(replay.selected.input_mode, false);
        }
        // A failed rebuilt send can be resumed by an idempotent client request.
        // Never let an uncertain charge mint a durable successor grant.
        if (*rebuild_attempted
            || callback
                .is_some_and(|state| state.get("semantic_rebuild") == Some(&Value::Bool(true))))
            && replay.selected.input_mode == RecoveryInputMode::SemanticMapped
            && (!failed
                || !billing_allows_replay(
                    billing,
                    receipt.as_ref().is_some_and(precommit_ws_retry),
                ))
        {
            ledger.select_input_representation(RecoveryInputMode::SemanticMapped, false);
        }
        let preparation = receipt
            .as_ref()
            .filter(|_| materializable || rebuilt_projection.is_some())
            .and_then(|receipt| ledger.prepare_local_owner(receipt, now, outer_attempt));
        let mut decision = if let Some(preparation) = preparation {
            preparation
        } else if materializable {
            ai_native_recovery::decide_native_owner_replay_with_default_bucket(
                ledger,
                receipt.as_ref().expect("typed owner loss"),
                partition,
                now,
                outer_attempt,
            )
        } else {
            decide_outer_replay_with_default_bucket(
                ledger,
                receipt.as_ref(),
                partition,
                now,
                outer_attempt,
            )
        };
        if let Some(projection) = rebuilt_projection {
            ledger.select_input_representation(RecoveryInputMode::SemanticMapped, false);
            if decision.decision == OuterReplayDecision::Retry {
                *rebuild_attempted = true;
                replay.resolved.generate_projection_receipt = Some(projection);
                if unix_millis(OffsetDateTime::now_utc()) >= ledger.absolute_deadline_unix_ms() {
                    decision.decision = OuterReplayDecision::DeadlineExceeded;
                    decision.original_terminal_preserved = true;
                }
            }
        }
        if materializable && decision.decision == OuterReplayDecision::Retry {
            *rebuild_attempted = true;
            let mut input = replay.selected.invocation.input.clone();
            input.run_context.insert(
                "task_deadline_unix_ms".into(),
                json!(ledger.absolute_deadline_unix_ms()),
            );
            let rebuilt = invoker
                .materialize_native_continuation(
                    &replay.resolved.runtime,
                    replay
                        .resolved
                        .route
                        .as_ref()
                        .expect("selected frozen route"),
                    input,
                )
                .await;
            match rebuilt {
                Ok(Some(input))
                    if unix_millis(OffsetDateTime::now_utc())
                        < ledger.absolute_deadline_unix_ms() =>
                {
                    replay.selected.invocation.input = input;
                }
                _ => {
                    // No new send occurred. Preserve the provider's original error and actual debit.
                    decision.decision = OuterReplayDecision::NonReproducible;
                    decision.original_terminal_preserved = true;
                }
            }
        }
        // A mixed callback was already sent in full. Prove the same sealed
        // history before granting a later client request, without spending
        // another automatic retry or changing the selected representation.
        let full_reissue = semantic
            && !has_cursor
            && !owner_loss
            && decision.decision == OuterReplayDecision::AttemptBudgetExhausted
            && callback.is_some_and(|state| {
                semantic_replay::materialize(
                    &replay.selected.invocation.input,
                    replay.selected.invocation.debug_context.pipeline(),
                    state,
                )
                .is_some()
            });
        (decision, full_reissue)
    }
}

pub(crate) async fn execute_llm_node_provider_round<I>(
    plan: &CompiledPlan,
    node: &CompiledNode,
    resolved_inputs: &Map<String, Value>,
    rendered_templates: &Map<String, Value>,
    variable_pool: &Map<String, Value>,
    runtime_context: &ExecutionRuntimeContext,
    invoker: &I,
) -> Result<LlmNodeExecution>
where
    I: ProviderInvoker + ?Sized,
{
    let runtime = node.llm_runtime.as_ref().ok_or_else(|| {
        anyhow!(
            "compiled llm node is missing runtime metadata: {}",
            node.node_id
        )
    })?;
    if runtime_context.operation() == domain::AiNativeOperation::CountTokens {
        let attempt_runtimes =
            llm_request_runtimes(node, runtime, runtime_context, invoker).await?;
        let selected_runtime = attempt_runtimes
            .first()
            .ok_or_else(|| anyhow!("CountTokens LLM consumer has no selected runtime"))?;
        return execute_count_tokens_consumer(
            plan,
            node,
            selected_runtime,
            resolved_inputs,
            rendered_templates,
            variable_pool,
            runtime_context,
            invoker,
        )
        .await;
    }
    if matches!(
        runtime_context.operation(),
        domain::AiNativeOperation::Compact(_)
    ) {
        let attempt_runtimes =
            llm_request_runtimes(node, runtime, runtime_context, invoker).await?;
        let selected_runtime = attempt_runtimes
            .first()
            .ok_or_else(|| anyhow!("Compact LLM consumer has no selected runtime"))?;
        return execute_compact_consumer(
            plan,
            node,
            selected_runtime,
            resolved_inputs,
            rendered_templates,
            variable_pool,
            runtime_context,
            invoker,
        )
        .await;
    }
    let routing_probe = match build_provider_invocation(
        plan,
        node,
        runtime,
        resolved_inputs,
        rendered_templates,
        variable_pool,
        runtime_context,
        invoker,
    )
    .await
    {
        Ok(invocation) => invocation,
        Err(error_payload) => {
            return build_failed_llm_execution(
                node,
                runtime,
                error_payload,
                LlmFailureProjection::NoNodeOutput,
                None,
                build_llm_metrics_payload(
                    runtime,
                    ProviderUsage::default(),
                    Some(ProviderFinishReason::Error),
                    0,
                    Vec::new(),
                    None,
                    None,
                ),
                Vec::new(),
                LlmDebugInvocation {
                    messages: &[],
                    context: None,
                },
            );
        }
    };
    let required_capabilities = routing_probe.input.required_capabilities.clone();
    let communication_pool = if let Some(communication) = &runtime_context.communication {
        if communication.is_main(node).await {
            let transcript = llm_tool_prompt_transcript(
                node,
                variable_pool,
                &routing_probe.input,
                runtime_context,
            );
            Some(
                communication
                    .prepare_round(node, variable_pool, &transcript)
                    .await?,
            )
        } else {
            None
        }
    } else {
        None
    };
    let variable_pool = communication_pool.as_ref().unwrap_or(variable_pool);
    let routing_probe = if communication_pool.is_some() {
        build_provider_invocation(
            plan,
            node,
            runtime,
            resolved_inputs,
            rendered_templates,
            variable_pool,
            runtime_context,
            invoker,
        )
        .await
        .map_err(|_| anyhow!("communication_prompt_invalid"))?
    } else {
        routing_probe
    };
    let required_capabilities = if communication_pool.is_some() {
        routing_probe.input.required_capabilities.clone()
    } else {
        required_capabilities
    };
    let callback = pending_llm_tool_callback_state(variable_pool, &node.node_id);
    let semantic_successor =
        callback.and_then(|state| state.get("semantic_rebuild")) == Some(&Value::Bool(true));
    let grant = routing_probe
        .input
        .run_context
        .get("native_inference_recovery");
    let recovery_deadline =
        recovery_absolute_deadline(&routing_probe.input, OffsetDateTime::now_utc());
    let budget = inference_round_budget(llm_request_count(node), grant, semantic_successor)?;
    let request_count = budget as usize;
    let mut recovery_ledger = AiNativeRecoveryLedger::with_total_attempt_budget(
        recovery_deadline,
        // Keep the stricter one-replay fence *inside* the node budget.
        u16::from(budget > 1),
        false,
        RecoveryInputMode::NativeOpaque,
        budget,
    )
    .map_err(anyhow::Error::msg)?;
    let retry_interval_ms = node
        .config
        .get("retry_interval_ms")
        .and_then(Value::as_u64)
        .unwrap_or(500);
    let mut attempt_metrics = Vec::new();
    let mut failed_attempts = Vec::new();
    let mut retry_reason: Option<String> = None;
    let mut retry_feedback: Option<String> = None;
    let mut configured_retries_used = 0_usize;
    // An automatic replay belongs to the selected logical invocation. In particular, rerunning
    // distribution/route resolution could choose another account even at the same queue index.
    let mut automatic_replay: Option<AutomaticTransportReplay> = None;
    let mut rebuild_attempted = false;

    // Keep invocation IDs/metrics distinct even when a local owner lookup
    // prepares the same send. Only one cursor transformation is admissible.
    let mut send_index = 0;
    while send_index < request_count {
        let attempt_index = attempt_metrics.len();
        let can_retry = send_index + 1 < request_count;
        let (resolved_attempt, replay_selected) = if let Some(replay) = automatic_replay.take() {
            (replay.resolved, Some(replay.selected))
        } else {
            (
                match resolve_llm_request_runtime(
                    &node.node_id,
                    runtime,
                    runtime_context,
                    invoker,
                    &required_capabilities,
                    Some(&routing_probe.input),
                    configured_retries_used,
                )
                .await
                {
                    Ok(attempt) => attempt,
                    Err(error) => {
                        let provider_error = provider_runtime_error_from_anyhow(&error);
                        let error_payload = build_provider_error_payload(runtime, &provider_error);
                        return build_failed_llm_execution(
                            node,
                            runtime,
                            error_payload,
                            LlmFailureProjection::NoNodeOutput,
                            None,
                            build_llm_metrics_payload(
                                runtime,
                                ProviderUsage::default(),
                                Some(ProviderFinishReason::Error),
                                0,
                                attempt_metrics,
                                None,
                                None,
                            ),
                            Vec::new(),
                            LlmDebugInvocation {
                                messages: &[],
                                context: None,
                            },
                        );
                    }
                },
                None,
            )
        };
        let mut generate_projection_receipt = resolved_attempt.generate_projection_receipt.clone();
        let distribution_selection_receipt =
            resolved_attempt.distribution_selection_receipt.clone();
        let attempt_runtime = &resolved_attempt.runtime;
        let resolved_route = match resolved_attempt.route {
            Ok(route) => route,
            Err(error) => {
                let attempt_started_at = OffsetDateTime::now_utc();
                let provider_error = provider_runtime_error_from_anyhow(&error);
                let mut error_payload =
                    build_provider_error_payload(attempt_runtime, &provider_error);
                error_payload["failed_after_first_token"] = Value::Bool(false);
                let mut attempt = build_attempt_metric(AttemptMetricInput {
                    attempt_index,
                    retry_reason: retry_reason.as_deref(),
                    runtime: attempt_runtime,
                    plugin_id: None,
                    reasoning_effort: None,
                    status: "failed",
                    failed_after_first_token: false,
                    error_payload: Some(&error_payload),
                    generate_projection_receipt: generate_projection_receipt.as_ref(),
                    usage: &ProviderUsage::default(),
                    event_count: 0,
                    started_at: attempt_started_at,
                    first_token_at: None,
                    finished_at: OffsetDateTime::now_utc(),
                    time_to_first_token_ms: None,
                });
                attach_distribution_selection_receipt(
                    &mut attempt,
                    distribution_selection_receipt.as_ref(),
                );
                attempt_metrics.push(attempt.clone());
                failed_attempts.push(attempt);
                if !semantic_successor && can_retry && provider_error_allows_retry(&provider_error)
                {
                    configured_retries_used += 1;
                    recovery_ledger
                        .rotate_epoch_for_configured_retry()
                        .map_err(anyhow::Error::msg)?;
                    retry_reason = error_payload
                        .get("error_code")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    send_index += 1;
                    wait_before_llm_retry(LlmRetryClass::Configured, retry_interval_ms).await;
                    continue;
                }
                return build_failed_llm_execution(
                    node,
                    attempt_runtime,
                    error_payload,
                    LlmFailureProjection::NoNodeOutput,
                    Some(recoverable_provider_error_message(&provider_error)),
                    build_llm_metrics_payload(
                        attempt_runtime,
                        ProviderUsage::default(),
                        Some(ProviderFinishReason::Error),
                        0,
                        attempt_metrics,
                        None,
                        None,
                    ),
                    Vec::new(),
                    LlmDebugInvocation {
                        messages: &[],
                        context: None,
                    },
                );
            }
        };
        let runtime_plugin_id = resolved_route.runtime_plugin_id().map(str::to_string);
        let retry_partition = resolved_route
            .retry_partition()
            .cloned()
            .unwrap_or_else(|| fallback_retry_partition(attempt_runtime));
        // Fresh/configured attempts start from canonical inputs after candidate preflight.
        // Automatic transport replay uses the complete first selected post-pipeline snapshot:
        // no new input pipeline, mutable protocol-context resolution, or host selection.
        let selected = if let Some(selected) = replay_selected {
            selected
        } else {
            let mut invocation = match build_provider_invocation(
                plan,
                node,
                attempt_runtime,
                resolved_inputs,
                rendered_templates,
                variable_pool,
                runtime_context,
                invoker,
            )
            .await
            {
                Ok(invocation) => invocation,
                Err(error_payload) => {
                    return build_failed_llm_execution(
                        node,
                        attempt_runtime,
                        error_payload,
                        LlmFailureProjection::NoNodeOutput,
                        None,
                        build_llm_metrics_payload(
                            attempt_runtime,
                            ProviderUsage::default(),
                            Some(ProviderFinishReason::Error),
                            0,
                            attempt_metrics,
                            None,
                            None,
                        ),
                        Vec::new(),
                        LlmDebugInvocation {
                            messages: &[],
                            context: None,
                        },
                    );
                }
            };
            if let Some(feedback) = retry_feedback.as_ref() {
                invocation.input.messages.push(ProviderMessage {
                    role: ProviderMessageRole::User,
                    content: feedback.clone(),
                    name: None,
                    tool_call_id: None,
                    is_error: None,
                    tool_calls: None,
                    content_blocks: None,
                });
            }
            let tool_prompt_transcript =
                llm_tool_prompt_transcript(node, variable_pool, &invocation.input, runtime_context);
            let invocation_tools = invocation.input.tools.clone();
            let input_mode = invoker.prepare_selected_llm_input(
                attempt_runtime,
                &resolved_route,
                &mut invocation.input,
            )?;
            let mut selected = SelectedLlmInvocation {
                invocation,
                input_mode,
                tool_prompt_transcript,
                invocation_tools,
            };
            if semantic_successor {
                generate_projection_receipt = Some(
                    selected
                        .rebuild_semantic(callback.expect("successor callback"), &resolved_route)
                        .ok_or_else(|| {
                            anyhow!("semantic recovery checkpoint is not reproducible")
                        })?,
                );
            }
            selected
        };
        let cursor_round = selected.input_mode == RecoveryInputMode::SemanticMapped
            && (semantic_successor
                || rebuild_attempted
                || selected.invocation.input.previous_response_id.is_some());
        // Only an actual cursorless resend has proved this transformation.
        let semantic_cursor_rebuilt = cursor_round && rebuild_attempted;
        let replay_selected_snapshot = selected.clone();
        let SelectedLlmInvocation {
            mut invocation,
            input_mode: selected_input_mode,
            tool_prompt_transcript,
            invocation_tools,
        } = selected;
        recovery_ledger.select_input_representation(
            selected_input_mode,
            invocation.input.previous_response_id.is_none(),
        );
        let native_responses_passthrough = selected_input_mode == RecoveryInputMode::NativeOpaque;
        if native_responses_passthrough
            && invoker.permits_selected_native_exact_replay(&invocation.input)
        {
            recovery_ledger.authorize_native_exact_transport_replay();
        }
        let reasoning_effort = invocation
            .input
            .model_parameters
            .get("reasoning_effort")
            .and_then(Value::as_str)
            .or_else(|| {
                invocation
                    .input
                    .model_parameters
                    .get("reasoning")
                    .and_then(|value| value.get("effort"))
                    .and_then(Value::as_str)
            })
            .map(str::to_string);
        let persisted_input_override = invoker
            .project_persisted_llm_input(attempt_runtime, &resolved_route, &invocation.input)
            .await?;
        let invocation_messages = if let Some(masked_persisted) = persisted_input_override.as_ref()
        {
            invocation
                .debug_context
                .replace_persisted_prompt_snapshot(masked_persisted);
            prompt_messages_from_provider_messages(&masked_persisted.messages)
        } else {
            build_llm_debug_invocation_messages(
                node,
                resolved_inputs,
                rendered_templates,
                variable_pool,
                &invocation.input,
            )
        };
        if invocation.input.messages.is_empty() && !native_responses_passthrough {
            let attempt_finished_at = OffsetDateTime::now_utc();
            let error_payload = build_empty_prompt_messages_error_payload(attempt_runtime);
            let mut attempt = build_attempt_metric(AttemptMetricInput {
                attempt_index,
                retry_reason: retry_reason.as_deref(),
                runtime: attempt_runtime,
                plugin_id: runtime_plugin_id.as_deref(),
                reasoning_effort: reasoning_effort.as_deref(),
                status: "failed",
                failed_after_first_token: false,
                error_payload: Some(&error_payload),
                generate_projection_receipt: generate_projection_receipt.as_ref(),
                usage: &ProviderUsage::default(),
                event_count: 0,
                started_at: attempt_finished_at,
                first_token_at: None,
                finished_at: attempt_finished_at,
                time_to_first_token_ms: None,
            });
            attach_distribution_selection_receipt(
                &mut attempt,
                distribution_selection_receipt.as_ref(),
            );
            attempt_metrics.push(attempt);

            return build_failed_llm_execution(
                node,
                attempt_runtime,
                error_payload,
                LlmFailureProjection::NoNodeOutput,
                None,
                build_llm_metrics_payload(
                    attempt_runtime,
                    ProviderUsage::default(),
                    Some(ProviderFinishReason::Error),
                    0,
                    attempt_metrics,
                    None,
                    None,
                ),
                Vec::new(),
                LlmDebugInvocation {
                    messages: &invocation_messages,
                    context: Some(&invocation.debug_context),
                },
            );
        }
        let attempt_started_at = OffsetDateTime::now_utc();
        invocation.input.trace_context.insert(
            "provider_attempt_index".to_string(),
            attempt_index.to_string(),
        );
        invocation.input.trace_context.insert(
            "provider_invocation_id".to_string(),
            uuid::Uuid::now_v7().to_string(),
        );
        invocation.input.run_context.insert(
            PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY.to_string(),
            serde_json::to_value(recovery_ledger.provider_directive())
                .expect("ProviderRecoveryDirective must always serialize"),
        );
        invocation
            .input
            .run_context
            .entry("task_deadline_unix_ms".to_string())
            .or_insert_with(|| Value::from(recovery_ledger.absolute_deadline_unix_ms()));
        if let Some(communication) = &runtime_context.communication {
            communication.check_active().await?;
        }
        if (cursor_round || attempt_index > 0)
            && unix_millis(OffsetDateTime::now_utc()) >= recovery_deadline
        {
            return Err(anyhow!("semantic recovery deadline exceeded"));
        }
        let mut replay_attempt = AutomaticTransportReplay {
            resolved: llm_route_preflight::ResolvedLlmRequestRuntime {
                runtime: attempt_runtime.clone(),
                route: Ok(resolved_route.clone()),
                generate_projection_receipt: generate_projection_receipt.clone(),
                distribution_selection_receipt: distribution_selection_receipt.clone(),
            },
            selected: replay_selected_snapshot,
        };
        // Attach only after cloning the replay snapshot: no cross-attempt state.
        let live = std::sync::Arc::new(ai_native_recovery::LiveStreamEvidence::default());
        let mut resolved_route = resolved_route;
        resolved_route.live_stream = Some(live.clone());
        let result = invoker
            .invoke_resolved_llm(attempt_runtime, resolved_route, invocation.input)
            .await;
        recovery_ledger.observe_live(&live);
        let mut output = match result {
            Ok(output) => output,
            Err(error) => {
                let attempt_finished_at = OffsetDateTime::now_utc();
                let provider_error = provider_runtime_error_from_anyhow(&error);
                let failed_after_first_token = live.first_token();
                let fee_details = provider_error.provider_details.as_ref();
                let failure_usage = fee_details
                    .and_then(|details| details.get("usage"))
                    .cloned()
                    .and_then(|usage| serde_json::from_value::<ProviderUsage>(usage).ok())
                    .unwrap_or_default();
                let mut error_payload =
                    build_provider_error_payload(attempt_runtime, &provider_error);
                error_payload["failed_after_first_token"] = Value::Bool(failed_after_first_token);
                let recoverable_error_message = recoverable_provider_error_message(&provider_error);
                let mut attempt = build_attempt_metric(AttemptMetricInput {
                    attempt_index,
                    retry_reason: retry_reason.as_deref(),
                    runtime: attempt_runtime,
                    plugin_id: runtime_plugin_id.as_deref(),
                    reasoning_effort: reasoning_effort.as_deref(),
                    status: "failed",
                    failed_after_first_token,
                    error_payload: Some(&error_payload),
                    generate_projection_receipt: generate_projection_receipt.as_ref(),
                    usage: &failure_usage,
                    event_count: 0,
                    started_at: attempt_started_at,
                    first_token_at: None,
                    finished_at: attempt_finished_at,
                    time_to_first_token_ms: None,
                });
                attach_distribution_selection_receipt(
                    &mut attempt,
                    distribution_selection_receipt.as_ref(),
                );
                let billing = fee_details.and_then(|details| details.get("_1flowbase_billing"));
                attach_provider_billing(&mut attempt, billing);
                if let Some(account) = fee_details
                    .and_then(|details| details.get("_1flowbase_user_account"))
                    .and_then(Value::as_str)
                {
                    attempt["user_account"] = json!(account);
                }
                // The typed recovery receipt is parsed from the same closed
                // contract key the success path uses. A present-but-invalid
                // receipt stays distinguishable from an absent one so a
                // corrupted receipt can never authorize a replay.
                let provider_recovery_receipt = parse_provider_recovery_receipt(&provider_error);
                let (recovery_receipt, full_reissue) = NativeReplayRecovery {
                    ledger: &mut recovery_ledger,
                    callback,
                    billing,
                    invoker,
                    replay: &mut replay_attempt,
                    rebuild_attempted: &mut rebuild_attempted,
                }
                .decide(
                    &provider_recovery_receipt,
                    retry_partition,
                    unix_millis(attempt_finished_at),
                    u16::try_from(attempt_index).unwrap_or(u16::MAX),
                    is_transport_failure(&provider_error),
                )
                .await;
                let typed_commit_blocks_replay = matches!(
                    recovery_receipt.decision,
                    OuterReplayDecision::SemanticCommitted
                        | OuterReplayDecision::SemanticTerminal
                        | OuterReplayDecision::InvalidReceipt
                        | OuterReplayDecision::StaleEpochNoop
                );
                attach_ai_native_recovery_receipt(&mut attempt, &recovery_receipt);
                record_recovery_failure(
                    &mut error_payload,
                    &recovery_receipt,
                    cursor_round || full_reissue,
                    semantic_cursor_rebuilt,
                );
                attempt_metrics.push(attempt.clone());
                failed_attempts.push(attempt);
                let observed_rejection = !cursor_round
                    && !native_responses_passthrough
                    && known_upstream_failure(&provider_error)
                    && provider_error_allows_retry(&provider_error)
                    && provider_recovery_receipt.as_ref().is_ok_and(|receipt| {
                        receipt.as_ref().is_none_or(|r| {
                            // The automatic replay allowance may be spent before
                            // the node budget. The configured branch still checks
                            // remaining sends, reproducibility and deadline below.
                            matches!(
                                recovery_receipt.decision,
                                OuterReplayDecision::Retry
                                    | OuterReplayDecision::AttemptBudgetExhausted
                            ) && r.transport == extension_contracts::RecoveryTransport::ProviderHttp
                                && r.commit_level == extension_contracts::CommitLevel::LifecycleOnly
                        })
                    });
                let billing_allows_retry = billing_allows_replay(
                    billing,
                    observed_rejection
                        || (!native_responses_passthrough
                            && is_transport_failure(&provider_error)
                            && permits_missing_ws_usage(&recovery_receipt)),
                );
                if billing_allows_retry && recovery_receipt.prepares_first_send() {
                    automatic_replay = Some(replay_attempt);
                    continue;
                }
                let retry_class = if !can_retry
                    || !billing_allows_retry
                    || recovery_ledger.semantic_replay_blocked()
                {
                    None
                } else if recovery_receipt.decision == OuterReplayDecision::Retry {
                    Some(LlmRetryClass::AutomaticTransport)
                } else if !cursor_round
                    && !is_transport_failure(&provider_error)
                    && !native_responses_passthrough
                    && provider_error_allows_retry(&provider_error)
                    && !typed_commit_blocks_replay
                    && provider_recovery_receipt.as_ref().is_ok_and(|receipt| {
                        if receipt.is_none() {
                            known_upstream_failure(&provider_error)
                        } else {
                            recovery_ledger
                                .allows_configured_replay_at(unix_millis(attempt_finished_at))
                        }
                    })
                {
                    Some(LlmRetryClass::Configured)
                } else {
                    None
                };
                if let Some(retry_class) = retry_class {
                    match retry_class {
                        LlmRetryClass::AutomaticTransport => {
                            automatic_replay = Some(replay_attempt);
                        }
                        LlmRetryClass::Configured => {
                            configured_retries_used += 1;
                            if provider_recovery_receipt
                                .as_ref()
                                .is_ok_and(|receipt| receipt.is_some())
                            {
                                // A provider-internal logical retry already rotated the
                                // epoch inside `decide_outer_replay`.
                                recovery_ledger
                                    .rotate_epoch_for_configured_replay()
                                    .map_err(anyhow::Error::msg)?;
                            } else {
                                recovery_ledger
                                    .rotate_epoch_for_configured_retry()
                                    .map_err(anyhow::Error::msg)?;
                            }
                        }
                    }
                    retry_reason = error_payload
                        .get("error_code")
                        .and_then(Value::as_str)
                        .map(str::to_string);
                    send_index += 1;
                    wait_before_llm_retry(retry_class, retry_interval_ms).await;
                    continue;
                }

                return build_failed_llm_execution(
                    node,
                    attempt_runtime,
                    error_payload,
                    LlmFailureProjection::NoNodeOutput,
                    Some(recoverable_error_message),
                    build_llm_metrics_payload(
                        attempt_runtime,
                        failure_usage,
                        Some(ProviderFinishReason::Error),
                        0,
                        attempt_metrics,
                        None,
                        None,
                    ),
                    Vec::new(),
                    LlmDebugInvocation {
                        messages: &invocation_messages,
                        context: Some(&invocation.debug_context),
                    },
                );
            }
        };
        let attempt_finished_at = OffsetDateTime::now_utc();
        canonicalize_provider_output_tool_call_names(&mut output, &invocation_tools);
        recovery_ledger.observe_events(&output.events);
        let mut provider_recovery_receipt = output.result.recovery_receipt();
        let provider_observability = take_provider_observability_metadata(&mut output.result);

        let chat_call_rejected = explicit_chat_tool_policy(variable_pool)
            .filter(|_| !native_responses_passthrough)
            .is_some_and(|policy| {
                chat_tool_policy::suppress_chat_tool_progress(&mut output.events);
                chat_tool_policy::rejects_batch(
                    node,
                    runtime_context,
                    &replay_attempt.selected.invocation.input,
                    policy,
                    &output.result.tool_calls,
                )
            });
        let usage = collect_usage(&output.events, &output.result.usage);
        let finish_reason = resolved_provider_finish_reason(&output.result, &output.events);
        let final_content = resolve_final_llm_content(
            output.result.final_content.clone(),
            collect_dify_style_deltas(&output.events),
        );
        let stream_provider_error = first_provider_error(&output.events).cloned().or_else(|| {
            native_responses_passthrough
                .then(|| native_output_contract_error(&output.result, &output.events))
                .flatten()
        });
        let output_protocol_failure =
            first_provider_output_protocol_failure(&output.events).cloned();
        let invalid_tool_call_error =
            if stream_provider_error.is_none() && output_protocol_failure.is_none() {
                invalid_tool_call_finish_error(finish_reason.as_ref(), &output.result)
            } else {
                None
            };
        let invalid_finish_reason_error = if stream_provider_error.is_none()
            && output_protocol_failure.is_none()
            && invalid_tool_call_error.is_none()
        {
            invalid_finish_reason_error(finish_reason.as_ref(), &output.result)
        } else {
            None
        };
        let retryable_invalid_finish_reason = invalid_finish_reason_error.is_some();
        let reasoning_only_output_error = if stream_provider_error.is_none()
            && output_protocol_failure.is_none()
            && invalid_tool_call_error.is_none()
            && invalid_finish_reason_error.is_none()
        {
            reasoning_only_provider_output_error(
                final_content.as_deref(),
                &output.result,
                native_responses_passthrough,
            )
        } else {
            None
        };
        let retryable_reasoning_only_output = reasoning_only_output_error.is_some();
        let terminal_finish_error = (stream_provider_error.is_none()
            && output_protocol_failure.is_none()
            && invalid_tool_call_error.is_none()
            && invalid_finish_reason_error.is_none()
            && reasoning_only_output_error.is_none()
            && matches!(finish_reason, Some(ProviderFinishReason::Error)))
        .then(|| {
            ProviderRuntimeError::normalize(
                "invoke",
                "provider invocation finished with error",
                None,
            )
        });
        let failure_projection = if output_protocol_failure.is_some() {
            LlmFailureProjection::NoNodeOutput
        } else if invalid_tool_call_error.is_some() {
            LlmFailureProjection::LegacyTerminalFallback
        } else if terminal_finish_error.is_some()
            && content_delta_seen_before_terminal_failure(&output.events, finish_reason.as_ref())
        {
            LlmFailureProjection::FailedNodeOutput
        } else {
            LlmFailureProjection::NoNodeOutput
        };
        let has_stream_error = stream_provider_error.is_some();
        let provider_error = stream_provider_error
            .or(invalid_tool_call_error)
            .or(invalid_finish_reason_error)
            .or(reasoning_only_output_error)
            .or(terminal_finish_error);
        if matches!(provider_recovery_receipt, Ok(None)) {
            if let Some(error) = provider_error.as_ref() {
                provider_recovery_receipt = parse_provider_recovery_receipt(error);
            }
        }
        let failed_after_first_token = (provider_error.is_some()
            || output_protocol_failure.is_some())
            && (live.first_token()
                || content_delta_seen_before_terminal_failure(
                    &output.events,
                    finish_reason.as_ref(),
                ));
        let recoverable_error_message = output_protocol_failure
            .as_ref()
            .map(|failure| failure.message.clone())
            .or_else(|| {
                provider_error
                    .as_ref()
                    .map(recoverable_provider_error_message)
            });
        let mut error_payload = output_protocol_failure
            .as_ref()
            .map(|failure| build_output_protocol_failure_payload(attempt_runtime, failure))
            .or_else(|| {
                provider_error
                    .as_ref()
                    .map(|error| build_provider_error_payload(attempt_runtime, error))
            })
            .or_else(|| {
                chat_call_rejected.then(|| json!({
                    "error_code": "chat_tool_policy_violation",
                    "message": "Provider tool call is ambiguous or violates the effective Chat tool policy"
                }))
            })
            .or_else(|| {
                (!has_valid_provider_output(
                    final_content.as_deref(),
                    &output.result,
                    native_responses_passthrough,
                ))
                .then(|| build_empty_provider_response_error_payload(attempt_runtime))
            });
        if failure_projection == LlmFailureProjection::LegacyTerminalFallback {
            if let (Some(error_payload), Some(message)) =
                (&mut error_payload, recoverable_error_message.as_deref())
            {
                // Invalid tool-call completion is generated by this runtime,
                // rather than copied from an upstream provider response.
                error_payload["message"] = Value::String(message.to_string());
            }
        }
        if let Some(error_payload) = &mut error_payload {
            error_payload["failed_after_first_token"] = Value::Bool(failed_after_first_token);
        }
        let attempt_status = match error_payload
            .as_ref()
            .and_then(|payload| payload.get("error_code"))
            .and_then(Value::as_str)
        {
            Some("empty_response") => "empty_response",
            Some(_) => "failed",
            None => "succeeded",
        };
        let mut attempt = build_attempt_metric(AttemptMetricInput {
            attempt_index,
            retry_reason: retry_reason.as_deref(),
            runtime: attempt_runtime,
            plugin_id: runtime_plugin_id.as_deref(),
            reasoning_effort: reasoning_effort.as_deref(),
            status: attempt_status,
            failed_after_first_token,
            error_payload: error_payload.as_ref(),
            generate_projection_receipt: generate_projection_receipt.as_ref(),
            usage: &usage,
            event_count: output.events.len(),
            started_at: attempt_started_at,
            first_token_at: output.first_token_at,
            finished_at: attempt_finished_at,
            time_to_first_token_ms: output.time_to_first_token_ms,
        });
        attach_distribution_selection_receipt(
            &mut attempt,
            distribution_selection_receipt.as_ref(),
        );
        attach_provider_stream_timing_summary(
            &mut attempt,
            provider_observability.stream_timing_summary.as_ref(),
        );
        attach_provider_stream_timing(&mut attempt, provider_observability.stream_timing.as_ref());
        attach_provider_timing_receipt(
            &mut attempt,
            &provider_observability,
            attempt_index,
            attempt_status,
            error_payload.as_ref(),
        );
        attach_provider_billing(&mut attempt, provider_observability.billing.as_ref());
        if let Some(account) = provider_observability.user_account {
            attempt["user_account"] = account;
        }
        // Account the final successful provider call too; a success does not
        // authorize another invocation, but its real consumption is auditable.
        super::super::llm_final_content::attach_recovery_diagnostics(
            &mut attempt,
            Some(&output.result.provider_metadata),
        );
        if (cursor_round || provider_error.as_ref().is_some_and(is_transport_failure))
            && error_payload.is_some()
        {
            recovery_ledger.observe_failed_result(&output.result, &output.events);
        }
        let (receipt, full_reissue) = {
            let outer_attempt = u16::try_from(attempt_index).unwrap_or(u16::MAX);
            NativeReplayRecovery {
                ledger: &mut recovery_ledger,
                callback,
                billing: provider_observability.billing.as_ref(),
                invoker,
                replay: &mut replay_attempt,
                rebuild_attempted: &mut rebuild_attempted,
            }
            .decide(
                &provider_recovery_receipt,
                retry_partition,
                unix_millis(attempt_finished_at),
                outer_attempt,
                error_payload.is_some()
                    && provider_error.as_ref().is_some_and(is_transport_failure),
            )
            .await
        };
        let ai_native_recovery = Some(receipt);
        if let Some(receipt) = ai_native_recovery.as_ref() {
            attach_ai_native_recovery_receipt(&mut attempt, receipt);
            if let Some(payload) = error_payload.as_mut() {
                record_recovery_failure(
                    payload,
                    receipt,
                    cursor_round || full_reissue,
                    semantic_cursor_rebuilt,
                );
            }
        }
        attempt_metrics.push(attempt.clone());

        if let Some(error_payload) = &error_payload {
            failed_attempts.push(attempt);
            // A completed but unusable answer may need node-level correction,
            // not transport replay. Never override live content or tool commits.
            let correction = !has_stream_error
                && !cursor_round
                && !native_responses_passthrough
                && (output_protocol_failure.is_some()
                    || retryable_invalid_finish_reason
                    || (attempt_status == "empty_response"
                        && matches!(finish_reason, Some(ProviderFinishReason::Stop))));
            let billing_allows_retry = billing_allows_replay(
                provider_observability.billing.as_ref(),
                correction
                    || (!native_responses_passthrough
                        && provider_error.as_ref().is_some_and(is_transport_failure)
                        && ai_native_recovery
                            .as_ref()
                            .is_some_and(permits_missing_ws_usage)),
            );
            if billing_allows_retry
                && ai_native_recovery
                    .as_ref()
                    .is_some_and(AiNativeRecoveryReceipt::prepares_first_send)
            {
                automatic_replay = Some(replay_attempt);
                continue;
            }
            let typed_commit_blocks_replay = ai_native_recovery.as_ref().is_some_and(|receipt| {
                matches!(
                    receipt.decision,
                    OuterReplayDecision::SemanticCommitted
                        | OuterReplayDecision::SemanticTerminal
                        | OuterReplayDecision::InvalidReceipt
                        | OuterReplayDecision::StaleEpochNoop
                )
            });
            let configured_retry_allowed = !cursor_round
                && !provider_error.as_ref().is_some_and(is_transport_failure)
                && !native_responses_passthrough
                && (output_protocol_failure.is_some()
                    || retryable_invalid_finish_reason
                    || retryable_reasoning_only_output
                    || !failed_after_first_token)
                && provider_error.as_ref().is_none_or(|error| {
                    provider_error_allows_retry(error)
                        && (error.kind != ProviderRuntimeErrorKind::ProviderUpstreamError
                            || known_upstream_failure(error))
                })
                && provider_recovery_receipt.as_ref().is_ok_and(|receipt| {
                    receipt.is_none()
                        || recovery_ledger
                            .allows_configured_replay_at(unix_millis(attempt_finished_at))
                })
                && !typed_commit_blocks_replay;
            let retry_class =
                if !can_retry || !billing_allows_retry || live.blocks_replay(correction) {
                    None
                } else if ai_native_recovery
                    .as_ref()
                    .is_some_and(|receipt| receipt.decision == OuterReplayDecision::Retry)
                {
                    Some(LlmRetryClass::AutomaticTransport)
                } else if configured_retry_allowed {
                    Some(LlmRetryClass::Configured)
                } else {
                    None
                };
            if let Some(retry_class) = retry_class {
                match retry_class {
                    LlmRetryClass::AutomaticTransport => {
                        automatic_replay = Some(replay_attempt);
                    }
                    LlmRetryClass::Configured => {
                        configured_retries_used += 1;
                        if provider_recovery_receipt
                            .as_ref()
                            .is_ok_and(|receipt| receipt.is_some())
                        {
                            recovery_ledger
                                .rotate_epoch_for_configured_replay()
                                .map_err(anyhow::Error::msg)?;
                        } else {
                            recovery_ledger
                                .rotate_epoch_for_configured_retry()
                                .map_err(anyhow::Error::msg)?;
                        }
                    }
                }
                retry_reason = error_payload
                    .get("error_code")
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if let Some(failure) = output_protocol_failure.as_ref() {
                    retry_feedback = Some(failure.retry_feedback.clone());
                }
                send_index += 1;
                wait_before_llm_retry(retry_class, retry_interval_ms).await;
                continue;
            }
            return build_failed_llm_execution(
                node,
                attempt_runtime,
                error_payload.clone(),
                failure_projection,
                recoverable_error_message,
                build_llm_metrics_payload(
                    attempt_runtime,
                    usage,
                    finish_reason,
                    output.events.len(),
                    attempt_metrics,
                    output.first_token_at,
                    output.time_to_first_token_ms,
                ),
                output.events,
                LlmDebugInvocation {
                    messages: &invocation_messages,
                    context: Some(&invocation.debug_context),
                },
            );
        }

        let mut execution = build_successful_llm_execution(
            node,
            attempt_runtime,
            &output.result,
            final_content,
            native_responses_passthrough,
            build_llm_metrics_payload(
                attempt_runtime,
                usage,
                finish_reason.clone(),
                output.events.len(),
                attempt_metrics,
                output.first_token_at,
                output.time_to_first_token_ms,
            ),
            output.events,
            LlmDebugInvocation {
                messages: &invocation_messages,
                context: Some(&invocation.debug_context),
            },
        )?;
        // Client execution owns the tools; the workflow owns the suspended node.
        execution.pending_callback = build_llm_tool_callback_wait(
            node,
            variable_pool,
            &execution.output_payload,
            &tool_prompt_transcript,
        )?;
        if !native_responses_passthrough && output.result.mcp_calls.is_empty() {
            if let Some(wait) = execution.pending_callback.as_mut() {
                let _ = semantic_replay::seal(
                    wait,
                    &replay_attempt.selected.invocation,
                    &tool_prompt_transcript,
                    callback,
                );
            }
        }
        if native_responses_passthrough {
            if let Some(wait) = execution.pending_callback.as_mut() {
                if pending_llm_tool_callback_state(variable_pool, &node.node_id)
                    .and_then(|state| state.get("host_tool_continuation_owner"))
                    .and_then(Value::as_str)
                    == Some("agentflow")
                {
                    wait.retain_agentflow_ownership();
                } else {
                    wait.continuation_owner = LlmToolContinuationOwner::ClientResponses;
                }
            }
        }
        // A pure-text result also needs a durable transcript: later inputs may arrive
        // between this result and the host's final send reservation.
        if let Some(communication) = &runtime_context.communication {
            if communication.is_main(node).await {
                communication
                    .retain_response(
                        node,
                        variable_pool,
                        &tool_prompt_transcript,
                        &execution.output_payload,
                    )
                    .await?;
            }
        }
        return Ok(execution);
    }

    let error_payload = json!({
        "error_code": "provider_unavailable",
        "message": "all llm node requests failed",
        "attempts": failed_attempts,
    });
    build_failed_llm_execution(
        node,
        runtime,
        error_payload,
        LlmFailureProjection::NoNodeOutput,
        None,
        build_llm_metrics_payload(
            runtime,
            ProviderUsage::default(),
            Some(ProviderFinishReason::Error),
            0,
            attempt_metrics,
            None,
            None,
        ),
        Vec::new(),
        LlmDebugInvocation {
            messages: &[],
            context: None,
        },
    )
}
