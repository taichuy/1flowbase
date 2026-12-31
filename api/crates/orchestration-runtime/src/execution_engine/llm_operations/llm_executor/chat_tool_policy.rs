use super::*;

// Progress is speculative until the entire batch passes. Only the normal
// callback handoff can publish validated calls, never queued stream fragments.
pub(super) fn suppress_chat_tool_progress(events: &mut Vec<ProviderStreamEvent>) {
    events.retain(|event| match event {
        ProviderStreamEvent::ToolCallCommit { .. } | ProviderStreamEvent::ToolCallDelta { .. } => {
            false
        }
        ProviderStreamEvent::OutputItem { item, .. } => !matches!(
            item["type"].as_str(),
            Some("function_call" | "custom_tool_call")
        ),
        ProviderStreamEvent::ResponsesOutputDelta { event } => !matches!(
            event["type"].as_str(),
            Some(
                "response.function_call_arguments.delta"
                    | "response.function_call_arguments.done"
                    | "response.custom_tool_call_input.delta"
                    | "response.custom_tool_call_input.done"
            )
        ),
        _ => true,
    });
}

fn declarations(tools: &[Value]) -> impl Iterator<Item = (Option<&str>, &Value)> {
    tools.iter().flat_map(|tool| {
        let (namespace, entries) = if tool["type"] == "namespace" {
            (
                tool["name"].as_str(),
                tool["tools"]
                    .as_array()
                    .map(Vec::as_slice)
                    .unwrap_or_default(),
            )
        } else {
            (tool["namespace"].as_str(), std::slice::from_ref(tool))
        };
        entries
            .iter()
            .map(move |entry| (namespace, entry.get("function").unwrap_or(entry)))
    })
}

pub(super) fn rejects_batch(
    node: &CompiledNode,
    runtime_context: &ExecutionRuntimeContext,
    input: &ProviderInvocationInput,
    policy: &Value,
    calls: &[ProviderToolCall],
) -> bool {
    if calls.is_empty() {
        return false;
    }
    let internal_names = runtime_context
        .runtime_internal_tool_registrations(node)
        .into_iter()
        .map(|registration| registration.provider_name)
        .chain(
            visible_internal_llm_provider_tools(node)
                .iter()
                .filter_map(provider_tool_name),
        )
        .collect::<std::collections::HashSet<_>>();
    let choice = input.model_parameters.get("tool_choice");
    calls.iter().any(|call| {
        let internal = call.namespace.is_none() && internal_names.contains(&call.name);
        !allows_chat_call(call, &input.tools, policy, choice, internal)
    })
}

fn allows_chat_call(
    call: &ProviderToolCall,
    tools: &[Value],
    policy: &Value,
    effective_choice: Option<&Value>,
    internal: bool,
) -> bool {
    if let Some(choice) = effective_choice.or_else(|| policy.get("tool_choice")) {
        let target = choice.get("function").unwrap_or(choice);
        let namespace = choice
            .get("namespace")
            .or_else(|| target.get("namespace"))
            .and_then(Value::as_str);
        if choice == "none"
            || choice["type"] == "none"
            || target["name"]
                .as_str()
                .is_some_and(|name| name != call.name || namespace != call.namespace.as_deref())
        {
            return false;
        }
    }
    let matches_call = |(ns, function): &(Option<&str>, &Value)| {
        *ns == call.namespace.as_deref() && function["name"] == call.name.as_str()
    };
    let mut sent = declarations(tools).filter(matches_call);
    let Some((_, function)) = sent.next() else {
        return false;
    };
    if sent.next().is_some() {
        return false;
    }
    // Runtime registrations can be shadowed in the sent list but still
    // win name-based dispatch. Do not silently switch owners.
    let mut clients = declarations(
        policy["tools"]
            .as_array()
            .map(Vec::as_slice)
            .unwrap_or_default(),
    )
    .filter(matches_call);
    let client = clients.next();
    if client.is_some() && (internal || clients.next().is_some()) {
        return false;
    }

    // A provider transform may simplify a declaration. It cannot expand the
    // client's enum, nor may a client declaration authorize an unsent call.
    let sent_schema = argument_schema(function);
    let client_schema = client.and_then(|(_, function)| argument_schema(function));
    let valid = |schema: &Value| {
        jsonschema::validator_for(schema).is_ok_and(|validator| validator.is_valid(&call.arguments))
    };
    sent_schema.is_none_or(valid)
        && (client_schema == sent_schema || client_schema.is_none_or(valid))
}

fn argument_schema(function: &Value) -> Option<&Value> {
    function
        .get("parameters")
        .or_else(|| function.get("input_schema"))
}

#[cfg(test)]
#[path = "_tests/chat_tool_policy.rs"]
mod tests;
