use std::collections::VecDeque;

use super::*;
use crate::execution_engine::full_jitter_delay_ms;
use crate::execution_state::FlowDebugExecutionOutcome;
use extension_contracts::error::ExtensionContractError;
use extension_contracts::provider_contract::{CommitLevel, RecoveryDisposition};
use time::OffsetDateTime;

struct SequencedTransportInvoker {
    attempts: Mutex<VecDeque<ScriptedAttempt>>,
    invocation_ids: Arc<Mutex<Vec<String>>>,
    emit_typed_recovery_receipts: bool,
    forward_output: bool,
    last_message: Mutex<Option<String>>,
}

/// One scripted provider attempt. `Error` exercises the real `invoke_llm -> Err`
/// path, where the typed recovery receipt must travel inside the error's
/// `provider_details` exactly as the real provider worker emits it.
enum ScriptedAttempt {
    UnknownOutcome,
    ForwardedError {
        details: Value,
        event: Box<ProviderStreamEvent>,
    },
    UpstreamRejection,
    Output(Box<ProviderInvocationOutput>),
    Error {
        kind: ProviderRuntimeErrorKind,
        disposition: RecoveryDisposition,
        commit_level: CommitLevel,
        /// `None` models a failure observed before any socket existed.
        socket_incarnation: Option<u64>,
    },
    /// An error with no `provider_details` at all: the pre-fix
    /// `missing_typed_receipt` shape.
    ErrorWithoutDetails {
        kind: ProviderRuntimeErrorKind,
    },
    /// An error whose `provider_details` carries a corrupt receipt: the receipt
    /// is present but untrustworthy and must never authorize a replay.
    ErrorWithRawDetails {
        kind: ProviderRuntimeErrorKind,
        details: Value,
    },
}

/// Build the exact `provider_details` object a real worker attaches to its
/// failed invocation, using the canonical contract type so the wire key and the
/// receipt shape cannot drift from the parser under test.
fn error_receipt_details(
    input: &ProviderInvocationInput,
    disposition: RecoveryDisposition,
    commit_level: CommitLevel,
    socket_incarnation: Option<u64>,
) -> anyhow::Result<Value> {
    let directive: extension_contracts::provider_contract::ProviderRecoveryDirective =
        serde_json::from_value(
            input.run_context
                [extension_contracts::provider_contract::PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY]
                .clone(),
        )?;
    let receipt = extension_contracts::provider_contract::ProviderRecoveryReceipt {
        attempt: 0,
        transport: extension_contracts::provider_contract::RecoveryTransport::AiNativeWebSocket,
        transport_epoch: directive.transport_epoch,
        socket_incarnation: socket_incarnation
            .map(extension_contracts::provider_contract::SocketIncarnation::new)
            .transpose()
            .map_err(anyhow::Error::msg)?,
        commit_level,
        disposition,
        reason: extension_contracts::provider_contract::RecoveryReason::TransportDisconnected,
    };
    Ok(raw_receipt_details(serde_json::to_value(receipt)?))
}

fn raw_receipt_details(receipt: Value) -> Value {
    let mut details = serde_json::Map::new();
    details.insert(
        extension_contracts::provider_contract::PROVIDER_RECOVERY_RECEIPT_METADATA_KEY.to_string(),
        receipt,
    );
    Value::Object(details)
}

#[async_trait]
impl ProviderInvoker for SequencedTransportInvoker {
    async fn invoke_resolved_llm(
        &self,
        runtime: &CompiledLlmRuntime,
        route: crate::execution_engine::ResolvedProviderRoute,
        input: ProviderInvocationInput,
    ) -> Result<ProviderInvocationOutput> {
        if let Some(ScriptedAttempt::ForwardedError { event, .. }) =
            self.attempts.lock().unwrap().front()
        {
            route.live_stream_evidence().unwrap().observe(event);
        }
        *self.last_message.lock().unwrap() = input.messages.last().map(|m| m.content.clone());
        let output = self.invoke_llm(runtime, input).await?;
        if self.forward_output {
            for event in &output.events {
                route.live_stream_evidence().unwrap().observe(event);
            }
        }
        Ok(output)
    }

    async fn invoke_llm(
        &self,
        _runtime: &CompiledLlmRuntime,
        input: ProviderInvocationInput,
    ) -> Result<ProviderInvocationOutput> {
        let directive: extension_contracts::provider_contract::ProviderRecoveryDirective =
            serde_json::from_value(input.run_context["provider_recovery"].clone())?;
        assert_eq!(directive.policy.budget().max_inner_attempts, 1);
        self.invocation_ids
            .lock()
            .expect("invocation ids mutex poisoned")
            .push(
                input
                    .trace_context
                    .get("provider_invocation_id")
                    .expect("each attempt must have an invocation id")
                    .clone(),
            );
        let attempt = self
            .attempts
            .lock()
            .expect("attempts mutex poisoned")
            .pop_front()
            .ok_or_else(|| anyhow::anyhow!("unexpected provider attempt"))?;
        let mut output = match attempt {
            ScriptedAttempt::ForwardedError { mut details, .. } => {
                if details.is_null() {
                    // The live delta was forwarded but only the error survived in the terminal vector.
                    provider_error_output(ProviderRuntimeErrorKind::ProviderInvalidResponse, false)
                } else {
                    if details["1flowbase_provider_recovery"].is_object() {
                        details["1flowbase_provider_recovery"]["transport_epoch"] =
                            input.run_context["provider_recovery"]["transport_epoch"].clone();
                    }
                    return Err(anyhow::Error::new(
                        ExtensionContractError::RuntimeContract {
                            error: Box::new(
                                ProviderRuntimeError::new(
                                    ProviderRuntimeErrorKind::ProviderUpstreamError,
                                    "stream rejected",
                                )
                                .with_provider_details(details),
                            ),
                        },
                    ));
                }
            }
            ScriptedAttempt::UnknownOutcome => anyhow::bail!("unknown invocation outcome"),
            ScriptedAttempt::UpstreamRejection => return Err(failover_rejection()),
            ScriptedAttempt::Output(output) => *output,
            ScriptedAttempt::Error {
                kind,
                disposition,
                commit_level,
                socket_incarnation,
            } => {
                return Err(anyhow::Error::new(
                    ExtensionContractError::RuntimeContract {
                        error: Box::new(ProviderRuntimeError {
                            kind,
                            message: "upstream connection reset".to_string(),
                            provider_summary: None,
                            provider_details: Some(error_receipt_details(
                                &input,
                                disposition,
                                commit_level,
                                socket_incarnation,
                            )?),
                        }),
                    },
                ))
            }
            ScriptedAttempt::ErrorWithoutDetails { kind } => {
                return Err(anyhow::Error::new(
                    ExtensionContractError::RuntimeContract {
                        error: Box::new(ProviderRuntimeError {
                            kind,
                            message: "upstream connection reset".to_string(),
                            provider_summary: None,
                            provider_details: None,
                        }),
                    },
                ))
            }
            ScriptedAttempt::ErrorWithRawDetails { kind, mut details } => {
                if details["1flowbase_provider_recovery"]["transport_epoch"] == "$current" {
                    details["1flowbase_provider_recovery"]["transport_epoch"] =
                        input.run_context["provider_recovery"]["transport_epoch"].clone();
                }
                return Err(anyhow::Error::new(
                    ExtensionContractError::RuntimeContract {
                        error: Box::new(ProviderRuntimeError {
                            kind,
                            message: "upstream connection reset".to_string(),
                            provider_summary: None,
                            provider_details: Some(details),
                        }),
                    },
                ));
            }
        };
        let retryable_transport_failure = output.events.iter().any(|event| {
            matches!(
                event,
                ProviderStreamEvent::Error { error }
                    if matches!(
                        error.kind,
                        ProviderRuntimeErrorKind::EndpointUnreachable
                            | ProviderRuntimeErrorKind::ProviderTransportUnavailable
                    )
            )
        });
        if self.emit_typed_recovery_receipts && retryable_transport_failure {
            assert!(
                output.result.provider_metadata.is_object(),
                "typed recovery receipt fixture requires object provider metadata"
            );
            output.result.set_recovery_receipt(
                extension_contracts::provider_contract::ProviderRecoveryReceipt {
                    attempt: 0,
                    transport:
                        extension_contracts::provider_contract::RecoveryTransport::AiNativeWebSocket,
                    transport_epoch: directive.transport_epoch,
                    socket_incarnation: Some(
                        extension_contracts::provider_contract::SocketIncarnation::new(1)
                            .unwrap(),
                    ),
                    commit_level: extension_contracts::provider_contract::CommitLevel::LifecycleOnly,
                    disposition:
                        extension_contracts::provider_contract::RecoveryDisposition::LogicalInvocationRetry,
                    reason:
                        extension_contracts::provider_contract::RecoveryReason::TransportDisconnected,
                },
            ).map_err(anyhow::Error::msg)?;
        }
        Ok(output)
    }
}

#[async_trait]
impl CapabilityInvoker for SequencedTransportInvoker {
    async fn invoke_capability_node(
        &self,
        _runtime: &CompiledPluginRuntime,
        _config_payload: Value,
        _input_payload: Value,
    ) -> Result<CapabilityInvocationOutput> {
        unreachable!("transport retry fixture does not execute capability nodes")
    }
}

#[async_trait]
impl CodeInvoker for SequencedTransportInvoker {
    async fn invoke_code_node(
        &self,
        _runtime: &CompiledCodeRuntime,
        _config_payload: Value,
        _input_payload: Value,
    ) -> Result<CodeInvocationOutput> {
        unreachable!("transport retry fixture does not execute code nodes")
    }
}

fn provider_error_output(
    kind: ProviderRuntimeErrorKind,
    after_first_token: bool,
) -> ProviderInvocationOutput {
    let error = ProviderRuntimeError::new(kind, "upstream connection reset");
    let mut events = Vec::new();
    if after_first_token {
        events.push(ProviderStreamEvent::TextDelta {
            delta: "partial".to_string(),
        });
    }
    events.push(ProviderStreamEvent::Error { error });
    ProviderInvocationOutput {
        events,
        result: ProviderInvocationResult {
            finish_reason: Some(ProviderFinishReason::Error),
            provider_metadata: json!({}),
            ..ProviderInvocationResult::default()
        },
        first_token_at: after_first_token.then(OffsetDateTime::now_utc),
        time_to_first_token_ms: after_first_token.then_some(1),
    }
}

fn sequenced_invoker(
    outputs: impl IntoIterator<Item = ProviderInvocationOutput>,
) -> (SequencedTransportInvoker, Arc<Mutex<Vec<String>>>) {
    scripted_invoker(
        outputs
            .into_iter()
            .map(|output| ScriptedAttempt::Output(Box::new(output))),
    )
}

fn scripted_invoker(
    attempts: impl IntoIterator<Item = ScriptedAttempt>,
) -> (SequencedTransportInvoker, Arc<Mutex<Vec<String>>>) {
    let invocation_ids = Arc::new(Mutex::new(Vec::new()));
    (
        SequencedTransportInvoker {
            attempts: Mutex::new(attempts.into_iter().collect()),
            invocation_ids: invocation_ids.clone(),
            emit_typed_recovery_receipts: true,
            forward_output: false,
            last_message: Mutex::new(None),
        },
        invocation_ids,
    )
}

fn sequenced_invoker_without_recovery_receipts(
    outputs: impl IntoIterator<Item = ProviderInvocationOutput>,
) -> (SequencedTransportInvoker, Arc<Mutex<Vec<String>>>) {
    let (mut invoker, invocation_ids) = sequenced_invoker(outputs);
    invoker.emit_typed_recovery_receipts = false;
    (invoker, invocation_ids)
}

fn llm_attempts(outcome: &FlowDebugExecutionOutcome) -> &Vec<Value> {
    outcome
        .node_traces
        .iter()
        .find(|trace| trace.node_id == "node-llm")
        .expect("llm trace should exist")
        .metrics_payload["attempts"]
        .as_array()
        .expect("attempt metrics should be present")
}

fn retry_plan(enabled: bool, retries: u64) -> CompiledPlan {
    let mut plan = base_plan();
    let config = &mut plan.nodes.get_mut("node-llm").unwrap().config;
    config["retry_enabled"] = json!(enabled);
    config["max_retries"] = json!(retries);
    config["retry_interval_ms"] = json!(0);
    plan
}

#[test]
fn node_budget_cannot_be_extended_by_recovery_grants() {
    for (configured, grant, successor, expected) in [
        (1, Some(8), false, 1),
        (3, Some(1), false, 1),
        (3, None, false, 3),
        (3, Some(0), false, 0),
        (1, Some(8), true, 0),
        (2, Some(8), true, 0),
        (3, Some(8), true, 1),
        // Cursor and cursorless rebuild failed. A single successor may
        // spend both remaining sends, but never expand its grant.
        (4, Some(2), true, 2),
        (4, Some(1), true, 1),
        (4, Some(8), true, 2),
        (3, Some(0), true, 0),
        (3, None, true, 0),
    ] {
        assert_eq!(
            crate::execution_engine::ai_native_recovery::AiNativeRecoveryLedger::round_budget(
                configured, grant, successor
            ),
            expected
        );
    }
}

#[tokio::test]
async fn absent_disabled_or_zero_budget_rejects_even_typed_transport_replay() {
    for plan in [base_plan(), retry_plan(false, 2), retry_plan(true, 0)] {
        for failure in [
            ScriptedAttempt::UpstreamRejection,
            ScriptedAttempt::Output(Box::new(provider_error_output(
                ProviderRuntimeErrorKind::EndpointUnreachable,
                false,
            ))),
            ScriptedAttempt::Output(Box::new(provider_error_output(
                ProviderRuntimeErrorKind::ProviderTransportUnavailable,
                false,
            ))),
            err_attempt(
                RecoveryDisposition::LogicalInvocationRetry,
                CommitLevel::LifecycleOnly,
                None,
            ),
        ] {
            let expected = if matches!(failure, ScriptedAttempt::UpstreamRejection) {
                "missing_typed_receipt"
            } else {
                "attempt_budget_exhausted"
            };
            let (invoker, ids) = scripted_invoker([
                failure,
                ScriptedAttempt::Output(Box::new(final_provider_output("must not execute".into()))),
            ]);
            let outcome =
                start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
                    .await
                    .unwrap();
            let attempts = llm_attempts(&outcome);
            assert_eq!(ids.lock().unwrap().len(), 1);
            assert_eq!(attempts.len(), 1);
            assert_eq!(attempts[0]["ai_native_recovery"]["decision"], expected);
            assert_eq!(attempts[0]["ai_native_recovery"]["total_attempt_budget"], 1);
            assert!(matches!(
                outcome.stop_reason,
                ExecutionStopReason::Failed(_)
            ));
        }
    }
}

#[tokio::test]
async fn typed_transport_and_configured_failures_share_three_sends() {
    let mut plan = retry_plan(true, 2);
    plan.nodes
        .get_mut("node-llm")
        .unwrap()
        .llm_runtime
        .as_mut()
        .unwrap()
        .provider_instance_id = "mixed-retry-budget".into();
    let (invoker, ids) = scripted_invoker([
        ScriptedAttempt::Output(Box::new(provider_error_output(
            ProviderRuntimeErrorKind::EndpointUnreachable,
            false,
        ))),
        ScriptedAttempt::UpstreamRejection,
        ScriptedAttempt::UpstreamRejection,
        ScriptedAttempt::Output(Box::new(final_provider_output("must not execute".into()))),
    ]);
    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .unwrap();
    let attempts = llm_attempts(&outcome);
    assert_eq!(ids.lock().unwrap().len(), 3);
    assert_eq!(attempts.len(), 3);
    for (index, attempt) in attempts.iter().enumerate() {
        assert_eq!(attempt["ai_native_recovery"]["total_attempt_budget"], 3);
        assert_eq!(
            attempt["ai_native_recovery"]["total_attempts_charged"],
            index + 1
        );
    }
    assert!(matches!(
        outcome.stop_reason,
        ExecutionStopReason::Failed(_)
    ));
}

#[tokio::test]
async fn endpoint_unreachable_before_first_token_retries_with_node_opt_in() {
    let plan = retry_plan(true, 1);
    let (invoker, invocation_ids) = sequenced_invoker([
        provider_error_output(ProviderRuntimeErrorKind::EndpointUnreachable, false),
        final_provider_output("recovered".to_string()),
    ]);

    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .expect("flow should execute");
    let attempts = llm_attempts(&outcome);
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[0]["error_code"], json!("endpoint_unreachable"));
    assert_eq!(attempts[0]["failed_after_first_token"], json!(false));
    assert_eq!(
        attempts[0]["ai_native_recovery"]["provider_inner_attempt"],
        json!(0)
    );
    assert_eq!(attempts[0]["ai_native_recovery"]["outer_attempt"], json!(0));
    assert_eq!(
        attempts[0]["ai_native_recovery"]["decision"],
        json!("retry")
    );
    assert_eq!(attempts[1]["is_retry"], json!(true));
    assert_eq!(attempts[1]["retry_reason"], json!("endpoint_unreachable"));
    assert_eq!(attempts[1]["status"], json!("succeeded"));

    let ids = invocation_ids
        .lock()
        .expect("invocation ids mutex poisoned");
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

#[tokio::test]
async fn endpoint_failure_without_typed_logical_retry_receipt_is_not_replayed() {
    let plan = retry_plan(true, 1);
    let (invoker, invocation_ids) = sequenced_invoker_without_recovery_receipts([
        provider_error_output(ProviderRuntimeErrorKind::EndpointUnreachable, false),
        final_provider_output("must not execute".to_string()),
    ]);

    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .expect("flow failure should remain an execution outcome");
    let attempts = llm_attempts(&outcome);
    assert_eq!(attempts.len(), 1);
    assert_eq!(
        attempts[0]["ai_native_recovery"]["decision"],
        json!("missing_typed_receipt")
    );
    assert_eq!(
        invocation_ids
            .lock()
            .expect("invocation ids mutex poisoned")
            .len(),
        1
    );
}

#[tokio::test]
async fn provider_transport_unavailable_before_first_token_retries_with_node_opt_in() {
    let plan = retry_plan(true, 1);
    let (invoker, invocation_ids) = sequenced_invoker([
        provider_error_output(
            ProviderRuntimeErrorKind::ProviderTransportUnavailable,
            false,
        ),
        final_provider_output("recovered".to_string()),
    ]);

    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .expect("flow should execute");
    let attempts = llm_attempts(&outcome);
    assert_eq!(attempts.len(), 2);
    assert_eq!(
        attempts[0]["error_code"],
        json!("provider_transport_unavailable")
    );
    assert_eq!(attempts[0]["failed_after_first_token"], json!(false));
    assert_eq!(attempts[1]["is_retry"], json!(true));
    assert_eq!(
        attempts[1]["retry_reason"],
        json!("provider_transport_unavailable")
    );
    assert_eq!(attempts[1]["status"], json!("succeeded"));

    let ids = invocation_ids
        .lock()
        .expect("invocation ids mutex poisoned");
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

#[tokio::test]
async fn automatic_transport_retry_budget_exhaustion_keeps_original_error() {
    let plan = retry_plan(true, 1);
    let (invoker, invocation_ids) = sequenced_invoker([
        provider_error_output(ProviderRuntimeErrorKind::EndpointUnreachable, false),
        provider_error_output(ProviderRuntimeErrorKind::EndpointUnreachable, false),
    ]);

    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .expect("flow failure should remain an execution outcome");
    let attempts = llm_attempts(&outcome);
    assert_eq!(attempts.len(), 2);
    assert_eq!(attempts[1]["error_code"], json!("endpoint_unreachable"));
    assert_eq!(
        invocation_ids
            .lock()
            .expect("invocation ids mutex poisoned")
            .len(),
        2
    );
    assert!(matches!(
        outcome.stop_reason,
        ExecutionStopReason::Failed(_)
    ));
}

#[tokio::test]
async fn automatic_transport_retry_rejects_post_token_and_non_endpoint_failures() {
    for (plan, output) in [
        (
            retry_plan(true, 2),
            provider_error_output(ProviderRuntimeErrorKind::EndpointUnreachable, true),
        ),
        (
            retry_plan(true, 2),
            provider_error_output(ProviderRuntimeErrorKind::ProviderTransportUnavailable, true),
        ),
        (
            base_plan(),
            provider_error_output(ProviderRuntimeErrorKind::ProviderInvalidResponse, false),
        ),
    ] {
        let (invoker, invocation_ids) = sequenced_invoker([output]);
        let outcome =
            start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
                .await
                .expect("flow failure should remain an execution outcome");
        assert_eq!(llm_attempts(&outcome).len(), 1);
        assert_eq!(
            invocation_ids
                .lock()
                .expect("invocation ids mutex poisoned")
                .len(),
            1
        );
    }
}

#[test]
fn automatic_transport_retry_uses_bounded_full_jitter() {
    assert_eq!(full_jitter_delay_ms(0, 0), 0);
    assert_eq!(full_jitter_delay_ms(0, 200), 200);
    assert_eq!(full_jitter_delay_ms(0, 201), 0);
    assert_eq!(full_jitter_delay_ms(3, u64::MAX), u64::MAX % 1_001);
    assert!(full_jitter_delay_ms(usize::MAX, u64::MAX) <= 1_000);
}

// The cases below pin the host-side `invoke_llm -> Err` path. Before this change
// that path always passed `None` to the AI Native decision, so the typed receipt
// the provider attached to its error could never authorize a bounded recovery -
// the incident's `missing_typed_receipt` symptom.

fn err_attempt(
    disposition: RecoveryDisposition,
    commit_level: CommitLevel,
    socket_incarnation: Option<u64>,
) -> ScriptedAttempt {
    ScriptedAttempt::Error {
        kind: ProviderRuntimeErrorKind::ProviderTransportUnavailable,
        disposition,
        commit_level,
        socket_incarnation,
    }
}

#[tokio::test]
async fn err_path_socketless_logical_retry_receipt_authorizes_one_bounded_retry() {
    let plan = retry_plan(true, 1);
    let (invoker, invocation_ids) = scripted_invoker([
        err_attempt(
            RecoveryDisposition::LogicalInvocationRetry,
            CommitLevel::LifecycleOnly,
            None,
        ),
        ScriptedAttempt::Output(Box::new(final_provider_output(
            "recovered via err path".to_string(),
        ))),
    ]);

    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .expect("flow should execute");
    let attempts = llm_attempts(&outcome);
    assert_eq!(attempts.len(), 2);
    assert_eq!(
        attempts[0]["ai_native_recovery"]["decision"],
        json!("retry")
    );
    assert_eq!(attempts[0]["ai_native_recovery"]["outer_attempt"], json!(0));
    assert_eq!(
        attempts[0]["ai_native_recovery"]["provider_inner_receipt"]["socket_incarnation"],
        Value::Null
    );
    assert_eq!(
        attempts[0]["error_code"],
        json!("provider_transport_unavailable")
    );
    assert_eq!(attempts[1]["is_retry"], json!(true));
    assert_eq!(attempts[1]["status"], json!("succeeded"));

    let ids = invocation_ids
        .lock()
        .expect("invocation ids mutex poisoned");
    assert_eq!(ids.len(), 2);
    assert_ne!(ids[0], ids[1]);
}

#[tokio::test]
async fn err_path_corrupt_receipt_is_invalid_not_retryable() {
    let plan = retry_plan(true, 1);
    let (invoker, invocation_ids) = scripted_invoker([
        ScriptedAttempt::ErrorWithRawDetails {
            kind: ProviderRuntimeErrorKind::ProviderTransportUnavailable,
            // A recoverable disposition that never names its socket and omits
            // the epoch: present, but not trustworthy.
            details: raw_receipt_details(json!({
                "attempt": 0,
                "transport": "ai_native_websocket",
                "commit_level": "lifecycle_only",
                "disposition": "same_epoch_reconnect",
                "reason": "transport_disconnected",
            })),
        },
        ScriptedAttempt::Output(Box::new(final_provider_output(
            "must not execute".to_string(),
        ))),
    ]);

    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .expect("flow failure should remain an execution outcome");
    assert_eq!(llm_attempts(&outcome).len(), 1);
    assert_eq!(
        llm_attempts(&outcome)[0]["ai_native_recovery"]["decision"],
        json!("invalid_receipt")
    );
    assert_eq!(
        invocation_ids
            .lock()
            .expect("invocation ids mutex poisoned")
            .len(),
        1
    );
}

#[tokio::test]
async fn err_path_terminal_socketless_receipt_stops_without_replay() {
    let plan = retry_plan(true, 1);
    let (invoker, invocation_ids) = scripted_invoker([
        err_attempt(
            RecoveryDisposition::TerminalInterruption,
            CommitLevel::Terminal,
            None,
        ),
        ScriptedAttempt::Output(Box::new(final_provider_output(
            "must not execute".to_string(),
        ))),
    ]);

    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .expect("flow failure should remain an execution outcome");
    let attempts = llm_attempts(&outcome);
    assert_eq!(attempts.len(), 1);
    assert_eq!(
        attempts[0]["ai_native_recovery"]["decision"],
        json!("semantic_terminal")
    );
    assert_eq!(
        attempts[0]["ai_native_recovery"]["original_terminal_preserved"],
        json!(true)
    );
    assert_eq!(
        attempts[0]["error_code"],
        json!("provider_transport_unavailable")
    );
    assert!(matches!(
        outcome.stop_reason,
        ExecutionStopReason::Failed(_)
    ));
    assert_eq!(
        invocation_ids
            .lock()
            .expect("invocation ids mutex poisoned")
            .len(),
        1
    );
}

#[tokio::test]
async fn err_path_without_any_receipt_reports_missing_typed_receipt() {
    for failure in [
        ScriptedAttempt::UnknownOutcome,
        ScriptedAttempt::ErrorWithoutDetails {
            kind: ProviderRuntimeErrorKind::EndpointUnreachable,
        },
        ScriptedAttempt::ErrorWithoutDetails {
            kind: ProviderRuntimeErrorKind::ProviderTransportUnavailable,
        },
        ScriptedAttempt::ErrorWithoutDetails {
            kind: ProviderRuntimeErrorKind::ProviderUpstreamError,
        },
    ] {
        let plan = retry_plan(true, 1);
        let (invoker, invocation_ids) = scripted_invoker([
            failure,
            ScriptedAttempt::Output(Box::new(final_provider_output(
                "must not execute".to_string(),
            ))),
        ]);

        let outcome =
            start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
                .await
                .expect("flow failure should remain an execution outcome");
        assert_eq!(llm_attempts(&outcome).len(), 1);
        assert_eq!(
            llm_attempts(&outcome)[0]["ai_native_recovery"]["decision"],
            json!("missing_typed_receipt")
        );
        assert_eq!(
            invocation_ids
                .lock()
                .expect("invocation ids mutex poisoned")
                .len(),
            1
        );
    }
}

#[tokio::test]
async fn exhausted_error_preserves_first_last_and_final_decision_in_engine_outcome() {
    let (invoker, ids) = scripted_invoker([ScriptedAttempt::ErrorWithRawDetails {
        kind: ProviderRuntimeErrorKind::ProviderTransportUnavailable,
        details: json!({
            "1flowbase_provider_recovery": {"attempt":0,"transport":"ai_native_web_socket","transport_epoch":"$current","socket_incarnation":4,"commit_level":"terminal","disposition":"terminal_interruption","reason":"budget_exhausted"},
            "1flowbase_provider_recovery_diagnostics": {
                "first_failure":{"kind":"websocket_close","close_code":1011,"reason_category":"proxy_failed","socket_incarnation":3,"attempt":0,"consumed_attempts":1},
                "last_failure":{"kind":"websocket_close","close_code":1008,"reason_category":"continuation_unavailable","socket_incarnation":4,"owner_socket_incarnation":3,"attempt":0,"consumed_attempts":1},
                "association_valid":false,"attempts":[],"secret":"SECRET_CANARY"
            }
        }),
    }]);
    let outcome = start_flow_debug_run(
        &base_plan(),
        &json!({"node-start":{"query":"hello"}}),
        &invoker,
    )
    .await
    .unwrap();
    assert_eq!(
        ids.lock().unwrap().len(),
        1,
        "terminal receipt must not cause an outer provider call"
    );
    let attempts = llm_attempts(&outcome);
    let metric = &attempts[0];
    assert_eq!(
        metric["ai_native_recovery"]["decision"],
        "semantic_terminal"
    );
    assert_eq!(
        metric["ai_native_recovery"]["provider_attempts_consumed"],
        1
    );
    assert_eq!(
        metric["1flowbase_provider_recovery_diagnostics"]["first_failure"]["close_code"],
        1011
    );
    let ExecutionStopReason::Failed(failure) = outcome.stop_reason else {
        panic!("expected provider failure")
    };
    assert_eq!(
        failure.error_payload["1flowbase_provider_recovery_diagnostics"]["last_failure"]
            ["close_code"],
        1008
    );
    assert_eq!(
        failure.error_payload["ai_native_recovery"]["decision"],
        "semantic_terminal"
    );
    assert!(!failure.error_payload.to_string().contains("SECRET_CANARY"));
}

#[tokio::test]
async fn observed_http_rejection_is_not_a_failed_settlement() {
    let observed = json!({"billing_status":"reconciliation_failed", "billing_error_code":"provider_usage_unavailable", "charge_skipped":true,"billing_session_id":null,"usage_ledger_id":"usage","cost_ledger_id":"cost"});
    for (status, override_fields, terminal, expected) in [
        (503, json!({}), false, 3),
        (401, json!({}), false, 1),
        (503, json!({}), true, 1),
        (
            503,
            json!({"billing_error_code":"billing_finalize_failed"}),
            false,
            1,
        ),
        (503, json!({"cost_ledger_id":null}), false, 1),
        (503, json!({"billing_session_id":"reserved"}), false, 1),
        (503, json!({"charge_skipped":false}), false, 1),
        (
            503,
            json!({"billing_status":"settled","charge_skipped":false,"billing_session_id":"paid"}),
            false,
            1,
        ),
        (503, json!({"billing_status":"unknown"}), false, 1),
    ] {
        let mut billing = observed.clone();
        billing
            .as_object_mut()
            .unwrap()
            .extend(override_fields.as_object().unwrap().clone());
        let (invoker, ids) = scripted_invoker((0..3).map(|_| ScriptedAttempt::ErrorWithRawDetails {
            kind:ProviderRuntimeErrorKind::ProviderUpstreamError,
            details:json!({"status_code":status,"semantic_terminal":terminal,"_1flowbase_billing":billing}),
        }));
        let outcome = start_flow_debug_run(
            &retry_plan(true, 2),
            &json!({"node-start":{"query":"hello"}}),
            &invoker,
        )
        .await
        .unwrap();
        assert_eq!(ids.lock().unwrap().len(), expected, "{status} {billing}");
        assert_eq!(llm_attempts(&outcome).len(), expected);
        assert!(matches!(
            outcome.stop_reason,
            ExecutionStopReason::Failed(_)
        ));
    }
}

#[tokio::test]
async fn responses_disconnect_replays_with_a_complete_unbilled_observation_only() {
    for streamed in [false, true] {
        for (change, expected) in [
            (json!({}), 2),
            (
                json!({"charge_skipped":false,"billing_session_id":"paid"}),
                1,
            ),
            (json!({"cost_ledger_id":null}), 1),
            (json!({"billing_error_code":"billing_finalize_failed"}), 1),
        ] {
            let mut fee = json!({"billing_status":"reconciliation_failed",
                "billing_error_code":"provider_usage_unavailable", "charge_skipped":true,
                "billing_session_id":null,"usage_ledger_id":"usage","cost_ledger_id":"cost"});
            fee.as_object_mut()
                .unwrap()
                .extend(change.as_object().unwrap().clone());
            let kind = ProviderRuntimeErrorKind::ProviderTransportUnavailable;
            let first = if streamed {
                let mut output = provider_error_output(kind, false);
                output.result.provider_metadata = json!({"_1flowbase_billing":fee,
                    "_1flowbase_upstream_provider_metadata":{}});
                ScriptedAttempt::Output(Box::new(output))
            } else {
                let mut details = raw_receipt_details(json!({"attempt":0,
                    "transport":extension_contracts::RecoveryTransport::AiNativeWebSocket,
                    "transport_epoch":"$current","socket_incarnation":1,"commit_level":"lifecycle_only",
                    "disposition":"logical_invocation_retry","reason":"transport_disconnected"}));
                details["_1flowbase_billing"] = fee;
                ScriptedAttempt::ErrorWithRawDetails { kind, details }
            };
            let (invoker, _) = scripted_invoker([
                first,
                ScriptedAttempt::Output(Box::new(final_provider_output("recovered".into()))),
            ]);
            let mut plan = retry_plan(true, 1);
            let runtime = plan
                .nodes
                .get_mut("node-llm")
                .unwrap()
                .llm_runtime
                .as_mut()
                .unwrap();
            runtime.protocol = "openai_responses".into();
            runtime.provider_instance_id = format!("observed-ws-{streamed}");
            let outcome =
                start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
                    .await
                    .unwrap();
            let attempts = llm_attempts(&outcome);
            assert_eq!(attempts[0]["ai_native_recovery"]["decision"], "retry");
            assert_eq!(attempts.len(), expected, "streamed={streamed} {change}");
            assert_eq!(
                matches!(outcome.stop_reason, ExecutionStopReason::Failed(_)),
                expected == 1
            );
        }
    }
}

#[tokio::test]
async fn http_rejection_with_typed_receipt_obeys_commit_fence() {
    for (commit, disposition, expected) in [
        ("lifecycle_only", "logical_invocation_retry", 3),
        ("terminal", "semantic_terminal", 1),
        ("semantic_committed", "logical_invocation_retry", 1),
    ] {
        let mut details = raw_receipt_details(json!({"attempt":0,"transport":"provider_http",
            "transport_epoch":"$current","commit_level":commit,"disposition":disposition,"reason":"budget_exhausted"}));
        details["status_code"] = json!(503);
        details["_1flowbase_billing"] = json!({"billing_status":"reconciliation_failed", "billing_error_code":"provider_usage_unavailable", "charge_skipped":true,"billing_session_id":null,"usage_ledger_id":"usage","cost_ledger_id":"cost"});
        let (invoker, ids) = scripted_invoker([
            ScriptedAttempt::ErrorWithRawDetails {
                kind: ProviderRuntimeErrorKind::ProviderUpstreamError,
                details: details.clone(),
            },
            ScriptedAttempt::ErrorWithRawDetails {
                kind: ProviderRuntimeErrorKind::ProviderUpstreamError,
                details,
            },
            ScriptedAttempt::Output(Box::new(final_provider_output("recovered".into()))),
        ]);
        // A logical retry spends a partition token; never drain another test's bucket.
        let mut plan = retry_plan(true, 2);
        plan.nodes
            .get_mut("node-llm")
            .unwrap()
            .llm_runtime
            .as_mut()
            .unwrap()
            .provider_instance_id = format!("observed-{commit}");
        let outcome =
            start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
                .await
                .unwrap();
        assert_eq!(
            ids.lock().unwrap().len(),
            expected,
            "{commit} {disposition}"
        );
        assert_eq!(llm_attempts(&outcome).len(), expected);
    }
}

#[tokio::test]
async fn live_output_fences_returned_http_errors_even_with_a_logical_retry_receipt() {
    for typed in [None, Some(false), Some(true)] {
        for (event, token) in [
            (
                ProviderStreamEvent::TextDelta {
                    delta: "visible".into(),
                },
                true,
            ),
            (
                ProviderStreamEvent::ReasoningSignatureDelta {
                    signature: "opaque".into(),
                },
                false,
            ),
        ] {
            let mut details = if typed == Some(true) {
                raw_receipt_details(json!({"attempt":0,"transport":"provider_http",
                "transport_epoch":"$current","commit_level":"lifecycle_only","disposition":"logical_invocation_retry","reason":"budget_exhausted"}))
            } else {
                json!({})
            };
            if typed.is_some() {
                details["status_code"] = json!(503);
            } else {
                details = Value::Null;
            }
            let (invoker, ids) = scripted_invoker([ScriptedAttempt::ForwardedError {
                details,
                event: Box::new(event),
            }]);
            let outcome = start_flow_debug_run(
                &retry_plan(true, 2),
                &json!({"node-start":{"query":"hello"}}),
                &invoker,
            )
            .await
            .unwrap();
            assert_eq!(ids.lock().unwrap().len(), 1);
            assert_eq!(
                llm_attempts(&outcome)[0]["failed_after_first_token"],
                json!(token)
            );
            assert!(matches!(
                outcome.stop_reason,
                ExecutionStopReason::Failed(_)
            ));
        }
    }
}

#[tokio::test]
async fn uncommitted_corrections_agree_with_or_without_live_writer() {
    for live in [false, true] {
        for protocol_failure in [false, true] {
            for (enabled, retries, expected) in [(false, 1, 1), (true, 0, 1), (true, 1, 2)] {
                let mut first = provider_output(ProviderInvocationResult {
                    finish_reason: Some(if protocol_failure {
                        ProviderFinishReason::Error
                    } else {
                        ProviderFinishReason::Stop
                    }),
                    provider_metadata: json!({"_1flowbase_billing":{"billing_status":"reconciliation_failed","billing_error_code":"provider_usage_unavailable","charge_skipped":true,"billing_session_id":null,"usage_ledger_id":"usage","cost_ledger_id":"cost"},"_1flowbase_upstream_provider_metadata":{}}),
                    ..Default::default()
                });
                if protocol_failure {
                    first.events.insert(
                        0,
                        ProviderStreamEvent::OutputProtocolFailure {
                            failure: ProviderOutputProtocolFailure {
                                protocol: "dsml".into(),
                                error_code: "ambiguous_envelope".into(),
                                message: "ambiguous tool call".into(),
                                retry_feedback: "Emit a single envelope".into(),
                                provider_details: json!({}),
                            },
                        },
                    );
                }
                let (mut invoker, ids) =
                    sequenced_invoker([first, provider_output(final_llm_response("corrected"))]);
                invoker.forward_output = live;
                let outcome = start_flow_debug_run(
                    &retry_plan(enabled, retries),
                    &json!({"node-start":{"query":"hello"}}),
                    &invoker,
                )
                .await
                .unwrap();
                assert_eq!(
                    ids.lock().unwrap().len(),
                    expected,
                    "live={live} protocol={protocol_failure}"
                );
                assert_eq!(llm_attempts(&outcome).len(), expected);
                assert_eq!(
                    matches!(outcome.stop_reason, ExecutionStopReason::Failed(_)),
                    expected == 1
                );
                if expected == 2 {
                    assert_eq!(
                        outcome
                            .node_traces
                            .iter()
                            .find(|t| t.node_id == "node-llm")
                            .unwrap()
                            .output_payload["text"],
                        "corrected"
                    );
                    assert_eq!(
                        invoker.last_message.lock().unwrap().as_deref()
                            == Some("Emit a single envelope"),
                        protocol_failure
                    );
                }
            }
        }
    }
}

#[tokio::test]
async fn settled_or_indeterminate_billing_fences_returned_errors_even_inside_wrappers() {
    let free = json!({"billing_status":"settled","charge_skipped":true,"billing_session_id":null,"usage_ledger_id":"u","cost_ledger_id":"c"});
    for (billing, expected) in [
        (
            json!({"billing_status":"settled","charge_skipped":false,"billing_session_id":"paid","usage_ledger_id":"u","cost_ledger_id":"c"}),
            1,
        ),
        (json!({"billing_status":"settled"}), 1),
        (
            json!({"billing_status":"reconciliation_failed","billing_error_code":"billing_finalize_failed"}),
            1,
        ),
        (free.clone(), 2),
    ] {
        let mut first = provider_output(ProviderInvocationResult {
            finish_reason: Some(ProviderFinishReason::Error),
            ..Default::default()
        });
        first.result.provider_metadata = json!({"_1flowbase_billing":billing,"_1flowbase_upstream_provider_metadata":{"_1flowbase_billing":free,"_1flowbase_upstream_provider_metadata":{}}});
        let (invoker, ids) =
            sequenced_invoker([first, provider_output(final_llm_response("second"))]);
        let outcome = start_flow_debug_run(
            &retry_plan(true, 1),
            &json!({"node-start":{"query":"hello"}}),
            &invoker,
        )
        .await
        .unwrap();
        assert_eq!(ids.lock().unwrap().len(), expected, "{billing}");
        assert_eq!(llm_attempts(&outcome)[0]["billing"], billing);
        assert_eq!(
            matches!(outcome.stop_reason, ExecutionStopReason::Failed(_)),
            expected == 1
        );
    }
}
