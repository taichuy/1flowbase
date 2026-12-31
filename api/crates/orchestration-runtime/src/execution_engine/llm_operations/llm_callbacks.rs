use super::*;

#[derive(Debug, Clone, PartialEq)]
pub(super) struct LlmToolPromptTranscript {
    pub(super) system: Vec<NativePromptBlock>,
    pub(super) messages: Vec<Value>,
}

pub(super) fn llm_tool_prompt_transcript(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
    invocation: &ProviderInvocationInput,
    runtime_context: &ExecutionRuntimeContext,
) -> LlmToolPromptTranscript {
    LlmToolPromptTranscript {
        system: invocation.system.clone(),
        messages: pending_llm_tool_callback_history(node, variable_pool).unwrap_or_else(|| {
            let mut messages = prompt_messages_from_provider_messages(&invocation.messages);
            // Provider wire messages exclude host-only metadata. Restore session provenance
            // from the trusted input before persisting the tool transcript, so the next
            // round keeps the session separate from the stable application/plugin system.
            for message in &mut messages {
                if runtime_context
                    .native_model_prompt_context
                    .messages
                    .iter()
                    .any(|source| {
                        source.get("__communication_session") == Some(&Value::Bool(true))
                            && source.get("role") == message.get("role")
                            && source.get("content") == message.get("content")
                    })
                {
                    message["__communication_session"] = Value::Bool(true);
                } else if message["role"] == "system" {
                    // Global prompts live in invocation.system, never in the
                    // provider's ordered transcript. Preserve this distinction.
                    message["__ordered_instruction"] = Value::Bool(true);
                }
            }
            messages
        }),
    }
}

pub(super) fn build_llm_tool_callback_wait(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
    output_payload: &Value,
    transcript: &LlmToolPromptTranscript,
) -> Result<Option<LlmToolCallbackWait>> {
    if !has_pending_tool_calls(output_payload) {
        return Ok(None);
    }

    let history = llm_callback_history_after_assistant_tool_call(transcript, output_payload);
    let serialized_system = serde_json::to_value(&transcript.system)
        .map_err(|error| anyhow!("failed to serialize LLM tool callback system: {error}"))?;
    Ok(Some(LlmToolCallbackWait {
        continuation_owner: LlmToolContinuationOwner::AgentFlow,
        node_id: node.node_id.clone(),
        node_alias: node.alias.clone(),
        request_payload: build_llm_tool_callback_request_payload(output_payload),
        checkpoint_variable_pool: variable_pool_with_pending_llm_tool_callback(
            node,
            variable_pool,
            output_payload,
            serialized_system,
            history,
        ),
        node_trace: None,
    }))
}

pub(super) fn build_llm_tool_callback_request_payload(output_payload: &Value) -> Value {
    let mut payload = Map::new();

    for key in [
        "text",
        "tool_calls",
        "finish_reason",
        "usage",
        "provider_route",
        "response_id",
        "provider_continuation",
        "provider_metadata",
    ] {
        if let Some(value) = output_payload.get(key) {
            payload.insert(key.to_string(), value.clone());
        }
    }
    payload.insert(
        "callback_kind".to_string(),
        Value::String(LLM_TOOL_CALLBACK_KIND.to_string()),
    );
    Value::Object(payload)
}

pub(super) fn variable_pool_with_pending_llm_tool_callback(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
    output_payload: &Value,
    system: Value,
    history: Vec<Value>,
) -> Map<String, Value> {
    let mut checkpoint_variable_pool = variable_pool.clone();
    let mut callback_state = Map::new();
    callback_state.insert(
        "callback_kind".to_string(),
        Value::String(LLM_TOOL_CALLBACK_KIND.to_string()),
    );
    callback_state.insert(
        "pending_tool_calls".to_string(),
        output_payload
            .get("tool_calls")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    );
    callback_state.insert("system".to_string(), system);
    callback_state.insert("history".to_string(), Value::Array(history));
    if let Some(response_id) = output_payload
        .get("response_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
    {
        callback_state.insert(
            "response_id".to_string(),
            Value::String(response_id.to_string()),
        );
    }
    if let Some(provider_route) = output_payload.get("provider_route") {
        callback_state.insert("provider_route".to_string(), provider_route.clone());
    }
    if let Some(provider_continuation) = output_payload.get("provider_continuation") {
        callback_state.insert(
            "provider_continuation".to_string(),
            provider_continuation.clone(),
        );
    }
    if let Some(provider_metadata) = output_payload.get("provider_metadata") {
        callback_state.insert("provider_metadata".to_string(), provider_metadata.clone());
    }
    let mut node_state = Map::new();
    node_state.insert(
        LLM_TOOL_CALLBACK_STATE_KEY.to_string(),
        Value::Object(callback_state),
    );
    checkpoint_variable_pool.insert(node.node_id.clone(), Value::Object(node_state));
    checkpoint_variable_pool
}

pub(super) fn llm_callback_history_after_assistant_tool_call(
    transcript: &LlmToolPromptTranscript,
    output_payload: &Value,
) -> Vec<Value> {
    let mut history = transcript.messages.clone();
    let mut assistant_message = Map::new();
    assistant_message.insert("role".to_string(), Value::String("assistant".to_string()));
    assistant_message.insert(
        "content".to_string(),
        Value::String(
            output_payload
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
        ),
    );
    assistant_message.insert(
        "tool_calls".to_string(),
        output_payload
            .get("tool_calls")
            .cloned()
            .unwrap_or_else(|| Value::Array(Vec::new())),
    );
    if let Some(usage) = output_payload.get("usage") {
        assistant_message.insert("usage".to_string(), usage.clone());
    }
    history.push(Value::Object(assistant_message));
    history
}

pub(super) fn apply_mixed_llm_tool_callback_results(
    variable_pool: &mut Map<String, Value>,
    waiting_node_id: &str,
    internal_tool_results: &[Value],
    external_tool_calls: &[Value],
) -> Result<()> {
    let state = variable_pool
        .get_mut(waiting_node_id)
        .and_then(|node_state| node_state.get_mut(LLM_TOOL_CALLBACK_STATE_KEY))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| anyhow!("llm tool callback state not found for {waiting_node_id}"))?;
    let history = state
        .get_mut("history")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow!("llm tool callback state is missing history"))?;
    for tool_result in internal_tool_results {
        let object = tool_result
            .as_object()
            .ok_or_else(|| anyhow!("internal tool result must be an object"))?;
        let tool_call_id = object
            .get("tool_call_id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("internal tool result is missing tool_call_id"))?;
        let mut message = Map::new();
        message.insert("role".to_string(), Value::String("tool".to_string()));
        message.insert(
            "tool_call_id".to_string(),
            Value::String(tool_call_id.to_string()),
        );
        let (content, content_blocks) = tool_result_prompt_content(
            object
                .get("content")
                .cloned()
                .unwrap_or_else(|| Value::String(String::new())),
        );
        message.insert("content".to_string(), content);
        if let Some(content_blocks) = content_blocks {
            message.insert("content_blocks".to_string(), content_blocks);
        }
        if let Some(is_error) = object.get("is_error").and_then(Value::as_bool) {
            message.insert("is_error".to_string(), Value::Bool(is_error));
        }
        if let Some(name) = object
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
        {
            message.insert("name".to_string(), Value::String(name.to_string()));
        }
        history.push(Value::Object(message));
    }
    state.insert(
        "pending_tool_calls".to_string(),
        Value::Array(external_tool_calls.to_vec()),
    );
    Ok(())
}

pub(super) fn discard_llm_tool_callback_calls(
    variable_pool: &mut Map<String, Value>,
    waiting_node_id: &str,
    discarded_tool_call_ids: &BTreeSet<String>,
    retained_tool_calls: &[Value],
) -> Result<()> {
    let state = variable_pool
        .get_mut(waiting_node_id)
        .and_then(|node_state| node_state.get_mut(LLM_TOOL_CALLBACK_STATE_KEY))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| anyhow!("llm tool callback state not found for {waiting_node_id}"))?;
    let assistant = state
        .get_mut("history")
        .and_then(Value::as_array_mut)
        .and_then(|history| history.last_mut())
        .and_then(Value::as_object_mut)
        .ok_or_else(|| anyhow!("llm tool callback state is missing assistant history"))?;
    let tool_calls = assistant
        .get_mut("tool_calls")
        .and_then(Value::as_array_mut)
        .ok_or_else(|| anyhow!("llm tool callback assistant history is missing tool_calls"))?;
    tool_calls.retain(|tool_call| {
        tool_call
            .get("id")
            .and_then(Value::as_str)
            .is_none_or(|id| !discarded_tool_call_ids.contains(id))
    });
    state.insert(
        "pending_tool_calls".to_string(),
        Value::Array(retained_tool_calls.to_vec()),
    );
    Ok(())
}

pub(super) fn refresh_llm_tool_callback_wait_from_checkpoint(
    wait: &mut LlmToolCallbackWait,
    checkpoint_variable_pool: Map<String, Value>,
) -> Result<()> {
    let state = pending_llm_tool_callback_state(&checkpoint_variable_pool, &wait.node_id)
        .ok_or_else(|| anyhow!("llm tool callback state not found for {}", wait.node_id))?;
    let history = state
        .get("history")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| anyhow!("llm tool callback state is missing history"))?;
    let pending_tool_calls = state
        .get("pending_tool_calls")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| anyhow!("llm tool callback state is missing pending_tool_calls"))?;
    let request_payload = wait
        .request_payload
        .as_object_mut()
        .ok_or_else(|| anyhow!("llm tool callback request payload must be an object"))?;
    request_payload.insert("history".to_string(), Value::Array(history));
    request_payload.insert("tool_calls".to_string(), Value::Array(pending_tool_calls));
    wait.checkpoint_variable_pool = checkpoint_variable_pool;
    Ok(())
}

pub(super) fn append_llm_tool_result_messages(
    variable_pool: &mut Map<String, Value>,
    waiting_node_id: &str,
    resume_payload: &Value,
) -> Result<()> {
    let state = pending_llm_tool_callback_state(variable_pool, waiting_node_id)
        .ok_or_else(|| anyhow!("llm tool callback state not found for {waiting_node_id}"))?;
    let response_id = state
        .get("response_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .map(ToOwned::to_owned);
    let mut system = state.get("system").cloned();
    let provider_route = state.get("provider_route").cloned();
    let provider_continuation = state.get("provider_continuation").cloned();
    let provider_metadata = state.get("provider_metadata").cloned();
    // This function is entered only by the host checkpoint-resume owner or its
    // internal tool loop. Completing that owned receipt retains the workflow,
    // including legacy checkpoints that predate explicit owner evidence.
    let host_tool_continuation_owner = json!("agentflow");
    let visible_internal_transcript = state.get("visible_internal_llm_tool_transcript").cloned();
    let visible_internal_events = state.get("visible_internal_llm_tool_events").cloned();
    let pending_tool_calls = state
        .get("pending_tool_calls")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("llm tool callback state is missing pending_tool_calls"))?;
    let tool_results = resume_payload
        .get("tool_results")
        .and_then(Value::as_array)
        .ok_or_else(|| anyhow!("llm tool callback resume payload requires tool_results"))?;
    let mut history = state
        .get("history")
        .and_then(Value::as_array)
        .cloned()
        .ok_or_else(|| anyhow!("llm tool callback state is missing history"))?;
    // Only propagate the host's seal for the exact pending call set.
    let replay_digest = state
        .get("semantic_replay_digest")
        .filter(|_| {
            history
                .last()
                .and_then(|message| message.get("tool_calls"))
                .and_then(Value::as_array)
                == Some(pending_tool_calls)
        })
        .cloned();
    let mut expected_ids = BTreeSet::new();
    let mut ordered_ids = Vec::new();
    let mut pending_tool_names_by_id = BTreeMap::new();
    let mut delta_messages = Vec::new();

    for tool_call in pending_tool_calls {
        let id = tool_call
            .get("id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("pending tool call is missing id"))?;
        expected_ids.insert(id.to_string());
        ordered_ids.push(id.to_string());
        if let Some(name) = tool_call
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
        {
            pending_tool_names_by_id.insert(id.to_string(), name.to_string());
        }
    }

    let mut results_by_id = BTreeMap::new();
    for tool_result in tool_results {
        let object = tool_result
            .as_object()
            .ok_or_else(|| anyhow!("tool result must be an object"))?;
        let tool_call_id = object
            .get("tool_call_id")
            .and_then(Value::as_str)
            .ok_or_else(|| anyhow!("tool result is missing tool_call_id"))?;
        if !expected_ids.contains(tool_call_id) {
            return Err(anyhow!("unexpected tool result for {tool_call_id}"));
        }
        if results_by_id
            .insert(tool_call_id.to_string(), object.clone())
            .is_some()
        {
            return Err(anyhow!("duplicate tool result for {tool_call_id}"));
        }
    }
    for expected_id in &ordered_ids {
        if !results_by_id.contains_key(expected_id) {
            return Err(anyhow!("missing tool result for {expected_id}"));
        }
    }

    for tool_call_id in ordered_ids {
        let result = results_by_id
            .remove(&tool_call_id)
            .ok_or_else(|| anyhow!("missing tool result for {tool_call_id}"))?;
        let mut message = Map::new();
        message.insert("role".to_string(), Value::String("tool".to_string()));
        message.insert(
            "tool_call_id".to_string(),
            Value::String(tool_call_id.clone()),
        );
        let (content, content_blocks) = callback_prompt_content(result.get("content"))?;
        message.insert("content".to_string(), content);
        if let Some(content_blocks) = content_blocks {
            message.insert("content_blocks".to_string(), content_blocks);
        }
        if let Some(is_error) = result.get("is_error").and_then(Value::as_bool) {
            message.insert("is_error".to_string(), Value::Bool(is_error));
        }
        let name = result
            .get("name")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .map(ToOwned::to_owned)
            .or_else(|| pending_tool_names_by_id.get(&tool_call_id).cloned());
        if let Some(name) = name {
            message.insert("name".to_string(), Value::String(name.to_string()));
        }
        let message = Value::Object(message);
        history.push(message.clone());
        delta_messages.push(message);
    }

    if let Some(value) = resume_payload.get("responses_continuation") {
        let continuation: domain::orchestration::ResponsesContinuation =
            serde_json::from_value(value.clone())?;
        // The control-plane verified ingress binds these messages to the owned full
        // tool set. Replace only this round's append, preserving predecessor state.
        let is_control_marker =
            |item: &Value| item.get("type").and_then(Value::as_str) == Some("compaction_trigger");
        let ordered_input = match continuation.ordered_input.split_last() {
            Some((trigger, context)) if is_control_marker(trigger) => {
                if trigger.as_object().is_none_or(|object| object.len() != 1) {
                    return Err(anyhow!("invalid ordered compaction trigger"));
                }
                // Keep the wire marker in the receipt/history proof, while the
                // Provider messages correspond only to the semantic context.
                context
            }
            _ => continuation.ordered_input.as_slice(),
        };
        if ordered_input
            .iter()
            .chain(continuation.ordered_messages.iter())
            .any(is_control_marker)
        {
            return Err(anyhow!("unexpected ordered compaction trigger"));
        }
        if ordered_input.len() != continuation.ordered_messages.len() {
            return Err(anyhow!("ordered continuation item count mismatch"));
        }
        let results = delta_messages
            .iter()
            .filter_map(|message| {
                message
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .map(|id| (id.to_owned(), message.clone()))
            })
            .collect::<BTreeMap<_, _>>();
        let mut ordered = Vec::with_capacity(ordered_input.len());
        let mut seen = BTreeSet::new();
        for (item, context) in ordered_input.iter().zip(continuation.ordered_messages) {
            if item.get("type").and_then(Value::as_str) == Some("function_call_output")
                && !item.get("call_id").is_none_or(Value::is_null)
            {
                let id = item
                    .get("call_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| anyhow!("ordered tool result missing call_id"))?;
                if !seen.insert(id.to_owned()) {
                    return Err(anyhow!("duplicate ordered tool result"));
                }
                ordered.push(
                    results
                        .get(id)
                        .cloned()
                        .ok_or_else(|| anyhow!("unknown ordered tool result"))?,
                );
            } else {
                ordered.push(context);
            }
        }
        if seen.len() != results.len() {
            return Err(anyhow!("ordered continuation is missing tool results"));
        }
        history.truncate(history.len() - delta_messages.len());
        delta_messages = ordered;
        history.extend(delta_messages.iter().cloned());
    }

    if let Some(value) = resume_payload.get("anthropic_continuation") {
        let continuation: domain::orchestration::AnthropicContinuation =
            serde_json::from_value(value.clone())?;
        // Decode the canonical system type here; malformed persisted data must
        // fail before a Provider invocation, never become a new prompt schema.
        let _: Vec<NativePromptBlock> = serde_json::from_value(continuation.system.clone())?;
        history = continuation.ordered_messages;
        system = Some(continuation.system);
        // Full source history is independently projected through the fresh
        // protocol envelope; an old upstream cursor cannot represent it.
        delta_messages.clear();
    }

    let mut callback_state = Map::new();
    callback_state.insert(
        "callback_kind".to_string(),
        Value::String(LLM_TOOL_CALLBACK_KIND.to_string()),
    );
    if let Some(system) = system {
        callback_state.insert("system".to_string(), system);
    }
    if resume_payload.get("anthropic_continuation").is_some() {
        callback_state.insert("verified_anthropic_context".into(), Value::Bool(true));
    }
    callback_state.insert("history".to_string(), Value::Array(history));
    if resume_payload.get("anthropic_continuation").is_none() {
        if let Some(response_id) = response_id {
            callback_state.insert("response_id".to_string(), Value::String(response_id));
        }
    }
    if let Some(provider_route) = provider_route {
        callback_state.insert("provider_route".to_string(), provider_route);
    }
    if let Some(provider_continuation) = provider_continuation {
        callback_state.insert("provider_continuation".to_string(), provider_continuation);
    }
    if let Some(provider_metadata) = provider_metadata {
        callback_state.insert("provider_metadata".to_string(), provider_metadata);
    }
    if let Some(digest) = replay_digest {
        callback_state.insert("semantic_replay_digest".into(), digest);
    }
    if !delta_messages.is_empty() {
        callback_state.insert("delta_messages".to_string(), Value::Array(delta_messages));
    }
    callback_state.insert(
        "host_tool_continuation_owner".into(),
        host_tool_continuation_owner,
    );
    if let Some(visible_internal_transcript) = visible_internal_transcript {
        callback_state.insert(
            "visible_internal_llm_tool_transcript".to_string(),
            visible_internal_transcript,
        );
    }
    if let Some(visible_internal_events) = visible_internal_events {
        callback_state.insert(
            "visible_internal_llm_tool_events".to_string(),
            visible_internal_events,
        );
    }
    let mut node_state = Map::new();
    node_state.insert(
        LLM_TOOL_CALLBACK_STATE_KEY.to_string(),
        Value::Object(callback_state),
    );
    variable_pool.insert(waiting_node_id.to_string(), Value::Object(node_state));

    Ok(())
}

// Consume the receipt, not the ordered placeholder: older checkpoints can
// contain a text-only projection. Never reparse a string as protocol input.
fn callback_prompt_content(content: Option<&Value>) -> Result<(Value, Option<Value>)> {
    let Some(content) = content else {
        return Ok((Value::String(String::new()), None));
    };
    let Some(parts) = content
        .as_array()
        .filter(|parts| parts.iter().any(|part| part["type"] == "input_image"))
    else {
        return Ok(tool_result_prompt_content(content.clone()));
    };
    let mut blocks = Vec::with_capacity(parts.len());
    let mut text = String::new();
    for part in parts {
        let block = match part["type"].as_str() {
            Some("input_text" | "text" | "output_text") => {
                let value = part["text"]
                    .as_str()
                    .ok_or_else(|| anyhow!("invalid tool output text"))?;
                if !text.is_empty() {
                    text.push('\n');
                }
                text.push_str(value);
                json!({"type":"text","text":value})
            }
            Some("input_image" | "image_url") => {
                let image = &part["image_url"];
                let url = image
                    .as_str()
                    .or_else(|| image["url"].as_str())
                    .filter(|url| !url.trim().is_empty())
                    .ok_or_else(|| anyhow!("invalid tool output image URL"))?;
                let mut block = json!({"type":"image_url","image_url":{"url":url}});
                if let Some(detail) = part.get("detail").or_else(|| image.get("detail")) {
                    if !detail.is_string() {
                        return Err(anyhow!("invalid tool output image detail"));
                    }
                    block["image_url"]["detail"] = detail.clone();
                }
                block
            }
            _ => return Err(anyhow!("invalid tool output part")),
        };
        blocks.push(block);
    }
    Ok((Value::String(text), Some(Value::Array(blocks))))
}

pub(super) fn tool_result_prompt_content(value: Value) -> (Value, Option<Value>) {
    match value {
        Value::String(_) => (value, None),
        Value::Array(blocks) => {
            let content_blocks = normalize_tool_result_content_blocks(blocks);
            let text = content_blocks
                .iter()
                .filter_map(|entry| entry.get("text").and_then(Value::as_str))
                .collect::<Vec<_>>()
                .join("\n");
            if content_blocks
                .iter()
                .all(is_canonical_tool_result_content_block)
            {
                return (Value::String(text), Some(Value::Array(content_blocks)));
            }

            let content = if text.is_empty() {
                Value::Array(content_blocks).to_string()
            } else {
                text
            };
            (Value::String(content), None)
        }
        other => (Value::String(other.to_string()), None),
    }
}

fn is_canonical_tool_result_content_block(block: &Value) -> bool {
    matches!(
        block
            .as_object()
            .and_then(|object| object.get("type"))
            .and_then(Value::as_str),
        Some(
            "text"
                | "image"
                | "image_url"
                | "document"
                | "tool_use"
                | "tool_result"
                | "reasoning"
                | "reasoning_redacted"
        )
    )
}

fn normalize_tool_result_content_blocks(blocks: Vec<Value>) -> Vec<Value> {
    blocks
        .into_iter()
        .map(normalize_tool_result_content_block)
        .collect()
}

fn normalize_tool_result_content_block(block: Value) -> Value {
    let Value::Object(mut object) = block else {
        return block;
    };
    if object.get("type").and_then(Value::as_str) == Some("image") {
        normalize_image_block_base64_source(&mut object);
    }
    Value::Object(object)
}

fn normalize_image_block_base64_source(object: &mut Map<String, Value>) {
    let Some(source) = object.get_mut("source").and_then(Value::as_object_mut) else {
        return;
    };
    let source_type = source.get("type").and_then(Value::as_str);
    if !matches!(source_type, None | Some("base64"))
        || source
            .get("data")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .is_none()
    {
        return;
    }
    source
        .entry("type".to_string())
        .or_insert_with(|| Value::String("base64".to_string()));
    source
        .entry("media_type".to_string())
        .or_insert_with(|| Value::String("image/png".to_string()));
}

pub(super) fn pending_llm_tool_callback_state<'a>(
    variable_pool: &'a Map<String, Value>,
    node_id: &str,
) -> Option<&'a Map<String, Value>> {
    variable_pool
        .get(node_id)?
        .get(LLM_TOOL_CALLBACK_STATE_KEY)?
        .as_object()
}

pub(super) fn pending_llm_tool_callback_history(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
) -> Option<Vec<Value>> {
    pending_llm_tool_callback_state(variable_pool, &node.node_id)?
        .get("history")?
        .as_array()
        .cloned()
}

pub(super) fn pending_llm_tool_callback_visible_internal_transcript(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
) -> Option<String> {
    pending_llm_tool_callback_state(variable_pool, &node.node_id)?
        .get("visible_internal_llm_tool_transcript")?
        .as_str()
        .map(str::to_string)
}

pub(super) fn pending_llm_tool_callback_visible_internal_events(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
) -> Vec<Value> {
    pending_llm_tool_callback_state(variable_pool, &node.node_id)
        .and_then(|state| state.get("visible_internal_llm_tool_events"))
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

pub(super) fn set_pending_llm_tool_callback_visible_internal_transcript(
    variable_pool: &mut Map<String, Value>,
    node_id: &str,
    transcript: String,
) -> Result<()> {
    let state = variable_pool
        .get_mut(node_id)
        .and_then(Value::as_object_mut)
        .and_then(|node_state| node_state.get_mut(LLM_TOOL_CALLBACK_STATE_KEY))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| anyhow!("llm tool callback state not found for {node_id}"))?;
    state.insert(
        "visible_internal_llm_tool_transcript".to_string(),
        Value::String(transcript),
    );
    Ok(())
}

pub(super) fn set_pending_llm_tool_callback_visible_internal_events(
    variable_pool: &mut Map<String, Value>,
    node_id: &str,
    events: Vec<Value>,
) -> Result<()> {
    let state = variable_pool
        .get_mut(node_id)
        .and_then(Value::as_object_mut)
        .and_then(|node_state| node_state.get_mut(LLM_TOOL_CALLBACK_STATE_KEY))
        .and_then(Value::as_object_mut)
        .ok_or_else(|| anyhow!("llm tool callback state not found for {node_id}"))?;
    state.insert(
        "visible_internal_llm_tool_events".to_string(),
        Value::Array(events),
    );
    Ok(())
}

pub(super) fn pending_llm_tool_callback_delta_messages(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
) -> Option<Vec<Value>> {
    pending_llm_tool_callback_state(variable_pool, &node.node_id)?
        .get("delta_messages")?
        .as_array()
        .cloned()
}

pub(super) fn pending_llm_tool_callback_uses_rebuilt_system(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
) -> bool {
    pending_llm_tool_callback_state(variable_pool, &node.node_id)
        .and_then(|state| state.get("verified_anthropic_context"))
        == Some(&Value::Bool(true))
}

pub(super) fn pending_llm_tool_callback_system(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
) -> Result<Option<Vec<NativePromptBlock>>, Value> {
    // The current binding/context policy already rebuilt all instruction
    // owners, including an intentionally empty effective system. Falling back
    // to the stored transcript would bypass that policy.
    if pending_llm_tool_callback_uses_rebuilt_system(node, variable_pool) {
        return Ok(None);
    }
    if let Some(system) = pending_llm_tool_callback_state(variable_pool, &node.node_id)
        .and_then(|state| state.get("system"))
    {
        return serde_json::from_value(system.clone())
            .map(Some)
            .map_err(|error| {
                json!({
                    "error_code": "llm_callback_context_invalid",
                    "message": "LLM tool callback system context is invalid",
                    "runtime_message": error.to_string(),
                })
            });
    }

    let Some(history) = pending_llm_tool_callback_history(node, variable_pool) else {
        return Ok(None);
    };
    provider_messages_from_prompt_messages(history).map(|context| Some(context.0))
}

pub(super) fn pending_llm_tool_callback_previous_response_id(
    node: &CompiledNode,
    runtime: &CompiledLlmRuntime,
    variable_pool: &Map<String, Value>,
) -> Option<String> {
    let state = pending_llm_tool_callback_state(variable_pool, &node.node_id)?;
    if !pending_llm_tool_callback_route_matches(runtime, state.get("provider_route")?) {
        return None;
    }
    if !pending_llm_tool_callback_uses_responses_websocket_cursor(state) {
        return None;
    }
    correlated_responses_websocket_callback_cursor(state)
}

fn correlated_responses_websocket_callback_cursor(state: &Map<String, Value>) -> Option<String> {
    let response_id = state
        .get("response_id")
        .and_then(Value::as_str)
        .filter(|value| !value.trim().is_empty())?;
    let delta_messages = state.get("delta_messages")?.as_array()?;
    if delta_messages.is_empty() {
        return None;
    }
    let mut call_ids = BTreeSet::new();
    for message in delta_messages {
        if message.get("role").and_then(Value::as_str) != Some("tool") {
            return None;
        }
        let call_id = message
            .get("tool_call_id")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())?;
        if !call_ids.insert(call_id) {
            return None;
        }
    }
    Some(response_id.to_string())
}

pub(super) fn pending_llm_tool_callback_uses_responses_websocket_cursor(
    state: &Map<String, Value>,
) -> bool {
    state
        .get("provider_metadata")
        .and_then(|metadata| metadata.get("transport"))
        .and_then(Value::as_str)
        == Some(RESPONSES_WEBSOCKET_TRANSPORT)
}

pub(super) fn pending_llm_tool_callback_route_matches(
    runtime: &CompiledLlmRuntime,
    provider_route: &Value,
) -> bool {
    let Some(provider_route) = provider_route.as_object() else {
        return false;
    };

    provider_route
        .get("provider_instance_id")
        .and_then(Value::as_str)
        == Some(runtime.provider_instance_id.as_str())
        && provider_route.get("provider_code").and_then(Value::as_str)
            == Some(runtime.provider_code.as_str())
        && provider_route.get("protocol").and_then(Value::as_str) == Some(runtime.protocol.as_str())
        && provider_route.get("model").and_then(Value::as_str) == Some(runtime.model.as_str())
}

pub fn pending_llm_tool_callback_requires_ephemeral_provider_continuation(
    variable_pool: &Map<String, Value>,
    node_id: &str,
) -> bool {
    pending_llm_tool_callback_state(variable_pool, node_id)
        .and_then(|state| state.get("provider_continuation"))
        .and_then(|continuation| continuation.get("storage"))
        .and_then(Value::as_str)
        == Some("ephemeral")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_result_prompt_content_normalizes_bare_base64_image_source() {
        let (_content, content_blocks) = tool_result_prompt_content(json!([
            {
                "type": "image",
                "source": {
                    "data": "aW1hZ2U="
                }
            }
        ]));

        let blocks = content_blocks.expect("image blocks should be preserved");
        assert_eq!(blocks[0]["type"], json!("image"));
        assert_eq!(blocks[0]["source"]["type"], json!("base64"));
        assert_eq!(blocks[0]["source"]["media_type"], json!("image/png"));
        assert_eq!(blocks[0]["source"]["data"], json!("aW1hZ2U="));
    }

    #[test]
    fn tool_result_prompt_content_keeps_an_untyped_result_array_as_plain_text() {
        let (content, content_blocks) = tool_result_prompt_content(json!([
            { "text": "MCP returned a record" }
        ]));

        assert_eq!(content, json!("MCP returned a record"));
        assert!(content_blocks.is_none());
    }

    #[test]
    fn responses_websocket_cursor_requires_a_correlated_tool_result_delta() {
        let state = json!({
            "response_id": "resp_first",
            "delta_messages": [
                {"role": "tool", "tool_call_id": "call_a", "content": "A"},
                {"role": "tool", "tool_call_id": "call_b", "content": "B"}
            ]
        })
        .as_object()
        .cloned()
        .expect("callback state should be an object");
        assert_eq!(
            correlated_responses_websocket_callback_cursor(&state).as_deref(),
            Some("resp_first")
        );

        let missing_delta = json!({"response_id": "resp_first"})
            .as_object()
            .cloned()
            .expect("callback state should be an object");
        assert_eq!(
            correlated_responses_websocket_callback_cursor(&missing_delta),
            None
        );

        let duplicate_call = json!({
            "response_id": "resp_first",
            "delta_messages": [
                {"role": "tool", "tool_call_id": "call_a"},
                {"role": "tool", "tool_call_id": "call_a"}
            ]
        })
        .as_object()
        .cloned()
        .expect("callback state should be an object");
        assert_eq!(
            correlated_responses_websocket_callback_cursor(&duplicate_call),
            None
        );
    }

    #[test]
    fn callback_resume_keeps_only_current_parallel_results_in_provider_delta() {
        let node_id = "llm";
        let mut variable_pool = json!({
            "llm": {
                "__llm_tool_callback": {
                    "callback_kind": "llm_tool_calls",
                    "response_id": "resp_first",
                    "provider_metadata": {"transport": RESPONSES_WEBSOCKET_TRANSPORT},
                    "pending_tool_calls": [
                        {"id": "call_a", "name": "first"},
                        {"id": "call_b", "name": "second"}
                    ],
                    "history": [
                        {"role": "user", "content": "old body"},
                        {"role": "assistant", "content": "old response", "tool_calls": [
                            {"id": "call_a"}, {"id": "call_b"}
                        ], "usage": {"total_tokens": 99}}
                    ]
                }
            }
        })
        .as_object()
        .cloned()
        .expect("variable pool should be an object");

        append_llm_tool_result_messages(
            &mut variable_pool,
            node_id,
            &json!({"tool_results": [
                {"tool_call_id": "call_b", "content": "B"},
                {"tool_call_id": "call_a", "content": "A"}
            ]}),
        )
        .expect("parallel results should correlate by call id");

        let state = pending_llm_tool_callback_state(&variable_pool, node_id)
            .expect("callback state should remain available");
        assert_eq!(state["response_id"], json!("resp_first"));
        assert_eq!(
            state["delta_messages"],
            json!([
                {"role": "tool", "tool_call_id": "call_a", "content": "A", "name": "first"},
                {"role": "tool", "tool_call_id": "call_b", "content": "B", "name": "second"}
            ])
        );
        let delta = state["delta_messages"].to_string();
        assert!(!delta.contains("old body"));
        assert!(!delta.contains("old response"));
        assert!(!delta.contains("total_tokens"));
    }
    #[test]
    fn semantic_callback_receipt_preserves_context_before_between_and_after_results() {
        let predecessor = json!([{"role":"user","content":"original"}, {"role":"assistant","content":"","tool_calls":[{"id":"a"},{"id":"b"}]}]);
        let mut pool = json!({"llm":{"__llm_tool_callback":{"pending_tool_calls":[{"id":"a","name":"first"},{"id":"b","name":"second"}],"history":predecessor,"system":[]}}}).as_object().unwrap().clone();
        let ordered = json!([{"role":"user","content":"before"},{"role":"tool","tool_call_id":"b","content":"B","name":"second"},{"role":"user","content":"between"},{"role":"tool","tool_call_id":"a","content":"A","name":"first"},{"role":"system","content":"after","__ordered_instruction":true}]);
        append_llm_tool_result_messages(&mut pool, "llm", &json!({"tool_results":[{"tool_call_id":"a","content":"A"},{"tool_call_id":"b","content":"B"}],
            "responses_continuation":{"ordered_input":[{"role":"user","content":"before"},{"type":"function_call_output","call_id":"b","output":"B"},{"role":"user","content":"between"},{"type":"function_call_output","call_id":"a","output":"A"},{"role":"developer","content":"after"}],"ordered_messages":ordered}})).unwrap();
        let state = pending_llm_tool_callback_state(&pool, "llm").unwrap();
        assert_eq!(state["delta_messages"], ordered);
        let context =
            provider_context_from_prompt_messages(state["history"].as_array().unwrap().clone())
                .unwrap();
        assert!(context.system.is_empty());
        let tail = context.messages.last().unwrap();
        assert_eq!(tail.role, ProviderMessageRole::System);
        assert_eq!(tail.content, "after");
        assert_eq!(
            context.messages[context.messages.len() - 2]
                .tool_call_id
                .as_deref(),
            Some("a")
        );
        assert_eq!(
            state["history"].as_array().unwrap(),
            &predecessor
                .as_array()
                .unwrap()
                .iter()
                .cloned()
                .chain(ordered.as_array().unwrap().iter().cloned())
                .collect::<Vec<_>>()
        );
    }
    #[test]
    fn semantic_callback_control_marker_preserves_messages_and_rejects_invalid_receipts() {
        let initial = json!({"llm":{"__llm_tool_callback":{
            "pending_tool_calls":[{"id":"a","name":"read"}],
            "history":[{"role":"user","content":"original"}],"system":[]
        }}})
        .as_object()
        .unwrap()
        .clone();
        let receipt = json!({
            "tool_results":[{"tool_call_id":"a","content":"canonical result"}],
            "responses_continuation":{
                "ordered_input":[
                    {"role":"user","content":"before"},
                    {"type":"function_call_output","call_id":"a","output":"canonical result"},
                    {"role":"user","content":"after"}
                ],
                "ordered_messages":[
                    {"role":"user","content":"before"},
                    {"role":"tool","tool_call_id":"a","content":"must not replace canonical result"},
                    {"role":"user","content":"after"}
                ]
            }
        });
        let mut baseline = initial.clone();
        append_llm_tool_result_messages(&mut baseline, "llm", &receipt).unwrap();
        let mut marked = receipt.clone();
        marked["responses_continuation"]["ordered_input"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"compaction_trigger"}));
        let mut actual = initial.clone();
        append_llm_tool_result_messages(&mut actual, "llm", &marked).unwrap();
        assert_eq!(actual, baseline);
        assert_eq!(
            actual["llm"]["__llm_tool_callback"]["delta_messages"][1]["content"],
            "canonical result"
        );
        assert_eq!(
            marked["responses_continuation"]["ordered_input"][3],
            json!({"type":"compaction_trigger"})
        );

        let mut invalid = Vec::new();
        for suffix in [
            json!([{"type":"compaction_trigger"},{"type":"compaction_trigger"}]),
            json!([{"type":"compaction_trigger","unexpected":true}]),
            json!([{"type":"compaction_trigger"},{"role":"user","content":"after marker"}]),
        ] {
            let mut changed = receipt.clone();
            changed["responses_continuation"]["ordered_input"]
                .as_array_mut()
                .unwrap()
                .extend(suffix.as_array().unwrap().iter().cloned());
            invalid.push(changed);
        }
        let mut mapped_marker = marked.clone();
        mapped_marker["responses_continuation"]["ordered_messages"]
            .as_array_mut()
            .unwrap()
            .push(json!({"type":"compaction_trigger"}));
        invalid.push(mapped_marker);
        let mut replaced_context = marked.clone();
        replaced_context["responses_continuation"]["ordered_messages"][2] =
            json!({"type":"compaction_trigger"});
        invalid.push(replaced_context);
        let mut missing = marked.clone();
        missing["responses_continuation"]["ordered_input"]
            .as_array_mut()
            .unwrap()
            .remove(1);
        missing["responses_continuation"]["ordered_messages"]
            .as_array_mut()
            .unwrap()
            .remove(1);
        invalid.push(missing);
        let mut unknown = marked.clone();
        unknown["responses_continuation"]["ordered_input"][1]["call_id"] = json!("unknown");
        invalid.push(unknown);
        let mut duplicate = marked.clone();
        let item = duplicate["responses_continuation"]["ordered_input"][1].clone();
        duplicate["responses_continuation"]["ordered_input"]
            .as_array_mut()
            .unwrap()
            .insert(2, item);
        let message = duplicate["responses_continuation"]["ordered_messages"][1].clone();
        duplicate["responses_continuation"]["ordered_messages"]
            .as_array_mut()
            .unwrap()
            .insert(2, message);
        invalid.push(duplicate);
        for (index, changed) in invalid.iter().enumerate() {
            let mut pool = initial.clone();
            assert!(
                append_llm_tool_result_messages(&mut pool, "llm", changed).is_err(),
                "case {index}"
            );
            assert_eq!(pool, initial, "case {index}");
        }
    }

    #[test]
    fn invalid_receipt_image_does_not_consume_the_pending_call() {
        let mut pool = json!({"llm":{"__llm_tool_callback":{"pending_tool_calls":[{"id":"photo"}],"history":[]}}}).as_object().unwrap().clone();
        let initial = pool.clone();
        let payload =
            json!({"tool_results":[{"tool_call_id":"photo","content":[{"type":"input_image"}]}]});
        assert!(append_llm_tool_result_messages(&mut pool, "llm", &payload).is_err());
        assert_eq!(pool, initial);
        let text = json!("[{\"type\":\"input_image\"}]");
        assert_eq!(callback_prompt_content(Some(&text)).unwrap(), (text, None));
    }

    #[test]
    fn responses_images_survive_raw_receipt_and_ordered_waiting_resume() {
        let url = "data:image/png;base64,YWJj";
        let image = json!({"type":"input_image","image_url":url,"detail":"low"});
        let block = json!({"type":"image_url","image_url":{"url":url,"detail":"low"}});
        for (output, text, blocks) in [
            (json!([image]), "", json!([block])),
            (
                json!([{"type":"input_text","text":"A"},image,image,{"type":"input_text","text":"B"}]),
                "A\nB",
                json!([{"type":"text","text":"A"},block,block,{"type":"text","text":"B"}]),
            ),
        ] {
            let mut payload = json!({"tool_results":[{"tool_call_id":"photo","content":output}]});
            for ordered in [false, true] {
                let mut pool = json!({"llm":{"__llm_tool_callback":{"pending_tool_calls":[{"id":"photo","name":"lookup"}],"history":[]}}}).as_object().unwrap().clone();
                if ordered {
                    payload["responses_continuation"] = json!({
                        "ordered_input":[{"type":"function_call_output","call_id":"photo","output":output}],
                        "ordered_messages":[{"role":"tool","tool_call_id":"photo","content":"ignored"}]});
                }
                append_llm_tool_result_messages(&mut pool, "llm", &payload).unwrap();
                let state = &pool["llm"]["__llm_tool_callback"];
                assert_eq!(state["history"], state["delta_messages"]);
                assert_eq!(
                    state["history"][0],
                    json!({"role":"tool","tool_call_id":"photo","name":"lookup","content":text,"content_blocks":blocks})
                );
                assert_eq!(payload["tool_results"][0]["content"], output);
            }
        }
    }

    #[test]
    fn semantic_ordered_receipt_reuses_multimodal_tool_result_conversion() {
        let initial = json!({"llm":{"__llm_tool_callback":{"pending_tool_calls":[{"id":"a","name":"image_tool"}],"history":[],"system":[]}}}).as_object().unwrap().clone();
        let result = json!({"tool_call_id":"a","content":[{"type":"text","text":"found"},{"type":"image_url","image_url":{"url":"https://example.test/image.png"}}],"is_error":true});
        let mut ordinary = initial.clone();
        append_llm_tool_result_messages(&mut ordinary, "llm", &json!({"tool_results":[result]}))
            .unwrap();
        let expected_tool = ordinary["llm"]["__llm_tool_callback"]["delta_messages"][0].clone();
        let mut semantic = initial;
        append_llm_tool_result_messages(&mut semantic, "llm", &json!({"tool_results":[result],"responses_continuation":{
            "ordered_input":[{"role":"user","content":"before"},{"type":"function_call_output","call_id":"a","output":result["content"]},{"role":"user","content":"after"}],
            "ordered_messages":[{"role":"user","content":"before"},{"role":"tool","tool_call_id":"a","content":"must not replace canonical result"},{"role":"user","content":"after"}]}})).unwrap();
        let delta = &semantic["llm"]["__llm_tool_callback"]["delta_messages"];
        assert_eq!(delta[1], expected_tool);
        assert_eq!(delta[1]["name"], "image_tool");
        assert_eq!(delta[1]["is_error"], true);
        assert_eq!(delta[0]["content"], "before");
        assert_eq!(delta[2]["content"], "after");
    }
    #[test]
    fn semantic_callback_notices_are_context_without_fabricated_receipt_ids() {
        let mut pool = json!({"llm":{"__llm_tool_callback":{"pending_tool_calls":[{"id":"a","name":"read"}],"history":[],"system":[]}}}).as_object().unwrap().clone();
        let notice = json!({"type":"function_call_output","call_id":null,"name":"notification","output":{"message":"context"}});
        let context = extension_contracts::provider_contract::ProviderExternalContext::from_responses_notification(&notice).unwrap();
        let ordered = json!([{"role":"user","external_context":context},{"role":"tool","tool_call_id":"a","content":"ignored"},{"role":"user","external_context":context}]);
        append_llm_tool_result_messages(&mut pool, "llm", &json!({"tool_results":[{"tool_call_id":"a","content":"real result"}],"responses_continuation":{"ordered_input":[notice,{"type":"function_call_output","call_id":"a","output":"real result"},notice],"ordered_messages":ordered}})).unwrap();
        let delta = &pool["llm"]["__llm_tool_callback"]["delta_messages"];
        assert_eq!(delta.as_array().unwrap().len(), 3);
        assert_eq!(delta[0], ordered[0]);
        assert_eq!(delta[2], ordered[2]);
        assert_eq!(delta[1]["content"], "real result");
        assert!(delta[0].get("tool_call_id").is_none());
        assert!(delta[2].get("tool_call_id").is_none());
    }
    #[test]
    fn anthropic_callback_keeps_complete_new_context_and_discards_stale_cursor() {
        let mut pool = json!({"llm":{"__llm_tool_callback":{
            "pending_tool_calls":[{"id":"a","name":"Read"}],
            "history":[{"role":"user","content":"old context"}],"system":[],"response_id":"old-response"
        }}}).as_object().unwrap().clone();
        let ordered = json!([
            {"role":"user","content":"source question"},
            {"role":"assistant","content":"","tool_calls":[{"id":"a","name":"Read","arguments":{}}]},
            {"role":"tool","tool_call_id":"a","content":"file"},
            {"role":"user","content":"new reminder"},
            {"role":"user","content":"new instruction"}
        ]);
        append_llm_tool_result_messages(&mut pool, "llm", &json!({
            "tool_results":[{"tool_call_id":"a","content":"file"}],
            "anthropic_continuation":{
                "ordered_messages":ordered,"model_tool_context":{"tools":[]},"model_parameters":{},
                "system":[{"type":"text","text":"new system"}],
                "client_protocol_envelope":{}
            }
        })).unwrap();
        let state = &pool["llm"]["__llm_tool_callback"];
        assert_eq!(state["history"], ordered);
        assert_eq!(state["system"][0]["text"], "new system");
        assert!(state.get("response_id").is_none());
        assert!(state.get("delta_messages").is_none());
    }
}
