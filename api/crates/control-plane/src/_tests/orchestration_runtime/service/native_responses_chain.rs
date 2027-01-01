use super::*;
use crate::ports::{ProviderRuntimeInvocationOutput, ProviderTransportPayload};
use plugin_framework::provider_contract::{
    ProviderFinishReason, ProviderInvocationResult, ProviderOutputItemPhase, ProviderStreamEvent,
    ProviderToolCall,
};

#[tokio::test]
async fn native_prewarm_tool_and_client_output_complete_without_external_callbacks() {
    let tool_item = json!({"type":"function_call", "id":"fc_native", "call_id":"call_native",
        "name":"lookup_weather", "arguments":"{\"city\":\"Shanghai\"}"});
    let (service, captured) =
        OrchestrationRuntimeService::for_tests_with_captured_provider_outputs(vec![
            ProviderRuntimeInvocationOutput {
                events: vec![ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::Stop,
                }],
                result: ProviderInvocationResult {
                    response_id: Some("upstream-pwarm".into()),
                    finish_reason: Some(ProviderFinishReason::Stop),
                    ..Default::default()
                },
            },
            ProviderRuntimeInvocationOutput {
                events: vec![
                    ProviderStreamEvent::OutputItem {
                        phase: ProviderOutputItemPhase::Added,
                        output_index: 0,
                        item: tool_item.clone(),
                    },
                    ProviderStreamEvent::OutputItem {
                        phase: ProviderOutputItemPhase::Done,
                        output_index: 0,
                        item: tool_item.clone(),
                    },
                    ProviderStreamEvent::Finish {
                        reason: ProviderFinishReason::ToolCall,
                    },
                ],
                result: ProviderInvocationResult {
                    response_id: Some("upstream-tool-round".into()),
                    tool_calls: vec![ProviderToolCall {
                        namespace: None,
                        id: "call_native".into(),
                        name: "lookup_weather".into(),
                        arguments: json!({"city":"Shanghai"}),
                        provider_metadata: json!({}),
                    }],
                    finish_reason: Some(ProviderFinishReason::ToolCall),
                    usage: plugin_framework::provider_contract::ProviderUsage {
                        input_tokens: Some(31),
                        output_tokens: Some(7),
                        total_tokens: Some(38),
                        ..Default::default()
                    },
                    ..Default::default()
                },
            },
            text_output(true),
        ]);
    service.enable_native_responses_fixture().await;
    let seeded = service
        .seed_application_with_flow("Native warmup chain")
        .await;
    let tools = json!([{"type":"function", "name":"lookup_weather", "description":"Lookup weather",
        "parameters":{"type":"object","properties":{"city":{"type":"string"}},"required":["city"]}}]);
    let initial_input = json!([{"role":"user","content":"weather"}]);
    let start = || StartFlowDebugRunCommand {
        actor_user_id: seeded.actor_user_id,
        application_id: seeded.application_id,
        input_payload: json!({"node-start":{"query":"weather"}}),
        document_snapshot: None,
        debug_session_id: None,
    };
    let prewarm = service.start_flow_debug_run(start()).await.unwrap();
    let prewarm = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: prewarm.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            ProviderTransportPayload::openai_responses(json!({"model":"gpt-5.4-mini",
        "generate":false,"tools":tools,"input":initial_input}))
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        prewarm.flow_run.status,
        domain::FlowRunStatus::Succeeded,
        "empty native warmup must remain successful: {:?}",
        prewarm.flow_run.error_payload
    );
    let continuation = service
        .native_continuation_fixture(prewarm.flow_run.id)
        .await;
    assert!(
        continuation.native_history().is_some(),
        "proof must come from empty successful provider events"
    );
    let turn = service.start_flow_debug_run(start()).await.unwrap();
    let payload = ProviderTransportPayload::openai_responses(json!({"model":"gpt-5.4-mini",
        "previous_response_id":format!("resp_{}",prewarm.flow_run.id),"tools":tools,"input":[]}))
    .unwrap()
    .bind_openai_continuation(continuation)
    .unwrap();
    let waiting = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: turn.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            payload,
        )
        .await
        .unwrap();
    assert_eq!(
        waiting.flow_run.status,
        domain::FlowRunStatus::Succeeded,
        "client-owned native tool output completes sampling: {:?}",
        waiting.flow_run.error_payload
    );
    assert!(waiting.callback_tasks.is_empty());
    let llm = waiting
        .node_runs
        .iter()
        .find(|node| node.node_type == "llm")
        .unwrap();
    assert_eq!(llm.metrics_payload["usage"]["input_tokens"], 31);
    assert_eq!(llm.metrics_payload["usage"]["output_tokens"], 7);
    assert_eq!(llm.output_payload["tool_calls"][0]["id"], "call_native");
    let continuation = service
        .native_continuation_fixture(waiting.flow_run.id)
        .await;
    let history = continuation
        .native_history()
        .expect("tool round continuation history");
    let mut full_input = initial_input.as_array().unwrap().clone();
    full_input.push(tool_item.clone());
    let client_output = json!({"type":"function_call_output","call_id":"call_native",
        "output":"sunny\0opaque","future":{"untouched":[1,null,false]}});
    full_input.push(client_output.clone());
    crate::_tests::validate_full_retry_input(
        &Value::Array(full_input),
        history,
        &["call_native".into()],
    )
    .expect("tool round proof preserves prewarm and formal tool item");
    let followup = service.start_flow_debug_run(start()).await.unwrap();
    let wire = json!({"model":"gpt-5.4-mini",
        "previous_response_id":format!("resp_{}",waiting.flow_run.id),
        "tools":tools,"input":[client_output]});
    let payload = ProviderTransportPayload::openai_responses(wire.clone())
        .unwrap()
        .bind_openai_continuation(continuation)
        .unwrap();
    let completed = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: followup.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            payload,
        )
        .await
        .unwrap();
    assert_eq!(
        completed.flow_run.status,
        domain::FlowRunStatus::Succeeded,
        "client output must start a new sampling invocation: {:?}",
        completed.flow_run.error_payload
    );
    assert!(completed.callback_tasks.is_empty());
    assert!(prewarm.callback_tasks.is_empty());
    {
        let inputs = captured.lock().unwrap();
        assert_eq!(inputs.len(), 3);
        let forwarded = &inputs[2].native_transport.as_ref().unwrap().wire_body;
        assert_eq!(forwarded["input"], wire["input"]);
        assert_eq!(forwarded["previous_response_id"], "upstream-tool-round");
    }
    for run_id in [
        prewarm.flow_run.id,
        waiting.flow_run.id,
        completed.flow_run.id,
    ] {
        assert_eq!(
            service
                .list_model_failover_attempt_ledger(run_id)
                .await
                .len(),
            1
        );
    }
}

#[tokio::test]
async fn failed_and_length_limited_native_invocations_never_publish_history_proof() {
    for (finish_reason, expected_status) in [
        (ProviderFinishReason::Error, domain::FlowRunStatus::Failed),
        (
            ProviderFinishReason::Length,
            domain::FlowRunStatus::Incomplete,
        ),
    ] {
        // The item lifecycle itself is valid and complete; it is the response that failed
        // or hit its output limit. Completed partial items do not prove a complete response.
        let item = json!({"type":"message","id":"msg_partial","role":"assistant",
            "content":[{"type":"output_text","text":"partial answer"}]});
        let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![
            ProviderRuntimeInvocationOutput {
                events: vec![
                    ProviderStreamEvent::OutputItem {
                        phase: ProviderOutputItemPhase::Added,
                        output_index: 0,
                        item: item.clone(),
                    },
                    ProviderStreamEvent::OutputItem {
                        phase: ProviderOutputItemPhase::Done,
                        output_index: 0,
                        item,
                    },
                    ProviderStreamEvent::Finish {
                        reason: finish_reason.clone(),
                    },
                ],
                result: ProviderInvocationResult {
                    response_id: Some("upstream-partial".into()),
                    final_content: Some("partial answer".into()),
                    finish_reason: Some(finish_reason.clone()),
                    ..Default::default()
                },
            },
        ]);
        service.enable_native_responses_fixture().await;
        let seeded = service
            .seed_application_with_flow("Native unsuccessful history")
            .await;
        let started = service
            .start_flow_debug_run(StartFlowDebugRunCommand {
                actor_user_id: seeded.actor_user_id,
                application_id: seeded.application_id,
                input_payload: json!({"node-start":{"query":"original request"}}),
                document_snapshot: None,
                debug_session_id: None,
            })
            .await
            .unwrap();
        let flow_run_id = started.flow_run.id;
        let ended = service
            .continue_native_responses_fixture(
                ContinueFlowDebugRunCommand {
                    application_id: seeded.application_id,
                    flow_run_id,
                    workspace_id: Uuid::nil(),
                },
                ProviderTransportPayload::openai_responses(json!({"model":"gpt-5.4-mini",
            "input":[{"role":"user","content":"original request"}]}))
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            ended.flow_run.status, expected_status,
            "finish reason {finish_reason:?}"
        );
        let continuation = service
            .optional_native_continuation_fixture(flow_run_id)
            .await;
        assert!(
            continuation
                .as_ref()
                .and_then(|value| value.native_history())
                .is_none(),
            "a failed or length-limited real invoker response must not publish complete history"
        );
        assert_eq!(
            service
                .list_model_failover_attempt_ledger(flow_run_id)
                .await
                .len(),
            1,
            "no fixture fallback or hidden retry may manufacture a successful response"
        );
    }
}

#[tokio::test]
async fn unfinished_native_output_item_never_creates_complete_history_proof() {
    // A response ID and Stop alone cannot turn an unfinished item into empty prewarm.
    let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![
        ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::OutputItem {
                    phase: ProviderOutputItemPhase::Added,
                    output_index: 0,
                    item: json!({"type":"message","id":"msg_open","role":"assistant","content":[]}),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::Stop,
                },
            ],
            result: ProviderInvocationResult {
                response_id: Some("upstream-open-item".into()),
                finish_reason: Some(ProviderFinishReason::Stop),
                ..Default::default()
            },
        },
    ]);
    service.enable_native_responses_fixture().await;
    let seeded = service
        .seed_application_with_flow("Native unfinished output")
        .await;
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({"node-start":{"query":"original request"}}),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();
    let flow_run_id = started.flow_run.id;
    service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id,
                workspace_id: Uuid::nil(),
            },
            ProviderTransportPayload::openai_responses(json!({"model":"gpt-5.4-mini",
        "input":[{"role":"user","content":"original request"}]}))
            .unwrap(),
        )
        .await
        .expect("the real service must persist the terminal outcome");
    let continuation = service
        .optional_native_continuation_fixture(flow_run_id)
        .await;
    assert!(
        continuation
            .as_ref()
            .and_then(|value| value.native_history())
            .is_none(),
        "Added without Done must never masquerade as successful empty output"
    );
    assert_eq!(
        service
            .list_model_failover_attempt_ledger(flow_run_id)
            .await
            .len(),
        1
    );
}

fn text_output(formal_native: bool) -> ProviderRuntimeInvocationOutput {
    let item = json!({"type":"message","id":"msg_selected","role":"assistant","status":"completed","content":[{"type":"output_text","text":"selected transport reply","annotations":[]}]});
    let mut events = Vec::new();
    if formal_native {
        events.extend([
            ProviderStreamEvent::OutputItem {
                phase: ProviderOutputItemPhase::Added,
                output_index: 0,
                item: item.clone(),
            },
            ProviderStreamEvent::OutputItem {
                phase: ProviderOutputItemPhase::Done,
                output_index: 0,
                item,
            },
        ]);
    }
    events.push(ProviderStreamEvent::Finish {
        reason: ProviderFinishReason::Stop,
    });
    ProviderRuntimeInvocationOutput {
        events,
        result: ProviderInvocationResult {
            final_content: Some("selected transport reply".into()),
            response_id: Some("upstream-selected".into()),
            finish_reason: Some(ProviderFinishReason::Stop),
            ..Default::default()
        },
    }
}

fn preferred_notice() -> ProviderTransportPayload {
    ProviderTransportPayload::openai_responses(
        json!({"model":"gpt-5.4-mini","input":[{"type":"function_call_output","output":"notice"}]}),
    )
    .unwrap()
    .preferred()
}

#[tokio::test]
async fn preferred_selected_mode_controls_real_executor_output_recovery_and_metadata() {
    use plugin_framework::provider_contract::{
        ProviderRecoveryDirective, RecoveryPolicy, PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY,
    };
    for (native_target, formal_output, expected_success) in [
        (false, false, true),
        (true, false, false),
        (true, true, true),
    ] {
        let (service, captured) =
            OrchestrationRuntimeService::for_tests_with_captured_provider_outputs(vec![
                text_output(formal_output),
            ]);
        if native_target {
            service.enable_native_responses_fixture().await;
        }
        let seeded = service
            .seed_application_with_flow("Preferred selected transport")
            .await;
        let started = service
            .start_flow_debug_run(StartFlowDebugRunCommand {
                actor_user_id: seeded.actor_user_id,
                application_id: seeded.application_id,
                input_payload: json!({"node-start":{"query":"canonical notice"}}),
                document_snapshot: None,
                debug_session_id: None,
            })
            .await
            .unwrap();
        let detail = service
            .continue_native_responses_fixture(
                ContinueFlowDebugRunCommand {
                    application_id: seeded.application_id,
                    flow_run_id: started.flow_run.id,
                    workspace_id: Uuid::nil(),
                },
                preferred_notice(),
            )
            .await
            .unwrap();
        assert_eq!(
            detail.flow_run.status,
            if expected_success {
                domain::FlowRunStatus::Succeeded
            } else {
                domain::FlowRunStatus::Failed
            },
            "{:?}",
            detail.flow_run.error_payload
        );
        {
            let inputs = captured.lock().unwrap();
            assert_eq!(inputs.len(), 1);
            assert_eq!(inputs[0].native_transport.is_some(), native_target);
            let directive: ProviderRecoveryDirective = serde_json::from_value(
                inputs[0].run_context[PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY].clone(),
            )
            .unwrap();
            assert_eq!(
                matches!(directive.policy, RecoveryPolicy::NativeOpaque { .. }),
                native_target
            );
        }
        if !native_target {
            assert!(service
                .optional_native_continuation_fixture(started.flow_run.id)
                .await
                .is_none());
            assert!(!detail
                .flow_run
                .output_payload
                .to_string()
                .contains("native_response"));
        }
        if native_target && !formal_output {
            assert!(detail
                .flow_run
                .error_payload
                .as_ref()
                .expect("native failure payload")
                .to_string()
                .contains("missing or duplicate formal output item"));
        }
    }
}

#[tokio::test]
async fn required_native_affinity_never_falls_back_in_the_real_executor() {
    let (service, captured) = OrchestrationRuntimeService::for_tests_with_captured_provider_outputs(
        vec![text_output(false)],
    );
    service.enable_native_responses_fixture().await;
    let seeded = service
        .seed_application_with_flow("Required affinity")
        .await;
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({"node-start":{"query":"canonical notice"}}),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();
    let required = preferred_notice().with_affinity(crate::ports::ProviderTransportAffinity::new(
        Uuid::now_v7().to_string(),
        "fixture_provider",
        "openai_compatible",
        "gpt-5.4-mini",
    ));
    let detail = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: started.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            required,
        )
        .await
        .unwrap();
    assert_eq!(detail.flow_run.status, domain::FlowRunStatus::Failed);
    assert!(captured.lock().unwrap().is_empty());
}

#[tokio::test]
async fn semantic_callback_resume_with_preferred_sidecar_keeps_selected_semantic_recovery() {
    semantic_callback(None, false, domain::FlowRunStatus::Succeeded).await;
    semantic_callback(
        Some(unavailable_owner_output("continuation_owner_unavailable")),
        false,
        domain::FlowRunStatus::Succeeded,
    )
    .await;
}

#[tokio::test]
async fn semantic_cursor_uses_only_remaining_node_sends_after_websocket_inner_exhaustion() {
    // A plain disconnect and the last inner attempt use the same charged replay.
    semantic_callback(
        Some(unavailable_owner_output("transport_disconnected")),
        true,
        domain::FlowRunStatus::Succeeded,
    )
    .await;
    for streamed in [false, true] {
        let failure = || {
            let mut output = unavailable_owner_output("budget_exhausted");
            let metadata = &mut output.result.provider_metadata;
            metadata["__fixture_recovery_failure"]["socket_incarnation"] = json!(5);
            metadata["__fixture_recovery_streamed"] = json!(streamed);
            output
        };
        semantic_callback(Some(failure()), true, domain::FlowRunStatus::Succeeded).await;
        semantic_callback(Some(failure()), false, domain::FlowRunStatus::Failed).await;
    }
}

#[tokio::test]
async fn semantic_cursor_requires_completed_no_charge_observation_for_missing_usage() {
    for (patch, expected) in [
        (json!({}), domain::FlowRunStatus::Succeeded),
        (
            json!({"billing_session_id":"reserved"}),
            domain::FlowRunStatus::Failed,
        ),
        (
            json!({"cost_ledger_id":null}),
            domain::FlowRunStatus::Failed,
        ),
        (
            json!({"billing_error_code":"billing_finalize_failed"}),
            domain::FlowRunStatus::Failed,
        ),
        (
            json!({"charge_skipped":false}),
            domain::FlowRunStatus::Failed,
        ),
    ] {
        let mut failure = unavailable_owner_output("budget_exhausted");
        let metadata = &mut failure.result.provider_metadata;
        metadata["__fixture_recovery_failure"]["socket_incarnation"] = json!(5);
        metadata["__fixture_recovery_streamed"] = json!(true);
        let mut billing = json!({"billing_status":"reconciliation_failed", "billing_error_code":"provider_usage_unavailable",
            "charge_skipped":true, "billing_session_id":null, "usage_ledger_id":"usage", "cost_ledger_id":"cost"});
        billing
            .as_object_mut()
            .unwrap()
            .extend(patch.as_object().unwrap().clone());
        metadata["_1flowbase_billing"] = billing;
        metadata["_1flowbase_upstream_provider_metadata"] = json!({});
        semantic_callback(Some(failure), true, expected).await;
    }
}

#[tokio::test]
async fn semantic_cursor_keeps_commit_billing_and_non_transport_vetoes_with_spare_budget() {
    let streamed = || {
        let mut failure = unavailable_owner_output("budget_exhausted");
        failure.result.provider_metadata["__fixture_recovery_streamed"] = json!(true);
        failure
    };
    let mut committed = streamed();
    committed.events.push(ProviderStreamEvent::TextDelta {
        delta: "already delivered".into(),
    });
    let mut tool_started = streamed();
    tool_started
        .events
        .push(ProviderStreamEvent::ToolCallDelta {
            call_id: "next-action".into(),
            delta: json!({"name":"send"}),
        });
    let mut billed = streamed();
    billed.result.provider_metadata["_1flowbase_billing"] = json!({
        "billing_status":"settled", "billing_session_id":"paid", "charge_skipped":false,
        "usage_ledger_id":"usage", "cost_ledger_id":"cost"
    });
    billed.result.provider_metadata["_1flowbase_upstream_provider_metadata"] = json!({});
    let mut auth = unavailable_owner_output("budget_exhausted");
    auth.result.provider_metadata["__fixture_auth_failure"] = json!(true);
    let rejected = unavailable_owner_output("transport_rejected");
    for failure in [committed, tool_started, billed, auth, rejected] {
        semantic_callback(Some(failure), true, domain::FlowRunStatus::Failed).await;
    }
}

async fn semantic_callback(
    failure: Option<ProviderRuntimeInvocationOutput>,
    retry_enabled: bool,
    expected: domain::FlowRunStatus,
) {
    use plugin_framework::provider_contract::{
        ProviderInvocationCapability, ProviderRecoveryDirective, RecoveryPolicy,
        PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY,
    };
    let calls = vec![ProviderToolCall {
        namespace: None,
        id: "call-selected".into(),
        name: "lookup_weather".into(),
        arguments: json!({}),
        provider_metadata: json!({}),
    }];
    let mut outputs = vec![
        ProviderRuntimeInvocationOutput {
            events: vec![ProviderStreamEvent::Finish {
                reason: ProviderFinishReason::ToolCall,
            }],
            result: ProviderInvocationResult {
                tool_calls: calls,
                finish_reason: Some(ProviderFinishReason::ToolCall),
                ..Default::default()
            },
        },
        text_output(false),
    ];
    let cursor = failure.is_some();
    if let Some(failure) = failure {
        outputs[0].result.response_id = Some("resp_before_idle".into());
        outputs[0].result.provider_metadata = json!({"transport":"responses_websocket"});
        outputs.insert(1, failure);
    }
    let (service, captured) =
        OrchestrationRuntimeService::for_tests_with_captured_provider_outputs(outputs);
    let seeded = service.seed_application_with_flow("Preferred resume").await;
    let mut document = service
        .editor_state_for_tests(seeded.application_id, seeded.actor_user_id)
        .await
        .draft
        .document;
    let config = &mut document["graph"]["nodes"][1]["config"];
    config["retry_enabled"] = json!(retry_enabled);
    config["max_retries"] = json!(1);
    config["retry_interval_ms"] = json!(0);
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({"node-start":{"query":"weather"}}),
            document_snapshot: Some(document),
            debug_session_id: None,
        })
        .await
        .unwrap();
    let waiting = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: started.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            preferred_notice(),
        )
        .await
        .unwrap();
    assert_eq!(
        waiting.flow_run.status,
        domain::FlowRunStatus::WaitingCallback
    );
    let completed = service.complete_callback_task(CompleteCallbackTaskCommand {
        anthropic_continuation: None,
        responses_continuation:None, transport_connection_scope:None, observation_context:None,
        native_transport:Some(preferred_notice()), actor_user_id:seeded.actor_user_id,
        application_id:seeded.application_id, callback_task_id:waiting.callback_tasks[0].id,
        response_payload:json!({"tool_results":[{"tool_call_id":"call-selected","content":"sunny"}]}),
    }).await.unwrap();
    assert_eq!(
        completed.flow_run.status, expected,
        "{:?}",
        completed.flow_run.error_payload
    );
    let inputs = captured.lock().unwrap();
    let rebuilt = cursor && expected == domain::FlowRunStatus::Succeeded;
    assert_eq!(inputs.len(), if rebuilt { 3 } else { 2 });
    if cursor {
        assert_eq!(
            inputs[1].previous_response_id.as_deref(),
            Some("resp_before_idle")
        );
        assert_eq!(inputs[1].messages.len(), 1);
        assert_eq!(
            inputs[1].messages[0].tool_call_id.as_deref(),
            Some("call-selected")
        );
    }
    if expected == domain::FlowRunStatus::Failed {
        let error = completed.flow_run.error_payload.as_ref().unwrap();
        // Only the verified, uncharged disconnects stopped by the disabled node
        // are eligible here. The other failures exercise commit and billing vetoes.
        assert_eq!(error["semantic_reissue_ready"] == true, !retry_enabled);
        assert!(error.get("semantic_cursor_rebuilt").is_none());
        let audit = &error["ai_native_recovery"];
        assert_eq!(
            audit["total_attempt_budget"],
            if retry_enabled { 2 } else { 1 }
        );
        assert_eq!(audit["total_attempts_charged"], 1);
        assert_eq!(audit["original_terminal_preserved"], true);
        if !retry_enabled {
            assert_eq!(
                audit["provider_inner_receipt"]["reason"],
                "budget_exhausted"
            );
            assert_eq!(audit["decision"], "attempt_budget_exhausted");
        }
    }
    if rebuilt {
        assert!(inputs[2].previous_response_id.is_none());
        assert!(!inputs[2]
            .required_capabilities
            .contains(&ProviderInvocationCapability::NativeContinuationSupported));
        assert_eq!(inputs[2].system, inputs[0].system);
        assert!(inputs[2].messages.starts_with(&inputs[0].messages));
        assert_eq!(inputs[2].messages.len(), inputs[0].messages.len() + 2);
        let assistant = &inputs[2].messages[inputs[0].messages.len()];
        assert_eq!(
            assistant.tool_calls.as_ref().unwrap()[0]["id"],
            "call-selected"
        );
        let before = &inputs[1].run_context[PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY];
        let after = &inputs[2].run_context[PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY];
        assert_eq!(before["policy"]["budget"]["max_inner_attempts"], 1);
        assert_eq!(before["policy"], after["policy"]);
        assert_ne!(before["transport_epoch"], after["transport_epoch"]);
        assert_eq!(
            inputs[2]
                .messages
                .iter()
                .filter(|m| m.tool_call_id.as_deref() == Some("call-selected"))
                .count(),
            1
        );
        assert!(inputs[2].messages.ends_with(&inputs[1].messages));
    }
    for input in inputs.iter() {
        assert!(input.native_transport.is_none());
        let directive: ProviderRecoveryDirective = serde_json::from_value(
            input.run_context[PROVIDER_RECOVERY_DIRECTIVE_CONTEXT_KEY].clone(),
        )
        .unwrap();
        assert!(matches!(
            directive.policy,
            RecoveryPolicy::SemanticMapped { .. }
        ));
    }
}

#[tokio::test]
async fn selected_input_fact_commits_before_provider_output_and_failure_prevents_invocation() {
    for fail_commit in [false, true] {
        let stream = std::sync::Arc::new(crate::_tests::RecordingRuntimeEventStream::default());
        let mut output = text_output(false);
        output.events.insert(
            0,
            ProviderStreamEvent::TextDelta {
                delta: "selected transport reply".into(),
            },
        );
        let (service, captured) =
            OrchestrationRuntimeService::for_tests_with_captured_provider_outputs(vec![output]);
        let service = std::sync::Arc::new(service.with_runtime_event_stream(stream.clone()));
        let seeded = service
            .seed_application_with_flow("Selected input commit gate")
            .await;
        let started = service
            .start_flow_debug_run(StartFlowDebugRunCommand {
                actor_user_id: seeded.actor_user_id,
                application_id: seeded.application_id,
                input_payload: json!({"node-start":{"query":"canonical notice"}}),
                document_snapshot: None,
                debug_session_id: None,
            })
            .await
            .unwrap();
        let run_id = started.flow_run.id;
        let (entered, release) = service.gate_llm_selection_fixture(fail_commit);
        let owner = tokio::spawn({
            let service = service.clone();
            async move {
                service
                    .continue_native_responses_fixture(
                        ContinueFlowDebugRunCommand {
                            application_id: seeded.application_id,
                            flow_run_id: run_id,
                            workspace_id: Uuid::nil(),
                        },
                        preferred_notice(),
                    )
                    .await
            }
        });
        tokio::time::timeout(std::time::Duration::from_secs(3), entered.notified())
            .await
            .unwrap();
        assert!(
            captured.lock().unwrap().is_empty(),
            "provider ran before selection commit"
        );
        assert!(!owner.is_finished());
        assert!(service
            .llm_selection_events_fixture(run_id)
            .await
            .iter()
            .all(|event| event.event_type != crate::ports::LlmInputSelection::EVENT_TYPE));
        release.notify_one();
        let detail = owner.await.unwrap().unwrap();
        let rows = service.llm_selection_events_fixture(run_id).await;
        let selected = rows
            .iter()
            .filter(|event| event.event_type == crate::ports::LlmInputSelection::EVENT_TYPE)
            .collect::<Vec<_>>();
        if fail_commit {
            assert!(
                captured.lock().unwrap().is_empty(),
                "provider ran after selection commit failed"
            );
            assert!(selected.is_empty());
            assert_eq!(detail.flow_run.status, domain::FlowRunStatus::Failed);
        } else {
            assert_eq!(captured.lock().unwrap().len(), 1);
            assert_eq!(selected.len(), 1);
            assert_eq!(selected[0].source, domain::RuntimeEventSource::Host);
            assert_eq!(selected[0].trust_level, domain::RuntimeTrustLevel::HostFact);
            assert_eq!(selected[0].payload["representation"], "semantic_mapped");
            let live = stream.events();
            let selection_index = live
                .iter()
                .position(|event| event.event_type == crate::ports::LlmInputSelection::EVENT_TYPE)
                .unwrap();
            let output_index = live
                .iter()
                .position(|event| event.event_type == "text_delta")
                .unwrap();
            assert!(selection_index < output_index);
            assert_eq!(detail.flow_run.status, domain::FlowRunStatus::Succeeded);
        }
    }
}

#[tokio::test]
async fn native_client_tool_completion_commits_durable_formal_items() {
    for custom in [false, true] {
        let item = if custom {
            json!({"type":"custom_tool_call","id":"ct_opaque","call_id":"call_delivery",
                "name":"exec","input":"read\0opaque","future":{"preserve":[1,null,false]}})
        } else {
            json!({"type":"function_call","id":"fc_opaque","call_id":"call_delivery",
                "name":"exec","arguments":"{ \"path\": \"fixture\" }","future":{"preserve":[1,null,false]}})
        };
        let output = ProviderRuntimeInvocationOutput {
            events: [
                ProviderOutputItemPhase::Added,
                ProviderOutputItemPhase::Done,
            ]
            .into_iter()
            .map(|phase| ProviderStreamEvent::OutputItem {
                phase,
                output_index: 0,
                item: item.clone(),
            })
            .collect(),
            result: ProviderInvocationResult {
                response_id: Some("provider-delivery".into()),
                finish_reason: Some(ProviderFinishReason::ToolCall),
                tool_calls: vec![ProviderToolCall {
                    namespace: None,
                    id: "call_delivery".into(),
                    name: "exec".into(),
                    arguments: if custom {
                        json!({"input":"read\0opaque"})
                    } else {
                        json!({"path":"fixture"})
                    },
                    provider_metadata: if custom {
                        json!({"type":"custom_tool_call"})
                    } else {
                        json!({})
                    },
                }],
                ..Default::default()
            },
        };
        let stream = std::sync::Arc::new(crate::_tests::RecordingRuntimeEventStream::default());
        let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![output])
            .with_runtime_event_stream(stream.clone());
        service.enable_native_responses_fixture().await;
        let seeded = service
            .seed_application_with_flow("Native committed client tool")
            .await;
        let started = service
            .start_flow_debug_run(StartFlowDebugRunCommand {
                actor_user_id: seeded.actor_user_id,
                application_id: seeded.application_id,
                input_payload: json!({"node-start":{"query":"run tool"}}),
                document_snapshot: None,
                debug_session_id: None,
            })
            .await
            .unwrap();
        let detail = service
            .continue_native_responses_fixture(
                ContinueFlowDebugRunCommand {
                    application_id: seeded.application_id,
                    flow_run_id: started.flow_run.id,
                    workspace_id: Uuid::nil(),
                },
                ProviderTransportPayload::openai_responses(
                    json!({"model":"gpt-5.4-mini","input":"run tool"}),
                )
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(detail.flow_run.status, domain::FlowRunStatus::Succeeded);
        assert!(detail.callback_tasks.is_empty());
        let events = service
            .llm_selection_events_fixture(detail.flow_run.id)
            .await;
        let formal: Vec<_> = events
            .iter()
            .filter(|event| event.event_type == "provider_output_item_done")
            .collect();
        assert_eq!(
            formal.len(),
            1,
            "successful client tool must commit its formal Done"
        );
        assert_eq!(formal[0].payload["item"], item);
        assert_eq!(formal[0].payload["committed_delivery"], true);
        let terminal = events
            .iter()
            .find(|event| event.event_type == "flow_finished")
            .unwrap();
        assert!(formal[0].sequence < terminal.sequence);
        // HTTP SSE and Responses WS both obtain executable formal items through
        // this shared durable delivery batch, including after producer completion.
        let batch = service
            .claim_native_tool_deliveries_fixture(detail.flow_run.id)
            .await
            .unwrap();
        assert!(
            matches!(
                batch.closed_proof.as_ref().map(|proof| proof.upper),
                Some(crate::ports::RuntimeEventDeliveryUpperBoundary::SuccessfulTerminal { .. })
            ),
            "the shared forwarding outlet requires closed terminal membership"
        );
        assert_eq!(batch.claims.len(), 1);
        assert_eq!(batch.events.len(), 1);
        assert_eq!(batch.claims[0].event.payload["item"], item);
        assert_eq!(batch.events[0].id, formal[0].id);
        let live = stream.events();
        let delivered: Vec<_> = live
            .iter()
            .filter(|event| event.event_type == "provider_output_item_done")
            .collect();
        assert_eq!(
            delivered.len(),
            1,
            "committed formal output must reach the shared live outlet"
        );
        assert_eq!(delivered[0].payload["item"], item);
        let delivered_position = live
            .iter()
            .position(|event| event.event_type == "provider_output_item_done")
            .unwrap();
        let terminal_position = live
            .iter()
            .position(|event| event.event_type == "flow_finished")
            .unwrap();
        assert!(delivered_position < terminal_position);
    }
}

fn unavailable_owner_output(reason: &str) -> ProviderRuntimeInvocationOutput {
    ProviderRuntimeInvocationOutput {
        events: vec![],
        result: ProviderInvocationResult {
            finish_reason: Some(ProviderFinishReason::Error),
            provider_metadata: json!({"__fixture_recovery_failure":{
                "attempt":0,"transport":"ai_native_web_socket","transport_epoch":1,
                "commit_level":"lifecycle_only","disposition":"logical_invocation_retry","reason":reason,
            }}),
            ..Default::default()
        },
    }
}

async fn recover_native_source_chain(mode: &str, custom: bool) {
    use crate::ports::NativeContinuationRecoverySource as Source;
    let reasoning = json!({"type":"reasoning","id":"rs_old","encrypted_content":"opaque==",
        "summary":[],"future":{"preserve":[1,null,false]}});
    let tool = if custom {
        json!({"type":"custom_tool_call","id":"ct_old","call_id":"call_native","name":"exec",
            "input":"read\0opaque","future":{"native":true}})
    } else {
        json!({"type":"function_call","id":"fc_old","call_id":"call_native","name":"exec",
            "arguments":"{ \"path\": \"fixture\" }","future":{"native":true}})
    };
    let tools = if custom {
        json!([{"type":"custom","name":"exec","format":{"type":"text"}}])
    } else {
        json!([{"type":"function","name":"exec","parameters":{"type":"object","properties":{"path":{"type":"string"}}}}])
    };
    let output = json!({"type":if custom {"custom_tool_call_output"} else {"function_call_output"},
        "call_id":"call_native","output":"result\0exact","future":{"suffix":true}});
    let mut events = Vec::new();
    for (index, item) in [(0, reasoning.clone()), (2, tool.clone())] {
        for phase in [
            ProviderOutputItemPhase::Added,
            ProviderOutputItemPhase::Done,
        ] {
            events.push(ProviderStreamEvent::OutputItem {
                phase,
                output_index: index,
                item: item.clone(),
            });
        }
    }
    events.push(ProviderStreamEvent::Finish {
        reason: ProviderFinishReason::ToolCall,
    });
    let reason = match mode {
        "generic_native_retry" => "transport_disconnected",
        "native_inner_exhausted" => "budget_exhausted",
        _ => "continuation_owner_unavailable",
    };
    let mut failure = unavailable_owner_output(reason);
    if matches!(
        mode,
        "upstream_owner_loss" | "upstream_disabled" | "native_inner_exhausted"
    ) {
        // An observed socket distinguishes a sent request from a local owner miss.
        // A socket alone does not authorize opaque reconstruction.
        failure.result.provider_metadata["__fixture_recovery_failure"]["socket_incarnation"] =
            json!(5);
    }
    if matches!(
        mode,
        "streamed" | "semantic" | "upstream_owner_loss" | "upstream_disabled"
    ) {
        failure.result.provider_metadata["__fixture_recovery_streamed"] = json!(true);
    }
    if mode == "semantic" {
        failure.events.push(ProviderStreamEvent::TextDelta {
            delta: "committed".into(),
        });
    }
    if mode == "auth" {
        failure.result.provider_metadata["__fixture_auth_failure"] = json!(true);
    }
    if mode == "peer_refusal" {
        failure.result.provider_metadata["__fixture_recovery_failure"]["reason"] =
            json!("transport_rejected");
        failure.result.provider_metadata["__fixture_recovery_failure"]["disposition"] =
            json!("terminal_interruption");
        failure.result.provider_metadata["__fixture_recovery_failure"]["commit_level"] =
            json!("terminal");
    }
    let final_output = if mode == "repeated_owner_loss" {
        unavailable_owner_output(reason)
    } else {
        text_output(true)
    };
    let (service, captured) =
        OrchestrationRuntimeService::for_tests_with_captured_provider_outputs(vec![
            ProviderRuntimeInvocationOutput {
                events: vec![ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::Stop,
                }],
                result: ProviderInvocationResult {
                    response_id: Some("upstream-pwarm".into()),
                    finish_reason: Some(ProviderFinishReason::Stop),
                    ..Default::default()
                },
            },
            ProviderRuntimeInvocationOutput {
                events,
                result: ProviderInvocationResult {
                    response_id: Some("upstream-tool-round".into()),
                    finish_reason: Some(ProviderFinishReason::ToolCall),
                    tool_calls: vec![ProviderToolCall {
                        namespace: None,
                        id: "call_native".into(),
                        name: "exec".into(),
                        arguments: if custom {
                            json!({"input":"read\0opaque"})
                        } else {
                            json!({"path":"fixture"})
                        },
                        provider_metadata: if custom {
                            json!({"type":"custom_tool_call"})
                        } else {
                            json!({})
                        },
                    }],
                    ..Default::default()
                },
            },
            failure,
            final_output,
        ]);
    service.enable_native_responses_fixture().await;
    let seeded = service
        .seed_application_with_flow("Native owner-loss recovery chain")
        .await;
    let mut document = service
        .editor_state_for_tests(seeded.application_id, seeded.actor_user_id)
        .await
        .draft
        .document;
    let config = &mut document["graph"]["nodes"][1]["config"];
    // A peer rejection has already spent a send. The socketless local owner
    // lookup must still permit the first full request with retries disabled.
    // Generic failures must not gain opaque replay even with a spare send.
    config["retry_enabled"] = json!(matches!(
        mode,
        "upstream_owner_loss" | "generic_native_retry" | "native_inner_exhausted"
    ));
    config["max_retries"] = json!(1);
    config["retry_interval_ms"] = json!(0);
    let start = || StartFlowDebugRunCommand {
        actor_user_id: seeded.actor_user_id,
        application_id: seeded.application_id,
        input_payload: json!({"node-start":{"query":"question"}}),
        document_snapshot: Some(document.clone()),
        debug_session_id: None,
    };
    let initial = service.start_flow_debug_run(start()).await.unwrap();
    let initial = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: initial.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            ProviderTransportPayload::openai_responses(
                json!({"model":"gpt-5.4-mini","generate":false,"tools":tools,"input":"question"}),
            )
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(initial.flow_run.status, domain::FlowRunStatus::Succeeded);
    let initial_source = Source {
        flow_run_id: initial.flow_run.id,
        response_round_id: initial.flow_run.id,
    };
    let continuation = service
        .native_continuation_fixture(initial.flow_run.id)
        .await;
    let turn = service.start_flow_debug_run(start()).await.unwrap();
    let turn = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: turn.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            ProviderTransportPayload::openai_responses(
                json!({"model":"gpt-5.4-mini","tools":tools,"input":[]}),
            )
            .unwrap()
            .with_native_recovery_source(initial_source)
            .bind_openai_continuation(continuation)
            .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(
        turn.flow_run.status,
        domain::FlowRunStatus::Succeeded,
        "{:?}",
        turn.flow_run.error_payload
    );
    assert_eq!(
        service.native_recovery_page_reads_fixture(),
        0,
        "ordinary continuation cannot load native history"
    );
    let stored = service.llm_selection_events_fixture(turn.flow_run.id).await;
    assert!(
        stored
            .iter()
            .any(|event| event.event_type == "provider_output_item_done"
                && event.payload["item"] == tool
                && event.payload["committed_delivery"] == true),
        "the real client-executable tool must own an indexed committed durable source"
    );
    if mode == "legacy" {
        service.alter_native_recovery_source_fixture(initial.flow_run.id, "legacy", None);
        service.alter_native_recovery_source_fixture(
            turn.flow_run.id,
            "legacy",
            Some(initial_source),
        );
    } else if matches!(
        mode,
        "missing_output"
            | "missing_reply"
            | "duplicate_output"
            | "ambiguous"
            | "proof"
            | "foreign_scope"
            | "cycle"
    ) {
        service.alter_native_recovery_source_fixture(turn.flow_run.id, mode, None);
    }
    let continuation = service.native_continuation_fixture(turn.flow_run.id).await;
    let followup = service.start_flow_debug_run(start()).await.unwrap();
    let mut source = Source {
        flow_run_id: turn.flow_run.id,
        response_round_id: turn.flow_run.id,
    };
    if mode == "missing_source" {
        source.flow_run_id = Uuid::now_v7();
    }
    let wire = json!({"model":"gpt-5.4-mini","tools":tools,"input":[output],
        "future":{"request":"unchanged"},"metadata":{"client":"opaque"}});
    let completed = service
        .continue_native_responses_fixture(
            ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: followup.flow_run.id,
                workspace_id: Uuid::nil(),
            },
            ProviderTransportPayload::openai_responses(wire.clone())
                .unwrap()
                .with_native_recovery_source(source)
                .bind_openai_continuation(continuation)
                .unwrap(),
        )
        .await
        .unwrap();
    let succeeds = matches!(
        mode,
        "complete" | "legacy" | "streamed" | "upstream_owner_loss"
    );
    let sends = if succeeds || mode == "repeated_owner_loss" {
        4
    } else {
        3
    };
    {
        let inputs = captured.lock().unwrap();
        assert_eq!(
            inputs.len(),
            sends,
            "mode={mode}; {:?}",
            completed.flow_run.error_payload
        );
        assert_eq!(
            completed.flow_run.status,
            if succeeds {
                domain::FlowRunStatus::Succeeded
            } else {
                domain::FlowRunStatus::Failed
            },
            "mode={mode}; {:?}",
            completed.flow_run.error_payload
        );
        assert_eq!(
            inputs[2].native_transport.as_ref().unwrap().wire_body["input"],
            wire["input"]
        );
        assert_eq!(
            inputs[2].native_transport.as_ref().unwrap().wire_body["previous_response_id"],
            "upstream-tool-round"
        );
        if succeeds {
            let rebuilt = &inputs[3].native_transport.as_ref().unwrap().wire_body;
            assert_eq!(
                rebuilt["input"],
                json!([
                    {"type":"message","role":"user","content":[{"type":"input_text","text":"question"}]},
                    reasoning,tool,output,
                ])
            );
            assert!(rebuilt.get("previous_response_id").is_none());
            assert!(inputs[3].previous_response_id.is_none());
            for field in ["model", "tools", "future", "metadata"] {
                assert_eq!(rebuilt[field], wire[field]);
            }
            assert_eq!(
                inputs[2].provider_config, inputs[3].provider_config,
                "same selected provider config"
            );
            assert_eq!(
                inputs[2].run_context["provider_recovery"]["policy"]["budget"]
                    ["absolute_deadline_unix_ms"],
                inputs[3].run_context["provider_recovery"]["policy"]["budget"]
                    ["absolute_deadline_unix_ms"]
            );
            assert!(service.native_recovery_page_reads_fixture() > 0);
        } else {
            assert!(
                completed
                    .flow_run
                    .error_payload
                    .as_ref()
                    .unwrap()
                    .to_string()
                    .contains("scripted continuation owner unavailable"),
                "preserve original provider failure"
            );
            if matches!(
                mode,
                "generic_native_retry"
                    | "native_inner_exhausted"
                    | "auth"
                    | "peer_refusal"
                    | "semantic"
                    | "upstream_disabled"
            ) {
                assert_eq!(service.native_recovery_page_reads_fixture(), 0);
            }
            if mode == "repeated_owner_loss" {
                assert_eq!(
                    service.native_recovery_page_reads_fixture(),
                    4,
                    "each of two flows is paged once; no second materialization"
                );
            }
        }
    }
    assert_eq!(
        service
            .list_model_failover_attempt_ledger(followup.flow_run.id)
            .await
            .len(),
        if sends == 4 { 2 } else { 1 },
        "record each provider invocation, including local owner lookup, once"
    );
}

#[tokio::test]
async fn native_owner_loss_rebuilds_complete_real_custom_and_function_tool_chains() {
    for custom in [true, false] {
        recover_native_source_chain("complete", custom).await;
    }
    recover_native_source_chain("legacy", true).await;
    recover_native_source_chain("streamed", true).await;
    recover_native_source_chain("upstream_owner_loss", false).await;
}

#[tokio::test]
async fn native_owner_loss_preserves_original_error_for_unprovable_sources_and_generic_retry() {
    for mode in [
        "missing_source",
        "missing_output",
        "missing_reply",
        "duplicate_output",
        "ambiguous",
        "proof",
        "foreign_scope",
        "cycle",
        "upstream_disabled",
        "generic_native_retry",
        "native_inner_exhausted",
        "auth",
        "peer_refusal",
        "semantic",
        "repeated_owner_loss",
    ] {
        recover_native_source_chain(mode, true).await;
    }
}
