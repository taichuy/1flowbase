use serde_json::json;

use super::*;
use crate::application_public_api::mapping::{
    ApplicationApiMappingInput, ApplicationApiMappingOutput,
};

fn request_with_model(model: &str) -> NativeRunRequest {
    serde_json::from_value(json!({
        "query": "hello",
        "model": model,
        "execution": {
            "idempotency_key": "idem-1"
        },
        "metadata": {
            "trace_id": "trace-1"
        }
    }))
    .unwrap()
}

#[test]
fn mapper_rejects_selector_collisions() {
    let mapping = ApplicationApiMappingConfig {
        input: ApplicationApiMappingInput {
            query_target: "start.query".into(),
            model_target: Some("start.query".into()),
            inputs_target: None,
            history_target: None,
            attachments_target: None,
        },
        output: ApplicationApiMappingOutput::default(),
        extension: None,
    };

    let error = NativeInputMapper::map(&request_with_model("any/provider"), &mapping).unwrap_err();

    assert_eq!(
        error,
        NativeInputMappingError::SelectorCollision {
            selector: "start.query".into()
        }
    );
}

#[test]
fn mapper_preserves_model_metadata_when_model_target_is_null() {
    let mapping = ApplicationApiMappingConfig {
        input: ApplicationApiMappingInput {
            query_target: "start.query".into(),
            model_target: None,
            inputs_target: None,
            history_target: None,
            attachments_target: None,
        },
        output: ApplicationApiMappingOutput::default(),
        extension: None,
    };

    let mapped = NativeInputMapper::map(&request_with_model("unlisted-model"), &mapping).unwrap();

    assert!(mapped.node_input_payload["start"].get("model").is_none());
    assert_eq!(mapped.metadata["model"], json!("unlisted-model"));
    assert_eq!(mapped.metadata["idempotency_key"], json!("idem-1"));
    assert_eq!(mapped.metadata["external_trace_id"], json!("trace-1"));
}

#[test]
fn mapper_keeps_requested_model_in_the_existing_start_model_builtin() {
    let mapped = NativeInputMapper::map(
        &request_with_model("provider/requested-model"),
        &ApplicationApiMappingConfig::default_native(),
    )
    .unwrap();

    assert_eq!(
        mapped.node_input_payload["node-start"]["model"],
        json!("provider/requested-model")
    );
    assert!(mapped.node_input_payload["node-start"]
        .get("requested_model")
        .is_none());
}

#[test]
fn mapper_places_tool_registry_under_default_start_input() {
    let request: NativeRunRequest = serde_json::from_value(json!({
        "query": "hello",
        "inputs": {
            "tools": [
                {
                    "name": "read_file",
                    "source": "openai_compatible",
                    "input_schema": {
                        "type": "object"
                    }
                }
            ],
            "tool_choice": "auto"
        }
    }))
    .unwrap();

    let mapped =
        NativeInputMapper::map(&request, &ApplicationApiMappingConfig::default_native()).unwrap();

    assert_eq!(
        mapped.node_input_payload["node-start"]["tools"][0]["name"],
        json!("read_file")
    );
    assert_eq!(
        mapped.node_input_payload["node-start"]["tool_choice"],
        json!("auto")
    );
    assert!(mapped.node_input_payload["node-start"]
        .get("compatibility")
        .is_none());
}

#[test]
fn mapper_places_native_tools_under_query_start_when_inputs_target_is_absent() {
    let request: NativeRunRequest = serde_json::from_value(json!({
        "query": "hello",
        "inputs": {
            "tools": [{"name": "read_file", "input_schema": {"type": "object"}}],
            "tool_choice": "auto"
        }
    }))
    .unwrap();
    let mapping = ApplicationApiMappingConfig {
        input: ApplicationApiMappingInput {
            query_target: "node-start.query".into(),
            model_target: None,
            inputs_target: None,
            history_target: Some("node-start.history".into()),
            attachments_target: None,
        },
        output: ApplicationApiMappingOutput::default(),
        extension: None,
    };

    let mapped = NativeInputMapper::map(&request, &mapping).unwrap();

    assert_eq!(
        mapped.node_input_payload["node-start"]["tools"]
            .as_array()
            .map(Vec::len),
        Some(1)
    );
    assert_eq!(
        mapped.node_input_payload["node-start"]["tool_choice"],
        "auto"
    );
}

#[test]
fn mapper_materializes_empty_typed_start_context() {
    let request: NativeRunRequest = serde_json::from_value(json!({
        "query": "hello"
    }))
    .unwrap();

    let mapped =
        NativeInputMapper::map(&request, &ApplicationApiMappingConfig::default_native()).unwrap();

    assert_eq!(mapped.node_input_payload["node-start"]["system"], json!([]));
    assert_eq!(
        mapped.node_input_payload["node-start"]["operation"],
        json!({"kind": "generate", "profile": "standard"})
    );
    assert_eq!(
        mapped.node_input_payload["node-start"]["history"],
        json!([])
    );
}

#[test]
fn mapper_materializes_only_the_safe_canonical_operation_view() {
    let request: NativeRunRequest = serde_json::from_value(json!({
        "query": "compact",
        "execution": {
            "operation": {
                "kind": "compact",
                "profile": "responses_compaction_v2"
            }
        }
    }))
    .unwrap();

    let mapped =
        NativeInputMapper::map(&request, &ApplicationApiMappingConfig::default_native()).unwrap();

    assert_eq!(
        mapped.node_input_payload["node-start"]["operation"],
        json!({"kind": "compact", "profile": "responses_compaction_v2"})
    );
    assert_eq!(
        mapped.node_input_payload["node-start"]["operation"]
            .as_object()
            .map(|operation| operation.len()),
        Some(2)
    );
}

#[test]
fn mapper_promotes_system_context_out_of_native_history() {
    let request: NativeRunRequest = serde_json::from_value(json!({
        "query": "hello",
        "system": "Use the request system.",
        "history": [
            { "role": "system", "content": "Use the legacy history system." },
            { "role": "user", "content": "Earlier question" }
        ]
    }))
    .unwrap();

    let mapped =
        NativeInputMapper::map(&request, &ApplicationApiMappingConfig::default_native()).unwrap();

    assert_eq!(
        mapped.node_input_payload["node-start"]["system"],
        json!([
            { "type": "text", "text": "Use the request system." },
            { "type": "text", "text": "Use the legacy history system." }
        ])
    );
    assert_eq!(
        mapped.node_input_payload["node-start"]["history"],
        json!([{ "role": "user", "content": "Earlier question" }])
    );
    assert_eq!(
        mapped.node_input_payload[NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY],
        json!({
            "system": [
                { "type": "text", "text": "Use the request system." },
                { "type": "text", "text": "Use the legacy history system." }
            ],
            "messages": [
                { "role": "user", "content": "Earlier question" }
            ]
        })
    );
}

#[test]
fn mapper_rebuilds_history_without_unknown_raw_fields() {
    let sentinel = "D2-NATIVE-MAPPER-RAW-HISTORY-MUST-NOT-REACH-MODEL";
    let mut request: NativeRunRequest = serde_json::from_value(json!({
        "query": "hello"
    }))
    .unwrap();
    request.history.push(json!({
        "role": "assistant",
        "content": "prior answer",
        "content_blocks": [
            {
                "type": "image_url",
                "image_url": {"url": "https://example.invalid/image.png"}
            }
        ],
        "raw_provider_body": sentinel
    }));

    let mapped =
        NativeInputMapper::map(&request, &ApplicationApiMappingConfig::default_native()).unwrap();

    let mapped_history = &mapped.node_input_payload["node-start"]["history"];
    assert_eq!(
        mapped_history,
        &json!([
            {
                "role": "assistant",
                "content": "prior answer",
                "content_blocks": [
                    {
                        "type": "image_url",
                        "image_url": {"url": "https://example.invalid/image.png"}
                    }
                ]
            }
        ])
    );
    assert!(!serde_json::to_string(&mapped.node_input_payload)
        .expect("mapped Native input should serialize")
        .contains(sentinel));
}

#[path = "_tests/tool_mounting.rs"]
mod tool_mounting;

#[test]
fn provider_session_identity_cannot_be_overwritten_by_public_inputs_or_mapping() {
    let mut request: NativeRunRequest = serde_json::from_value(json!({
        "query": "hello", "inputs": {"provider_session_identity": "client-forged"}
    }))
    .unwrap();
    request
        .metadata
        .set_provider_session_identity(Some("host-sealed".into()));
    let mut mapping = ApplicationApiMappingConfig::default_native();
    let mapped = NativeInputMapper::map(&request, &mapping).unwrap();
    assert_eq!(
        mapped.node_input_payload["sys"]["provider_session_identity"],
        json!("host-sealed")
    );
    assert!(mapped.metadata.get("provider_session_identity").is_none());
    mapping.input.inputs_target = Some("sys".into());
    assert_eq!(
        NativeInputMapper::map(&request, &mapping).unwrap_err(),
        NativeInputMappingError::SelectorCollision {
            selector: "sys.provider_session_identity".into()
        }
    );
    request.metadata.set_provider_session_identity(None);
    assert_eq!(
        NativeInputMapper::map(&request, &mapping).unwrap_err(),
        NativeInputMappingError::SelectorCollision {
            selector: "sys.provider_session_identity".into()
        }
    );
    let mapped =
        NativeInputMapper::map(&request, &ApplicationApiMappingConfig::default_native()).unwrap();
    assert!(mapped
        .node_input_payload
        .pointer("/sys/provider_session_identity")
        .is_none());
}

#[path = "_tests/communication.rs"]
mod communication;

#[test]
fn ac008_responses_query_origin_is_only_on_the_current_media_prompt() {
    use crate::application_public_api::compat::openai::map_response_request;

    let mapping = ApplicationApiMappingConfig {
        input: ApplicationApiMappingInput {
            query_target: "start.task".into(),
            model_target: None,
            inputs_target: None,
            history_target: Some("start.history".into()),
            attachments_target: None,
        },
        output: ApplicationApiMappingOutput::default(),
        extension: None,
    };
    let media = json!({"role":"user","content":[
        {"type":"input_text","text":"L"}, {"type":"input_image","image_url":"https://example.invalid/a.png"},
        {"type":"input_text","text":"M"}, {"type":"input_image","image_url":"https://example.invalid/b.png"},
        {"type":"input_text","text":"M"}, {"type":"input_image","image_url":"https://example.invalid/a.png"},
        {"type":"input_text","text":"R"}
    ]});
    let text = "L\nM\nM\nR";
    for (input, origin) in [
        (json!([media]), json!("start.task")),
        (json!([media, {"role":"user","content":text}]), Value::Null),
    ] {
        let request =
            map_response_request(json!({"model":"gpt-compatible","input":input}), None).unwrap();
        let payload = NativeInputMapper::map(&request, &mapping)
            .unwrap()
            .node_input_payload;
        assert_eq!(payload["start"]["task"], text);
        assert_eq!(payload["start"]["history"], json!(request.history));
        let messages = &payload[NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY]["messages"];
        assert_eq!(messages[0]["__derived_query_target"], origin);
        assert_eq!(messages[0]["content_blocks"].as_array().unwrap().len(), 7);
    }
}

#[test]
fn ac008_responses_plain_blocks_keep_legacy_selectors_and_private_byte_lengths() {
    use crate::application_public_api::compat::openai::map_response_request;
    let mapping = ApplicationApiMappingConfig {
        input: ApplicationApiMappingInput {
            query_target: "start.task".into(),
            model_target: None,
            inputs_target: None,
            history_target: Some("start.history".into()),
            attachments_target: None,
        },
        output: ApplicationApiMappingOutput::default(),
        extension: None,
    };
    let user = json!({"role":"user","content":[
        {"type":"input_text","text":""}, {"type":"input_text","text":"中\n🌍"},
        {"type":"input_text","text":"中\n🌍"}, {"type":"input_text","text":""}
    ]});
    let text = "中\n🌍\n中\n🌍\n";
    for (current, lengths) in [
        (user.clone(), json!([0, 8, 8, 0])),
        (
            json!({"role":"user","content":[{"type":"input_text","text":text}]}),
            Value::Null,
        ),
        (json!({"role":"user","content":text}), Value::Null),
    ] {
        let request = map_response_request(
            json!({"model":"gpt-compatible","input":[user,current]}),
            None,
        )
        .unwrap();
        let payload = NativeInputMapper::map(&request, &mapping)
            .unwrap()
            .node_input_payload;
        assert_eq!(payload["start"]["task"], text);
        assert_eq!(
            payload["start"]["history"],
            json!([{"role":"user","content":text}])
        );
        let messages = &payload[NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY]["messages"];
        assert_eq!(messages[0]["__text_bytes"], json!([0, 8, 8, 0]));
        assert_eq!(messages.as_array().unwrap().len(), 1);
        if lengths.is_array() {
            assert_eq!(
                payload["__native_direct_query_text"],
                json!(["start.task", lengths])
            );
        } else {
            assert!(payload.get("__native_direct_query_text").is_none());
        }
    }
    let mut request =
        map_response_request(json!({"model":"gpt-compatible","input":[user]}), None).unwrap();
    let payload = NativeInputMapper::map(&request, &mapping)
        .unwrap()
        .node_input_payload;
    assert!(payload
        .get(NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY)
        .is_none());
    assert_eq!(
        payload["__native_direct_query_text"],
        json!(["start.task", [0, 8, 8, 0]])
    );

    // Previous turns can contain ordinary system entries that leave the history projection.
    request.history = vec![
        json!({"role":"user","content":text}),
        json!({"role":"system","content":"policy"}),
        json!({"role":"assistant","content":text}),
        json!({"role":"system","content":"inline","__ordered_instruction":true}),
        json!({"role":"user","content":text}),
    ];
    request.metadata.responses_history_text_bytes = vec![(2, vec![8, 9]), (4, vec![3, 14])];
    let payload = NativeInputMapper::map(&request, &mapping)
        .unwrap()
        .node_input_payload;
    let messages = payload[NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY]["messages"]
        .as_array()
        .unwrap();
    assert_eq!(messages.len(), 4);
    assert!(messages[0].get("__text_bytes").is_none());
    assert_eq!(messages[1]["__text_bytes"], json!([8, 9]));
    assert!(messages[2].get("__text_bytes").is_none());
    assert_eq!(messages[3]["__text_bytes"], json!([3, 14]));
    assert!(payload["start"]["history"]
        .as_array()
        .unwrap()
        .iter()
        .all(|m| m.get("__text_bytes").is_none()));
}

#[test]
fn ac008_responses_plain_blocks_do_not_reinterpret_tool_json_or_instructions() {
    use crate::application_public_api::compat::openai::map_response_request;
    let parts = json!([{"type":"input_text","text":"a"},{"type":"input_text","text":"b"}]);
    let request = map_response_request(
        json!({"model":"gpt-compatible","input":[
            {"role":"developer","content":parts},
            {"role":"user","content":parts},
            {"type":"function_call","call_id":"call_read","name":"read","arguments":"{}"},
            {"type":"function_call_output","call_id":"call_read","output":parts.to_string()}
        ]}),
        None,
    )
    .unwrap();
    assert_eq!(
        request.metadata.responses_history_text_bytes,
        vec![(0, vec![1, 1])]
    );
    assert!(request.metadata.responses_query_text_bytes.is_empty());
    assert_eq!(request.history[2]["content"], parts.to_string());
    assert!(request.history[2].get("content_blocks").is_none());
}
