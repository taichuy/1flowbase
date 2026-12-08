use anyhow::Result;
use control_plane_contracts::ports::{
    RestoreRunArchiveBatchInput, RestoreRunArchiveBatchResult, RestoredRunFinalUpdate,
};
use control_plane_contracts::ControlPlaneContractError as ControlPlaneError;
use sqlx::PgPool;
use uuid::Uuid;

use super::restore_context_records::{
    insert_canonical_contents_from_archive, insert_context_projections_from_archive,
    insert_invocation_context_bindings_from_archive, insert_recovery_history_from_archive,
};
use super::restore_records::{
    archive_json_string, archive_required_string, insert_capability_invocations_from_archive,
    insert_import_mapping, insert_model_failover_attempts_from_archive,
    insert_resume_claims_from_archive, insert_runtime_event_from_archive,
    insert_runtime_items_from_archive, insert_runtime_spans_from_archive,
    insert_usage_ledger_from_archive, link_model_failover_attempt_usage_from_archive,
    parse_archive_time, parse_flow_run_status, parse_optional_archive_time, preassign_archive_ids,
};
use super::ArchiveRestoreIdMaps;

pub(super) async fn restore_run_archive_entries(
    pool: &PgPool,
    input: &RestoreRunArchiveBatchInput,
) -> Result<RestoreRunArchiveBatchResult> {
    let mut run_mappings = Vec::with_capacity(input.entries.len());
    let mut final_run_updates = Vec::with_capacity(input.entries.len());
    let mut tx = pool.begin().await?;

    let mut hashes = std::collections::BTreeSet::new();
    for entry in &input.entries {
        for content in &entry.canonical_contents {
            hashes.insert(archive_required_string(
                content,
                "content_hash",
                "canonical_content_hash",
            )?);
        }
        let mut plan =
            |v: &serde_json::Value| crate::PgControlPlaneStore::plan_merkle_hashes(v, &mut hashes);
        plan(&entry.flow_run.input_payload)?;
        for n in &entry.node_runs {
            plan(&n.input_payload)?;
            plan(&n.output_payload)?;
            if let Some(v) = &n.error_payload {
                plan(v)?;
            }
            plan(&n.debug_payload)?;
        }
        for t in &entry.callback_tasks {
            plan(&t.request_payload)?;
            if let Some(v) = &t.response_payload {
                plan(v)?;
            }
        }
        for e in &entry.runtime_events {
            if e["event_type"] == "provider_output_item_done" {
                plan(&e["payload"])?;
            }
        }
        for c in &entry.resume_claims {
            plan(&c["request_payload"])?;
        }
    }
    crate::PgControlPlaneStore::lock_merkle_hashes(&mut tx, input.application_id, hashes).await?;
    for entry in &input.entries {
        let source_run_id = Uuid::parse_str(&entry.source_run_id)
            .map_err(|_| ControlPlaneError::InvalidInput("source_run_id"))?;
        let target_run_id = Uuid::now_v7();
        let source_flow_run = &entry.flow_run;
        let flow_schema_version = entry
            .compiled_plan
            .as_ref()
            .and_then(|value| value.get("schema_version"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("1flowbase.flow/v2");
        let document_hash = entry
            .flow_run_fact
            .get("document_hash")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("imported-run-archive");
        let compiled_plan_payload = entry
            .compiled_plan
            .as_ref()
            .and_then(|value| value.get("plan").cloned())
            .unwrap_or_else(|| serde_json::json!({}));

        let compiled_plan_id = match sqlx::query_scalar::<_, Uuid>(
            "select id from flow_compiled_plans where flow_draft_id = $1",
        )
        .bind(input.flow_draft_id)
        .fetch_optional(&mut *tx)
        .await?
        {
            Some(existing_id) => existing_id,
            None => {
                let compiled_plan_id = Uuid::now_v7();
                sqlx::query(
                    r#"
                    insert into flow_compiled_plans (
                        id, flow_id, flow_draft_id, schema_version, document_hash,
                        document_updated_at, plan, scope_id, created_by, updated_by
                    ) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $9)
                    "#,
                )
                .bind(compiled_plan_id)
                .bind(input.flow_id)
                .bind(input.flow_draft_id)
                .bind(flow_schema_version)
                .bind(document_hash)
                .bind(input.flow_draft_updated_at)
                .bind(compiled_plan_payload)
                .bind(input.workspace_id)
                .bind(input.actor_user_id)
                .execute(&mut *tx)
                .await?;
                compiled_plan_id
            }
        };

        sqlx::query(
            r#"
            insert into flow_runs (
                id, application_id, flow_id, flow_draft_id, compiled_plan_id,
                debug_session_id, flow_schema_version, document_hash, run_mode, target_node_id,
                title, status, input_payload, output_payload, error_payload, created_by,
                api_key_id, publication_version_id, external_user, external_conversation_id,
                external_trace_id, compatibility_mode, idempotency_key, started_at, finished_at,
                created_at, updated_at, scope_id, import_job_id, import_source_run_id
            ) values (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                $11, 'running', $12, '{}'::jsonb, null, $13, null, null,
                $14, $15, $16, $17, null, $18, null, $19, $19, $20, $21, $22
            )
            "#,
        )
        .bind(target_run_id)
        .bind(input.application_id)
        .bind(input.flow_id)
        .bind(input.flow_draft_id)
        .bind(compiled_plan_id)
        .bind(format!("imported:{}:{source_run_id}", input.job_id))
        .bind(flow_schema_version)
        .bind(document_hash)
        .bind(source_flow_run.run_mode.as_str())
        .bind(source_flow_run.target_node_id.as_deref())
        .bind(&source_flow_run.title)
        .bind(serde_json::json!({}))
        .bind(input.actor_user_id)
        .bind(archive_json_string(&entry.flow_run_fact, "external_user"))
        .bind(archive_json_string(
            &entry.flow_run_fact,
            "external_conversation_id",
        ))
        .bind(archive_json_string(
            &entry.flow_run_fact,
            "external_trace_id",
        ))
        .bind(archive_json_string(
            &entry.flow_run_fact,
            "compatibility_mode",
        ))
        .bind(parse_archive_time(&source_flow_run.started_at)?)
        .bind(parse_archive_time(&source_flow_run.created_at)?)
        .bind(input.workspace_id)
        .bind(input.job_id)
        .bind(source_run_id.to_string())
        .execute(&mut *tx)
        .await?;

        let input_packet = crate::PgControlPlaneStore::run_json_parameter(
            &mut tx,
            target_run_id,
            "input_payload",
            &source_flow_run.input_payload,
        )
        .await?;
        sqlx::query("update flow_runs set input_payload=$2::jsonb->0,raw_json_payloads=jsonb_strip_nulls(jsonb_build_object('input_payload',$2::jsonb->1)) where id=$1").bind(target_run_id).bind(input_packet).execute(&mut *tx).await?;

        let mut id_maps = ArchiveRestoreIdMaps {
            runtime_spans: preassign_archive_ids(&entry.runtime_spans, "runtime_span_id")?,
            runtime_events: preassign_archive_ids(&entry.runtime_events, "runtime_event_id")?,
            runtime_items: preassign_archive_ids(&entry.runtime_items, "runtime_item_id")?,
            usage_ledger: preassign_archive_ids(&entry.usage_ledger, "usage_ledger_id")?,
            model_failover_attempts: preassign_archive_ids(
                &entry.model_failover_attempts,
                "model_failover_attempt_id",
            )?,
            context_projections: preassign_archive_ids(
                &entry.context_projections,
                "context_projection_id",
            )?,
            canonical_contents: preassign_archive_ids(
                &entry.canonical_contents,
                "canonical_content_id",
            )?,
            ..Default::default()
        };

        for node in &entry.node_runs {
            let source_node_run_id = Uuid::parse_str(&node.id)
                .map_err(|_| ControlPlaneError::InvalidInput("node_run_id"))?;
            let target_node_run_id = Uuid::now_v7();
            id_maps
                .node_runs
                .insert(source_node_run_id, target_node_run_id);
            sqlx::query(
                r#"
                insert into node_run_records (
                    id, scope_id, flow_run_id, node_id, node_type, node_alias, status,
                    input_payload, output_payload, error_payload, metrics_payload,
                    debug_payload, started_at, finished_at,raw_json_payloads
                ) values ($1,$2,$3,$4,$5,$6,$7,$8::jsonb->0,$9::jsonb->0,$10::jsonb->0,$11::jsonb->0,$12::jsonb->0,$13,$14,
                    jsonb_strip_nulls(jsonb_build_object('input_payload',$8::jsonb->1,'output_payload',$9::jsonb->1,'error_payload',$10::jsonb->1,'metrics_payload',$11::jsonb->1,'debug_payload',$12::jsonb->1)))
                "#,
            )
            .bind(target_node_run_id)
            .bind(input.workspace_id)
            .bind(target_run_id)
            .bind(&node.node_id)
            .bind(&node.node_type)
            .bind(&node.node_alias)
            .bind(&node.status)
            .bind(crate::PgControlPlaneStore::run_json_parameter(&mut tx,target_run_id,"input_payload",&node.input_payload).await?)
            .bind(crate::PgControlPlaneStore::run_json_parameter(&mut tx,target_run_id,"output_payload",&node.output_payload).await?)
            .bind(crate::PgControlPlaneStore::run_json_parameter(&mut tx,target_run_id,"error_payload",&node.error_payload).await?)
            .bind(crate::orchestration_runtime_repository::lossless_json_value(&node.metrics_payload))
            .bind(crate::PgControlPlaneStore::run_json_parameter(&mut tx,target_run_id,"debug_payload",&node.debug_payload).await?)
            .bind(parse_archive_time(&node.started_at)?)
            .bind(parse_optional_archive_time(node.finished_at.as_deref())?)
            .execute(&mut *tx)
            .await?;
            insert_import_mapping(
                &mut tx,
                input.job_id,
                "node_run",
                &source_node_run_id.to_string(),
                target_node_run_id,
            )
            .await?;
        }

        for event in &entry.events {
            let source_event_id = Uuid::parse_str(&event.id)
                .map_err(|_| ControlPlaneError::InvalidInput("run_event_id"))?;
            let target_event_id = Uuid::now_v7();
            let target_node_run_id = event
                .node_run_id
                .as_deref()
                .and_then(|value| Uuid::parse_str(value).ok())
                .and_then(|source_id| id_maps.node_runs.get(&source_id).copied());
            sqlx::query(
                r#"
                insert into flow_run_events (
                    id, scope_id, flow_run_id, node_run_id, sequence, event_type, payload, created_at
                ) values ($1, $2, $3, $4, $5, $6, $7, $8)
                "#,
            )
            .bind(target_event_id)
            .bind(input.workspace_id)
            .bind(target_run_id)
            .bind(target_node_run_id)
            .bind(event.sequence)
            .bind(&event.event_type)
            .bind(&event.payload)
            .bind(parse_archive_time(&event.created_at)?)
            .execute(&mut *tx)
            .await?;
            insert_import_mapping(
                &mut tx,
                input.job_id,
                "run_event",
                &source_event_id.to_string(),
                target_event_id,
            )
            .await?;
        }

        for checkpoint in &entry.checkpoints {
            let source_checkpoint_id = Uuid::parse_str(&checkpoint.id)
                .map_err(|_| ControlPlaneError::InvalidInput("checkpoint_id"))?;
            let target_checkpoint_id = Uuid::now_v7();
            id_maps
                .checkpoints
                .insert(source_checkpoint_id, target_checkpoint_id);
            let target_node_run_id = checkpoint
                .node_run_id
                .as_deref()
                .and_then(|value| Uuid::parse_str(value).ok())
                .and_then(|source_id| id_maps.node_runs.get(&source_id).copied());
            let mut locator_payload = checkpoint.locator_payload.clone();
            if let Some(source_context_id) = locator_payload
                .get("context_version_id")
                .and_then(serde_json::Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            {
                if let Some(target_context_id) = id_maps.context_projections.get(&source_context_id)
                {
                    locator_payload["context_version_id"] = serde_json::json!(target_context_id);
                }
            }
            let mut variable_snapshot = checkpoint.variable_snapshot.clone();
            if let Some(source_context_id) = variable_snapshot
                .pointer("/__runtime_recovery_context/context_version_id")
                .and_then(serde_json::Value::as_str)
                .and_then(|value| Uuid::parse_str(value).ok())
            {
                if let Some(target_context_id) = id_maps.context_projections.get(&source_context_id)
                {
                    variable_snapshot["__runtime_recovery_context"]["context_version_id"] =
                        serde_json::json!(target_context_id);
                }
            }
            sqlx::query(
                r#"
                insert into flow_run_checkpoints (
                    id, scope_id, flow_run_id, node_run_id, status, reason,
                    locator_payload, variable_snapshot, external_ref_payload, created_at
                ) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10)
                "#,
            )
            .bind(target_checkpoint_id)
            .bind(input.workspace_id)
            .bind(target_run_id)
            .bind(target_node_run_id)
            .bind(&checkpoint.status)
            .bind(&checkpoint.reason)
            .bind(&locator_payload)
            .bind(&variable_snapshot)
            .bind(&checkpoint.external_ref_payload)
            .bind(parse_archive_time(&checkpoint.created_at)?)
            .execute(&mut *tx)
            .await?;
            insert_import_mapping(
                &mut tx,
                input.job_id,
                "checkpoint",
                &source_checkpoint_id.to_string(),
                target_checkpoint_id,
            )
            .await?;
        }

        for task in &entry.callback_tasks {
            let source_task_id = Uuid::parse_str(&task.id)
                .map_err(|_| ControlPlaneError::InvalidInput("callback_task_id"))?;
            let target_task_id = Uuid::now_v7();
            id_maps
                .callback_tasks
                .insert(source_task_id, target_task_id);
            let source_node_id = Uuid::parse_str(&task.node_run_id)
                .map_err(|_| ControlPlaneError::InvalidInput("callback_task_node_run_id"))?;
            let target_node_run_id = id_maps
                .node_runs
                .get(&source_node_id)
                .copied()
                .ok_or(ControlPlaneError::InvalidInput("callback_task_node_run_id"))?;
            sqlx::query(
                r#"
                insert into flow_run_callback_tasks (
                    id, scope_id, flow_run_id, node_run_id, callback_kind, status,
                    request_payload, response_payload, external_ref_payload, created_at, completed_at,raw_json_payloads
                ) values ($1,$2,$3,$4,$5,$6,$7::jsonb->0,$8::jsonb->0,$9::jsonb->0,$10,$11,
                    jsonb_strip_nulls(jsonb_build_object('request_payload',$7::jsonb->1,'response_payload',$8::jsonb->1,'external_ref_payload',$9::jsonb->1)))
                "#,
            )
            .bind(target_task_id)
            .bind(input.workspace_id)
            .bind(target_run_id)
            .bind(target_node_run_id)
            .bind(&task.callback_kind)
            .bind(&task.status)
            .bind(crate::PgControlPlaneStore::run_json_parameter(&mut tx,target_run_id,"callback_request",&task.request_payload).await?)
            .bind(crate::PgControlPlaneStore::run_json_parameter(&mut tx,target_run_id,"callback_response",&task.response_payload).await?)
            .bind(task.external_ref_payload.as_ref().map(crate::orchestration_runtime_repository::lossless_json_value))
            .bind(parse_archive_time(&task.created_at)?)
            .bind(parse_optional_archive_time(task.completed_at.as_deref())?)
            .execute(&mut *tx)
            .await?;
            insert_import_mapping(
                &mut tx,
                input.job_id,
                "callback_task",
                &source_task_id.to_string(),
                target_task_id,
            )
            .await?;
        }

        insert_runtime_spans_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            target_run_id,
            &id_maps,
            &entry.runtime_spans,
        )
        .await?;
        insert_model_failover_attempts_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            target_run_id,
            &id_maps,
            &entry.model_failover_attempts,
        )
        .await?;
        for usage in &entry.usage_ledger {
            insert_usage_ledger_from_archive(
                &mut tx,
                input.job_id,
                input.workspace_id,
                target_run_id,
                &id_maps,
                usage,
            )
            .await?;
        }
        link_model_failover_attempt_usage_from_archive(
            &mut tx,
            &id_maps,
            &entry.model_failover_attempts,
        )
        .await?;
        for runtime_event in &entry.runtime_events {
            insert_runtime_event_from_archive(
                &mut tx,
                input.job_id,
                input.workspace_id,
                target_run_id,
                &id_maps,
                runtime_event,
            )
            .await?;
        }
        insert_runtime_items_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            target_run_id,
            &id_maps,
            &entry.runtime_items,
        )
        .await?;
        insert_canonical_contents_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            input.application_id,
            &mut id_maps,
            &entry.canonical_contents,
        )
        .await?;
        insert_context_projections_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            input.application_id,
            target_run_id,
            &id_maps,
            &entry.context_projections,
        )
        .await?;
        insert_invocation_context_bindings_from_archive(
            &mut tx,
            input.workspace_id,
            input.application_id,
            target_run_id,
            &id_maps,
            &entry.invocation_context_bindings,
        )
        .await?;
        insert_recovery_history_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            input.application_id,
            target_run_id,
            &id_maps,
            &entry.recovery_history,
        )
        .await?;
        insert_resume_claims_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            input.application_id,
            target_run_id,
            &id_maps,
            &entry.resume_claims,
        )
        .await?;
        insert_capability_invocations_from_archive(
            &mut tx,
            input.job_id,
            input.workspace_id,
            target_run_id,
            &id_maps,
            &entry.capability_invocations,
        )
        .await?;

        insert_import_mapping(
            &mut tx,
            input.job_id,
            "flow_run",
            &source_run_id.to_string(),
            target_run_id,
        )
        .await?;
        run_mappings.push((source_run_id.to_string(), target_run_id));
        final_run_updates.push(RestoredRunFinalUpdate {
            target_run_id,
            status: parse_flow_run_status(&source_flow_run.status)?,
            input_payload: source_flow_run.input_payload.clone(),
            output_payload: source_flow_run.output_payload.clone(),
            error_payload: source_flow_run.error_payload.clone(),
            finished_at: parse_optional_archive_time(source_flow_run.finished_at.as_deref())?,
        });
    }

    tx.commit().await?;
    Ok(RestoreRunArchiveBatchResult {
        run_mappings,
        final_run_updates,
    })
}
