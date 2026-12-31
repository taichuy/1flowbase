use super::*;

#[derive(Default)]
struct ImmediateRuntimeInternalToolInvoker;

#[async_trait::async_trait]
impl orchestration_runtime::execution_engine::RuntimeInternalToolInvoker
    for ImmediateRuntimeInternalToolInvoker
{
    fn registrations_for_node(
        &self,
        _node: &orchestration_runtime::compiled_plan::CompiledNode,
    ) -> Vec<orchestration_runtime::execution_engine::RuntimeInternalToolRegistration> {
        vec![
            orchestration_runtime::execution_engine::RuntimeInternalToolRegistration {
                registration_id: "assistant_client|get_client_context".to_string(),
                provider_name: "get_client_context".to_string(),
                provider_tool: json!({
                    "type": "function",
                    "function": {
                        "name": "get_client_context",
                        "description": "read client context",
                        "parameters": {"type": "object"}
                    }
                }),
                owner: json!({
                    "kind": "assistant_client",
                    "tool_id": "get_client_context"
                }),
            },
        ]
    }

    async fn invoke_runtime_internal_tool(
        &self,
        node: &orchestration_runtime::compiled_plan::CompiledNode,
        registration: &orchestration_runtime::execution_engine::RuntimeInternalToolRegistration,
        _arguments: Value,
    ) -> anyhow::Result<orchestration_runtime::execution_engine::RuntimeInternalToolOutput> {
        Ok(
            orchestration_runtime::execution_engine::RuntimeInternalToolOutput {
                content: json!({"url": "/applications"}),
                is_error: false,
                event: json!({
                    "event_type": "assistant_client_tool_call_completed",
                    "node_id": node.node_id,
                    "provider_name": registration.provider_name
                }),
            },
        )
    }
}

#[tokio::test]
async fn ac_002_runtime_internal_tool_lifecycle_is_durable_and_live_before_node_completion() {
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderToolCall, ProviderUsage,
    };

    let service = OrchestrationRuntimeService::for_tests_with_provider_results(vec![
        ProviderInvocationResult {
            tool_calls: vec![ProviderToolCall {
                namespace: None,
                id: "call-context".to_string(),
                name: "get_client_context".to_string(),
                arguments: json!({}),
                provider_metadata: json!({}),
            }],
            finish_reason: Some(ProviderFinishReason::ToolCall),
            usage: ProviderUsage {
                input_tokens: Some(1_147),
                output_tokens: Some(108),
                ..ProviderUsage::default()
            },
            ..ProviderInvocationResult::default()
        },
        ProviderInvocationResult {
            final_content: Some("context loaded".to_string()),
            finish_reason: Some(ProviderFinishReason::Stop),
            usage: ProviderUsage {
                input_tokens: Some(9_008),
                output_tokens: Some(802),
                ..ProviderUsage::default()
            },
            ..ProviderInvocationResult::default()
        },
    ])
    .with_runtime_internal_tool_invoker(std::sync::Arc::new(ImmediateRuntimeInternalToolInvoker));
    let seeded = service
        .seed_application_with_flow("Live internal tools")
        .await;
    let stream =
        std::sync::Arc::new(crate::_tests::support::RecordingRuntimeEventStream::default());
    let service = service.with_runtime_event_stream(stream.clone());
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({"node-start": {"query": "read context"}}),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();

    let completed = service
        .continue_flow_debug_run(ContinueFlowDebugRunCommand {
            application_id: seeded.application_id,
            flow_run_id: started.flow_run.id,
            workspace_id: Uuid::nil(),
        })
        .await
        .unwrap();

    assert_eq!(completed.flow_run.status, domain::FlowRunStatus::Succeeded);
    let live_events = stream.events();
    let started_index = live_events
        .iter()
        .position(|event| event.event_type == "assistant_tool_call_started")
        .expect("tool start should be streamed");
    let finished_index = live_events
        .iter()
        .position(|event| event.event_type == "assistant_tool_call_finished")
        .expect("tool finish should be streamed");
    let node_finished_index = live_events
        .iter()
        .position(|event| {
            event.event_type == "node_finished" && event.payload["node_id"] == "node-llm"
        })
        .expect("LLM node finish should be streamed");
    assert!(started_index < finished_index);
    assert!(finished_index < node_finished_index);
    assert_eq!(
        live_events[started_index].payload["tool_call"]["id"],
        "call-context"
    );
    assert_eq!(
        live_events[finished_index].payload["tool_result"]["tool_call_id"],
        "call-context"
    );

    let durable_events = service.list_runtime_events(started.flow_run.id, 0).await;
    assert!(durable_events
        .iter()
        .any(|event| event.event_type == "assistant_tool_call_started"));
    assert!(durable_events
        .iter()
        .any(|event| event.event_type == "assistant_tool_call_finished"));

    let attempts = service
        .list_model_failover_attempt_ledger(started.flow_run.id)
        .await;
    assert_eq!(
        attempts.len(),
        2,
        "each upstream provider round must remain independently observable"
    );
    assert!(attempts.iter().all(|attempt| attempt.status == "succeeded"));

    let usage = service.list_usage_ledger(started.flow_run.id).await;
    assert_eq!(usage.len(), 2);
    assert_eq!(usage[0].total_tokens, Some(1_255));
    assert_eq!(usage[1].total_tokens, Some(9_810));
}

#[tokio::test]
async fn live_llm_tool_calls_create_callback_task_and_pause_downstream() {
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderToolCall, ProviderUsage,
    };

    let service =
        OrchestrationRuntimeService::for_tests_with_provider_result(ProviderInvocationResult {
            final_content: Some("need tool".to_string()),
            tool_calls: vec![ProviderToolCall {
                namespace: Some("multi_agent_v1".into()),
                id: "call_weather".to_string(),
                name: "send_input".to_string(),
                arguments: json!({ "city": "Shanghai" }),
                provider_metadata: json!({}),
            }],
            usage: ProviderUsage {
                input_tokens: Some(8),
                output_tokens: Some(4),
                total_tokens: Some(12),
                ..ProviderUsage::default()
            },
            finish_reason: Some(ProviderFinishReason::ToolCall),
            ..ProviderInvocationResult::default()
        });
    let seeded = service.seed_application_with_flow("Support Agent").await;
    let detail = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({
                "node-start": { "query": "天气？" }
            }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();

    let waiting_detail = service
        .continue_flow_debug_run(ContinueFlowDebugRunCommand {
            application_id: seeded.application_id,
            flow_run_id: detail.flow_run.id,
            workspace_id: Uuid::nil(),
        })
        .await
        .unwrap();

    assert_eq!(
        waiting_detail.flow_run.status,
        domain::FlowRunStatus::WaitingCallback,
        "flow error: {:?}",
        waiting_detail.flow_run.error_payload
    );
    let llm_node = node_run(&waiting_detail, "node-llm");
    assert_eq!(llm_node.status, domain::NodeRunStatus::WaitingCallback);
    assert_eq!(
        llm_node.output_payload["tool_calls"][0]["id"],
        "call_weather"
    );
    let projections = service
        .list_context_projections(waiting_detail.flow_run.id)
        .await;
    let attempts = service
        .list_model_failover_attempt_ledger(waiting_detail.flow_run.id)
        .await;
    assert_resolved_llm_debug_refs(
        &llm_node.debug_payload,
        &projections,
        &attempts,
        llm_node.id,
    );
    assert!(waiting_detail
        .node_runs
        .iter()
        .all(|node_run| node_run.node_id != "node-answer"));
    assert_eq!(
        waiting_detail.flow_run.output_payload["answer"],
        json!("need tool")
    );
    assert_eq!(
        waiting_detail.flow_run.output_payload["__canonical_answer_presentation"],
        json!(true)
    );
    assert_eq!(waiting_detail.callback_tasks.len(), 1);
    assert_eq!(
        waiting_detail.callback_tasks[0].callback_kind,
        "llm_tool_calls"
    );
    assert_eq!(
        waiting_detail.callback_tasks[0].request_payload["tool_calls"][0]["id"],
        "call_weather"
    );
    assert!(waiting_detail.callback_tasks[0]
        .external_ref_payload
        .is_none());
    let checkpoint = waiting_detail
        .checkpoints
        .last()
        .expect("llm tool wait should store checkpoint");
    assert_eq!(checkpoint.locator_payload["node_id"], "node-llm");
    assert!(checkpoint.external_ref_payload.is_none());
    assert_eq!(checkpoint.locator_payload["next_node_index"], json!(1));
    let snapshot = service.checkpoint_snapshot_for_tests(checkpoint).await;
    assert_eq!(
        snapshot.variable_pool["node-llm"]["__llm_tool_callback"]["pending_tool_calls"][0]["id"],
        "call_weather"
    );
    assert_eq!(
        waiting_detail.callback_tasks[0].request_payload["tool_calls"][0]["namespace"],
        "multi_agent_v1"
    );
    let state = &snapshot.variable_pool["node-llm"]["__llm_tool_callback"];
    assert_eq!(
        state["pending_tool_calls"][0]["namespace"],
        "multi_agent_v1"
    );
    assert_eq!(
        state["history"].as_array().unwrap().last().unwrap()["tool_calls"][0]["namespace"],
        "multi_agent_v1"
    );
}

#[tokio::test]
async fn committed_tool_delivery_stays_pending_until_protocol_ack() {
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderOutputItemPhase,
        ProviderStreamEvent, ProviderToolCall,
    };

    for fail_delivery_append in [false, true] {
        let tool_call = ProviderToolCall {
            namespace: None,
            id: "call_weather".to_string(),
            name: "lookup_weather".to_string(),
            arguments: json!({"city":"Shanghai"}),
            provider_metadata: json!({}),
        };
        let item = json!({
            "type":"function_call",
            "id":"item_weather",
            "call_id":"call_weather",
            "name":"lookup_weather",
            "arguments":"{\"city\":\"Shanghai\"}"
        });
        let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![
            crate::ports::ProviderRuntimeInvocationOutput {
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
                        reason: ProviderFinishReason::ToolCall,
                    },
                ],
                result: ProviderInvocationResult {
                    tool_calls: vec![tool_call],
                    finish_reason: Some(ProviderFinishReason::ToolCall),
                    provider_metadata: json!({}),
                    ..ProviderInvocationResult::default()
                },
            },
        ]);
        let stream =
            std::sync::Arc::new(crate::_tests::support::RecordingRuntimeEventStream::default());
        let service = service.with_runtime_event_stream(stream.clone());
        let seeded = service.seed_application_with_flow("Delivery Agent").await;
        let started = service
            .start_flow_debug_run(StartFlowDebugRunCommand {
                actor_user_id: seeded.actor_user_id,
                application_id: seeded.application_id,
                input_payload: json!({"node-start":{"query":"weather"}}),
                document_snapshot: None,
                debug_session_id: None,
            })
            .await
            .unwrap();
        if fail_delivery_append {
            stream.fail_event_type_once("provider_output_item_done");
        }
        let waiting = service
            .continue_flow_debug_run(ContinueFlowDebugRunCommand {
                application_id: seeded.application_id,
                flow_run_id: started.flow_run.id,
                workspace_id: Uuid::nil(),
            })
            .await
            .unwrap();
        assert_eq!(
            waiting.flow_run.status,
            domain::FlowRunStatus::WaitingCallback,
            "flow error: {:?}",
            waiting.flow_run.error_payload
        );

        let pending = service
            .claim_runtime_deliveries_for_tests(waiting.flow_run.id)
            .await;
        assert_eq!(
            pending.len(),
            1,
            "a process-local append is not a protocol delivery acknowledgement"
        );
        assert_eq!(
            stream
                .events()
                .iter()
                .filter(|event| event.event_type == "provider_output_item_done")
                .count(),
            usize::from(!fail_delivery_append)
        );
    }
}

#[tokio::test]
async fn complete_llm_tool_callback_resolves_final_llm_debug_refs() {
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderToolCall, ProviderUsage,
    };

    let service = OrchestrationRuntimeService::for_tests_with_provider_results(vec![
        ProviderInvocationResult {
            final_content: Some("need tool".to_string()),
            tool_calls: vec![ProviderToolCall {
                namespace: None,
                id: "call_weather".to_string(),
                name: "lookup_weather".to_string(),
                arguments: json!({ "city": "Shanghai" }),
                provider_metadata: json!({}),
            }],
            usage: ProviderUsage {
                input_tokens: Some(8),
                output_tokens: Some(4),
                total_tokens: Some(12),
                ..ProviderUsage::default()
            },
            finish_reason: Some(ProviderFinishReason::ToolCall),
            ..ProviderInvocationResult::default()
        },
        ProviderInvocationResult {
            final_content: Some("Shanghai is sunny".to_string()),
            usage: ProviderUsage {
                input_tokens: Some(11),
                output_tokens: Some(5),
                total_tokens: Some(16),
                ..ProviderUsage::default()
            },
            finish_reason: Some(ProviderFinishReason::Stop),
            ..ProviderInvocationResult::default()
        },
    ]);
    let seeded = service.seed_application_with_flow("Support Agent").await;
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({
                "node-start": { "query": "天气？" }
            }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();

    let waiting_detail = service
        .continue_flow_debug_run(ContinueFlowDebugRunCommand {
            application_id: seeded.application_id,
            flow_run_id: started.flow_run.id,
            workspace_id: Uuid::nil(),
        })
        .await
        .unwrap();

    service.reset_application_run_detail_read_count();
    let completed = service
        .complete_callback_task(CompleteCallbackTaskCommand {
            anthropic_continuation: None,
            responses_continuation: None,
            transport_connection_scope: None,
            observation_context: None,
            native_transport: None,
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            callback_task_id: waiting_detail.callback_tasks[0].id,
            response_payload: json!({
                "tool_results": [
                    {
                        "tool_call_id": "call_weather",
                        "content": "sunny"
                    }
                ]
            }),
        })
        .await
        .unwrap();

    assert_eq!(service.application_run_detail_read_count(), 1);
    assert_eq!(completed.flow_run.status, domain::FlowRunStatus::Succeeded);
    assert_eq!(
        completed.flow_run.output_payload["answer"],
        json!("Shanghai is sunny")
    );
    let projections = service
        .list_context_projections(completed.flow_run.id)
        .await;
    let attempts = service
        .list_model_failover_attempt_ledger(completed.flow_run.id)
        .await;
    let llm_nodes = completed
        .node_runs
        .iter()
        .filter(|node_run| node_run.node_id == "node-llm")
        .collect::<Vec<_>>();

    assert_eq!(llm_nodes.len(), 2);
    for llm_node in llm_nodes {
        assert_no_pending_debug_ref(&llm_node.debug_payload);
    }
    let final_llm_node = completed
        .node_runs
        .iter()
        .filter(|node_run| node_run.node_id == "node-llm")
        .find(|node_run| node_run.output_payload["finish_reason"] == json!("stop"))
        .expect("final llm node run should be persisted");
    assert_resolved_llm_debug_refs(
        &final_llm_node.debug_payload,
        &projections,
        &attempts,
        final_llm_node.id,
    );
}

#[tokio::test]
async fn callback_resume_persists_final_answer_without_reopening_waiting_stream() {
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderStreamEvent, ProviderToolCall,
    };

    let tool_call = ProviderToolCall {
        namespace: None,
        id: "call_weather".to_string(),
        name: "lookup_weather".to_string(),
        arguments: json!({ "city": "Shanghai" }),
        provider_metadata: json!({}),
    };
    let final_answer = "NATIVE-CALLBACK-7319|Cargo.toml=不存在|AGENTS=# 记忆";
    let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![
        crate::ports::ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::TextDelta {
                    delta: "我先检查文件。".to_string(),
                },
                ProviderStreamEvent::ToolCallCommit {
                    call: tool_call.clone(),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::ToolCall,
                },
            ],
            result: ProviderInvocationResult {
                final_content: Some("我先检查文件。".to_string()),
                tool_calls: vec![tool_call],
                finish_reason: Some(ProviderFinishReason::ToolCall),
                ..ProviderInvocationResult::default()
            },
        },
        crate::ports::ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::TextDelta {
                    delta: final_answer.to_string(),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::Stop,
                },
            ],
            result: ProviderInvocationResult {
                final_content: Some(final_answer.to_string()),
                finish_reason: Some(ProviderFinishReason::Stop),
                ..ProviderInvocationResult::default()
            },
        },
    ]);
    let seeded = service.seed_application_with_flow("Support Agent").await;
    let stream =
        std::sync::Arc::new(crate::_tests::support::RecordingRuntimeEventStream::default());
    let service = service.with_runtime_event_stream(stream.clone());
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({
                "node-start": { "query": "检查 Cargo.toml 和 AGENTS.md" }
            }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();
    let waiting = service
        .continue_flow_debug_run(ContinueFlowDebugRunCommand {
            application_id: seeded.application_id,
            flow_run_id: started.flow_run.id,
            workspace_id: Uuid::nil(),
        })
        .await
        .unwrap();
    let waiting_presentation = service
        .list_runtime_events(waiting.flow_run.id, 0)
        .await
        .into_iter()
        .filter(|event| event.event_type == "text_delta")
        .filter(|event| event.payload["presentation"]["kind"].as_str() == Some("answer"))
        .filter_map(|event| event.payload["text"].as_str().map(str::to_string))
        .collect::<String>();
    let waiting_streamed_presentation = stream
        .events()
        .into_iter()
        .filter(|event| event.event_type == "text_delta")
        .filter(|event| event.payload["presentation"]["kind"].as_str() == Some("answer"))
        .filter_map(|event| event.payload["text"].as_str().map(str::to_string))
        .collect::<String>();
    assert!(waiting_presentation.is_empty());
    assert_eq!(waiting_streamed_presentation, "我先检查文件。");

    let completed = service
        .complete_callback_task(CompleteCallbackTaskCommand {
            anthropic_continuation: None,
            responses_continuation: None,
            transport_connection_scope: None,
            observation_context: None,
            native_transport: None,
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            callback_task_id: waiting.callback_tasks[0].id,
            response_payload: json!({
                "tool_results": [{
                    "tool_call_id": "call_weather",
                    "content": "file inspection complete"
                }]
            }),
        })
        .await
        .unwrap();

    assert_eq!(
        completed.flow_run.status,
        domain::FlowRunStatus::Succeeded,
        "callback must persist its terminal answer: error={:?}; nodes={:?}",
        completed.flow_run.error_payload,
        completed.node_runs
    );
    assert_eq!(
        completed.flow_run.output_payload["answer"],
        json!(final_answer)
    );
    let selections = service
        .llm_selection_events_fixture(completed.flow_run.id)
        .await;
    let selection_nodes = selections
        .iter()
        .filter(|event| event.event_type == crate::ports::LlmInputSelection::EVENT_TYPE)
        .map(|event| event.node_run_id)
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(
        selection_nodes.len(),
        2,
        "both provider rounds must commit selection"
    );
    assert_eq!(
        stream
            .events()
            .iter()
            .filter(|event| event.event_type == crate::ports::LlmInputSelection::EVENT_TYPE)
            .count(),
        1,
        "the callback selection must not reopen the waiting stream"
    );
    let streamed_text = stream
        .events()
        .into_iter()
        .filter(|event| event.event_type == "text_delta")
        .filter(|event| event.payload["presentation"]["kind"].as_str() == Some("answer"))
        .filter_map(|event| event.payload["text"].as_str().map(str::to_string))
        .collect::<String>();
    assert_eq!(streamed_text, "我先检查文件。");
    assert_eq!(
        streamed_text.matches(final_answer).count(),
        0,
        "the waiting stream must not reopen to append a later callback terminal: {streamed_text}"
    );
    assert_eq!(
        stream.close_calls(),
        vec![(
            completed.flow_run.id,
            crate::ports::RuntimeEventCloseReason::WaitingCallback
        )]
    );
}

#[tokio::test]
async fn assistant_llm_tool_callback_keeps_the_preview_stream_open_until_the_final_terminal() {
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderStreamEvent, ProviderToolCall,
    };

    let tool_call = ProviderToolCall {
        namespace: None,
        id: "call_catalog".to_string(),
        name: "lookup_catalog".to_string(),
        arguments: json!({ "sku": "sku-1" }),
        provider_metadata: json!({}),
    };
    let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![
        crate::ports::ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::ToolCallCommit {
                    call: tool_call.clone(),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::ToolCall,
                },
            ],
            result: ProviderInvocationResult {
                tool_calls: vec![tool_call],
                finish_reason: Some(ProviderFinishReason::ToolCall),
                ..ProviderInvocationResult::default()
            },
        },
        crate::ports::ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::TextDelta {
                    delta: "Catalog result".to_string(),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::Stop,
                },
            ],
            result: ProviderInvocationResult {
                final_content: Some("Catalog result".to_string()),
                finish_reason: Some(ProviderFinishReason::Stop),
                ..ProviderInvocationResult::default()
            },
        },
    ]);
    let seeded = service
        .seed_application_with_flow("Embedded Assistant")
        .await;
    let stream =
        std::sync::Arc::new(crate::_tests::support::RecordingRuntimeEventStream::default());
    let service = service.with_runtime_event_stream(stream.clone());
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({ "node-start": { "query": "Find sku-1" } }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();
    service
        .force_flow_run_mode(started.flow_run.id, domain::FlowRunMode::AssistantExecution)
        .await;

    let waiting = service
        .continue_flow_debug_run(ContinueFlowDebugRunCommand {
            application_id: seeded.application_id,
            flow_run_id: started.flow_run.id,
            workspace_id: Uuid::nil(),
        })
        .await
        .unwrap();

    assert_eq!(
        waiting.flow_run.status,
        domain::FlowRunStatus::WaitingCallback
    );
    assert!(stream
        .events()
        .iter()
        .all(|event| event.event_type != "waiting_callback"));
    assert!(service
        .list_runtime_events(waiting.flow_run.id, 0)
        .await
        .iter()
        .any(|event| event.event_type == "waiting_callback"));
    assert!(stream.close_calls().is_empty());

    let completed = service
        .complete_callback_task(CompleteCallbackTaskCommand {
            anthropic_continuation: None,
            responses_continuation: None,
            transport_connection_scope: None,
            observation_context: None,
            native_transport: None,
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            callback_task_id: waiting.callback_tasks[0].id,
            response_payload: json!({
                "tool_results": [{
                    "tool_call_id": "call_catalog",
                    "content": "sku-1 is available"
                }]
            }),
        })
        .await
        .unwrap();

    assert_eq!(completed.flow_run.status, domain::FlowRunStatus::Succeeded);
    assert!(stream
        .events()
        .iter()
        .any(|event| event.event_type == "flow_finished"));
    assert_eq!(
        stream.close_calls(),
        vec![(
            completed.flow_run.id,
            crate::ports::RuntimeEventCloseReason::Finished
        )]
    );
}

#[tokio::test]
async fn ac_004_answer_node_truth_two_callbacks_create_only_the_executed_final_answer_run() {
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderStreamEvent, ProviderToolCall,
    };

    let first_call = ProviderToolCall {
        namespace: None,
        id: "call_weather".to_string(),
        name: "lookup_weather".to_string(),
        arguments: json!({ "city": "Shanghai" }),
        provider_metadata: json!({}),
    };
    let second_call = ProviderToolCall {
        namespace: None,
        id: "call_policy".to_string(),
        name: "lookup_policy".to_string(),
        arguments: json!({ "topic": "refund" }),
        provider_metadata: json!({}),
    };
    let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![
        crate::ports::ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::TextDelta {
                    delta: "checking weather".to_string(),
                },
                ProviderStreamEvent::ToolCallCommit {
                    call: first_call.clone(),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::ToolCall,
                },
            ],
            result: ProviderInvocationResult {
                final_content: Some("checking weather".to_string()),
                tool_calls: vec![first_call],
                finish_reason: Some(ProviderFinishReason::ToolCall),
                ..ProviderInvocationResult::default()
            },
        },
        crate::ports::ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::TextDelta {
                    delta: "checking policy".to_string(),
                },
                ProviderStreamEvent::ToolCallCommit {
                    call: second_call.clone(),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::ToolCall,
                },
            ],
            result: ProviderInvocationResult {
                final_content: Some("checking policy".to_string()),
                tool_calls: vec![second_call],
                finish_reason: Some(ProviderFinishReason::ToolCall),
                ..ProviderInvocationResult::default()
            },
        },
        crate::ports::ProviderRuntimeInvocationOutput {
            events: vec![
                ProviderStreamEvent::TextDelta {
                    delta: "final answer".to_string(),
                },
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::Stop,
                },
            ],
            result: ProviderInvocationResult {
                final_content: Some("final answer".to_string()),
                finish_reason: Some(ProviderFinishReason::Stop),
                ..ProviderInvocationResult::default()
            },
        },
    ]);
    let seeded = service.seed_application_with_flow("Support Agent").await;
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({
                "node-start": { "query": "天气？" }
            }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .unwrap();

    let first_waiting = service
        .continue_flow_debug_run(ContinueFlowDebugRunCommand {
            application_id: seeded.application_id,
            flow_run_id: started.flow_run.id,
            workspace_id: Uuid::nil(),
        })
        .await
        .unwrap();
    assert_eq!(
        first_waiting.flow_run.status,
        domain::FlowRunStatus::WaitingCallback
    );
    assert_eq!(
        first_waiting.flow_run.output_payload["answer"],
        json!("checking weather")
    );
    assert!(first_waiting
        .node_runs
        .iter()
        .all(|node_run| node_run.node_id != "node-answer"));

    let second_waiting = service
        .complete_callback_task(CompleteCallbackTaskCommand {
            anthropic_continuation: None,
            responses_continuation: None,
            transport_connection_scope: None,
            observation_context: None,
            native_transport: None,
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            callback_task_id: first_waiting.callback_tasks[0].id,
            response_payload: json!({
                "tool_results": [
                    {
                        "tool_call_id": "call_weather",
                        "content": "sunny"
                    }
                ]
            }),
        })
        .await
        .unwrap();

    assert_eq!(
        second_waiting.flow_run.status,
        domain::FlowRunStatus::WaitingCallback
    );
    assert_eq!(
        second_waiting.flow_run.output_payload["answer"],
        json!("checking policy")
    );
    let second_callback_task_id = second_waiting.callback_tasks.last().unwrap().id;
    let runtime_events = service
        .list_runtime_events(second_waiting.flow_run.id, 0)
        .await;
    assert!(second_waiting
        .node_runs
        .iter()
        .all(|node_run| node_run.node_id != "node-answer"));

    let waiting_callback_sequence = runtime_events
        .iter()
        .find(|event| {
            event.event_type == "waiting_callback"
                && event.payload["callback_task_id"].as_str()
                    == Some(second_callback_task_id.to_string().as_str())
        })
        .expect("second waiting callback runtime event should be persisted")
        .sequence;
    assert!(waiting_callback_sequence > 0);

    let completed = service
        .complete_callback_task(CompleteCallbackTaskCommand {
            anthropic_continuation: None,
            responses_continuation: None,
            transport_connection_scope: None,
            observation_context: None,
            native_transport: None,
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            callback_task_id: second_callback_task_id,
            response_payload: json!({
                "tool_results": [{
                    "tool_call_id": "call_policy",
                    "content": "policy found"
                }]
            }),
        })
        .await
        .unwrap();

    assert_eq!(completed.flow_run.status, domain::FlowRunStatus::Succeeded);
    assert_eq!(
        completed.flow_run.output_payload["answer"],
        json!("final answer")
    );
    assert_eq!(completed.callback_tasks.len(), 2);
    assert!(completed
        .callback_tasks
        .iter()
        .all(|task| task.status == domain::CallbackTaskStatus::Completed));
    assert_eq!(
        completed
            .node_runs
            .iter()
            .filter(|node_run| node_run.node_id == "node-llm")
            .count(),
        3
    );
    let answer_node_runs = completed
        .node_runs
        .iter()
        .filter(|node_run| node_run.node_id == "node-answer")
        .collect::<Vec<_>>();
    assert_eq!(answer_node_runs.len(), 1);
    assert_eq!(answer_node_runs[0].status, domain::NodeRunStatus::Succeeded);
    assert_eq!(
        answer_node_runs[0].output_payload["answer"],
        json!("final answer")
    );
}

#[path = "callback_tasks/callback_completion.rs"]
mod callback_completion;
mod event_projection;

#[tokio::test]
async fn native_mixed_tool_wait_delivers_only_remaining_external_formal_item() {
    use crate::ports::ProviderTransportPayload;
    use plugin_framework::provider_contract::{
        ProviderFinishReason, ProviderInvocationResult, ProviderOutputItemPhase,
        ProviderStreamEvent, ProviderToolCall,
    };
    for custom in [false, true] {
        let internal = json!({"type":"function_call","id":"fc_internal","call_id":"call_internal",
            "name":"get_client_context","arguments":"{}"});
        let external = if custom {
            json!({"type":"custom_tool_call","id":"ct_external","call_id":"call_external",
                "name":"exec","input":"read\0opaque","future":{"preserve":[null,false,1]}})
        } else {
            json!({"type":"function_call","id":"fc_external","call_id":"call_external",
                "name":"exec","arguments":"{ \"path\": \"fixture\" }","future":{"preserve":[null,false,1]}})
        };
        let output = crate::ports::ProviderRuntimeInvocationOutput {
            events: [internal.clone(), external.clone()]
                .into_iter()
                .enumerate()
                .flat_map(|(output_index, item)| {
                    [
                        ProviderOutputItemPhase::Added,
                        ProviderOutputItemPhase::Done,
                    ]
                    .map(|phase| ProviderStreamEvent::OutputItem {
                        phase,
                        output_index,
                        item: item.clone(),
                    })
                })
                .collect(),
            result: ProviderInvocationResult {
                response_id: Some("upstream-mixed-delivery".into()),
                finish_reason: Some(ProviderFinishReason::ToolCall),
                tool_calls: vec![
                    ProviderToolCall {
                        namespace: None,
                        id: "call_internal".into(),
                        name: "get_client_context".into(),
                        arguments: json!({}),
                        provider_metadata: json!({}),
                    },
                    ProviderToolCall {
                        namespace: None,
                        id: "call_external".into(),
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
                    },
                ],
                ..Default::default()
            },
        };
        let stream = std::sync::Arc::new(crate::_tests::RecordingRuntimeEventStream::default());
        let service = OrchestrationRuntimeService::for_tests_with_provider_outputs(vec![output])
            .with_runtime_internal_tool_invoker(std::sync::Arc::new(
                ImmediateRuntimeInternalToolInvoker,
            ))
            .with_runtime_event_stream(stream.clone());
        service.enable_native_responses_fixture().await;
        let seeded = service
            .seed_application_with_flow("Native mixed delivery owner")
            .await;
        let started = service.start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id:seeded.actor_user_id,application_id:seeded.application_id,
            input_payload:json!({"node-start":{"query":"read host context and run external tool"}}),
            document_snapshot:None,debug_session_id:None,
        }).await.unwrap();
        let waiting = service
            .continue_native_responses_fixture(
                ContinueFlowDebugRunCommand {
                    application_id: seeded.application_id,
                    flow_run_id: started.flow_run.id,
                    workspace_id: Uuid::nil(),
                },
                ProviderTransportPayload::openai_responses(
                    json!({"model":"gpt-5.4-mini","input":"run tools"}),
                )
                .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            waiting.flow_run.status,
            domain::FlowRunStatus::WaitingCallback,
            "{:?}",
            waiting.flow_run.error_payload
        );
        assert_eq!(waiting.callback_tasks.len(), 1);
        let task = &waiting.callback_tasks[0];
        assert_eq!(
            task.request_payload["host_tool_continuation_owner"],
            "agentflow"
        );
        assert_eq!(
            task.request_payload["tool_calls"].as_array().unwrap().len(),
            1
        );
        assert_eq!(task.request_payload["tool_calls"][0]["id"], "call_external");
        let durable = service.list_runtime_events(waiting.flow_run.id, 0).await;
        assert!(
            durable
                .iter()
                .any(|event| event.event_type == "assistant_tool_call_finished"
                    && event.payload["tool_result"]["tool_call_id"] == "call_internal"),
            "host tool must execute and retain its audit fact"
        );
        let formal: Vec<_> = durable
            .iter()
            .filter(|event| event.event_type == "provider_output_item_done")
            .collect();
        assert_eq!(
            formal.len(),
            1,
            "host-executed Done must not become client work"
        );
        assert_eq!(formal[0].node_run_id, Some(task.node_run_id));
        assert_eq!(formal[0].payload["item"], external);
        let live = stream.events();
        let formal: Vec<_> = live
            .iter()
            .filter(|event| event.event_type == "provider_output_item_done")
            .collect();
        assert_eq!(formal.len(), 1);
        assert_eq!(formal[0].payload["item"], external);
        let batch = service
            .claim_native_tool_deliveries_fixture(waiting.flow_run.id)
            .await
            .unwrap();
        assert!(
            matches!(
                batch.closed_proof.as_ref().map(|proof| proof.upper),
                Some(crate::ports::RuntimeEventDeliveryUpperBoundary::Recovery(_))
            ),
            "mixed host-owned wait must retain its original recovery boundary"
        );
        assert_eq!(batch.claims.len(), 1);
        assert_eq!(batch.events.len(), 1);
        assert_eq!(batch.claims[0].event.payload["item"], external);
    }
}
