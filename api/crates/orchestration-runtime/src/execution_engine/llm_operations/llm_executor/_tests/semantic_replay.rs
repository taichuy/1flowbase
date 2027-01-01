use super::*;

#[test]
fn sealed_round_projects_original_order_and_only_the_accepted_tool_results() {
    let calls = json!([
        {"id":"a","name":"first","arguments":{"x":42}},
        {"id":"b","name":"second","arguments":{}}
    ]);
    let mut waiting = json!({
        "response_id":"r1",
        "provider_metadata":{"transport":RESPONSES_WEBSOCKET_TRANSPORT},
        "provider_route":{"provider_instance_id":"p","provider_code":"test","model":"m","protocol":"responses"},
        "system":[NativePromptBlock::text("policy")],
        "pending_tool_calls":calls,
        "history":[
            {"role":"user","content":"start"},
            {"role":"system","__ordered_instruction":true,"content":"later"},
            {"role":"assistant","content":"","tool_calls":calls}
        ]
    });
    let mut input = ProviderInvocationInput {
        provider_instance_id: "p".into(),
        provider_code: "test".into(),
        model: "m".into(),
        protocol: "responses".into(),
        system: serde_json::from_value(waiting["system"].clone()).unwrap(),
        ..Default::default()
    };
    let seal = digest(
        &input,
        None,
        waiting.as_object().unwrap(),
        waiting["history"].as_array().unwrap(),
    )
    .unwrap();
    waiting["semantic_replay_digest"] = json!(seal);
    let mut pool = json!({"llm":{"__llm_tool_callback":waiting}})
        .as_object()
        .unwrap()
        .clone();
    append_llm_tool_result_messages(&mut pool,"llm",&json!({"tool_results":[
        {"tool_call_id":"a","content":"A"},{"tool_call_id":"b","content":"B"}
    ],"responses_continuation":{
        "ordered_input":[{"type":"function_call_output","call_id":"b","output":"B"},{"type":"function_call_output","call_id":"a","output":"A"}],
        "ordered_messages":[{"role":"tool","tool_call_id":"b","content":"B"},{"role":"tool","tool_call_id":"a","content":"A"}]
    }})).unwrap();
    let state = pending_llm_tool_callback_state(&pool, "llm").unwrap();
    input.previous_response_id = Some("r1".into());
    input.messages =
        provider_context_from_prompt_messages(state["delta_messages"].as_array().unwrap().clone())
            .unwrap()
            .messages;
    let full = materialize(&input, None, state).unwrap();
    assert!(full.previous_response_id.is_none());
    assert_eq!(full.system, input.system);
    assert_eq!(full.messages[1].role, ProviderMessageRole::System);
    assert_eq!(full.messages[2].tool_calls.as_ref(), Some(&calls));
    assert_eq!(&full.messages[3..], input.messages.as_slice());
    assert_eq!(full.messages[3].content, "B");
    assert_eq!(input.previous_response_id.as_deref(), Some("r1"));
    for pointer in [
        "/history/0/content",
        "/history/2/tool_calls/0/arguments/x",
        "/history/3/content",
        "/delta_messages/1/content",
        "/semantic_replay_digest",
        "/response_id",
        "/provider_route/model",
        "/system/0",
    ] {
        let mut changed = Value::Object(state.clone());
        *changed.pointer_mut(pointer).unwrap() = json!("tampered");
        assert!(
            materialize(&input, None, changed.as_object().unwrap()).is_none(),
            "{pointer}"
        );
    }
    let mut changed = state.clone();
    changed.get_mut("provider_metadata").unwrap()["_1flowbase_internal_compaction"] =
        json!({"status":"reused"});
    assert!(materialize(&input, None, &changed).is_none());
    let mut different_delta = input.clone();
    different_delta.messages.swap(0, 1);
    assert!(materialize(&different_delta, None, state).is_none());
    let mut duplicate = state.clone();
    duplicate.get_mut("history").unwrap()[4] = state["history"][3].clone();
    duplicate.get_mut("delta_messages").unwrap()[1] = state["delta_messages"][0].clone();
    different_delta.messages[0] = input.messages[0].clone();
    assert!(materialize(&different_delta, None, &duplicate).is_none());
    // An ordered developer message changes the first send to a full request.
    // A client reissue must prove the whole request, including its order.
    let mut mixed = state.clone();
    let instruction =
        json!({"role":"system","content":"additional context","__ordered_instruction":true});
    mixed
        .get_mut("delta_messages")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .insert(1, instruction.clone());
    mixed
        .get_mut("history")
        .unwrap()
        .as_array_mut()
        .unwrap()
        .insert(4, instruction);
    let mut sent = full.clone();
    sent.messages =
        provider_context_from_prompt_messages(mixed["history"].as_array().unwrap().clone())
            .unwrap()
            .messages;
    let verified = materialize(&sent, None, &mixed).unwrap();
    assert_eq!(verified.messages, sent.messages);
    assert!(verified.previous_response_id.is_none());
    let mut cursor = input.clone();
    cursor.messages = sent.messages[3..].to_vec();
    assert!(materialize(&cursor, None, &mixed).is_none());
    for (a, b) in [(0, 1), (3, 4), (4, 5)] {
        let mut reordered = sent.clone();
        reordered.messages.swap(a, b);
        assert!(materialize(&reordered, None, &mixed).is_none());
    }
    let mut missing = mixed.clone();
    for key in ["history", "delta_messages"] {
        missing.get_mut(key).unwrap().as_array_mut().unwrap().pop();
    }
    sent.messages.pop();
    assert!(materialize(&sent, None, &missing).is_none());
    input.tools.push(json!({"name":"unexpected"}));
    assert!(materialize(&input, None, state).is_none());
}
