use super::*;
use extension_contracts::{ReasoningIntent, TransportPreference};

pub(super) fn value_to_text(value: &Value) -> Option<String> {
    match value {
        Value::Null => None,
        Value::String(text) => Some(text.clone()),
        other => Some(other.to_string()),
    }
}

pub(super) struct ResolvedLlmModelParameters {
    pub(super) values: BTreeMap<String, Value>,
    pub(super) effective_max_output_tokens: Option<u64>,
    pub(super) max_output_tokens_source: &'static str,
}

pub(super) fn resolve_model_parameters(
    plan: &CompiledPlan,
    node: &CompiledNode,
    resolved_inputs: &Map<String, Value>,
    variable_pool: &Map<String, Value>,
) -> Result<ResolvedLlmModelParameters, Value> {
    if let Some(field) = legacy_max_tokens_field(&node.config) {
        return Err(json!({
            "error_code": "unsupported_model_parameter",
            "message": "max_tokens is unsupported; use max_output_tokens",
            "field": field,
        }));
    }
    let mut parameters = build_configured_model_parameters(&node.config);
    let external = llm_follows_external_reasoning(&node.config)
        .then(|| external_reasoning(variable_pool))
        .flatten();
    ReasoningIntent::project(&mut parameters, external.as_ref())
        .and_then(|()| TransportPreference::project(&mut parameters))
        .map_err(|message| json!({"error_code": "invalid_model_parameter", "message": message}))?;
    if !parameters.contains_key("requested_context_window") {
        if let Some(requested_context_window) = external_requested_context_window(variable_pool) {
            parameters.insert(
                "requested_context_window".to_string(),
                json!(requested_context_window),
            );
        }
    }
    if let Some(policy) = explicit_chat_tool_policy(variable_pool) {
        if let Some(choice) = policy.get("tool_choice") {
            parameters.insert("tool_choice".into(), choice.clone());
        } else if policy.get("tools").is_some() {
            parameters.remove("tool_choice");
        }
        parameters.remove("tools");
    } else if !parameters.contains_key("tool_choice") {
        let external_tool_choice = resolved_inputs
            .get("tool_choice")
            .cloned()
            .or_else(|| run_level_tool_choice(plan, variable_pool));
        if let Some(tool_choice) = external_tool_choice.filter(|value| {
            !value.is_null()
                && !value.as_str().is_some_and(|value| value.trim().is_empty())
                && !value.as_object().is_some_and(Map::is_empty)
        }) {
            parameters.insert("tool_choice".to_string(), tool_choice);
        }
    }

    let configured_max_output_tokens = parameters.get("max_output_tokens").and_then(parameter_u64);
    let (effective_max_output_tokens, max_output_tokens_source) =
        if parameters.contains_key("max_output_tokens") {
            (configured_max_output_tokens, "llm_node")
        } else if llm_follows_external_max_output_tokens(&node.config) {
            match external_max_output_tokens(variable_pool) {
                Some(max_output_tokens) => {
                    parameters.insert("max_output_tokens".to_string(), json!(max_output_tokens));
                    (Some(max_output_tokens), "external_request")
                }
                None => (None, "provider_default"),
            }
        } else {
            (None, "provider_default")
        };

    Ok(ResolvedLlmModelParameters {
        values: parameters,
        effective_max_output_tokens,
        max_output_tokens_source,
    })
}

fn legacy_max_tokens_field(config: &Value) -> Option<&'static str> {
    if config.get("max_tokens").is_some() {
        return Some("max_tokens");
    }
    config
        .get("llm_parameters")
        .and_then(Value::as_object)
        .and_then(|parameters| parameters.get("items"))
        .and_then(Value::as_object)
        .and_then(|items| {
            items
                .contains_key("max_tokens")
                .then_some("llm_parameters.items.max_tokens")
        })
}

fn enabled_parameter(item: &Value) -> Option<&Value> {
    (item.get("enabled") == Some(&Value::Bool(true))).then(|| &item["value"])
}

// Only lift Chat function declarations. Native provider parameters (e.g. a
// Responses built-in) must keep their protocol-specific representation.
pub(super) fn configured_chat_parameter_tools(config: &Value) -> Option<Vec<Value>> {
    let value = enabled_parameter(config.pointer("/llm_parameters/items/tools")?)?;
    chat_parameter_tools(value).map(std::borrow::Cow::into_owned)
}

fn chat_parameter_tools(value: &Value) -> Option<std::borrow::Cow<'_, [Value]>> {
    use std::borrow::Cow;
    let tools: Cow<'_, [Value]> = match value {
        Value::Array(tools) => Cow::Borrowed(tools),
        Value::String(text) => Cow::Owned(serde_json::from_str(text).ok()?),
        _ => return None,
    };
    tools
        .iter()
        .all(|tool| {
            tool["type"] == "function"
                && tool["function"]["name"]
                    .as_str()
                    .is_some_and(|name| !name.trim().is_empty())
        })
        .then_some(tools)
}

pub(super) fn build_configured_model_parameters(config: &Value) -> BTreeMap<String, Value> {
    if let Some(items) = config
        .get("llm_parameters")
        .and_then(Value::as_object)
        .and_then(|value| value.get("items"))
        .and_then(Value::as_object)
    {
        return items
            .iter()
            .filter_map(|(key, item)| {
                let value = enabled_parameter(item)?;
                // The primary catalog now owns these declarations, including
                // when filtering or a later pipeline stage empties that list.
                if key == "tools" && chat_parameter_tools(value).is_some() {
                    return None;
                }
                Some((key.clone(), value.clone()))
            })
            .collect();
    }

    [
        "temperature",
        "top_p",
        "presence_penalty",
        "frequency_penalty",
        "max_output_tokens",
        "seed",
        "reasoning_effort",
        "reasoning",
        "transport_preference",
        "responses_transport_policy",
        "use_responses_websocket",
    ]
    .into_iter()
    .filter_map(|key| {
        config
            .get(key)
            .cloned()
            .map(|value| (key.to_string(), value))
    })
    .collect()
}

pub(super) fn llm_follows_external_reasoning(config: &Value) -> bool {
    config
        .get("external_reasoning_policy")
        .and_then(|value| value.get("follow_external_reasoning"))
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

pub(super) fn llm_follows_external_max_output_tokens(config: &Value) -> bool {
    config
        .get("external_model_parameter_policy")
        .and_then(|value| value.get("follow_external_max_output_tokens"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

fn external_max_output_tokens(variable_pool: &Map<String, Value>) -> Option<u64> {
    variable_pool
        .get("sys")
        .and_then(|value| value.get("model_parameters"))
        .and_then(|value| value.get("max_output_tokens"))
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
}

fn external_requested_context_window(variable_pool: &Map<String, Value>) -> Option<u64> {
    variable_pool
        .get("sys")
        .and_then(|value| value.get("model_parameters"))
        .and_then(|value| value.get("requested_context_window"))
        .and_then(Value::as_u64)
        .filter(|value| *value > 0)
}

fn parameter_u64(value: &Value) -> Option<u64> {
    match value {
        Value::Number(number) => number.as_u64(),
        Value::String(text) => text.trim().parse().ok(),
        _ => None,
    }
}

fn external_reasoning(variable_pool: &Map<String, Value>) -> Option<Value> {
    let reasoning = variable_pool
        .get("sys")?
        .get("model_parameters")?
        .get("reasoning")?
        .as_object()?;
    // Keep the host contract provider-neutral. Native fields belong to the plugin.
    let mut canonical = ["mode", "effort", "budget_tokens"]
        .into_iter()
        .filter_map(|key| reasoning.get(key).cloned().map(|v| (key.to_string(), v)))
        .collect::<Map<_, _>>();
    if !canonical.contains_key("mode") {
        if let Some(enabled) = reasoning.get("enabled").and_then(Value::as_bool) {
            canonical.insert(
                "mode".into(),
                json!(if enabled { "enabled" } else { "disabled" }),
            );
        }
    }
    (!canonical.is_empty()).then_some(Value::Object(canonical))
}
