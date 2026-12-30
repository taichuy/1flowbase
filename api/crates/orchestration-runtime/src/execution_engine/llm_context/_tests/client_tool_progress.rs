use super::*;

fn node() -> CompiledNode {
    serde_json::from_value(json!({
        "node_id":"llm","node_type":"llm","alias":"LLM","container_id":null,
        "dependency_node_ids":[],"downstream_node_ids":[],"bindings":{},"outputs":[],
        "config":{
            "visible_internal_llm_tools_enabled":true,
            "visible_internal_llm_tools":[{"type":"visible_internal_llm_tool","name":"image_agent","target_node_id":"vision"}]
        }
    })).unwrap()
}

#[test]
fn client_progress_names_come_from_external_owner_and_exclude_visible_tool_collisions() {
    let node = node();
    let inputs = json!({"tools":[{"name":"Bash"},{"name":"image_agent"}]})
        .as_object()
        .unwrap()
        .clone();
    let names = client_tool_progress_names(
        &node,
        &inputs,
        &Map::new(),
        &Map::new(),
        &ExecutionRuntimeContext::default(),
    );
    assert_eq!(names, vec![(None, "Bash".into())]);
    // Even inherited external tools in a nested agent do not establish the
    // direct public callback ownership required for an early tool_use id.
    let nested = json!({"visible_internal_llm_tool":{"external_tool_policy":"inherited"}})
        .as_object()
        .unwrap()
        .clone();
    assert!(client_tool_progress_names(
        &node,
        &inputs,
        &Map::new(),
        &nested,
        &ExecutionRuntimeContext::default()
    )
    .is_empty());
    let control = json!({"tools":[{"name":"Bash"}],"compatibility":{"claude_code_control":"compact_summary"}})
        .as_object().unwrap().clone();
    assert!(client_tool_progress_names(
        &node,
        &control,
        &Map::new(),
        &Map::new(),
        &ExecutionRuntimeContext::default()
    )
    .is_empty());
}

#[test]
fn live_output_item_names_use_the_same_canonical_tool_spelling_as_committed_calls() {
    let tools = vec![json!({"type":"function","function":{"name":"Bash"}})];
    for phase in [
        extension_contracts::provider_contract::ProviderOutputItemPhase::Added,
        extension_contracts::provider_contract::ProviderOutputItemPhase::Done,
    ] {
        let mut event = ProviderStreamEvent::OutputItem {
            phase,
            output_index: 0,
            item: json!({"type":"function_call","id":"item","call_id":"call","name":"bash","arguments":""}),
        };
        canonicalize_provider_stream_event_tool_call_name(&mut event, &tools);
        let ProviderStreamEvent::OutputItem { item, .. } = event else {
            unreachable!()
        };
        assert_eq!(item["name"], "Bash");
    }
}

#[test]
fn namespace_pair_is_preserved_when_merging_and_replaying_client_tools() {
    let left = provider_tool_payload(&json!({"name":"send_input","namespace":"multi_agent_v1"}));
    let right = provider_tool_payload(&json!({"name":"send_input","namespace":"other"}));
    let merged = merge_external_provider_tools(vec![left], &[right, json!({"name":"send_input"})]);
    assert_eq!(merged[0]["namespace"], "multi_agent_v1");
    assert_eq!(merged[1]["namespace"], "other");
    for tool in &merged {
        assert_eq!(provider_tool_name(tool).as_deref(), Some("send_input"));
    }
    let calls = json!([{"id":"a","name":"wait_agent","namespace":"multi_agent_v1","arguments":{}},{"id":"b","name":"wait_agent","arguments":{}}]);
    let context =
        provider_context_from_prompt_messages(vec![json!({"role":"assistant","tool_calls":calls})])
            .unwrap();
    assert_eq!(context.messages[0].tool_calls.as_ref(), Some(&calls));
}

#[test]
fn grouped_tools_keep_declaration_order_and_callback_scope_across_mounts() {
    let group = json!({"type":"namespace","name":"ops","tools":[
        {"type":"function","name":"lookup","parameters":{"type":"object"}},
        {"type":"function","name":"image_agent"}
    ]});
    let inputs = json!({"tools":[group]});
    let inputs = inputs.as_object().unwrap();
    let node = node();
    let mut runtime = ExecutionRuntimeContext::default();
    runtime.tools = provider_tool_payloads(&[
        json!({"name":"lookup","namespace":"audit"}),
        json!({"name":"Lookup"}),
    ]);
    let tools = external_provider_tools(&node, inputs, &Map::new(), &Map::new(), &runtime);
    assert_eq!(tools, [vec![group], runtime.tools.clone()].concat());
    // The visible unscoped image_agent must not shadow the grouped child.
    assert_eq!(
        client_tool_progress_names(&node, inputs, &Map::new(), &Map::new(), &runtime),
        vec![
            (Some("ops".into()), "lookup".into()),
            (Some("ops".into()), "image_agent".into()),
            (Some("audit".into()), "lookup".into()),
            (None, "Lookup".into()),
        ]
    );

    for (namespace, requested, expected) in [
        (Some("ops"), "lookup", "lookup"),
        (Some("audit"), "LOOKUP", "lookup"),
        (None, "lookup", "Lookup"),
    ] {
        let mut event = ProviderStreamEvent::ToolCallCommit {
            call: ProviderToolCall {
                namespace: namespace.map(str::to_owned),
                id: "call_lookup".into(),
                name: requested.into(),
                arguments: json!({}),
                provider_metadata: json!({}),
            },
        };
        canonicalize_provider_stream_event_tool_call_name(&mut event, &tools);
        let ProviderStreamEvent::ToolCallCommit { call } = event else {
            panic!("expected tool call commit");
        };
        assert_eq!(call.namespace.as_deref(), namespace);
        assert_eq!(call.name, expected);
    }
}

#[test]
fn chat_callback_explicit_policy_is_not_merged_with_stale_client_aliases() {
    let mut node = node();
    node.dependency_node_ids.push("start".into());
    let before = json!({"tools":[{"name":"old"}]});
    let before = before.as_object().unwrap();
    for current in [
        json!([]),
        json!([{"name":"replacement","input_schema":{"enum":["narrowed"]}}]),
    ] {
        let mut runtime = ExecutionRuntimeContext::default();
        runtime.tools = provider_tool_payloads(current.as_array().unwrap());
        let pool = json!({"start":before, (NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY):{"chat_tool_policy":true,"replace_client_tools":true,"tools":current}});
        assert_eq!(
            external_provider_tools(&node, before, before, pool.as_object().unwrap(), &runtime),
            runtime.tools
        );
        let mut configured = node.clone();
        configured.config["tools"] = json!([{"name":"configured"}]);
        let active = external_provider_tools(
            &configured,
            before,
            before,
            pool.as_object().unwrap(),
            &runtime,
        );
        assert_eq!(active.len(), runtime.tools.len() + 1);
        assert_eq!(active[0]["function"]["name"], "configured");
    }
}
