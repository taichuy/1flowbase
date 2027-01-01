use crate::ports::OrchestrationRuntimeRepository;
use anyhow::{anyhow, ensure, Result};
use orchestration_runtime::{compiled_plan::CompiledPlan, execution_state::CheckpointSnapshot};
use serde_json::{json, Value};
use uuid::Uuid;

pub(super) async fn load_snapshot<R: OrchestrationRuntimeRepository>(
    repository: &R,
    successor: &domain::FlowRunRecord,
    plan: &mut CompiledPlan,
) -> Result<Option<CheckpointSnapshot>> {
    let Some(grant) = successor
        .input_payload
        .pointer("/sys/native_inference_recovery")
    else {
        return Ok(None);
    };
    let parse_id = |key: &str| -> Result<Uuid> {
        Ok(Uuid::parse_str(grant[key].as_str().ok_or_else(|| {
            anyhow!("native_recovery_grant_invalid")
        })?)?)
    };
    let callback_id = parse_id("callback_task_id")?;
    let failed_id = parse_id("failed_flow_run_id")?;
    let after = grant
        .get("reissue_after")
        .map(|_| parse_id("reissue_after"))
        .transpose()?;
    let key = crate::application_public_api::callback_resume::recovery_key(callback_id, after);
    let node_run_id = parse_id("node_run_id")?;
    let node_id = grant["node_id"]
        .as_str()
        .ok_or_else(|| anyhow!("native_recovery_grant_invalid"))?;
    ensure!(
        successor.run_mode == domain::FlowRunMode::PublishedApiRun
            && successor.idempotency_key.as_deref() == Some(key.as_str())
            && (after.is_none()
                || (grant["semantic_rebuild"] == true && grant["client_reissue"] == true)),
        "native_recovery_grant_invalid"
    );
    let context = repository
        .get_callback_resume_context(successor.application_id, callback_id)
        .await?
        .ok_or_else(|| anyhow!("native_recovery_checkpoint_missing"))?;
    let semantic = grant["semantic_rebuild"] == true;
    // Semantic callbacks finish the waiting node and execute the next inference
    // in a separate node run. Native replay resumes the failed waiting node.
    let expected_status = if semantic {
        domain::NodeRunStatus::Succeeded
    } else {
        domain::NodeRunStatus::Failed
    };
    ensure!(
        context.flow_run.id == failed_id
            && context.flow_run.status == domain::FlowRunStatus::Failed
            && context.flow_run.publication_version_id == successor.publication_version_id
            && context.flow_run.compiled_plan_id == successor.compiled_plan_id
            && context.flow_run.api_key_id == successor.api_key_id
            && context.flow_run.created_by == successor.created_by
            && context.callback_task.status == domain::CallbackTaskStatus::Completed
            && context.callback_task.node_run_id == node_run_id
            && context.waiting_node.id == node_run_id
            && context.waiting_node.status == expected_status
            && context.checkpoint.node_run_id == Some(node_run_id)
            && context.checkpoint.locator_payload["node_id"].as_str() == Some(node_id),
        "native_recovery_checkpoint_mismatch"
    );
    ensure!(
        context
            .flow_run
            .error_payload
            .as_ref()
            .and_then(|error| error.get("native_inference_binding"))
            == grant.get("binding"),
        "native_recovery_configuration_mismatch"
    );
    let mut snapshot =
        crate::orchestration_runtime::persistence::checkpoint_snapshot_from_record_with_context(
            repository,
            &context.checkpoint,
            successor.id,
        )
        .await?;
    let execution_id = super::super::container::waiting_execution_id(
        repository,
        failed_id,
        &snapshot,
        node_id,
        Some(node_run_id),
    )
    .await?;
    if semantic {
        let accepted = context
            .callback_task
            .response_payload
            .as_ref()
            .ok_or_else(|| anyhow!("semantic_recovery_receipt_missing"))?;
        let suffix = accepted
            .pointer("/responses_continuation/ordered_input")
            .and_then(Value::as_array)
            .ok_or_else(|| anyhow!("semantic_recovery_receipt_missing"))?;
        // The public resume context intentionally omits private history.
        let owned = repository
            .get_callback_task(callback_id)
            .await?
            .filter(|task| {
                task.flow_run_id == failed_id
                    && task.node_run_id == node_run_id
                    && task.status == domain::CallbackTaskStatus::Completed
                    && task.response_payload.as_ref() == Some(accepted)
            })
            .ok_or_else(|| anyhow!("semantic_recovery_receipt_missing"))?;
        let prefix = owned
            .request_payload
            .pointer("/responses_round/history")
            .ok_or_else(|| anyhow!("semantic_recovery_history_missing"))?;
        let history =
            crate::application_public_api::compat::openai::history::append_items(prefix, suffix)?;
        ensure!(
            history == grant["history"],
            "semantic_recovery_history_mismatch"
        );
        orchestration_runtime::execution_engine::restore_semantic_recovery_input(
            &mut snapshot,
            node_id,
            execution_id,
            accepted,
        )?;
    } else {
        let metadata = super::super::container::waiting_variable_pool(&snapshot, execution_id)?
            .get(node_id)
            .and_then(|node| node.pointer("/__llm_tool_callback/provider_metadata/native_response"))
            .ok_or_else(|| anyhow!("native_recovery_checkpoint_mismatch"))?;
        ensure!(
            metadata.get("history") == grant.get("history")
                && metadata.get("binding") == grant.get("binding"),
            "native_recovery_checkpoint_mismatch"
        );
    }
    // The predecessor sys/env and every upstream value come from its persisted checkpoint.
    // Only host recovery authorization is overlaid; current mutable environment is never read.
    if !snapshot
        .variable_pool
        .get("sys")
        .is_some_and(Value::is_object)
    {
        snapshot.variable_pool.insert("sys".into(), json!({}));
    }
    let system_variables = snapshot
        .variable_pool
        .get_mut("sys")
        .and_then(Value::as_object_mut)
        .ok_or_else(|| anyhow!("native_recovery_checkpoint_mismatch"))?;
    system_variables.insert("native_inference_recovery".into(), grant.clone());
    let binding = &grant["binding"];
    let text = |key: &str| -> Result<String> {
        binding[key]
            .as_str()
            .filter(|value| !value.is_empty())
            .map(str::to_owned)
            .ok_or_else(|| anyhow!("native_recovery_binding_missing"))
    };
    orchestration_runtime::execution_engine::validate_native_inference_recovery_scope(
        plan, node_id,
    )?;
    let runtime = plan
        .nodes
        .get_mut(node_id)
        .and_then(|node| node.llm_runtime.as_mut())
        .ok_or_else(|| anyhow!("native_recovery_node_missing"))?;
    runtime.provider_instance_id = text("provider_instance_id")?;
    runtime.provider_code = text("provider_code")?;
    runtime.protocol = text("protocol")?;
    runtime.model = text("model")?;
    runtime.routing = None;
    if let Some(execution_id) = execution_id {
        repository
            .fork_container_checkpoint(failed_id, successor.id, execution_id)
            .await?;
        if let Some(state) = snapshot.container_state.as_mut() {
            state.root_variable_pool = snapshot.variable_pool.clone();
        }
    }
    Ok(Some(snapshot))
}
