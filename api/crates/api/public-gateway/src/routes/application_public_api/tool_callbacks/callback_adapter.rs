use std::collections::BTreeSet;

use control_plane::application_public_api::callback_tool_ids::{
    decode_anthropic_callback_tool_use_id, decode_openai_callback_tool_call_id,
};
use serde_json::{json, Value};
use uuid::Uuid;

#[derive(Debug, Clone, PartialEq)]
pub(crate) struct CorrelatedToolCallback {
    pub(crate) callback_task_id: Uuid,
    pub(crate) tool_results: Value,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct CallbackCorrelationError {
    pub(crate) param: &'static str,
    pub(crate) message: &'static str,
}

impl CallbackCorrelationError {
    fn new(param: &'static str, message: &'static str) -> Self {
        Self { param, message }
    }
}

/// Recognizes only a complete tool-result turn paired with the immediately
/// preceding assistant tool-call turn. Historical markers followed by new
/// user text deliberately do not participate in callback admission.
pub(crate) fn correlate_openai_chat_callback(
    request: &Value,
) -> Result<Option<CorrelatedToolCallback>, CallbackCorrelationError> {
    let Some(messages) = request.get("messages").and_then(Value::as_array) else {
        return Ok(None);
    };
    let trailing_start = messages
        .iter()
        .rposition(|message| message.get("role").and_then(Value::as_str) != Some("tool"))
        .map_or(0, |index| index + 1);
    let trailing = &messages[trailing_start..];
    if trailing.is_empty() || !contains_encoded_openai_tool_result(trailing) {
        return Ok(None);
    }

    let assistant_ids = messages
        .get(trailing_start.saturating_sub(1))
        .filter(|_| trailing_start > 0)
        .filter(|message| message.get("role").and_then(Value::as_str) == Some("assistant"))
        .and_then(|message| message.get("tool_calls"))
        .and_then(Value::as_array)
        .map(|tool_calls| openai_chat_assistant_tool_ids(tool_calls))
        .filter(|ids| !ids.is_empty())
        .ok_or_else(|| {
            CallbackCorrelationError::new(
                "messages",
                "callback tool results require the immediately preceding assistant tool calls",
            )
        })?;

    let results = trailing.iter().map(|message| {
        let external_id = message
            .get("tool_call_id")
            .and_then(Value::as_str)
            .ok_or_else(|| {
                CallbackCorrelationError::new(
                    "messages",
                    "callback tool result tool_call_id is required",
                )
            })?;
        let content = openai_tool_message_content(message);
        Ok((external_id, content))
    });
    correlate_openai_results(results, "messages", Some(&assistant_ids))
}

/// Responses callbacks resume from either a prior response cursor or a
/// complete function-call turn carried in the request. Every result still
/// carries the callback task and original provider call id in its call_id.
pub(crate) fn correlate_openai_responses_callback(
    request: &Value,
    previous_response_id: Option<&str>,
) -> Result<Option<CorrelatedToolCallback>, CallbackCorrelationError> {
    let Some(items) = request.get("input").and_then(Value::as_array) else {
        return Ok(None);
    };
    let trailing_start = items
        .iter()
        .rposition(|item| item.get("type").and_then(Value::as_str) != Some("function_call_output"))
        .map_or(0, |index| index + 1);
    let trailing = &items[trailing_start..];
    if trailing.is_empty() || !contains_encoded_responses_tool_result(trailing) {
        return Ok(None);
    }
    let paired_ids = if previous_response_id.is_some_and(|value| !value.trim().is_empty()) {
        None
    } else {
        let function_call_ids = items[..trailing_start]
            .iter()
            .rev()
            .take_while(|item| item.get("type").and_then(Value::as_str) == Some("function_call"))
            .map(|item| {
                item.get("call_id")
                    .and_then(Value::as_str)
                    .map(str::to_string)
                    .ok_or_else(|| {
                        CallbackCorrelationError::new(
                            "input",
                            "preceding function_call call_id is required",
                        )
                    })
            })
            .collect::<Result<BTreeSet<_>, _>>()?;
        if function_call_ids.is_empty() {
            return Err(CallbackCorrelationError::new(
                "input",
                "callback function_call_output requires previous_response_id or immediately preceding function calls",
            ));
        }
        Some(function_call_ids)
    };
    let results = trailing
        .iter()
        .filter(|item| {
            !control_plane::application_public_api::compat::openai::is_standalone_function_output(
                item,
            )
        })
        .map(|item| {
            let external_id = item.get("call_id").and_then(Value::as_str).ok_or_else(|| {
                CallbackCorrelationError::new(
                    "input",
                    "callback function_call_output call_id is required",
                )
            })?;
            Ok((external_id, responses_tool_output(item.get("output"))?))
        });
    correlate_openai_results(results, "input", paired_ids.as_ref())
}

fn responses_tool_output(output: Option<&Value>) -> Result<Value, CallbackCorrelationError> {
    match output {
        Some(Value::Array(parts)) if parts.iter().any(|part| part["type"] == "input_image") => {
            // Reject malformed parts before admitting a receipt. Leave image mapping to the runtime.
            if !parts.iter().all(valid_responses_tool_part) {
                return Err(CallbackCorrelationError::new(
                    "input",
                    "invalid tool output part",
                ));
            }
            Ok(Value::Array(parts.clone()))
        }
        Some(text @ Value::String(_)) => Ok(text.clone()),
        Some(other) => Ok(Value::String(other.to_string())),
        None => Ok(Value::String(String::new())),
    }
}

fn valid_responses_tool_part(part: &Value) -> bool {
    match part["type"].as_str() {
        Some("input_text" | "text" | "output_text") => part["text"].is_string(),
        Some("input_image" | "image_url") => {
            let image = &part["image_url"];
            image
                .as_str()
                .or_else(|| image["url"].as_str())
                .is_some_and(|url| !url.trim().is_empty())
                && [part, image]
                    .iter()
                    .all(|value| value.get("detail").is_none_or(Value::is_string))
        }
        _ => false,
    }
}

/// Restores Provider-owned call IDs before an encoded Responses callback is
/// handed back to the native Provider transport. The public projection adds a
/// callback-task prefix so the next request can be correlated without exposing
/// durable callback state; that adapter-only identity must not cross the
/// Provider boundary on resume.
pub(crate) fn restore_openai_responses_provider_call_ids(request: &Value) -> Value {
    let mut restored = request.clone();
    let Some(items) = restored.get_mut("input").and_then(Value::as_array_mut) else {
        return restored;
    };
    for item in items {
        if !matches!(
            item.get("type").and_then(Value::as_str),
            Some("function_call" | "function_call_output")
        ) {
            continue;
        }
        let Some((_, original_id)) = item
            .get("call_id")
            .and_then(Value::as_str)
            .and_then(decode_openai_callback_tool_call_id)
        else {
            continue;
        };
        item["call_id"] = Value::String(original_id);
    }
    restored
}

pub(crate) fn correlate_anthropic_callback(
    request: &Value,
) -> Result<Option<CorrelatedToolCallback>, CallbackCorrelationError> {
    let Some(messages) = request.get("messages").and_then(Value::as_array) else {
        return Ok(None);
    };
    // Only the latest assistant turn may own a callback. The following user
    // turn may contain text/reminders alongside receipts, including additional
    // user messages sent by Claude Code after the tool result message.
    let latest_assistant = messages
        .iter()
        .rposition(|message| message.get("role").and_then(Value::as_str) == Some("assistant"));
    let trailing_start = latest_assistant.map_or(0, |index| index + 1);
    let trailing = &messages[trailing_start..];
    if !contains_encoded_anthropic_tool_result(trailing) {
        return Ok(None);
    }
    let preceding = &messages[..trailing_start];
    let assistant_start = preceding
        .iter()
        .rposition(|message| message.get("role").and_then(Value::as_str) != Some("assistant"))
        .map_or(0, |index| index + 1);
    let assistant_ids = preceding[assistant_start..]
        .iter()
        .flat_map(anthropic_assistant_tool_ids)
        .collect::<Vec<_>>();
    let Some(latest_callback_task_id) = assistant_ids
        .last()
        .and_then(|external_id| decode_anthropic_callback_tool_use_id(external_id))
        .map(|(task_id, _)| task_id)
    else {
        return Err(CallbackCorrelationError::new(
            "messages",
            "callback tool results require the immediately preceding assistant tool calls",
        ));
    };
    let assistant_id_set = assistant_ids.iter().cloned().collect::<BTreeSet<_>>();
    if assistant_id_set.len() != assistant_ids.len() {
        return Err(CallbackCorrelationError::new(
            "messages",
            "preceding assistant tool call ids must be unique",
        ));
    }

    let mut decoded = Vec::new();
    for message in trailing {
        let Some(blocks) = message.get("content").and_then(Value::as_array) else {
            continue;
        };
        for block in blocks
            .iter()
            .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_result"))
        {
            let external_id = block
                .get("tool_use_id")
                .and_then(Value::as_str)
                .ok_or_else(|| {
                    CallbackCorrelationError::new(
                        "messages",
                        "callback tool_result tool_use_id is required",
                    )
                })?;
            let (task_id, original_id) = decode_anthropic_callback_tool_use_id(external_id)
                .ok_or_else(|| {
                    CallbackCorrelationError::new(
                        "messages",
                        "callback tool_result tool_use_id is invalid",
                    )
                })?;
            if !assistant_id_set.contains(external_id) {
                return Err(CallbackCorrelationError::new(
                    "messages",
                    "callback tool_result does not match the preceding assistant tool calls",
                ));
            }
            let mut result = json!({
                "tool_call_id": original_id,
                "content": anthropic_tool_result_content(block),
            });
            if let Some(is_error) = block.get("is_error").and_then(Value::as_bool) {
                result["is_error"] = Value::Bool(is_error);
            }
            decoded.push((task_id, external_id.to_string(), result));
        }
    }
    let result_ids = decoded
        .iter()
        .map(|(_, external_id, _)| external_id.clone())
        .collect::<BTreeSet<_>>();
    if result_ids.len() != decoded.len() {
        return Err(CallbackCorrelationError::new(
            "messages",
            "callback tool result ids must be unique",
        ));
    }
    if result_ids != assistant_id_set {
        return Err(CallbackCorrelationError::new(
            "messages",
            "callback tool results must cover the preceding assistant tool calls exactly",
        ));
    }
    correlated_results(
        decoded
            .into_iter()
            .filter(|(task_id, _, _)| *task_id == latest_callback_task_id)
            .collect(),
        "messages",
    )
}

fn correlate_openai_results<'a, T: Into<Value>>(
    results: impl Iterator<Item = Result<(&'a str, T), CallbackCorrelationError>>,
    param: &'static str,
    paired_ids: Option<&BTreeSet<String>>,
) -> Result<Option<CorrelatedToolCallback>, CallbackCorrelationError> {
    let mut decoded = Vec::new();
    for result in results {
        let (external_id, content) = result?;
        let (task_id, original_id) =
            decode_openai_callback_tool_call_id(external_id).ok_or_else(|| {
                CallbackCorrelationError::new(param, "callback tool result id is invalid")
            })?;
        if paired_ids.is_some_and(|ids| !ids.contains(external_id)) {
            return Err(CallbackCorrelationError::new(
                param,
                "callback tool result does not match the preceding assistant tool calls",
            ));
        }
        let mut result = json!({ "tool_call_id": original_id });
        result["content"] = content.into();
        decoded.push((task_id, external_id.to_string(), result));
    }
    if let Some(paired_ids) = paired_ids {
        let result_ids = decoded
            .iter()
            .map(|(_, external_id, _)| external_id.clone())
            .collect::<BTreeSet<_>>();
        if result_ids != *paired_ids {
            return Err(CallbackCorrelationError::new(
                param,
                "callback tool results must cover the preceding assistant tool calls exactly",
            ));
        }
    }
    correlated_results(decoded, param)
}

fn correlated_results(
    decoded: Vec<(Uuid, String, Value)>,
    param: &'static str,
) -> Result<Option<CorrelatedToolCallback>, CallbackCorrelationError> {
    let Some(callback_task_id) = decoded.first().map(|(task_id, _, _)| *task_id) else {
        return Ok(None);
    };
    let mut seen_external_ids = BTreeSet::new();
    let mut seen_original_ids = BTreeSet::new();
    let mut tool_results = Vec::with_capacity(decoded.len());
    for (task_id, external_id, result) in decoded {
        if task_id != callback_task_id {
            return Err(CallbackCorrelationError::new(
                param,
                "tool results must belong to one callback task",
            ));
        }
        if !seen_external_ids.insert(external_id) {
            return Err(CallbackCorrelationError::new(
                param,
                "callback tool result ids must be unique",
            ));
        }
        let original_id = result
            .get("tool_call_id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string();
        if !seen_original_ids.insert(original_id) {
            return Err(CallbackCorrelationError::new(
                param,
                "callback call ids must be unique",
            ));
        }
        tool_results.push(result);
    }
    Ok(Some(CorrelatedToolCallback {
        callback_task_id,
        tool_results: Value::Array(tool_results),
    }))
}

fn contains_encoded_openai_tool_result(messages: &[Value]) -> bool {
    messages.iter().any(|message| {
        message
            .get("tool_call_id")
            .and_then(Value::as_str)
            .and_then(decode_openai_callback_tool_call_id)
            .is_some()
    })
}

fn contains_encoded_responses_tool_result(items: &[Value]) -> bool {
    items.iter().any(|item| {
        item.get("call_id")
            .and_then(Value::as_str)
            .and_then(decode_openai_callback_tool_call_id)
            .is_some()
    })
}

fn contains_encoded_anthropic_tool_result(messages: &[Value]) -> bool {
    messages.iter().any(|message| {
        message
            .get("content")
            .and_then(Value::as_array)
            .is_some_and(|blocks| {
                blocks.iter().any(|block| {
                    block
                        .get("tool_use_id")
                        .and_then(Value::as_str)
                        .and_then(decode_anthropic_callback_tool_use_id)
                        .is_some()
                })
            })
    })
}

fn openai_chat_assistant_tool_ids(tool_calls: &[Value]) -> BTreeSet<String> {
    tool_calls
        .iter()
        .filter_map(|call| call.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

fn anthropic_assistant_tool_ids(message: &Value) -> Vec<String> {
    message
        .get("content")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|block| block.get("type").and_then(Value::as_str) == Some("tool_use"))
        .filter_map(|block| block.get("id").and_then(Value::as_str).map(str::to_string))
        .collect()
}

fn openai_tool_message_content(message: &Value) -> String {
    match message.get("content") {
        Some(Value::String(content)) => content.clone(),
        Some(Value::Null) | None => String::new(),
        Some(content) => content.to_string(),
    }
}

fn anthropic_tool_result_content(block: &Value) -> Value {
    let Some(content) = block.get("content") else {
        return Value::String(String::new());
    };
    if let Some(text) = content.as_str() {
        return Value::String(text.to_string());
    }
    if let Some(blocks) = content.as_array() {
        let text = blocks
            .iter()
            .filter_map(|entry| entry.get("text").and_then(Value::as_str))
            .collect::<Vec<_>>()
            .join("\n");
        if blocks
            .iter()
            .all(|entry| entry.get("type").and_then(Value::as_str) == Some("text"))
        {
            return Value::String(text);
        }
        return Value::Array(blocks.clone());
    }
    content.clone()
}

#[cfg(test)]
#[path = "callback_adapter/tests.rs"]
mod tests;
