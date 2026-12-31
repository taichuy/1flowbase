use super::*;
use control_plane::application_public_api::callback_tool_ids::{
    encode_anthropic_callback_tool_use_id, encode_openai_callback_tool_call_id,
};

fn callback(value: u128) -> Uuid {
    Uuid::from_u128(value)
}

#[test]
fn chat_parallel_results_correlate_only_with_the_preceding_assistant_turn() {
    let task = callback(1);
    let first = encode_openai_callback_tool_call_id(task, "call_first");
    let second = encode_openai_callback_tool_call_id(task, "call_second");
    let request = json!({
        "messages": [
            {"role": "user", "content": "old body"},
            {"role": "assistant", "content": "old response", "tool_calls": [
                {"id": first, "type": "function", "function": {"name": "first", "arguments": "{}"}},
                {"id": second, "type": "function", "function": {"name": "second", "arguments": "{}"}}
            ]},
            {"role": "tool", "tool_call_id": first, "content": "A"},
            {"role": "tool", "tool_call_id": second, "content": "B"}
        ]
    });

    let correlated = correlate_openai_chat_callback(&request)
        .expect("parallel callback should be valid")
        .expect("parallel callback should resume");
    assert_eq!(correlated.callback_task_id, task);
    assert_eq!(
        correlated.tool_results,
        json!([
            {"tool_call_id": "call_first", "content": "A"},
            {"tool_call_id": "call_second", "content": "B"}
        ])
    );
    assert!(correlated
        .tool_results
        .to_string()
        .find("old body")
        .is_none());
    assert!(correlated
        .tool_results
        .to_string()
        .find("old response")
        .is_none());
}

#[test]
fn chat_orphan_callback_marker_is_invalid_but_paired_stale_history_with_new_text_is_fresh() {
    let task = callback(2);
    let call_id = encode_openai_callback_tool_call_id(task, "call_stale");
    let orphan = json!({"messages": [
        {"role": "tool", "tool_call_id": call_id, "content": "isolated"}
    ]});
    assert_eq!(
        correlate_openai_chat_callback(&orphan)
            .expect_err("isolated callback output must fail")
            .param,
        "messages"
    );

    let historical = json!({"messages": [
        {"role": "assistant", "tool_calls": [{"id": call_id}]},
        {"role": "tool", "tool_call_id": call_id, "content": "stale"},
        {"role": "user", "content": "new text"}
    ]});
    assert!(correlate_openai_chat_callback(&historical)
        .expect("historical marker is valid history")
        .is_none());
}

#[test]
fn responses_previous_response_preserves_only_current_parallel_results() {
    let task = callback(3);
    let first = encode_openai_callback_tool_call_id(task, "call_a");
    let second = encode_openai_callback_tool_call_id(task, "call_b");
    let request = json!({"input": [
        {"type": "function_call_output", "call_id": first, "output": "A"},
        {"type": "function_call_output", "call_id": second, "output": {"value": "B"}}
    ]});
    let correlated = correlate_openai_responses_callback(&request, Some("resp_first"))
        .expect("Responses callback should be valid")
        .expect("Responses callback should resume");
    assert_eq!(correlated.callback_task_id, task);
    assert_eq!(
        correlated.tool_results,
        json!([
            {"tool_call_id": "call_a", "content": "A"},
            {"tool_call_id": "call_b", "content": "{\"value\":\"B\"}"}
        ])
    );
}

#[test]
fn responses_encoded_receipts_ignore_standalone_notifications_without_dropping_context() {
    let task = callback(21);
    let first = encode_openai_callback_tool_call_id(task, "call_a");
    let second = encode_openai_callback_tool_call_id(task, "call_b");
    let notice = json!({"type":"function_call_output","name":"notification","namespace":"app","output":"context"});
    let request = json!({"input":[
        {"type":"function_call","call_id":first,"name":"a","arguments":"{}"},
        {"type":"function_call","call_id":second,"name":"b","arguments":"{}"},
        notice,
        {"type":"function_call_output","call_id":first,"output":"A"},
        {"type":"function_call_output","call_id":null,"output":"middle context"},
        {"type":"function_call_output","call_id":second,"output":"B"},
        notice
    ]});
    for previous in [None, Some("resp_previous")] {
        let correlated = correlate_openai_responses_callback(&request, previous)
            .unwrap()
            .unwrap();
        assert_eq!(correlated.callback_task_id, task);
        assert_eq!(
            correlated.tool_results,
            json!([
                {"tool_call_id":"call_a","content":"A"},
                {"tool_call_id":"call_b","content":"B"}
            ])
        );
    }
    let mut expected = request.clone();
    for (index, call_id) in [(0, "call_a"), (1, "call_b"), (3, "call_a"), (5, "call_b")] {
        expected["input"][index]["call_id"] = json!(call_id);
    }
    assert_eq!(
        restore_openai_responses_provider_call_ids(&request),
        expected
    );
    let only_notices = json!({"input":[notice]});
    assert!(correlate_openai_responses_callback(&only_notices, None)
        .unwrap()
        .is_none());
    for malformed in [json!(""), json!(7), json!(false)] {
        let mut invalid = request.clone();
        invalid["input"][4]["call_id"] = malformed;
        assert!(correlate_openai_responses_callback(&invalid, Some("resp_previous")).is_err());
    }
    let mut duplicate = request;
    duplicate["input"][5]["call_id"] = duplicate["input"][3]["call_id"].clone();
    assert!(correlate_openai_responses_callback(&duplicate, Some("resp_previous")).is_err());
}

#[test]
fn responses_encoded_callback_restores_provider_ids_without_changing_wire_policy() {
    let task = callback(19);
    let original_id = "call_provider";
    let external_id = encode_openai_callback_tool_call_id(task, original_id);
    let request = json!({
        "model": "gpt-test",
        "store": false,
        "input": [
            {"type": "message", "role": "user", "content": "inspect"},
            {"type": "function_call", "call_id": external_id, "name": "exec", "arguments": "{}"},
            {"type": "function_call_output", "call_id": external_id, "output": "done"}
        ]
    });

    let restored = restore_openai_responses_provider_call_ids(&request);

    assert_eq!(restored["store"], false);
    assert_eq!(restored["input"][0], request["input"][0]);
    assert_eq!(restored["input"][1]["call_id"], original_id);
    assert_eq!(restored["input"][2]["call_id"], original_id);
    assert_eq!(request["input"][1]["call_id"], external_id);
}

#[test]
fn responses_provider_id_restore_ignores_stale_history_and_native_custom_tools() {
    let task = callback(20);
    let external_id = encode_openai_callback_tool_call_id(task, "call_old");
    let request = json!({"input": [
        {"type": "function_call_output", "call_id": external_id, "output": "old"},
        {"type": "custom_tool_call", "call_id": "call_custom", "name": "exec", "input": "pwd"},
        {"type": "custom_tool_call_output", "call_id": "call_custom", "output": "workspace"},
        {"type": "message", "role": "user", "content": "continue"}
    ]});

    let restored = restore_openai_responses_provider_call_ids(&request);

    assert_eq!(restored["input"][0]["call_id"], "call_old");
    assert_eq!(restored["input"][1], request["input"][1]);
    assert_eq!(restored["input"][2], request["input"][2]);
    assert!(
        correlate_openai_responses_callback(&request, Some("resp_old"))
            .expect("stale history should remain valid input")
            .is_none()
    );
}

#[test]
fn responses_complete_history_without_previous_response_correlates_parallel_results() {
    let task = callback(9);
    let first = encode_openai_callback_tool_call_id(task, "call_a");
    let second = encode_openai_callback_tool_call_id(task, "call_b");
    let request = json!({"input": [
        {"role": "user", "content": "run both"},
        {"type": "function_call", "call_id": first, "name": "a", "arguments": "{}"},
        {"type": "function_call", "call_id": second, "name": "b", "arguments": "{}"},
        {"type": "function_call_output", "call_id": first, "output": "A"},
        {"type": "function_call_output", "call_id": second, "output": "B"}
    ]});

    let correlated = correlate_openai_responses_callback(&request, None)
        .expect("complete Responses history should be valid")
        .expect("complete Responses history should resume");
    assert_eq!(correlated.callback_task_id, task);
    assert_eq!(
        correlated.tool_results,
        json!([
            {"tool_call_id": "call_a", "content": "A"},
            {"tool_call_id": "call_b", "content": "B"}
        ])
    );
}

#[test]
fn responses_complete_history_without_previous_response_must_match_outputs_exactly() {
    let task = callback(10);
    let first = encode_openai_callback_tool_call_id(task, "call_a");
    let second = encode_openai_callback_tool_call_id(task, "call_b");
    let mismatched = encode_openai_callback_tool_call_id(task, "call_other");
    let request = json!({"input": [
        {"type": "function_call", "call_id": first},
        {"type": "function_call", "call_id": second},
        {"type": "function_call_output", "call_id": mismatched, "output": "other"}
    ]});

    assert_eq!(
        correlate_openai_responses_callback(&request, None)
            .expect_err("mismatched Responses history must fail")
            .message,
        "callback tool result does not match the preceding assistant tool calls"
    );
}

#[test]
fn responses_orphan_output_without_previous_response_is_invalid() {
    let call_id = encode_openai_callback_tool_call_id(callback(11), "call_orphan");
    let request = json!({"input": [
        {"type": "function_call_output", "call_id": call_id, "output": "isolated"}
    ]});

    assert_eq!(
        correlate_openai_responses_callback(&request, None)
            .expect_err("orphan Responses output must fail")
            .param,
        "input"
    );
}

#[test]
fn responses_new_text_after_a_stale_marker_is_a_fresh_turn() {
    let call_id = encode_openai_callback_tool_call_id(callback(4), "call_old");
    let request = json!({"input": [
        {"type": "function_call_output", "call_id": call_id, "output": "old"},
        {"role": "user", "content": [{"type": "input_text", "text": "new text"}]}
    ]});
    assert!(
        correlate_openai_responses_callback(&request, Some("resp_old"))
            .expect("stale marker plus new text should parse")
            .is_none()
    );
}

#[test]
fn anthropic_parallel_results_must_match_one_preceding_callback_group() {
    let task = callback(5);
    let first = encode_anthropic_callback_tool_use_id(task, "toolu_a");
    let second = encode_anthropic_callback_tool_use_id(task, "toolu_b");
    let request = json!({"messages": [
        {"role": "assistant", "content": [
            {"type": "tool_use", "id": first, "name": "a", "input": {}},
            {"type": "tool_use", "id": second, "name": "b", "input": {}}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": first, "content": "A"},
            {"type": "tool_result", "tool_use_id": second, "content": "B", "is_error": true}
        ]}
    ]});
    let correlated = correlate_anthropic_callback(&request)
        .expect("Anthropic callback should be valid")
        .expect("Anthropic callback should resume");
    assert_eq!(correlated.callback_task_id, task);
    assert_eq!(
        correlated.tool_results,
        json!([
            {"tool_call_id": "toolu_a", "content": "A"},
            {"tool_call_id": "toolu_b", "content": "B", "is_error": true}
        ])
    );
}

#[test]
fn anthropic_merged_sequential_history_resumes_only_the_latest_callback_task() {
    let historical_task = callback(12);
    let latest_task = callback(13);
    let historical = encode_anthropic_callback_tool_use_id(historical_task, "toolu_old");
    let latest = encode_anthropic_callback_tool_use_id(latest_task, "toolu_latest");
    let request = json!({"messages": [
        {"role": "assistant", "content": [
            {"type": "tool_use", "id": historical, "name": "old", "input": {}},
            {"type": "tool_use", "id": latest, "name": "latest", "input": {}}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": historical, "content": "OLD"},
            {"type": "tool_result", "tool_use_id": latest, "content": "LATEST"}
        ]}
    ]});

    let correlated = correlate_anthropic_callback(&request)
        .expect("merged sequential callback history should be valid")
        .expect("the latest callback task should resume");
    assert_eq!(correlated.callback_task_id, latest_task);
    assert_eq!(
        correlated.tool_results,
        json!([{"tool_call_id": "toolu_latest", "content": "LATEST"}])
    );
}

#[test]
fn anthropic_merged_history_preserves_all_parallel_results_for_the_latest_task() {
    let historical_task = callback(14);
    let latest_task = callback(15);
    let historical = encode_anthropic_callback_tool_use_id(historical_task, "toolu_old");
    let latest_first = encode_anthropic_callback_tool_use_id(latest_task, "toolu_a");
    let latest_second = encode_anthropic_callback_tool_use_id(latest_task, "toolu_b");
    let request = json!({"messages": [
        {"role": "assistant", "content": [
            {"type": "tool_use", "id": historical, "name": "old", "input": {}},
            {"type": "tool_use", "id": latest_first, "name": "a", "input": {}},
            {"type": "tool_use", "id": latest_second, "name": "b", "input": {}}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": historical, "content": "OLD"},
            {"type": "tool_result", "tool_use_id": latest_first, "content": "A"},
            {"type": "tool_result", "tool_use_id": latest_second, "content": "B"}
        ]}
    ]});

    let correlated = correlate_anthropic_callback(&request)
        .expect("merged parallel callback history should be valid")
        .expect("the latest parallel callback task should resume");
    assert_eq!(correlated.callback_task_id, latest_task);
    assert_eq!(
        correlated.tool_results,
        json!([
            {"tool_call_id": "toolu_a", "content": "A"},
            {"tool_call_id": "toolu_b", "content": "B"}
        ])
    );
}

#[test]
fn anthropic_merged_history_rejects_an_incomplete_latest_callback_task() {
    let historical_task = callback(16);
    let latest_task = callback(17);
    let historical = encode_anthropic_callback_tool_use_id(historical_task, "toolu_old");
    let latest_first = encode_anthropic_callback_tool_use_id(latest_task, "toolu_a");
    let latest_second = encode_anthropic_callback_tool_use_id(latest_task, "toolu_b");
    let request = json!({"messages": [
        {"role": "assistant", "content": [
            {"type": "tool_use", "id": historical},
            {"type": "tool_use", "id": latest_first},
            {"type": "tool_use", "id": latest_second}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": historical, "content": "OLD"},
            {"type": "tool_result", "tool_use_id": latest_first, "content": "A"}
        ]}
    ]});

    assert_eq!(
        correlate_anthropic_callback(&request)
            .expect_err("an incomplete latest callback task must fail")
            .message,
        "callback tool results must cover the preceding assistant tool calls exactly"
    );
}

#[test]
fn anthropic_merged_history_rejects_an_unpaired_tool_result() {
    let task = callback(18);
    let paired = encode_anthropic_callback_tool_use_id(task, "toolu_paired");
    let unpaired = encode_anthropic_callback_tool_use_id(task, "toolu_unpaired");
    let request = json!({"messages": [
        {"role": "assistant", "content": [
            {"type": "tool_use", "id": paired}
        ]},
        {"role": "user", "content": [
            {"type": "tool_result", "tool_use_id": unpaired, "content": "forged"}
        ]}
    ]});

    assert_eq!(
        correlate_anthropic_callback(&request)
            .expect_err("an unpaired callback result must fail")
            .message,
        "callback tool_result does not match the preceding assistant tool calls"
    );
}

#[test]
fn mixed_callback_task_ids_are_rejected() {
    let first = encode_openai_callback_tool_call_id(callback(6), "call_a");
    let second = encode_openai_callback_tool_call_id(callback(7), "call_b");
    let request = json!({"input": [
        {"type": "function_call_output", "call_id": first, "output": "A"},
        {"type": "function_call_output", "call_id": second, "output": "B"}
    ]});
    assert_eq!(
        correlate_openai_responses_callback(&request, Some("resp_previous"))
            .expect_err("mixed callback tasks must fail")
            .message,
        "tool results must belong to one callback task"
    );
}

#[test]
fn exact_callback_payload_retries_are_stable() {
    let task = callback(8);
    let call_id = encode_openai_callback_tool_call_id(task, "call_retry");
    let request = json!({"messages": [
        {"role": "assistant", "tool_calls": [{"id": call_id}]},
        {"role": "tool", "tool_call_id": call_id, "content": "same payload"}
    ]});

    let first = correlate_openai_chat_callback(&request)
        .expect("first callback payload should be valid")
        .expect("first callback payload should resume");
    let retry = correlate_openai_chat_callback(&request)
        .expect("retry callback payload should be valid")
        .expect("retry callback payload should resume");
    assert_eq!(retry, first);
}

#[test]
fn anthropic_current_mixed_context_resumes_without_claiming_old_completed_history() {
    let task = callback(29);
    let id = encode_anthropic_callback_tool_use_id(task, "toolu_read");
    let mut body = json!({"messages":[
        {"role":"user","content":"read"},
        {"role":"assistant","content":[{"type":"text","text":"checking"}]},
        {"role":"assistant","content":[{"type":"tool_use","id":id,"name":"Read","input":{}}]},
        {"role":"user","content":[{"type":"tool_result","tool_use_id":id,"content":"file"},{"type":"text","text":"<system-reminder>new context</system-reminder>"}]},
        {"role":"user","content":"finish with this additional instruction"}
    ]});
    let matched = correlate_anthropic_callback(&body).unwrap().unwrap();
    assert_eq!(matched.callback_task_id, task);
    assert_eq!(
        matched.tool_results,
        json!([{"tool_call_id":"toolu_read","content":"file"}])
    );
    let messages = body["messages"].as_array_mut().unwrap();
    messages.push(json!({"role":"assistant","content":"finished"}));
    messages.push(json!({"role":"user","content":"a new ordinary turn"}));
    assert!(correlate_anthropic_callback(&body).unwrap().is_none());
}

#[test]
fn anthropic_mixed_context_retains_duplicate_foreign_and_missing_receipt_checks() {
    let task = callback(30);
    let a = encode_anthropic_callback_tool_use_id(task, "a");
    let b = encode_anthropic_callback_tool_use_id(task, "b");
    let body = json!({"messages":[
        {"role":"assistant","content":[{"type":"tool_use","id":a},{"type":"tool_use","id":b}]},
        {"role":"user","content":[{"type":"text","text":"context"},{"type":"tool_result","tool_use_id":a,"content":"A"},{"type":"tool_result","tool_use_id":b,"content":"B"}]},
        {"role":"user","content":"extra context"}
    ]});
    assert!(correlate_anthropic_callback(&body).unwrap().is_some());
    let mut missing = body.clone();
    missing["messages"][1]["content"]
        .as_array_mut()
        .unwrap()
        .pop();
    assert!(correlate_anthropic_callback(&missing)
        .unwrap_err()
        .message
        .contains("exactly"));
    let mut duplicate = body.clone();
    duplicate["messages"][1]["content"]
        .as_array_mut()
        .unwrap()
        .push(body["messages"][1]["content"][1].clone());
    assert!(correlate_anthropic_callback(&duplicate)
        .unwrap_err()
        .message
        .contains("unique"));
    let mut foreign = body;
    foreign["messages"][1]["content"][2]["tool_use_id"] = json!(
        encode_anthropic_callback_tool_use_id(callback(31), "foreign")
    );
    assert!(correlate_anthropic_callback(&foreign)
        .unwrap_err()
        .message
        .contains("does not match"));
}

#[test]
fn responses_image_receipts_preserve_parts_and_submitted_call_order() {
    let task = callback(71);
    let a = encode_openai_callback_tool_call_id(task, "call_a");
    let b = encode_openai_callback_tool_call_id(task, "call_b");
    let image =
        json!({"type":"input_image","image_url":"data:image/png;base64,YWJj","detail":"high"});
    let parts = json!([{"type":"input_text","text":"look"}, image, image]);
    let plain = json!([{"type":"input_text","text":"plain"}]);
    let mut request = json!({"input":[
        {"type":"function_call","call_id":a},
        {"type":"function_call","call_id":b},
        {"type":"function_call_output","call_id":b,"output":parts},
        {"type":"function_call_output","call_id":a,"output":plain}
    ]});
    for previous in [None, Some("resp_previous")] {
        let result = correlate_openai_responses_callback(&request, previous)
            .unwrap()
            .unwrap();
        assert_eq!(result.callback_task_id, task);
        assert_eq!(
            result.tool_results,
            json!([
                {"tool_call_id":"call_b","content":parts},
                {"tool_call_id":"call_a","content":plain.to_string()}
            ])
        );
    }
    request["input"][3]["output"] = json!(parts.to_string());
    let result = correlate_openai_responses_callback(&request, None)
        .unwrap()
        .unwrap();
    assert_eq!(result.tool_results[1]["content"], parts.to_string());
    request["input"][3]["call_id"] = json!(b);
    assert!(correlate_openai_responses_callback(&request, None).is_err());
}

#[test]
fn responses_reject_malformed_image_receipts_before_resume() {
    let id = encode_openai_callback_tool_call_id(callback(71), "call_a");
    for output in [
        json!([{"type":"input_image"}]),
        json!([{"type":"input_image","image_url":{"url":" "}}]),
        json!([{"type":"input_image","image_url":"photo","detail":false}]),
        json!([{"type":"input_image","image_url":"photo"},{"type":"input_text","text":1}]),
    ] {
        let request =
            json!({"input":[{"type":"function_call_output","call_id":id,"output":output}]});
        let error =
            correlate_openai_responses_callback(&request, Some("resp_previous")).unwrap_err();
        assert_eq!(error.param, "input");
    }
}
