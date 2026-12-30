//! Resolve node-owned and client-owned declarations before provider dispatch.
use super::*;

fn first_tool_catalog<'a>(
    sources: impl IntoIterator<Item = Option<&'a Value>>,
) -> Option<Vec<Value>> {
    sources
        .into_iter()
        .flatten()
        .filter_map(Value::as_array)
        .find(|tools| !tools.is_empty())
        .map(|tools| provider_tool_payloads(tools))
}

fn primary_node_tools(config: &Value) -> Option<Vec<Value>> {
    first_tool_catalog([config.get("tools"), config.pointer("/compatibility/tools")])
}

/// Node-owned declarations in legacy precedence order, without client or run mounts.
pub(super) fn configured_node_provider_tools(config: &Value) -> Vec<Value> {
    primary_node_tools(config)
        .or_else(|| configured_chat_parameter_tools(config))
        .unwrap_or_default()
}

/// A choice without a replacement list may refer only to tools already owned
/// by the run or configured on this node. An unqualified name is not authority
/// for an internal registration or another namespace. None means `required`.
pub fn inherited_chat_choice_allowed(
    plan: &CompiledPlan,
    node: &CompiledNode,
    pool: &Map<String, Value>,
    name: Option<&str>,
) -> bool {
    if visible_internal_llm_tool_blocks_external_tools(pool)
        || claude_code_control_run_blocks_tools(&Map::new(), pool)
    {
        return false;
    }
    let mounted = run_level_provider_tools(plan, pool);
    let configured = configured_node_provider_tools(&node.config);
    let mut candidates = mounted
        .iter()
        .chain(&configured)
        .filter_map(unscoped_tool_name);
    match name {
        None => candidates.next().is_some(),
        Some(name) => {
            candidates
                .filter(|candidate| candidate == name)
                .take(2)
                .count()
                == 1
        }
    }
}

pub(super) fn external_provider_tools(
    node: &CompiledNode,
    resolved_inputs: &Map<String, Value>,
    rendered_templates: &Map<String, Value>,
    variable_pool: &Map<String, Value>,
    runtime_context: &ExecutionRuntimeContext,
) -> Vec<Value> {
    if visible_internal_llm_tool_blocks_external_tools(variable_pool) {
        return Vec::new();
    }

    let policy = explicit_chat_tool_policy(variable_pool);
    let mounted = &runtime_context.tools;
    if policy.is_some_and(|p| p["replace_client_tools"] == true) {
        // Rendered inputs and upstream aliases may still mirror the revoked list.
        let configured = configured_node_provider_tools(&node.config);
        return if configured.is_empty() {
            mounted.clone()
        } else {
            merge_external_provider_tools(configured, mounted)
        };
    }

    // On initial Chat input the same client catalog can appear in bindings
    // and start payloads. A mirror must not mask a node-owned declaration.
    let independent = |tools: &Vec<Value>| policy.is_none() || tools != mounted;
    let primary = first_tool_catalog([
        rendered_templates.get("tools"),
        resolved_inputs.get("tools"),
        resolved_inputs
            .get("compatibility")
            .and_then(|value| value.get("tools")),
    ])
    .filter(independent)
    .or_else(|| primary_node_tools(&node.config))
    .or_else(|| {
        node.dependency_node_ids
            .iter()
            .filter_map(|node_id| variable_pool.get(node_id))
            .find_map(|payload| {
                first_tool_catalog([
                    payload.pointer("/compatibility/tools"),
                    payload.get("tools"),
                ])
            })
            .filter(independent)
    });
    // Without client policy, parameter tools historically filled only an empty catalog.
    let configured = primary.or_else(|| {
        if policy.is_some() || mounted.is_empty() {
            configured_chat_parameter_tools(&node.config)
        } else {
            None
        }
    });
    match configured {
        Some(tools) if !tools.is_empty() => merge_external_provider_tools(tools, mounted),
        _ => mounted.clone(),
    }
}
