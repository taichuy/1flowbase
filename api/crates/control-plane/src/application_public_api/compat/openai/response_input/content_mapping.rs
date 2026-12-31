use super::*;

pub(in super::super) fn parse_openai_tool_arguments(arguments: &Value) -> Value {
    match arguments {
        Value::String(arguments) => {
            serde_json::from_str(arguments).unwrap_or_else(|_| Value::String(arguments.clone()))
        }
        arguments => arguments.clone(),
    }
}

pub(in super::super) fn responses_previous_history(
    previous: Option<&OpenAiPreviousResponseContext>,
) -> Vec<Value> {
    previous
        .and_then(|previous| previous.answer.as_ref())
        .map(|answer| vec![json!({ "role": "assistant", "content": answer })])
        .unwrap_or_default()
}

#[derive(Debug, Clone, Default, PartialEq)]
pub(in super::super) struct ResponsesInputMapping {
    pub(in super::super) query: String,
    pub(in super::super) query_text_bytes: Vec<usize>,
    pub(in super::super) history_text_bytes: Vec<(usize, Vec<usize>)>,
    pub(in super::super) query_from_media: bool,
    pub(in super::super) history: Vec<Value>,
    pub(in super::super) system_parts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub(in super::super) struct ResponsesInputMessage {
    pub(super) role: String,
    pub(super) content: String,
    pub(super) content_blocks: Option<Value>,
}

impl ResponsesInputMessage {
    /// The provider contract uses System for in-band instructions (Responses
    /// emits developer). Keep their position distinct from global instructions.
    pub(super) fn into_history(self) -> Value {
        if matches!(self.role.as_str(), "system" | "developer") {
            return json!({"role":"system", "content":self.content, "__ordered_instruction":true});
        }
        let mut value = json!({"role":self.role,"content":self.content});
        if let Some(blocks) = self.content_blocks {
            value["content_blocks"] = blocks;
        }
        value
    }
}

pub(super) fn is_instruction(item: &Value) -> bool {
    matches!(
        item.get("type").and_then(Value::as_str),
        None | Some("message")
    ) && matches!(
        item.get("role").and_then(Value::as_str),
        Some("system" | "developer")
    )
}

pub(in super::super) fn responses_input_message(
    item: &Value,
) -> Result<ResponsesInputMessage, OpenAiCompatError> {
    let object = item
        .as_object()
        .ok_or_else(|| OpenAiCompatError::invalid("input", "input message must be an object"))?;
    let role = object
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("user")
        .to_string();
    let content = object
        .get("content")
        .ok_or_else(|| OpenAiCompatError::invalid("input", "input content is required"))
        .and_then(openai_content)?;
    Ok(ResponsesInputMessage {
        role,
        content: content.text,
        content_blocks: content.content_blocks,
    })
}

#[derive(Debug, Clone, PartialEq)]
pub(in super::super) struct OpenAiMappedContent {
    pub(in super::super) text: String,
    pub(in super::super) content_blocks: Option<Value>,
}

impl OpenAiMappedContent {
    pub(in super::super) fn trim(&self) -> &str {
        self.text.trim()
    }
}

pub(in super::super) fn openai_message_content(
    message: &Value,
) -> Result<OpenAiMappedContent, OpenAiCompatError> {
    match message.get("content") {
        Some(Value::Null) | None if message.get("tool_calls").is_some() => {
            Ok(OpenAiMappedContent {
                text: String::new(),
                content_blocks: None,
            })
        }
        Some(content) => openai_content(content),
        None => Err(OpenAiCompatError::invalid(
            "messages",
            "message content is required",
        )),
    }
}

pub(in super::super) fn openai_content(
    content: &Value,
) -> Result<OpenAiMappedContent, OpenAiCompatError> {
    if let Some(text) = content.as_str() {
        return Ok(OpenAiMappedContent {
            text: text.to_owned(),
            content_blocks: None,
        });
    }
    let parts = content
        .as_array()
        .ok_or_else(|| OpenAiCompatError::invalid("messages", "content must be text"))?;
    let mut text = String::new();
    let mut blocks = Vec::new();
    // Pure text needs only the legacy string and byte lengths, not a second body.
    let has_media_blocks = parts
        .iter()
        .any(|part| matches!(part["type"].as_str(), Some("image_url" | "input_image")));
    for part in parts {
        let part_type = part.get("type").and_then(Value::as_str).unwrap_or_default();
        match part_type {
            "text" | "input_text" | "output_text" => {
                if let Some(value) = part.get("text").and_then(Value::as_str) {
                    if !text.is_empty() {
                        text.push('\n');
                    }
                    text.push_str(value);
                    if has_media_blocks {
                        blocks.push(json!({ "type": "text", "text": value }));
                    }
                }
            }
            "image_url" | "input_image" => {
                let Some(block) = openai_image_content_block(part) else {
                    return Err(OpenAiCompatError::invalid(
                        "messages",
                        "image content is invalid",
                    ));
                };
                blocks.push(block);
            }
            "input_audio" | "file" | "input_file" => {
                return Err(OpenAiCompatError::unsupported("messages"));
            }
            _ => return Err(OpenAiCompatError::unsupported("messages")),
        }
    }
    Ok(OpenAiMappedContent {
        text,
        content_blocks: has_media_blocks.then_some(Value::Array(blocks)),
    })
}

pub(in super::super) fn openai_image_content_block(part: &Value) -> Option<Value> {
    let object = part.as_object()?;
    let image_url = object.get("image_url")?;
    let (url, nested_detail) = match image_url {
        Value::String(url) => (url.clone(), None),
        Value::Object(image) => (
            image.get("url")?.as_str()?.to_string(),
            image
                .get("detail")
                .and_then(Value::as_str)
                .map(ToOwned::to_owned),
        ),
        _ => return None,
    };
    let detail = object
        .get("detail")
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
        .or(nested_detail);
    let mut canonical_image_url = Map::new();
    canonical_image_url.insert("url".to_string(), Value::String(url));
    if let Some(detail) = detail {
        canonical_image_url.insert("detail".to_string(), Value::String(detail));
    }
    Some(json!({
        "type": "image_url",
        "image_url": Value::Object(canonical_image_url)
    }))
}

// Only structured image results are content parts. Strings (including JSON
// strings) and ordinary tool data retain their original text projection.
pub(super) fn function_output_message(item: &Value) -> Result<Value, OpenAiCompatError> {
    let output = &item["output"];
    let mut message = json!({"role":"tool", "tool_call_id":item["call_id"]});
    if let Some(parts) = output
        .as_array()
        .filter(|parts| parts.iter().any(|part| part["type"] == "input_image"))
    {
        for part in parts {
            match part["type"].as_str() {
                Some("input_text" | "text" | "output_text") if part["text"].is_string() => (),
                Some("input_image" | "image_url") => {
                    let image = &part["image_url"];
                    let url = image.as_str().or_else(|| image["url"].as_str());
                    if url.is_none_or(|url| url.trim().is_empty())
                        || [part, image]
                            .iter()
                            .any(|v| v.get("detail").is_some_and(|d| !d.is_string()))
                    {
                        return Err(OpenAiCompatError::invalid(
                            "input",
                            "invalid tool output image",
                        ));
                    }
                }
                _ => {
                    return Err(OpenAiCompatError::invalid(
                        "input",
                        "invalid tool output part",
                    ))
                }
            }
        }
        let mapped = openai_content(output)?;
        message["content"] = Value::String(mapped.text);
        if let Some(blocks) = mapped.content_blocks {
            message["content_blocks"] = blocks;
        }
    } else {
        message["content"] = Value::String(match output {
            Value::String(text) => text.clone(),
            other => other.to_string(),
        });
    }
    Ok(message)
}

/// Translate a verified callback suffix without extracting a latest user message or
/// moving system/context entries away from their submitted position.
pub(crate) fn continuation_messages(items: &[Value]) -> Result<Vec<Value>, OpenAiCompatError> {
    let mut report = TranslationReportBuilder::new(TranslationProtocol::OpenAiResponses);
    let items = match items.split_last() {
        Some((trigger, context))
            if super::super::compaction::is_compaction_trigger_item(trigger) =>
        {
            // Validate only the control marker's shape with V2 rules. Context
            // keeps the semantic contract, including messages without a type.
            // Any earlier trigger remains in context and is rejected below.
            // The caller retains the complete input in its history proof.
            super::validate_responses_compaction_v2_input(
                &Value::Array(vec![trigger.clone()]),
                &mut report,
            )?;
            context
        }
        _ => items,
    };
    validate_responses_items(&Value::Array(items.to_vec()), false, &mut report, true, 0)?;
    items
        .iter()
        .map(|item| match item.get("type").and_then(Value::as_str) {
            Some("function_call_output") if super::super::is_standalone_function_output(item) => {
                external_context_message(item)
            }
            Some("function_call_output") => function_output_message(item),
            None | Some("message") => Ok(responses_input_message(item)?.into_history()),
            _ => Err(OpenAiCompatError::invalid(
                "input",
                "unsupported semantic continuation item",
            )),
        })
        .collect()
}

pub(super) fn external_context_message(item: &Value) -> Result<Value, OpenAiCompatError> {
    let context = extension_contracts::provider_contract::ProviderExternalContext::from_responses_notification(item)
        .map_err(|message| OpenAiCompatError::invalid("input", message))?;
    Ok(json!({"role":"user", "content":"", "external_context":context}))
}
