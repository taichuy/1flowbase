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
pub(in crate::execution_engine) fn configured_node_provider_tools(config: &Value) -> Vec<Value> {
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
    validate_choice(
        plan,
        node,
        pool,
        &configured_node_provider_tools(&node.config),
        &run_level_provider_tools(plan, pool),
        name.map_or(ForcedChoice::Required, ForcedChoice::Named),
    )
    .is_ok()
}

enum ForcedChoice<'a> {
    Required,
    Named(&'a str),
}

fn forced_choice(policy: &Value) -> Result<Option<ForcedChoice<'_>>, &'static str> {
    let choice = &policy["tool_choice"];
    match choice["type"].as_str() {
        Some("tool") => Ok(Some(ForcedChoice::Named(
            choice["name"].as_str().ok_or("tool_choice")?,
        ))),
        Some("required") => Ok(Some(ForcedChoice::Required)),
        _ => Ok(None),
    }
}

/// Chat names are unqualified. Check the source catalogs, not the names after
/// merge: a suffix is a transport detail, never authority to select another T.
fn validate_choice(
    plan: &CompiledPlan,
    node: &CompiledNode,
    pool: &Map<String, Value>,
    configured: &[Value],
    mounted: &[Value],
    choice: ForcedChoice<'_>,
) -> Result<(), &'static str> {
    if visible_internal_llm_tool_blocks_external_tools(pool)
        || claude_code_control_run_blocks_tools(&Map::new(), pool)
    {
        return Err("tool_choice");
    }
    let internal = frozen_runtime_internal_provider_names(plan, pool);
    let visible = visible_internal_llm_provider_tools(node);
    let reserved = |candidate: &str| {
        internal.contains(candidate)
            || visible
                .iter()
                .filter_map(unscoped_tool_name)
                .any(|n| n == candidate)
    };
    // Preserve the existing whole-catalog mirror rule, not a name-only dedup.
    let configured = if configured == mounted {
        &[][..]
    } else {
        configured
    };
    let mut candidates = mounted
        .iter()
        .chain(configured)
        .filter_map(unscoped_tool_name);
    match choice {
        ForcedChoice::Named(name) => {
            let mut matches = candidates.filter(|candidate| candidate == name);
            if matches.next().is_none() {
                return Err("tool_choice");
            }
            if matches.next().is_some() || reserved(name) {
                return Err("ambiguous_tool_choice");
            }
            Ok(())
        }
        ForcedChoice::Required if candidates.any(|candidate| !reserved(&candidate)) => Ok(()),
        ForcedChoice::Required => Err("tool_choice"),
    }
}

/// Validate against the waiting scope without changing its tools or receipts.
/// A replacement is authoritative even when empty; a choice alone inherits.
pub fn validate_chat_callback_choice(
    plan: &CompiledPlan,
    node: &CompiledNode,
    pool: &Map<String, Value>,
    policy: &Value,
) -> Result<(), &'static str> {
    let Some(choice) = forced_choice(policy)? else {
        return Ok(());
    };
    let mounted = match policy.get("tools") {
        Some(tools) => provider_tool_payloads(tools.as_array().ok_or("tools")?),
        None => run_level_provider_tools(plan, pool),
    };
    validate_choice(
        plan,
        node,
        pool,
        &configured_node_provider_tools(&node.config),
        &mounted,
        choice,
    )
}

pub(in crate::execution_engine) fn validate_chat_dispatch_choice(
    plan: &CompiledPlan,
    node: &CompiledNode,
    resolved_inputs: &Map<String, Value>,
    rendered_templates: &Map<String, Value>,
    pool: &Map<String, Value>,
    runtime: &ExecutionRuntimeContext,
) -> Result<(), &'static str> {
    let Some(policy) = explicit_chat_tool_policy(pool) else {
        return Ok(());
    };
    let Some(choice) = forced_choice(policy)? else {
        return Ok(());
    };
    let configured = node_catalog(node, resolved_inputs, rendered_templates, pool, runtime);
    validate_choice(plan, node, pool, &configured, &runtime.tools, choice)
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

    let configured = node_catalog(
        node,
        resolved_inputs,
        rendered_templates,
        variable_pool,
        runtime_context,
    );
    if configured.is_empty() {
        runtime_context.tools.clone()
    } else {
        merge_external_provider_tools(configured, &runtime_context.tools)
    }
}

fn node_catalog(
    node: &CompiledNode,
    resolved_inputs: &Map<String, Value>,
    rendered_templates: &Map<String, Value>,
    variable_pool: &Map<String, Value>,
    runtime_context: &ExecutionRuntimeContext,
) -> Vec<Value> {
    let policy = explicit_chat_tool_policy(variable_pool);
    let mounted = &runtime_context.tools;
    if policy.is_some_and(|p| p["replace_client_tools"] == true) {
        // Rendered inputs and upstream aliases may still mirror the revoked list.
        return configured_node_provider_tools(&node.config);
    }

    // On initial Chat input the same client catalog can appear in bindings
    // and start payloads. A mirror must not mask a node-owned declaration.
    // Start aliases may also contain materialized internal registrations.
    // They are mounted separately by provider_tools from their active owner.
    let internal = runtime_context
        .frozen_internal_names()
        .collect::<HashSet<_>>();
    let independent = |tools: &Vec<Value>| {
        if policy.is_none() {
            return true;
        }
        if internal.is_empty() {
            return tools != mounted;
        }
        let mut external = tools
            .iter()
            .filter(|tool| {
                unscoped_tool_name(tool).is_none_or(|name| !internal.contains(name.as_str()))
            })
            .peekable();
        external.peek().is_some() && !external.eq(mounted)
    };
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
    primary
        .or_else(|| {
            if policy.is_some() || mounted.is_empty() {
                configured_chat_parameter_tools(&node.config)
            } else {
                None
            }
        })
        .unwrap_or_default()
}
