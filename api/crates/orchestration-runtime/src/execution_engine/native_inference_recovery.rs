//! Re-enter one proven failed inference; never traverse the workflow prefix again.
use super::*;

/// Restore the *already consumed* callback into its own frame. This is a pure
/// checkpoint transformation, with no callback reservation or tool dispatch.
pub fn restore_semantic_recovery_input(
    snapshot: &mut CheckpointSnapshot,
    node_id: &str,
    execution_id: Option<uuid::Uuid>,
    accepted: &Value,
) -> Result<()> {
    let pool = match (&mut snapshot.container_state, execution_id) {
        (Some(state), Some(id))
            if !state
                .root_nodes
                .values()
                .any(|n| n.identity.execution_id == id) =>
        {
            &mut state
                .frames
                .values_mut()
                .flat_map(|frame| frame.rounds.values_mut())
                .find(|round| {
                    round
                        .nodes
                        .get(node_id)
                        .is_some_and(|n| n.identity.execution_id == id)
                })
                .ok_or_else(|| anyhow!("semantic_recovery_scope_missing"))?
                .variable_pool
        }
        _ => &mut snapshot.variable_pool,
    };
    let state = pending_llm_tool_callback_state(pool, node_id)
        .ok_or_else(|| anyhow!("semantic_recovery_checkpoint_missing"))?;
    if state
        .get("semantic_replay_digest")
        .and_then(Value::as_str)
        .is_none()
        || state.contains_key("delta_messages")
        || accepted.get("responses_continuation").is_none()
    {
        bail!("semantic_recovery_checkpoint_unverified");
    }
    append_llm_tool_result_messages(pool, node_id, accepted)?;
    pool.get_mut(node_id)
        .and_then(|node| node.get_mut(LLM_TOOL_CALLBACK_STATE_KEY))
        .ok_or_else(|| anyhow!("semantic_recovery_checkpoint_missing"))?["semantic_rebuild"] =
        json!(true);
    Ok(())
}

/// Opaque requests already carry their outputs. Semantic recovery needs the sealed transcript.
pub(super) fn prepare_recovery_pool(pool: &mut Map<String, Value>, node_id: &str) -> Result<()> {
    if pool
        .get("sys")
        .and_then(|sys| sys.pointer("/native_inference_recovery/semantic_rebuild"))
        == Some(&Value::Bool(true))
    {
        if pending_llm_tool_callback_state(pool, node_id).and_then(|s| s.get("semantic_rebuild"))
            != Some(&Value::Bool(true))
        {
            bail!("semantic_recovery_checkpoint_missing");
        }
    } else {
        pool.remove(node_id);
    }
    Ok(())
}

/// Validates the complete possible tail, including error edges, before any invocation.
pub fn validate_native_inference_recovery_scope(plan: &CompiledPlan, node_id: &str) -> Result<()> {
    if let Some(node) = plan
        .nodes
        .get(node_id)
        .filter(|node| node.container_id.is_some())
    {
        if node.node_type != "llm" || node.llm_runtime.is_none() {
            bail!("native_recovery_scope_unsupported");
        }
        let mut visited = BTreeSet::new();
        let mut owner = node.container_id.as_deref();
        while let Some(id) = owner {
            if !visited.insert(id) {
                bail!("native_recovery_scope_invalid");
            }
            let parent = plan
                .nodes
                .get(id)
                .ok_or_else(|| anyhow!("native_recovery_scope_invalid"))?;
            crate::container_contract::ContainerConfig::from_node(parent)?;
            owner = parent.container_id.as_deref();
        }
        return Ok(());
    }
    recovery_scope(plan, node_id).map(|_| ())
}

struct RecoveryScope<'a> {
    node_ids: BTreeSet<String>,
    positions: BTreeMap<&'a str, usize>,
}

fn recovery_scope<'a>(plan: &'a CompiledPlan, node_id: &str) -> Result<RecoveryScope<'a>> {
    let selected = plan
        .nodes
        .get(node_id)
        .ok_or_else(|| anyhow!("native_recovery_node_missing"))?;
    if selected.node_type != "llm"
        || selected.llm_runtime.is_none()
        || selected.container_id.is_some()
        || !visible_internal_llm_tool_target_node_ids(plan).is_empty()
    {
        return Err(anyhow!("native_recovery_scope_unsupported"));
    }
    let positions: std::collections::BTreeMap<_, _> = plan
        .topological_order
        .iter()
        .enumerate()
        .map(|(index, id)| (id.as_str(), index))
        .collect();
    if positions.len() != plan.topological_order.len() || !positions.contains_key(node_id) {
        return Err(anyhow!("native_recovery_scope_invalid"));
    }
    let edge_index = CompiledEdgeIndex::new(&plan.edges);
    let mut visited = BTreeSet::new();
    let mut pending = vec![node_id.to_string()];
    while let Some(id) = pending.pop() {
        if !visited.insert(id.clone()) {
            continue;
        }
        let node = plan
            .nodes
            .get(&id)
            .ok_or_else(|| anyhow!("native_recovery_node_missing"))?;
        if id != node_id
            && (!matches!(node.node_type.as_str(), "answer" | "variable_aggregator")
                || node.plugin_runtime.is_some()
                || node.code_runtime.is_some()
                || node.container_id.is_some())
        {
            return Err(anyhow!("native_recovery_scope_unsupported"));
        }
        let targets: Vec<&str> = if plan.edges.is_empty() {
            node.downstream_node_ids
                .iter()
                .map(String::as_str)
                .collect()
        } else {
            edge_index
                .outgoing(&id)
                .map(|edge| edge.target.as_str())
                .collect()
        };
        for target in targets {
            if positions
                .get(target)
                .zip(positions.get(id.as_str()))
                .is_none_or(|(target_index, index)| target_index <= index)
            {
                return Err(anyhow!("native_recovery_scope_invalid"));
            }
            pending.push(target.to_string());
        }
    }
    Ok(RecoveryScope {
        node_ids: visited,
        positions,
    })
}

pub async fn recover_native_inference_with_runtime_context_and_lifecycle<I>(
    plan: &CompiledPlan,
    checkpoint: &CheckpointSnapshot,
    node_id: &str,
    runtime_context: ExecutionRuntimeContext,
    invoker: &I,
    lifecycle: &dyn ExecutionLifecycle,
) -> Result<FlowDebugExecutionOutcome>
where
    I: ProviderInvoker + CapabilityInvoker + CodeInvoker + ?Sized,
{
    if checkpoint.container_state.is_some() {
        return container::recover_native_container(
            plan,
            checkpoint,
            node_id,
            &runtime_context,
            invoker,
            lifecycle,
        )
        .await;
    }
    let scope = recovery_scope(plan, node_id)?;
    if plan
        .topological_order
        .get(checkpoint.next_node_index)
        .map(String::as_str)
        != Some(node_id)
        || !checkpoint.active_node_ids.iter().any(|id| id == node_id)
        || has_visible_internal_llm_tool_callback_state(&checkpoint.variable_pool)
    {
        return Err(anyhow!("native_recovery_checkpoint_mismatch"));
    }
    for active in &checkpoint.active_node_ids {
        if scope.positions.get(active.as_str()).is_none_or(|index| {
            *index >= checkpoint.next_node_index && !scope.node_ids.contains(active)
        }) {
            return Err(anyhow!("native_recovery_parallel_scope_unsupported"));
        }
    }
    // Admission-only graph views need not remain in the future during provider I/O.
    drop(scope);
    let mut variables = checkpoint.variable_pool.clone();
    prepare_recovery_pool(&mut variables, node_id)?;
    execute_from(
        plan,
        checkpoint.next_node_index,
        variables,
        Some(BTreeSet::from([node_id.to_owned()])),
        &runtime_context,
        invoker,
        lifecycle,
    )
    .await
}

#[cfg(test)]
#[path = "_tests/native_inference_recovery.rs"]
mod tests;
