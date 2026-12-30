use super::*;

fn call() -> ProviderToolCall {
    serde_json::from_value(json!({"id":"c1","name":"lookup","arguments":{"mode":"new"}})).unwrap()
}

#[test]
fn chat_policy_requires_explicit_host_marker() {
    let mut pool = Map::new();
    let key = extension_contracts::provider_contract::NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY;
    pool.insert(key.into(), json!({"tools":[],"tool_choice":"none"}));
    assert!(explicit_chat_tool_policy(&pool).is_none());
    pool.get_mut(key).unwrap()["chat_tool_policy"] = json!(true);
    assert!(explicit_chat_tool_policy(&pool).is_some());
}

#[test]
fn chat_output_needs_effective_identity_choice_and_complete_arguments() {
    let tool = json!({"function":{"name":"lookup","parameters":{"type":"object",
        "required":["mode"],"properties":{"mode":{"enum":["new"]}}}}});
    let tools = [tool.clone()];
    let policy = json!({"tools":[tool],"tool_choice":"none"});
    let mut request = call();
    let auto = json!("auto");
    let allows = |call: &ProviderToolCall, choice: Option<&Value>, tools: &[Value]| {
        allows_chat_call(call, tools, &policy, choice, false)
    };
    assert!(!allows(&request, None, &tools));
    assert!(!allows(&request, Some(&auto), &[]));
    assert!(!allows(
        &request,
        Some(&json!({"function":{"name":"other"}})),
        &tools
    ));
    assert!(allows(
        &request,
        Some(&json!({"function":{"name":"lookup"}})),
        &tools
    ));
    for args in [json!({"mode":"old"}), json!({})] {
        request.arguments = args;
        assert!(!allows(&request, Some(&auto), &tools));
        assert!(!allows_chat_call(
            &request,
            &tools,
            &json!({"tools":[]}),
            None,
            true
        ));
    }
}

#[test]
fn chat_internal_collision_is_not_a_dispatch_fallback() {
    let tools = [json!({"function":{"name":"lookup"}})];
    let mut request = call();
    assert!(!allows_chat_call(
        &request,
        &tools,
        &json!({"tools":tools}),
        None,
        true
    ));
    assert!(allows_chat_call(
        &request,
        &tools,
        &json!({"tools":[]}),
        None,
        true
    ));
    assert!(!allows_chat_call(
        &request,
        &tools,
        &json!({"tools":[]}),
        Some(&json!("none")),
        true
    ));
    request.namespace = Some("other".into());
    assert!(!allows_chat_call(&request, &tools, &json!({}), None, false));
}

#[test]
fn chat_progress_never_publishes_unverified_fragments_or_commits() {
    let mut events = vec![
        ProviderStreamEvent::ToolCallDelta {
            call_id: "c1".into(),
            delta: json!({"arguments":"{"}),
        },
        ProviderStreamEvent::ToolCallCommit { call: call() },
        ProviderStreamEvent::ResponsesOutputDelta {
            event: json!({"type":"response.function_call_arguments.delta","delta":"{"}),
        },
        ProviderStreamEvent::TextDelta { delta: "ok".into() },
    ];
    suppress_chat_tool_progress(&mut events);
    assert!(matches!(
        events.as_slice(),
        [ProviderStreamEvent::TextDelta { .. }]
    ));
}

#[test]
fn chat_sent_schema_cannot_weaken_the_current_client_enum() {
    let policy = json!({"tools":[{"name":"lookup","input_schema":{
        "properties":{"mode":{"enum":["new"]}}
    }}]});
    let sent = [json!({"function":{"name":"lookup"}})];
    let mut request = call();
    assert!(allows_chat_call(&request, &sent, &policy, None, false));
    request.arguments = json!({"mode":"old"});
    assert!(!allows_chat_call(&request, &sent, &policy, None, false));
}

#[test]
fn chat_identity_is_unique_within_its_namespace() {
    let scoped = json!({"type":"namespace","name":"catalog","tools":[{"name":"lookup"}]});
    let sent = [scoped.clone(), json!({"name":"lookup"})];
    let mut request = call();
    request.namespace = Some("catalog".into());
    let choice = json!({"type":"function","namespace":"catalog","function":{"name":"lookup"}});
    assert!(allows_chat_call(
        &request,
        &sent,
        &json!({}),
        Some(&choice),
        false
    ));
    assert!(!allows_chat_call(
        &request,
        &[scoped.clone(), scoped],
        &json!({}),
        None,
        false
    ));
    request.namespace = None;
    assert!(!allows_chat_call(
        &request,
        &sent,
        &json!({}),
        Some(&choice),
        false
    ));
}
