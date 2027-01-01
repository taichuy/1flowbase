// A cursor proves ownership of a delta, not reproducibility. Only checkpoint history
// sealed by the original successful semantic invocation can supply the missing prefix.
use super::*;
use crate::provider_input_pipeline::PipelineExecutionReceipt;
use sha2::{Digest, Sha256};

fn digest(
    input: &ProviderInvocationInput,
    pipeline: Option<&PipelineExecutionReceipt>,
    state: &Map<String, Value>,
    history: &[Value],
) -> Option<String> {
    // A contribution may depend on the entire prompt, even if it left a delta
    // unchanged. Never rerun it or compose two independently rewritten halves.
    if pipeline.is_some_and(|receipt| !receipt.contributions.is_empty())
        || input.operation != ProviderWireOperation::Generate
        || input.native_transport.is_some()
        || state
            .get("provider_metadata")?
            .get("_1flowbase_internal_compaction")
            .is_some()
        || input
            .run_context
            .get(internal_compaction::POLICY_KEY)
            .and_then(|policy| policy.get("enabled"))
            == Some(&Value::Bool(true))
        || input
            .client_protocol_envelope
            .as_ref()
            .is_some_and(|envelope| {
                ["previous_response_id", "conversation"].iter().any(|key| {
                    envelope
                        .body
                        .get(*key)
                        .is_some_and(|value| !value.is_null())
                })
            })
        || !pending_llm_tool_callback_uses_responses_websocket_cursor(state)
        || state.get("provider_continuation").is_some()
        || state.get("system")? != &serde_json::to_value(&input.system).ok()?
    {
        return None;
    }
    let route = state.get("provider_route")?;
    if route["provider_instance_id"] != input.provider_instance_id
        || route["provider_code"] != input.provider_code
        || route["model"] != input.model
        || route["protocol"] != input.protocol
    {
        return None;
    }
    let cursor = state.get("response_id")?.as_str()?;
    // JSONB changes object key order, while array order is part of the proof.
    let mut frozen = json!([
        cursor,
        input.trace_context.get("node_id"),
        route,
        input.system,
        history,
        input.tools,
        input.model_parameters,
        input.response_format,
        input.request_context,
        input.mcp_bindings,
        pipeline.map(|receipt| &receipt.graph_fingerprint)
    ]);
    frozen.sort_all_objects();
    Some(format!(
        "{:x}",
        base16ct::HexDisplay(&Sha256::digest(serde_json::to_vec(&frozen).ok()?))
    ))
}

pub(super) fn materialize(
    input: &ProviderInvocationInput,
    pipeline: Option<&PipelineExecutionReceipt>,
    state: &Map<String, Value>,
) -> Option<ProviderInvocationInput> {
    let delta = state.get("delta_messages")?.as_array()?;
    let history = state.get("history")?.as_array()?;
    let prefix = history.strip_suffix(delta.as_slice())?;
    let (assistant, prior) = prefix.split_last()?;
    let cursor = input.previous_response_id.as_deref();
    let response_id = state.get("response_id")?.as_str()?;
    if prior.is_empty()
        || assistant.get("role")? != "assistant"
        || response_id.trim().is_empty()
        || cursor.is_some_and(|id| id != response_id)
        || state.get("host_tool_continuation_owner")? != "agentflow"
        || state.get("semantic_replay_digest")?.as_str()? != digest(input, pipeline, state, prefix)?
    {
        return None;
    }
    let calls = assistant.get("tool_calls")?.as_array()?;
    if calls.is_empty() {
        return None;
    }
    let mut pending = BTreeMap::new();
    for call in calls {
        let id = call.get("id")?.as_str()?;
        let name = call.get("name")?.as_str()?;
        if id.trim().is_empty() || name.trim().is_empty() || pending.insert(id, name).is_some() {
            return None;
        }
    }
    for result in delta {
        // Ordered instructions force a full send. They must survive in place,
        // never masquerade as a tool result or enter a cursor-only delta.
        if cursor.is_none()
            && result.get("role")? == "system"
            && result.get("__ordered_instruction") == Some(&Value::Bool(true))
            && result.get("tool_call_id").is_none()
            && result.get("tool_calls").is_none()
        {
            continue;
        }
        let name = pending.remove(result.get("tool_call_id")?.as_str()?)?;
        if result.get("role")? != "tool" || result.get("name")?.as_str()? != name {
            return None;
        }
    }
    if !pending.is_empty() {
        return None;
    }
    let context = provider_context_from_prompt_messages(history.clone()).ok()?;
    let offset = if cursor.is_some() { prefix.len() } else { 0 };
    if !context.system.is_empty()
        || context.messages.len() != history.len()
        || context.messages[offset..] != input.messages[..]
    {
        return None;
    }
    let mut full = input.clone();
    full.messages = context.messages;
    full.previous_response_id = None;
    full.required_capabilities
        .remove(&extension_contracts::ProviderInvocationCapability::NativeContinuationSupported);
    full.synchronize_required_capabilities().ok()?;
    Some(full)
}

pub(super) fn seal(
    wait: &mut LlmToolCallbackWait,
    invocation: &BuiltProviderInvocation,
    transcript: &LlmToolPromptTranscript,
    previous: Option<&Map<String, Value>>,
) -> Option<()> {
    let state = wait
        .checkpoint_variable_pool
        .get_mut(&wait.node_id)?
        .get_mut(LLM_TOOL_CALLBACK_STATE_KEY)?
        .as_object_mut()?;
    let input = &invocation.input;
    let pipeline = invocation.debug_context.pipeline();
    let history = state.get("history")?.as_array()?;
    let hash = digest(input, pipeline, state, history)?;
    // Do not promote an unverified or transformed predecessor into a new sealed round.
    if input.previous_response_id.is_some() {
        materialize(input, pipeline, previous?)?;
    } else {
        let projected = provider_context_from_prompt_messages(transcript.messages.clone()).ok()?;
        if !projected.system.is_empty()
            || projected.messages != input.messages
            || transcript.messages.len() != input.messages.len()
        {
            return None;
        }
    }
    state.insert("semantic_replay_digest".into(), Value::String(hash));
    Some(())
}

#[cfg(test)]
#[path = "_tests/semantic_replay.rs"]
mod tests;
