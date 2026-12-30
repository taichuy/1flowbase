use super::*;

#[derive(Default)]
struct DecodedOpenAiChatStream {
    text_deltas: Vec<String>,
    finish_reasons: Vec<String>,
    error_messages: Vec<String>,
    done_count: usize,
}

fn decode_openai_chat_sse(body: &str) -> DecodedOpenAiChatStream {
    let mut decoded = DecodedOpenAiChatStream::default();
    for data in body.lines().filter_map(|line| line.strip_prefix("data: ")) {
        if data == "[DONE]" {
            decoded.done_count += 1;
            continue;
        }

        let payload: serde_json::Value =
            serde_json::from_str(data).expect("OpenAI Chat SSE data must be valid JSON");
        if let Some(message) = payload["error"]["message"].as_str() {
            decoded.error_messages.push(message.to_string());
            continue;
        }
        let choice = &payload["choices"][0];
        if choice["finish_reason"].is_null() {
            if let Some(text) = choice["delta"]["content"].as_str() {
                decoded.text_deltas.push(text.to_string());
            }
        }
        if let Some(reason) = choice["finish_reason"].as_str() {
            decoded.finish_reasons.push(reason.to_string());
        }
    }
    decoded
}

#[tokio::test]
async fn issue_1474_openai_chat_error_preserves_native_message_exactly() {
    let mut run = native_run();
    run.status = NativeRunStatus::Failed;
    run.error = Some(NativeError {
        code: "provider_upstream_error".to_string(),
        message: PROVIDER_UPSTREAM_ERROR_BODY.to_string(),
        details: json!({}),
    });
    let mut mapper =
        OpenAiChatStreamMapper::new("1flowbase".to_string(), "chatcmpl-test".to_string());
    let events = mapper.runtime_event_to_sse(
        &run,
        RuntimeEventEnvelope::new(
            run.id,
            1,
            debug_stream_events::flow_failed(run.id, json!({})),
        ),
    );

    let response = test_projected_events_response(events);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("OpenAI Chat error SSE body should be readable");
    let body = String::from_utf8(body.to_vec()).expect("OpenAI Chat error SSE should be UTF-8");
    let decoded = decode_openai_chat_sse(&body);

    assert_eq!(
        decoded.error_messages,
        vec![PROVIDER_UPSTREAM_ERROR_BODY.to_string()]
    );
}

#[tokio::test]
async fn ac_001_ac_002_openai_chat_decoder_preserves_ordered_text_deltas_exactly() {
    let mut run = native_run();
    run.answer = Some("terminal answer must not be reconstructed".to_string());
    let fixture = [
        "A",
        " ",
        " ",
        "\n",
        "\n",
        "`",
        "`",
        "---",
        "---",
        "中文🙂",
        "\r\n",
        "",
        "Z",
    ];
    let mut mapper =
        OpenAiChatStreamMapper::new("1flowbase".to_string(), "chatcmpl-test".to_string());
    let mut events = mapper.runtime_event_to_sse(
        &run,
        RuntimeEventEnvelope::new(run.id, 1, debug_stream_events::flow_started(run.id)),
    );

    for (index, text) in fixture.iter().enumerate() {
        let projected = mapper.runtime_event_to_sse(
            &run,
            RuntimeEventEnvelope::new(
                run.id,
                index as i64 + 2,
                debug_stream_events::answer_text_delta(
                    "node-answer",
                    (*text).to_string(),
                    index,
                    Some("node-llm"),
                    None,
                    Some("text"),
                ),
            ),
        );
        assert_eq!(
            projected.len(),
            1,
            "each canonical text event must project immediately"
        );
        events.extend(projected);
    }
    events.extend(mapper.runtime_event_to_sse(
        &run,
        RuntimeEventEnvelope::new(
            run.id,
            fixture.len() as i64 + 2,
            debug_stream_events::flow_finished(
                run.id,
                json!({ "answer": "terminal answer must not be reconstructed" }),
            ),
        ),
    ));

    let response = test_projected_events_response(events);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("OpenAI Chat SSE body should be readable");
    let body = String::from_utf8(body.to_vec()).expect("OpenAI Chat SSE should be UTF-8");
    let decoded = decode_openai_chat_sse(&body);
    let expected_deltas = fixture.map(str::to_string);

    assert_eq!(decoded.text_deltas, expected_deltas);
    assert_eq!(decoded.text_deltas.concat(), fixture.concat());
    assert!(!body.contains("terminal answer must not be reconstructed"));
}

#[tokio::test]
async fn ac_003_openai_chat_first_terminal_is_absorbing_and_finishes_once() {
    let run = native_run();
    let mut mapper =
        OpenAiChatStreamMapper::new("1flowbase".to_string(), "chatcmpl-test".to_string());
    let mut events = mapper.runtime_event_to_sse(
        &run,
        RuntimeEventEnvelope::new(
            run.id,
            1,
            debug_stream_events::answer_text_delta(
                "node-answer",
                "kept".to_string(),
                0,
                Some("node-llm"),
                None,
                Some("text"),
            ),
        ),
    );
    let terminal = mapper.runtime_event_to_sse(
        &run,
        RuntimeEventEnvelope::new(
            run.id,
            2,
            debug_stream_events::flow_finished(run.id, json!({ "answer": "kept" })),
        ),
    );
    assert_eq!(
        terminal.len(),
        2,
        "success terminal must emit finish and DONE"
    );
    events.extend(terminal);

    assert!(
        mapper
            .runtime_event_to_sse(
                &run,
                RuntimeEventEnvelope::new(
                    run.id,
                    3,
                    debug_stream_events::flow_finished(run.id, json!({ "answer": "kept" })),
                ),
            )
            .is_empty(),
        "duplicate terminal must be absorbed"
    );
    assert!(
        mapper
            .runtime_event_to_sse(
                &run,
                RuntimeEventEnvelope::new(
                    run.id,
                    4,
                    debug_stream_events::answer_text_delta(
                        "node-answer",
                        "must-not-appear".to_string(),
                        1,
                        Some("node-llm"),
                        None,
                        Some("text"),
                    ),
                ),
            )
            .is_empty(),
        "post-terminal text must be absorbed"
    );

    let response = test_projected_events_response(events);
    let body = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .expect("OpenAI Chat SSE body should be readable");
    let body = String::from_utf8(body.to_vec()).expect("OpenAI Chat SSE should be UTF-8");
    let decoded = decode_openai_chat_sse(&body);

    assert_eq!(decoded.text_deltas, ["kept".to_string()]);
    assert_eq!(decoded.finish_reasons, ["stop".to_string()]);
    assert_eq!(decoded.done_count, 1);
    assert!(!body.contains("must-not-appear"));
}

#[tokio::test]
async fn chat_sse_preserves_full_upstream_error_object() {
    for upstream in [
        json!({"message":"rejected\nnext line","type":"vendor_refusal","code":"unknown_vendor_code","param":null,"extra":{"opaque":[null,1]}}),
        json!({"message":null,"type":null,"code":null,"future":true}),
        json!({"extra":[]}),
        json!({"message":"","code":""}),
    ] {
        let mut run = native_run();
        run.status = NativeRunStatus::Failed;
        run.error = Some(NativeError {
            code: "unknown_vendor_code".into(),
            message: "fallback".into(),
            details: json!({"upstream_error":upstream,"semantic_terminal":true}),
        });
        let mut mapper = OpenAiChatStreamMapper::new("fixture".into(), "chatcmpl-error".into());
        let events = mapper.runtime_event_to_sse(
            &run,
            RuntimeEventEnvelope::new(
                run.id,
                1,
                debug_stream_events::flow_failed(run.id, json!({})),
            ),
        );
        let response = test_projected_events_response(events);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        let frames = body
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .map(|data| serde_json::from_str::<Value>(data).unwrap())
            .collect::<Vec<_>>();
        assert_eq!(frames.len(), 1);
        assert_eq!(frames[0]["error"], upstream);
    }
}

#[tokio::test]
async fn chat_usage_details_stream_preserves_cache_and_reasoning() {
    for cached in [Some(4096), Some(0), None] {
        let mut run = native_run();
        run.status = NativeRunStatus::Succeeded;
        run.usage = Some(NativeUsage {
            prompt_tokens: Some(4107),
            completion_tokens: Some(120),
            total_tokens: Some(4227),
            cache_read_tokens: cached,
            reasoning_tokens: Some(80),
            ..NativeUsage::default()
        });
        let mut mapper = OpenAiChatStreamMapper::new("deepseek-flash".into(), "test".into());
        let events = mapper.runtime_event_to_sse(
            &run,
            RuntimeEventEnvelope::new(
                run.id,
                1,
                debug_stream_events::flow_finished(run.id, json!({"answer":"OK"})),
            ),
        );
        let response = test_projected_events_response(events);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = String::from_utf8(body.to_vec()).unwrap();
        let terminal: Value = body
            .lines()
            .filter_map(|line| line.strip_prefix("data: "))
            .filter_map(|data| serde_json::from_str::<Value>(data).ok())
            .find(|event| event.get("usage").is_some())
            .unwrap();
        assert_eq!(terminal["usage"]["prompt_tokens"], 4107);
        assert_eq!(terminal["usage"]["completion_tokens"], 120);
        assert_eq!(terminal["usage"]["total_tokens"], 4227);
        assert_eq!(
            terminal["usage"]["completion_tokens_details"]["reasoning_tokens"],
            80
        );
        match cached {
            Some(tokens) => assert_eq!(
                terminal["usage"]["prompt_tokens_details"]["cached_tokens"],
                tokens
            ),
            None => assert!(terminal["usage"].get("prompt_tokens_details").is_none()),
        }
        assert_eq!(decode_openai_chat_sse(&body).done_count, 1);
    }
}

#[tokio::test]
async fn chat_resume_sse_usage_is_turn_local_and_missing_boundary_is_omitted() {
    use crate::routes::application_public_api::openai::usage::ResponseUsageBaseline;
    let mut run = native_run();
    run.usage = Some(NativeUsage {
        prompt_tokens: Some(16212),
        completion_tokens: Some(157),
        total_tokens: Some(16369),
        input_cache_hit_tokens: Some(8448),
        ..NativeUsage::default()
    });
    for baseline_payload in [
        json!({"native_usage_baseline_source":"usage_ledger","native_usage_baseline":{"prompt_tokens":7995,"completion_tokens":132,"total_tokens":8127,"input_cache_hit_tokens":512}}),
        json!({}),
    ] {
        for event_type in ["flow_finished", "flow_incomplete", "waiting_callback"] {
            let baseline = ResponseUsageBaseline::from_callback_payload(&baseline_payload);
            let mut mapper = OpenAiChatStreamMapper::new("deepseek-flash".into(), "turn".into())
                .with_usage_baseline(baseline);
            let payload = if event_type == "waiting_callback" {
                json!({"callback_task_id":Uuid::now_v7(),"callback_kind":"llm_tool_calls","required_action":{"action_type":"submit_tool_outputs","payload":{"tool_calls":[{"id":"call-1","name":"read","arguments":{}}]}}})
            } else {
                json!({})
            };
            let envelope = RuntimeEventEnvelope::new(
                run.id,
                1,
                control_plane::ports::RuntimeEventPayload {
                    event_type: event_type.into(),
                    source: control_plane::ports::RuntimeEventSource::Runtime,
                    durability: control_plane::ports::RuntimeEventDurability::DurableRequired,
                    persist_required: true,
                    trace_visible: true,
                    payload,
                },
            );
            let response =
                test_projected_events_response(mapper.runtime_event_to_sse(&run, envelope));
            let body = axum::body::to_bytes(response.into_body(), usize::MAX)
                .await
                .unwrap();
            let body = String::from_utf8(body.to_vec()).unwrap();
            let terminal: Value = body
                .lines()
                .filter_map(|line| line.strip_prefix("data: "))
                .filter_map(|value| serde_json::from_str::<Value>(value).ok())
                .find(|value| value["choices"][0]["finish_reason"].is_string())
                .unwrap();
            if baseline_payload.get("native_usage_baseline").is_some() {
                assert_eq!(terminal["usage"]["prompt_tokens"], 8217);
                assert_eq!(terminal["usage"]["completion_tokens"], 25);
                assert_eq!(
                    terminal["usage"]["prompt_tokens_details"]["cached_tokens"],
                    7936
                );
            } else {
                assert!(terminal.get("usage").is_none());
            }
            assert_eq!(decode_openai_chat_sse(&body).done_count, 1);
        }
    }
    assert_eq!(run.usage.unwrap().prompt_tokens, Some(16212));
}

#[tokio::test]
async fn chat_only_replays_settled_response_when_durable_round_has_no_presentation() {
    for (settled, recorded, expected) in [
        (true, false, "durable"),
        (true, true, "recorded"),
        (false, false, ""),
    ] {
        let mut run = native_run();
        run.status = NativeRunStatus::Succeeded;
        run.answer = Some("durable".into());
        let mut mapper = OpenAiChatStreamMapper::new("fixture".into(), "chatcmpl-round".into())
            .with_settled_replay(settled);
        let mut events = Vec::new();
        for index in 0..2 {
            events.extend(mapper.runtime_event_to_sse(
                &run,
                RuntimeEventEnvelope::new(run.id, index, debug_stream_events::flow_started(run.id)),
            ));
        }
        if recorded {
            events.extend(mapper.runtime_event_to_sse(
                &run,
                RuntimeEventEnvelope::new(
                    run.id,
                    2,
                    debug_stream_events::answer_text_delta(
                        "answer",
                        "recorded".into(),
                        0,
                        None,
                        None,
                        None,
                    ),
                ),
            ));
        }
        events.extend(mapper.runtime_event_to_sse(
            &run,
            RuntimeEventEnvelope::new(
                run.id,
                3,
                debug_stream_events::flow_finished(run.id, json!({"answer":"not authoritative"})),
            ),
        ));
        let response = test_projected_events_response(events);
        let body = axum::body::to_bytes(response.into_body(), usize::MAX)
            .await
            .unwrap();
        let body = std::str::from_utf8(&body).unwrap();
        let decoded = decode_openai_chat_sse(body);
        assert_eq!(decoded.text_deltas.concat(), expected);
        assert_eq!(decoded.done_count, 1);
        assert_eq!(body.matches(r#""delta":{"role":"assistant"}"#).count(), 1);
    }
}
