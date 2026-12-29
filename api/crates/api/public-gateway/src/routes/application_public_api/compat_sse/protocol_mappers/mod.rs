// Protocol-specific projectors live below this registry so later packets can
// evolve them without putting the compatible bridge back in charge of text.
use super::*;
use crate::routes::application_public_api::llm_tool_visibility::external_llm_tool_call_values;

#[cfg(any(test, feature = "test-support"))]
use crate::routes::application_public_api::stream_terminal_fallback::{
    terminal_answer_deltas_from_payload, terminal_answer_text_from_payload, TerminalAnswerDelta,
    TerminalAnswerDeltaKind,
};

mod openai_responses;
use openai_responses::OpenAiResponseOutputItemKind;
test_support_item! { pub(super), [
]
use openai_responses::OpenAiResponseStreamMapper;
}

fn openai_response_output_item_payload(
    initial_run: &NativeRunResult,
    kind: OpenAiResponseOutputItemKind,
    text: Option<String>,
) -> Value {
    control_plane::application_public_api::compat::openai::projection::output_item(
        initial_run.id,
        kind,
        text,
    )
}

#[cfg(any(test, feature = "test-support"))]
fn terminal_answer_text(run: &NativeRunResult, payload: &Value) -> Option<String> {
    terminal_answer_text_from_payload(payload).or_else(|| {
        run.answer
            .as_ref()
            .filter(|answer| !answer.is_empty())
            .cloned()
    })
}

test_support_item! { pub(super), [
#[cfg(any(test,feature="test-support"))]
]
fn terminal_answer_deltas_from_run_or_payload(
    run: &NativeRunResult,
    payload: &Value,
) -> Vec<TerminalAnswerDelta> {
    let payload_deltas = terminal_answer_deltas_from_payload(payload);
    if !payload_deltas.is_empty() {
        return payload_deltas;
    }

    if let Some(answer_segments) = run
        .answer_segments
        .as_ref()
        .filter(|segments| !segments.is_empty())
    {
        return terminal_answer_deltas_from_payload(&json!({
            "answer_segments": answer_segments
        }));
    }

    terminal_answer_text(run, payload)
        .map(|answer| terminal_answer_deltas_from_payload(&json!({ "answer": answer })))
        .unwrap_or_default()
}
}

fn openai_response_runtime_event_to_sse(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
    completed_output_items: &[Value],
    envelope: RuntimeEventEnvelope,
) -> Vec<(&'static str, Value)> {
    match envelope.event_type.as_str() {
        "flow_started" => vec![named_sse_payload(
            "response.created",
            json!({
                "type": "response.created",
                "response": openai_response_stream_snapshot(
                    initial_run,
                    model,
                    previous_response_id,
                    "in_progress"
                )
            }),
        )],
        "text_delta" if is_answer_presentation_delta(&envelope) => vec![named_sse_payload(
            "response.output_text.delta",
            openai_response_output_text_delta_payload(
                initial_run,
                envelope.text.unwrap_or_default(),
            ),
        )],
        "reasoning_delta" if is_answer_presentation_delta(&envelope) => vec![named_sse_payload(
            "response.reasoning_text.delta",
            json!({
                "type": "response.reasoning_text.delta",
                "response_id": native_response_id(initial_run),
                "item_id": format!("rs_{}", initial_run.id),
                "output_index": 0,
                "content_index": 0,
                "delta": envelope.text.unwrap_or_default()
            }),
        )],
        "text_delta" | "reasoning_delta" => Vec::new(),
        "flow_finished" => {
            // Settled callback replay may carry only the terminal. Re-emit the
            // persisted public items for that exact response, never an executable
            // item or a previous round's output. Live streams already own their items.
            if completed_output_items.is_empty() {
                let round = &initial_run.metadata["responses_round"];
                if let Some(items) = round["output"].as_array().filter(|items| {
                    round["response_id"] == native_response_id(initial_run)
                        && !items.is_empty()
                        && items.iter().all(|item| {
                            matches!(item["type"].as_str(), Some("message" | "reasoning"))
                        })
                }) {
                    return openai_response_completed_items_sse(
                        initial_run,
                        model,
                        previous_response_id,
                        &[],
                        items.clone(),
                    );
                }
            }
            vec![named_sse_payload(
                "response.completed",
                json!({
                    "type": "response.completed",
                    "response": openai_response_completed_snapshot(
                        initial_run, model, previous_response_id, completed_output_items
                    )
                }),
            )]
        }
        "flow_incomplete" => vec![named_sse_payload(
            "response.incomplete",
            json!({
                "type": "response.incomplete",
                "response": openai_response_incomplete_snapshot(
                    initial_run,
                    model,
                    previous_response_id,
                    completed_output_items
                )
            }),
        )],
        "flow_failed" => {
            let mut response = openai_response_failed_snapshot(
                initial_run,
                model,
                previous_response_id,
                canonical_runtime_error_message(initial_run),
                "server_error",
                canonical_runtime_error_code(initial_run),
            );
            if let Some(upstream) = initial_run
                .error
                .as_ref()
                .and_then(|error| error.upstream_error())
            {
                response["error"] = upstream.clone();
            }
            response["output"] = Value::Array(completed_output_items.to_vec());
            vec![named_sse_payload(
                "response.failed",
                json!({
                    "type": "response.failed", "response": response
                }),
            )]
        }
        "flow_cancelled" => vec![named_sse_payload(
            "response.failed",
            json!({
                "type": "response.failed",
                "response": openai_response_failed_snapshot(
                    initial_run,
                    model,
                    previous_response_id,
                    "published run cancelled",
                    "invalid_request_error",
                    "run_cancelled"
                )
            }),
        )],
        "waiting_callback"
            if completed_output_items.iter().any(|item| {
                matches!(
                    item.get("type").and_then(Value::as_str),
                    Some("function_call" | "custom_tool_call")
                )
            }) =>
        {
            vec![named_sse_payload(
                "response.completed",
                json!({
                    "type": "response.completed",
                    "response": openai_response_completed_snapshot(initial_run, model, previous_response_id, completed_output_items),
                }),
            )]
        }
        "waiting_callback" => {
            if let Some(items) = openai_response_function_call_output_items(&envelope.payload) {
                openai_response_completed_items_sse(
                    initial_run,
                    model,
                    previous_response_id,
                    completed_output_items,
                    items,
                )
            } else {
                required_action_not_supported_openai_response_sse(
                    initial_run,
                    model,
                    previous_response_id,
                )
            }
        }
        "waiting_human" => required_action_not_supported_openai_response_sse(
            initial_run,
            model,
            previous_response_id,
        ),
        _ => Vec::new(),
    }
}

fn openai_response_stream_snapshot(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
    status: &'static str,
) -> Value {
    json!({
        "id": native_response_id(initial_run),
        "object": "response",
        "created_at": initial_run.created_at.unix_timestamp(),
        "status": status,
        "model": model,
        "output": [],
        "output_text": "",
        "previous_response_id": previous_response_id
    })
}

fn openai_response_failed_snapshot(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
    message: &str,
    error_type: &str,
    code: &str,
) -> Value {
    let mut response =
        openai_response_stream_snapshot(initial_run, model, previous_response_id, "failed");
    response["error"] = json!({
        "message": message,
        "type": error_type,
        "param": null,
        "code": code
    });
    response
}

fn openai_response_completed_snapshot(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
    completed_output_items: &[Value],
) -> Value {
    let mut response =
        openai_response_stream_snapshot(initial_run, model, previous_response_id, "completed");
    response["usage"] = openai_responses_usage_payload(initial_run.usage.as_ref());
    response["output"] = Value::Array(completed_output_items.to_vec());
    response
}

fn openai_response_incomplete_snapshot(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
    completed_output_items: &[Value],
) -> Value {
    let mut response =
        openai_response_stream_snapshot(initial_run, model, previous_response_id, "incomplete");
    response["incomplete_details"] = json!({ "reason": "max_output_tokens" });
    response["usage"] = openai_responses_usage_payload(initial_run.usage.as_ref());
    response["output"] = Value::Array(completed_output_items.to_vec());
    response
}

fn openai_responses_usage_payload(usage: Option<&NativeUsage>) -> Value {
    json!(crate::routes::application_public_api::openai::openai_responses_usage(usage))
}

fn openai_response_output_text_delta_payload(initial_run: &NativeRunResult, text: String) -> Value {
    json!({
        "type": "response.output_text.delta",
        "response_id": native_response_id(initial_run),
        "item_id": format!("msg_{}", initial_run.id),
        "output_index": 0,
        "content_index": 0,
        "delta": text
    })
}

fn anthropic_message_start_usage_payload(usage: Option<&NativeUsage>) -> Value {
    let Some(usage) = usage else {
        return json!({
            "input_tokens": 0,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 0,
            "output_tokens": 0
        });
    };

    json!({
        "input_tokens": usage.prompt_tokens.unwrap_or_default(),
        "cache_creation_input_tokens": usage.cache_write_tokens.unwrap_or_default(),
        "cache_read_input_tokens": anthropic_cache_read_input_tokens(usage),
        "output_tokens": 0
    })
}

fn anthropic_message_delta_usage_payload(usage: Option<&NativeUsage>) -> Value {
    let Some(usage) = usage else {
        return json!({
            "input_tokens": 0,
            "cache_creation_input_tokens": 0,
            "cache_read_input_tokens": 0,
            "output_tokens": 0
        });
    };

    json!({
        "input_tokens": usage.prompt_tokens.unwrap_or_default(),
        "cache_creation_input_tokens": usage.cache_write_tokens.unwrap_or_default(),
        "cache_read_input_tokens": anthropic_cache_read_input_tokens(usage),
        "output_tokens": usage.completion_tokens.unwrap_or_default()
    })
}

fn anthropic_cache_read_input_tokens(usage: &NativeUsage) -> u64 {
    usage
        .cache_read_tokens
        .or(usage.input_cache_hit_tokens)
        .unwrap_or_default()
}

test_support_item! { pub(super), [
]
fn openai_response_function_call_output_items(payload: &Value) -> Option<Vec<Value>> {
    llm_tool_callback_task_id(payload)?;
    let calls = llm_tool_calls(payload)?;
    let output =
        control_plane::application_public_api::compat::openai::projection::function_call_items(
            calls,
        );
    (!output.is_empty()).then_some(output)
}
}

fn openai_response_completed_items_sse(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
    previous: &[Value],
    output: Vec<Value>,
) -> Vec<(&'static str, Value)> {
    let mut events = Vec::with_capacity(output.len() * 2 + 1);
    for (index, item) in output.iter().enumerate() {
        let index = previous.len() + index;
        events.push(named_sse_payload(
            "response.output_item.added",
            json!({
                "type": "response.output_item.added",
                "response_id": native_response_id(initial_run),
                "output_index": index,
                "item": item
            }),
        ));
        events.push(named_sse_payload(
            "response.output_item.done",
            json!({
                "type": "response.output_item.done",
                "response_id": native_response_id(initial_run),
                "output_index": index,
                "item": item
            }),
        ));
    }
    events.push(named_sse_payload(
        "response.completed",
        json!({
            "type": "response.completed",
            "response": openai_response_stream_snapshot_with_output(
                initial_run,
                model,
                previous_response_id,
                previous.iter().cloned().chain(output).collect()
            )
        }),
    ));
    events
}

fn openai_response_stream_snapshot_with_output(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
    output: Vec<Value>,
) -> Value {
    let mut response =
        openai_response_stream_snapshot(initial_run, model, previous_response_id, "completed");
    response["output_text"] = json!(output
        .iter()
        .filter(|item| item["type"] == "message")
        .filter_map(|item| item.get("content").and_then(Value::as_array))
        .flatten()
        .filter(|part| part["type"] == "output_text")
        .filter_map(|part| part.get("text").and_then(Value::as_str))
        .collect::<String>());
    response["output"] = Value::Array(output);
    response["usage"] = openai_responses_usage_payload(initial_run.usage.as_ref());
    response
}

test_support_item! { pub(super), [
]
fn anthropic_tool_use_blocks_from_waiting_payload(
    payload: &Value,
) -> Option<Vec<Value>> {
    let callback_task_id = llm_tool_callback_task_id(payload)?;
    let calls = llm_tool_calls(payload)?;
    let blocks = calls
        .iter()
        .filter_map(|call| {
            let name = call.get("name").and_then(Value::as_str)?;
            let original_id = call
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("toolu_call")
                .to_string();
            let input = call.get("arguments").cloned().unwrap_or_else(|| json!({}));
            Some(json!({
                "type": "tool_use",
                "id": encode_anthropic_callback_tool_use_id(callback_task_id, &original_id),
                "name": name,
                "input": input
            }))
        })
        .collect::<Vec<_>>();
    (!blocks.is_empty()).then_some(blocks)
}
}

test_support_item! { pub(super), [
#[cfg(any(test,feature="test-support"))]
]
fn anthropic_completed_run_to_sse(
    run: &NativeRunResult,
    model: &str,
) -> Vec<Result<Event, Infallible>> {
    let mut mapper = AnthropicStreamMapper::new(model.to_string());
    let mut events = mapper.runtime_event_to_sse(
        run,
        RuntimeEventEnvelope::new(run.id, 0, debug_stream_events::flow_started(run.id)),
    );
    if let Some(payload) = waiting_payload_from_run(run) {
        if let Some(tool_events) = mapper.anthropic_tool_use_events(&payload, run.usage.as_ref()) {
            events.extend(tool_events);
            return events;
        }
    }
    for (index, delta) in terminal_answer_deltas_from_run_or_payload(run, &json!({}))
        .into_iter()
        .enumerate()
    {
        let event = terminal_answer_delta_to_runtime_event(run, index as i64 + 1, delta);
        events.extend(mapper.runtime_event_to_sse(run, event));
    }
    events.extend(mapper.anthropic_stop_events(run.usage.as_ref()));
    events
}
}

test_support_item! { , [
#[cfg(any(test,feature="test-support"))]
]
fn terminal_answer_delta_to_runtime_event(
    run: &NativeRunResult,
    sequence: i64,
    delta: TerminalAnswerDelta,
) -> RuntimeEventEnvelope {
    let payload = match delta.kind {
        TerminalAnswerDeltaKind::Reasoning => debug_stream_events::answer_reasoning_delta(
            "assistant",
            delta.text,
            sequence as usize,
            None,
            None,
            None,
        ),
        TerminalAnswerDeltaKind::Text => debug_stream_events::answer_text_delta(
            "assistant",
            delta.text,
            sequence as usize,
            None,
            None,
            None,
        ),
    };
    RuntimeEventEnvelope::new(run.id, sequence, payload)
}
}

test_support_item! { , [
#[cfg(any(test,feature="test-support"))]
]
fn waiting_payload_from_run(run: &NativeRunResult) -> Option<Value> {
    let action = run.required_action.as_ref()?;
    Some(json!({
        "callback_kind": action.payload.get("callback_kind").cloned().unwrap_or(Value::Null),
        "callback_task_id": action.payload.get("callback_task_id").cloned().unwrap_or(Value::Null),
        "tool_calls": run.tool_calls.clone().unwrap_or(Value::Null),
    }))
}
}

fn llm_tool_callback_task_id(payload: &Value) -> Option<uuid::Uuid> {
    if payload.get("callback_kind").and_then(Value::as_str) != Some("llm_tool_calls") {
        return None;
    }
    payload
        .get("callback_task_id")
        .and_then(Value::as_str)
        .and_then(|value| uuid::Uuid::parse_str(value).ok())
}

fn llm_tool_calls(payload: &Value) -> Option<Vec<&Value>> {
    let calls = payload
        .get("tool_calls")
        .and_then(Value::as_array)
        .or_else(|| {
            payload
                .get("request_payload")
                .and_then(|request| request.get("tool_calls"))
                .and_then(Value::as_array)
        })
        .or_else(|| {
            payload
                .get("required_action")
                .and_then(|action| action.get("payload"))
                .and_then(|action_payload| action_payload.get("tool_calls"))
                .and_then(Value::as_array)
        })?;

    external_llm_tool_call_values(calls)
}

fn tool_call_arguments_string(arguments: Value) -> String {
    match arguments {
        Value::String(value) => value,
        value => value.to_string(),
    }
}

fn required_action_not_supported_openai_response_sse(
    initial_run: &NativeRunResult,
    model: &str,
    previous_response_id: Option<&str>,
) -> Vec<(&'static str, Value)> {
    vec![named_sse_payload(
        "response.failed",
        json!({
            "type": "response.failed",
            "response": openai_response_failed_snapshot(
                initial_run,
                model,
                previous_response_id,
                "waiting states are not supported by compatible endpoints; use the Native API to inspect and resume required_action runs",
                "invalid_request_error",
                "required_action_not_supported"
            )
        }),
    )]
}

fn named_sse_payload(event_name: &'static str, payload: Value) -> (&'static str, Value) {
    (event_name, payload)
}

fn required_action_not_supported_anthropic_sse() -> Vec<Result<Event, Infallible>> {
    vec![event_json_sse(
        "error",
        json!({
            "type": "error",
            "error": {
                "type": "required_action_not_supported",
                "message": "waiting states are not supported by compatible endpoints; use the Native API to inspect and resume required_action runs"
            }
        }),
    )]
}

mod anthropic_stream;
mod openai_chat;

test_support_item! { pub(super), [
#[cfg(any(test,feature="test-support"))]
]
use anthropic_stream::anthropic_delta_payload;
}

test_support_item! { pub(super), [
]
use anthropic_stream::AnthropicStreamMapper;
}
test_support_item! { pub(super), [
]
use openai_chat::OpenAiChatStreamMapper;
}

#[cfg(any(test, feature = "test-support"))]
test_support_item! {pub(super), []
use openai_chat::{
    openai_delta_chunk_payload, openai_finish_chunk_payload, openai_tool_call_chunk_payload,
};
}

pub(super) fn canonical_runtime_error_message(run: &NativeRunResult) -> &str {
    run.error
        .as_ref()
        .map(|error| error.message.as_str())
        .unwrap_or("published run failed")
}

pub(super) fn canonical_runtime_error_code(run: &NativeRunResult) -> &str {
    run.error
        .as_ref()
        .map(|error| error.code.as_str())
        .unwrap_or("runtime_error")
}

fn json_sse(payload: Value) -> Result<Event, Infallible> {
    Ok(Event::default()
        .json_data(payload)
        .expect("compatible SSE payload should serialize"))
}

fn event_json_sse(event_name: &str, payload: Value) -> Result<Event, Infallible> {
    Ok(Event::default()
        .event(event_name)
        .json_data(payload)
        .expect("compatible SSE payload should serialize"))
}

fn done_sse() -> Result<Event, Infallible> {
    Ok(Event::default().data("[DONE]"))
}
