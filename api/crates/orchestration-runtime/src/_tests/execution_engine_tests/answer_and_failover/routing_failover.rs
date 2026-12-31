use super::*;

#[tokio::test]
async fn provider_routing_does_not_retry_when_llm_node_retry_is_disabled() {
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.config["retry_enabled"] = json!(false);
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::None,
        &["provider-a", "provider-b"],
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let invoker = FailFirstFailoverInvoker {
        calls: calls.clone(),
    };

    let outcome = start_flow_debug_run(
        &plan,
        &json!({ "node-start": { "query": "hello" } }),
        &invoker,
    )
    .await
    .unwrap();

    assert!(matches!(
        outcome.stop_reason,
        ExecutionStopReason::Failed(_)
    ));
    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a"]
    );
}

#[tokio::test]
async fn round_robin_distribution_rotates_first_attempt_across_runs() {
    // AC-006: round_robin rotates aggregate model attempts A/B/A via ephemeral counter.
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::RoundRobin,
        &["provider-a", "provider-b"],
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let counter_store = Arc::new(RecordingRoutingCounterStore::default());
    let invoker = RecordingSuccessInvoker {
        calls: calls.clone(),
    };

    for _ in 0..3 {
        let runtime_context = ExecutionRuntimeContext::from_plan_input(
            &plan,
            &serde_json::Map::from_iter([("node-start".to_string(), json!({ "query": "hello" }))]),
        )
        .expect("runtime context should parse")
        .with_llm_routing_counter_store(counter_store.clone());
        start_flow_debug_run_with_runtime_context(
            &plan,
            &json!({ "node-start": { "query": "hello" } }),
            runtime_context,
            &invoker,
        )
        .await
        .unwrap();
    }

    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-b", "provider-a"]
    );
    let keys = counter_store
        .keys
        .lock()
        .expect("counter keys mutex poisoned");
    assert!(keys.iter().all(|key| key.contains("workspace:workspace-1")));
    assert!(keys
        .iter()
        .all(|key| key.contains("provider:fixture_provider")));
    assert!(keys.iter().all(|key| key.contains("model:gpt-5.4-mini")));
    assert!(keys.iter().all(|key| key.contains("targets:")));
}

#[tokio::test]
async fn none_distribution_keeps_existing_attempt_order_across_runs() {
    // AC-007: none preserves the current ordered failover behavior.
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::None,
        &["provider-a", "provider-b"],
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let counter_store = Arc::new(RecordingRoutingCounterStore::default());
    let invoker = RecordingSuccessInvoker {
        calls: calls.clone(),
    };

    for _ in 0..3 {
        let runtime_context = ExecutionRuntimeContext::from_plan_input(
            &plan,
            &serde_json::Map::from_iter([("node-start".to_string(), json!({ "query": "hello" }))]),
        )
        .expect("runtime context should parse")
        .with_llm_routing_counter_store(counter_store.clone());
        start_flow_debug_run_with_runtime_context(
            &plan,
            &json!({ "node-start": { "query": "hello" } }),
            runtime_context,
            &invoker,
        )
        .await
        .unwrap();
    }

    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-a", "provider-a"]
    );
    assert!(counter_store
        .keys
        .lock()
        .expect("counter keys mutex poisoned")
        .is_empty());
}

#[tokio::test]
async fn none_distribution_pins_first_target_across_retries() {
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.config["retry_enabled"] = json!(true);
    llm.config["max_retries"] = json!(1);
    llm.config["retry_interval_ms"] = json!(0);
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::None,
        &["provider-a", "provider-b"],
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let invoker = FailFirstAttemptsInvoker {
        calls: calls.clone(),
        remaining_failures: std::sync::atomic::AtomicUsize::new(1),
    };

    start_flow_debug_run(
        &plan,
        &json!({ "node-start": { "query": "hello" } }),
        &invoker,
    )
    .await
    .unwrap();

    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-a"]
    );
}

#[tokio::test]
async fn round_robin_distribution_pins_selected_target_across_retries() {
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.config["retry_enabled"] = json!(true);
    llm.config["max_retries"] = json!(1);
    llm.config["retry_interval_ms"] = json!(0);
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::RoundRobin,
        &["provider-a", "provider-b"],
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let counter_store = Arc::new(RecordingRoutingCounterStore::default());
    let invoker = FailFirstAttemptsInvoker {
        calls: calls.clone(),
        remaining_failures: std::sync::atomic::AtomicUsize::new(1),
    };
    let runtime_context = ExecutionRuntimeContext::from_plan_input(
        &plan,
        &serde_json::Map::from_iter([("node-start".to_string(), json!({ "query": "hello" }))]),
    )
    .expect("runtime context should parse")
    .with_llm_routing_counter_store(counter_store.clone());

    let outcome = start_flow_debug_run_with_runtime_context(
        &plan,
        &json!({ "node-start": { "query": "hello" } }),
        runtime_context,
        &invoker,
    )
    .await
    .unwrap();

    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-a"]
    );
    assert_eq!(
        counter_store
            .keys
            .lock()
            .expect("counter keys mutex poisoned")
            .len(),
        1
    );
    let attempts = outcome
        .node_traces
        .iter()
        .find(|trace| trace.node_id == "node-llm")
        .expect("llm trace should exist")
        .metrics_payload["attempts"]
        .as_array()
        .expect("attempt metrics should be present");
    assert_eq!(
        attempts[1]["provider_distribution_selection"]["decision"]["target_id"],
        json!("provider-a")
    );
}

#[tokio::test]
async fn all_distribution_rules_emit_the_canonical_receipt_contract_identity() {
    let canonical = extension_contracts::PROVIDER_DISTRIBUTION_RULE_CONTRACT_V1;
    for rule in [
        LlmDistributionRule::None,
        LlmDistributionRule::RoundRobin,
        LlmDistributionRule::RetryRoundRobin,
    ] {
        let mut plan = base_plan();
        plan.nodes
            .get_mut("node-llm")
            .expect("llm node should exist")
            .llm_runtime = Some(model_group_llm_runtime(rule, &["provider-a", "provider-b"]));
        let runtime_context = ExecutionRuntimeContext::from_plan_input(
            &plan,
            &serde_json::Map::from_iter([("node-start".to_string(), json!({ "query": "hello" }))]),
        )
        .expect("runtime context should parse")
        .with_llm_routing_counter_store(Arc::new(RecordingRoutingCounterStore::default()));
        let outcome = start_flow_debug_run_with_runtime_context(
            &plan,
            &json!({ "node-start": { "query": "hello" } }),
            runtime_context,
            &RecordingSuccessInvoker {
                calls: Arc::new(Mutex::new(Vec::new())),
            },
        )
        .await
        .unwrap();
        assert_eq!(
            outcome
                .node_traces
                .iter()
                .find(|trace| trace.node_id == "node-llm")
                .unwrap()
                .metrics_payload["attempts"][0]["provider_distribution_selection"]
                ["contract_version"],
            json!(canonical)
        );
    }

    let mut plan = base_plan();
    plan.nodes
        .get_mut("node-llm")
        .expect("llm node should exist")
        .llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::Dynamic {
            rule_id: "fixture.session_retry".to_string(),
            rule_version: "1.0.0".to_string(),
            contract_version: canonical.to_string(),
            config: BTreeMap::new(),
        },
        &["provider-a", "provider-b"],
    ));
    let outcome = start_flow_debug_run(
        &plan,
        &json!({ "node-start": { "query": "hello" } }),
        &CanonicalDynamicDistributionInvoker,
    )
    .await
    .unwrap();
    assert_eq!(
        outcome
            .node_traces
            .iter()
            .find(|trace| trace.node_id == "node-llm")
            .unwrap()
            .metrics_payload["attempts"][0]["provider_distribution_selection"]["contract_version"],
        json!(canonical)
    );
}

#[tokio::test]
async fn retry_round_robin_resets_to_first_target_across_runs() {
    // AC-002: a new LLM node call always starts at target A.
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.config["retry_enabled"] = json!(false);
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::RetryRoundRobin,
        &["provider-a", "provider-b", "provider-c"],
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let counter_store = Arc::new(RecordingRoutingCounterStore::default());
    let invoker = RecordingSuccessInvoker {
        calls: calls.clone(),
    };

    for _ in 0..3 {
        let runtime_context = ExecutionRuntimeContext::from_plan_input(
            &plan,
            &serde_json::Map::from_iter([("node-start".to_string(), json!({ "query": "hello" }))]),
        )
        .expect("runtime context should parse")
        .with_llm_routing_counter_store(counter_store.clone());
        start_flow_debug_run_with_runtime_context(
            &plan,
            &json!({ "node-start": { "query": "hello" } }),
            runtime_context,
            &invoker,
        )
        .await
        .unwrap();
    }

    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-a", "provider-a"]
    );
    assert!(counter_store
        .keys
        .lock()
        .expect("counter keys mutex poisoned")
        .is_empty());
}

#[tokio::test]
async fn retry_round_robin_cycles_targets_within_llm_retry_budget() {
    // AC-003/AC-008: retries use A/B/C/A and keep attempt facts.
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.config["retry_enabled"] = json!(true);
    llm.config["max_retries"] = json!(3);
    llm.config["retry_interval_ms"] = json!(0);
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::RetryRoundRobin,
        &["provider-a", "provider-b", "provider-c"],
    ));
    let calls = Arc::new(Mutex::new(Vec::new()));
    let counter_store = Arc::new(RecordingRoutingCounterStore::default());
    let invoker = FailFirstAttemptsInvoker {
        calls: calls.clone(),
        remaining_failures: std::sync::atomic::AtomicUsize::new(3),
    };
    let runtime_context = ExecutionRuntimeContext::from_plan_input(
        &plan,
        &serde_json::Map::from_iter([("node-start".to_string(), json!({ "query": "hello" }))]),
    )
    .expect("runtime context should parse")
    .with_llm_routing_counter_store(counter_store.clone());

    let outcome = start_flow_debug_run_with_runtime_context(
        &plan,
        &json!({ "node-start": { "query": "hello" } }),
        runtime_context,
        &invoker,
    )
    .await
    .unwrap();
    let llm_trace = outcome
        .node_traces
        .iter()
        .find(|trace| trace.node_id == "node-llm")
        .expect("llm trace should exist");

    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-b", "provider-c", "provider-a"]
    );
    assert_eq!(
        llm_trace.metrics_payload["attempts"]
            .as_array()
            .unwrap()
            .len(),
        4
    );
    assert_eq!(
        llm_trace.metrics_payload["attempts"][0]["is_retry"],
        json!(false)
    );
    assert_eq!(
        llm_trace.metrics_payload["attempts"][1]["is_retry"],
        json!(true)
    );
    assert_eq!(
        llm_trace.metrics_payload["attempts"][1]["provider_instance_id"],
        json!("provider-b")
    );
    assert!(counter_store
        .keys
        .lock()
        .expect("counter keys mutex poisoned")
        .is_empty());
}

#[tokio::test]
async fn retry_round_robin_keeps_concurrent_retry_sequences_request_local() {
    // AC-004: concurrent calls do not share a retry cursor or routing counter.
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.config["retry_enabled"] = json!(true);
    llm.config["max_retries"] = json!(1);
    llm.config["retry_interval_ms"] = json!(0);
    llm.llm_runtime = Some(model_group_llm_runtime(
        LlmDistributionRule::RetryRoundRobin,
        &["provider-a", "provider-b"],
    ));
    let counter_store = Arc::new(RecordingRoutingCounterStore::default());
    let calls_a = Arc::new(Mutex::new(Vec::new()));
    let calls_b = Arc::new(Mutex::new(Vec::new()));
    let invoker_a = FailFirstAttemptsInvoker {
        calls: calls_a.clone(),
        remaining_failures: std::sync::atomic::AtomicUsize::new(1),
    };
    let invoker_b = FailFirstAttemptsInvoker {
        calls: calls_b.clone(),
        remaining_failures: std::sync::atomic::AtomicUsize::new(1),
    };
    let plan_input =
        serde_json::Map::from_iter([("node-start".to_string(), json!({ "query": "hello" }))]);
    let runtime_context_a = ExecutionRuntimeContext::from_plan_input(&plan, &plan_input)
        .expect("runtime context should parse")
        .with_llm_routing_counter_store(counter_store.clone());
    let runtime_context_b = ExecutionRuntimeContext::from_plan_input(&plan, &plan_input)
        .expect("runtime context should parse")
        .with_llm_routing_counter_store(counter_store.clone());
    let input = json!({ "node-start": { "query": "hello" } });

    let (outcome_a, outcome_b) = tokio::join!(
        start_flow_debug_run_with_runtime_context(&plan, &input, runtime_context_a, &invoker_a,),
        start_flow_debug_run_with_runtime_context(&plan, &input, runtime_context_b, &invoker_b,)
    );

    outcome_a.unwrap();
    outcome_b.unwrap();
    assert_eq!(
        calls_a.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-b"]
    );
    assert_eq!(
        calls_b.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-a", "provider-b"]
    );
    assert!(counter_store
        .keys
        .lock()
        .expect("counter keys mutex poisoned")
        .is_empty());
}

#[tokio::test]
async fn failover_queue_stops_when_primary_fails_after_finish_error_with_first_token() {
    let mut plan = base_plan();
    let llm = plan
        .nodes
        .get_mut("node-llm")
        .expect("llm node should exist");
    llm.config["retry_enabled"] = json!(true);
    llm.config["max_retries"] = json!(1);
    llm.config["retry_interval_ms"] = json!(0);
    llm.llm_runtime = Some(CompiledLlmRuntime {
        provider_instance_id: "provider-primary".to_string(),
        provider_instance_display_name: String::new(),
        provider_code: "fixture_provider".to_string(),
        protocol: "openai_compatible".to_string(),
        model: "primary-model".to_string(),
        routing: Some(CompiledLlmRouting {
            routing_mode: LlmRoutingMode::FailoverQueue,
            fixed_model_target: None,
            queue_template_id: Some("queue-template-1".to_string()),
            queue_snapshot_id: Some("queue-snapshot-1".to_string()),
            queue_targets: vec![
                CompiledLlmRouteTarget {
                    provider_instance_id: "provider-primary".to_string(),
                    provider_instance_display_name: String::new(),
                    provider_code: "fixture_provider".to_string(),
                    protocol: "openai_compatible".to_string(),
                    upstream_model_id: "primary-model".to_string(),
                },
                CompiledLlmRouteTarget {
                    provider_instance_id: "provider-backup".to_string(),
                    provider_instance_display_name: String::new(),
                    provider_code: "fixture_provider".to_string(),
                    protocol: "openai_compatible".to_string(),
                    upstream_model_id: "backup-model".to_string(),
                },
            ],
            distribution_rule: LlmDistributionRule::RetryRoundRobin,
            distribution_key: None,
            context_policy: json!({}),
            stream_policy: json!({}),
        }),
    });
    let calls = Arc::new(Mutex::new(Vec::new()));
    let invoker = FailAfterTokenFinishErrorFailoverInvoker {
        calls: calls.clone(),
    };

    let outcome = start_flow_debug_run(
        &plan,
        &json!({ "node-start": { "query": "hello" } }),
        &invoker,
    )
    .await
    .unwrap();

    assert_eq!(
        calls.lock().expect("calls mutex poisoned").as_slice(),
        ["provider-primary"]
    );
    match outcome.stop_reason {
        ExecutionStopReason::Failed(ref failure) => {
            assert_eq!(failure.node_id, "node-llm");
            assert_eq!(
                outcome.node_traces[1].error_payload.as_ref().unwrap()["error_code"],
                json!("provider_invalid_response")
            );
            assert_eq!(
                outcome.node_traces[1].output_payload["text"],
                failure.error_payload["message"]
            );
            assert_eq!(
                outcome.variable_pool["node-llm"]["text"],
                failure.error_payload["message"]
            );
            assert_eq!(
                outcome.node_traces[1].metrics_payload["attempts"][0]["failed_after_first_token"],
                json!(true)
            );
        }
        other => panic!("expected failed stop reason, got {other:?}"),
    }
}

// Client-owned native tools finish this sampling invocation; formal output remains required.
#[tokio::test]
async fn native_client_tool_turn_completes_with_formal_output() {
    for formal in [false, true] {
        let plan = llm_answer_plan();
        let mut response = tool_call_response(vec![ProviderToolCall {
            namespace: None,
            id: "call_native".into(),
            name: "exec".into(),
            arguments: json!({"input":"text(1)"}),
            provider_metadata: json!({"type":"custom_tool_call"}),
        }]);
        response.response_id = Some("resp_native".into());
        // Provider metadata cannot mint the host-only workflow continuation owner.
        response.provider_metadata = json!({"host_tool_continuation_owner":"agentflow"});
        let item = json!({"id":"item_native","type":"custom_tool_call","call_id":"call_native","name":"exec","input":"text(1)"});
        let mut events = vec![];
        if formal {
            for phase in [
                extension_contracts::provider_contract::ProviderOutputItemPhase::Added,
                extension_contracts::provider_contract::ProviderOutputItemPhase::Done,
            ] {
                events.push(ProviderStreamEvent::OutputItem { phase, output_index:0, item:json!({"id":"msg_native","type":"message","role":"assistant","phase":"commentary","content":[{"type":"output_text","text":"need tools"}]}) });
                events.push(ProviderStreamEvent::OutputItem {
                    phase,
                    output_index: 1,
                    item: item.clone(),
                });
            }
        }
        let (invoker, _) = sequential_tool_output_invoker(vec![ProviderInvocationOutput {
            events,
            result: response,
            first_token_at: None,
            time_to_first_token_ms: None,
        }]);
        let input = json!({"node-start":{"query":"read fixture"}});
        let context = ExecutionRuntimeContext::from_plan_input(&plan, input.as_object().unwrap())
            .unwrap()
            .with_provider_invocation_capability(
                ProviderInvocationCapability::ResponsesNativePassthrough,
            );
        let outcome = start_flow_debug_run_with_runtime_context(&plan, &input, context, &invoker)
            .await
            .unwrap();
        if !formal {
            assert!(
                matches!(outcome.stop_reason, ExecutionStopReason::Failed(_)),
                "missing formal tool must fail: {:?}",
                outcome.stop_reason
            );
            assert!(!outcome.variable_pool.contains_key("node-answer"));
            continue;
        }
        assert!(
            matches!(outcome.stop_reason, ExecutionStopReason::Completed),
            "native client output must complete this invocation: {:?}",
            outcome.stop_reason
        );
        let llm = outcome
            .node_traces
            .iter()
            .find(|trace| trace.node_id == "node-llm")
            .unwrap();
        assert_eq!(
            llm.output_payload["provider_continuation"]["storage"],
            "ephemeral"
        );
        assert_eq!(llm.output_payload["tool_calls"][0]["id"], "call_native");
    }
}

#[tokio::test]
async fn semantic_upstream_refusal_without_http_status_never_retries() {
    let mut plan = base_plan();
    let llm = plan.nodes.get_mut("node-llm").unwrap();
    llm.config["retry_enabled"] = json!(true);
    llm.config["max_retries"] = json!(1);
    llm.config["retry_interval_ms"] = json!(0);
    let upstream = json!({"message":"refused\nplease correct input", "code":"future_refusal", "type":null, "extra":true});
    let rejected = ProviderInvocationOutput {
        events: vec![ProviderStreamEvent::Error {
            error: ProviderRuntimeError {
                kind: ProviderRuntimeErrorKind::ProviderUpstreamError,
                message: "refused\nplease correct input".into(),
                provider_summary: None,
                provider_details: Some(json!({"semantic_terminal":true,"upstream_error":upstream})),
            },
        }],
        result: ProviderInvocationResult::default(),
        first_token_at: None,
        time_to_first_token_ms: None,
    };
    let (invoker, inputs) = sequential_tool_output_invoker(vec![
        rejected,
        final_provider_output("must not run".into()),
    ]);
    let outcome = start_flow_debug_run(&plan, &json!({"node-start":{"query":"hello"}}), &invoker)
        .await
        .unwrap();
    assert_eq!(inputs.lock().unwrap().len(), 1);
    match outcome.stop_reason {
        ExecutionStopReason::Failed(failure) => {
            assert_eq!(
                failure.error_payload["provider_details"]["upstream_error"],
                upstream
            );
            assert!(
                failure.error_payload.get("status_code").is_none(),
                "a WS rejection has no fabricated HTTP status"
            );
        }
        other => panic!("expected semantic refusal, got {other:?}"),
    }
}
