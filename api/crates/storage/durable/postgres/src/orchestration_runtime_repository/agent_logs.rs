pub(super) mod deletion_jobs;
pub(super) mod instructions;
use super::*;
pub(super) mod reader;
pub(super) mod reprice;
use control_plane_contracts::ports::*;
use std::collections::{BTreeMap, BTreeSet};

pub(super) async fn ingest(
    store: &PgControlPlaneStore,
    application_id: Uuid,
    scope_id: Uuid,
    api_key_id: Option<Uuid>,
    batch: &AgentLogsBatch,
    costs: &[Option<String>],
) -> Result<AgentLogsReceipt> {
    batch.validate()?;
    anyhow::ensure!(
        costs.len() == batch.events.len(),
        "agent_logs.cost_snapshot"
    );
    // Resolve before taking a connection: a cache miss can itself require the pool.
    let mask = match &store.agent_log_privacy {
        Some(privacy) => privacy
            .prepare_agent_log_mask(scope_id)
            .await
            .map_err(|_| anyhow!("agent_logs.privacy_unavailable"))?,
        None => {
            // Standalone stores cannot silently bypass a published policy.
            anyhow::ensure!(
                store
                    .list_active_privacy_masking_policies(scope_id)
                    .await
                    .map_err(|_| anyhow!("agent_logs.privacy_unavailable"))?
                    .is_empty(),
                "agent_logs.privacy_unavailable"
            );
            None
        }
    };
    let mut tx = store.pool().begin().await?;
    // Lock application before source identity so deletion cannot interleave any ingest.
    sqlx::query("select pg_advisory_xact_lock_shared(hashtextextended($1,0))")
        .bind(format!("agent-logs-application:{application_id}"))
        .execute(&mut *tx)
        .await?;
    // Serializes the entire identity namespace, including creation and parent binding.
    sqlx::query("select pg_advisory_xact_lock(hashtextextended($1,0))")
        .bind(format!("agent-logs:{application_id}:{}", batch.source_id))
        .execute(&mut *tx)
        .await?;
    // Hold a row share lock through commit: disabling reception waits for already
    // admitted batches, and every later batch observes the disabled state.
    let enabled: Option<bool> = sqlx::query_scalar("select api_enabled from applications where lifecycle_state = 'active' and id=$1 and scope_id=$2 and application_type='agent_logs' for share")
        .bind(application_id).bind(scope_id).fetch_optional(&mut *tx).await?;
    let enabled = enabled.ok_or_else(|| anyhow!("agent_logs.application_type"))?;
    anyhow::ensure!(enabled, "agent_logs.ingestion_disabled");
    let mut receipt = AgentLogsReceipt {
        accepted_events: 0,
        duplicate_events: 0,
        record_ids: vec![],
    };
    let mut records = BTreeSet::new();
    let mut changed_records = BTreeSet::new();
    for (event, cost) in batch.events.iter().zip(costs) {
        // Compare pre-mask facts. A newly derived instruction label is not a new event.
        let mut payload = serde_json::to_value(event)?;
        let (hash, _) = canonical_runtime_json_identity(
            &json!({"source_client":batch.source_client,"event":instructions::receipt_event(&batch.source_client,event,&payload)}),
        )?;
        let existing:Option<(String,Uuid)>=sqlx::query_as("select payload_hash,record_id from application_log_upload_receipts where application_id=$1 and source_id=$2 and event_id=$3")
            .bind(application_id).bind(&batch.source_id).bind(&event.event_id).fetch_optional(&mut *tx).await?;
        if let Some((old, record)) = existing {
            anyhow::ensure!(old == hash, "agent_logs.event_conflict");
            receipt.duplicate_events += 1;
            records.insert(record);
            continue;
        }
        // Only the masked value may reach titles, previews, raw columns and content hashes.
        let protected;
        let event = if let Some(mask) = &mask {
            mask(&mut payload).map_err(|_| anyhow!("agent_logs.privacy_unavailable"))?;
            protected = serde_json::from_value::<AgentLogEvent>(payload.clone())
                .map_err(|_| anyhow!("agent_logs.privacy_unavailable"))?;
            &protected
        } else {
            event
        };
        let record_id =
            ensure_task(&mut tx, application_id, scope_id, api_key_id, batch, event).await?;
        let request_id = record_id;
        sqlx::query("insert into client_trajectory_captures(request_id,record_id,event_sequence,status) values($1,$1,0,'complete') on conflict(request_id) do nothing").bind(record_id).execute(&mut *tx).await?;
        let step_id = Uuid::now_v7();
        let kind_value = serde_json::to_value(event.kind)?;
        let kind = kind_value
            .as_str()
            .ok_or_else(|| anyhow!("agent_logs.event_kind_contract"))?
            .to_owned();
        let step = ClientTrajectoryStep {
            id: step_id,
            request_id,
            sequence: event.sequence,
            created_at: event.occurred_at.clone(),
            category: kind.clone(),
            name: event.name.clone().unwrap_or(kind),
            namespace: None,
            preview: event
                .content
                .as_deref()
                .unwrap_or("")
                .chars()
                .take(200)
                .collect(),
            parameters_preview: None,
            result_preview: None,
            status: if event.inherited {
                "inherited"
            } else {
                "observed"
            }
            .into(),
            origin: "imported".into(),
            protocol: batch.source_client.clone(),
            transport: ClientTrajectoryTransport::File,
            flow_run_id: None,
            node_run_id: None,
            parent_id: None,
            call_id: event.call_id.clone(),
            item_id: Some(event.event_id.clone()),
            response_id: event.usage.as_ref().and_then(|u| u.response_id.clone()),
            turn_id: Some(event.source_task_id.clone()),
            related_step_id: None,
            available_sections: vec!["overview".into(), "raw".into(), "result".into()],
        };
        let (metadata, originals) = lossless_json_columns("metadata", &serde_json::to_value(step)?);
        sqlx::query("insert into client_trajectory_steps(id,request_id,record_id,event_sequence,metadata,raw_json_payloads,observed_at,semantic_metadata_restored) values($1,$2,$3,$4,$5,$6,$7,true)")
            .bind(step_id).bind(request_id).bind(record_id).bind(event.sequence).bind(metadata).bind(originals).bind(&event.occurred_at).execute(&mut *tx).await?;
        let (content_id, _value_hash, _value_byte_size, created) =
            put_canonical_runtime_content_with_creation(
                &mut tx,
                scope_id,
                application_id,
                &payload,
            )
            .await?;
        if created {
            sqlx::query("insert into runtime_observation_body_ownership(content_id) values($1) on conflict do nothing").bind(content_id).execute(&mut *tx).await?;
        }
        // Body lives once. Selected sections reference the whole source fact or its content child.
        for section in ["overview", "raw", "result"] {
            let path: Vec<String> = if section == "result" && event.content.is_some() {
                vec!["content".into()]
            } else {
                vec![]
            };
            let selected_value = if path.is_empty() {
                &payload
            } else {
                payload.get("content").expect("source content exists")
            };
            let (value_hash, value_byte_size) = canonical_runtime_json_identity(selected_value)?;
            sqlx::query("insert into client_trajectory_sections(id,request_id,step_id,record_id,section,event_sequence,content_id,content_path,body_kind,observed_at,value_hash,value_byte_size) values($1,$2,$3,$4,$5,$6,$7,$8,'content',$9,$10,$11)")
                .bind(Uuid::now_v7()).bind(request_id).bind(step_id).bind(record_id).bind(section).bind(event.sequence).bind(content_id).bind(path).bind(&event.occurred_at).bind(&value_hash).bind(value_byte_size).execute(&mut *tx).await?;
        }
        sqlx::query("insert into application_log_upload_receipts(application_id,source_id,event_id,payload_hash,record_id,step_id,rated_cost) values($1,$2,$3,$4,$5,$6,$7::numeric)")
            .bind(application_id).bind(&batch.source_id).bind(&event.event_id).bind(hash).bind(record_id).bind(step_id).bind(cost).execute(&mut *tx).await?;
        records.insert(record_id);
        changed_records.insert(record_id);
        receipt.accepted_events += 1;
    }
    for record in &changed_records {
        refresh_task(&mut tx, application_id, *record).await?;
    }
    if !changed_records.is_empty() {
        hierarchy::resolve(
            &mut tx,
            application_id,
            scope_id,
            &batch.source_id,
            &batch.source_client,
        )
        .await?;
    }
    receipt.record_ids = records.into_iter().collect();
    tx.commit().await?;
    Ok(receipt)
}

async fn ensure_task(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    application_id: Uuid,
    scope_id: Uuid,
    api_key_id: Option<Uuid>,
    batch: &AgentLogsBatch,
    event: &AgentLogEvent,
) -> Result<Uuid> {
    let id:Option<(Uuid,String)>=sqlx::query_as("select id,source_client from application_run_log_tasks where application_id=$1 and source_id=$2 and source_session_id=$3 and source_task_id=$4 and source_kind='imported'")
        .bind(application_id).bind(&batch.source_id).bind(&event.source_session_id).bind(&event.source_task_id).fetch_optional(&mut **tx).await?;
    if let Some((id, client)) = id {
        anyhow::ensure!(client == batch.source_client, "agent_logs.event_conflict");
        return Ok(id);
    }
    let id = Uuid::now_v7();
    sqlx::query("insert into application_run_log_tasks(id,application_id,scope_id,member_run_ids,run_mode,status,outcome,title,call_kind,api_key_id,started_at,created_at,updated_at,source_kind,source_id,source_client,source_session_id,source_task_id,total_cost) values($1,$2,$3,'{}','imported','running','in_progress',$4,'collected',$5,$6::timestamptz,$6::timestamptz,$6::timestamptz,'imported',$7,$8,$9,$10,0)")
        .bind(id).bind(application_id).bind(scope_id).bind(event.content.as_deref().filter(|_| event.kind == AgentLogEventKind::User && !event.inherited).unwrap_or(&event.source_task_id).chars().take(100).collect::<String>()).bind(api_key_id).bind(&event.occurred_at).bind(&batch.source_id).bind(&batch.source_client).bind(&event.source_session_id).bind(&event.source_task_id).execute(&mut **tx).await?;
    Ok(id)
}

async fn refresh_task(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    application_id: Uuid,
    record_id: Uuid,
) -> Result<()> {
    let rows=sqlx::query("select runtime_original_json(c.content,c.raw_json_payloads,'content') as body,r.rated_cost::text as cost from application_log_upload_receipts r join client_trajectory_sections s on s.step_id=r.step_id and s.section='overview' join runtime_canonical_contents c on c.id=s.content_id and c.application_id=r.application_id where r.application_id=$1 and r.record_id=$2 order by s.event_sequence,r.event_id")
        .bind(application_id).bind(record_id).fetch_all(&mut **tx).await?;
    let events = rows
        .into_iter()
        .map(|r| {
            Ok((
                serde_json::from_value::<AgentLogEvent>(r.get("body"))?,
                r.get::<Option<String>, _>("cost"),
            ))
        })
        .collect::<Result<Vec<_>>>()?;
    let mut messages = vec![];
    let mut user = None;
    let mut final_output = None;
    let mut terminal = None;
    let mut parent = None;
    let mut model_id = None;
    let mut reasoning_effort = None;
    let mut usage_groups: BTreeMap<String, Vec<&AgentLogUsage>> = BTreeMap::new();
    for item in &events {
        let e = &item.0;
        if e.parent_source_task_id.is_some() {
            parent = e.parent_source_task_id.clone();
        }
        if e.inherited {
            continue;
        }
        if e.model_id.is_some() {
            model_id = e.model_id.clone();
        }
        if e.reasoning_effort.is_some() {
            reasoning_effort = e.reasoning_effort.clone();
        }
        if let Some(content) = &e.content {
            match e.kind {
                AgentLogEventKind::User => {
                    user = Some(content.clone());
                }
                AgentLogEventKind::Assistant | AgentLogEventKind::TaskEnd
                    if e.phase.as_deref() == Some("final_answer") && !content.trim().is_empty() =>
                {
                    final_output = Some((content.clone(), e.sequence, e.occurred_at.clone()));
                }
                _ => {}
            }
        }
        if e.kind == AgentLogEventKind::TaskEnd {
            terminal = Some((e.phase.as_deref(), e.occurred_at.as_str()));
        }
        if let Some(u) = &e.usage {
            if u.basis == AgentLogUsageBasis::Cumulative
                && u.response_id.as_deref().is_none_or(|id| id.is_empty())
            {
                continue;
            }
            usage_groups
                .entry(u.response_id.clone().unwrap_or_default())
                .or_default()
                .push(u);
        }
    }
    if let Some(e) = events
        .iter()
        .rev()
        .find(|(e, _)| !e.inherited && e.kind == AgentLogEventKind::User)
    {
        if let Some(c) = &e.0.content {
            messages.push(AgentLogMessage {
                role: "user".into(),
                content: c.clone(),
                sequence: e.0.sequence,
            });
        }
    }
    if let Some((content, sequence, _)) = &final_output {
        messages.push(AgentLogMessage {
            role: "assistant".into(),
            content: content.clone(),
            sequence: *sequence,
        });
    }
    let mut totals = [None::<i64>; 4];
    let mut complete = [true; 4];
    let total_cost = reprice::total_cost(events.iter().filter_map(|(event, cost)| {
        event
            .usage
            .as_ref()
            .map(|usage| (usage, event.inherited, cost.as_deref()))
    }))?;
    for group in usage_groups.values() {
        let deltas = group
            .iter()
            .filter(|usage| usage.basis == AgentLogUsageBasis::Delta)
            .copied()
            .collect::<Vec<_>>();
        let selected = if deltas.is_empty() {
            group.last().copied().into_iter().collect::<Vec<_>>()
        } else {
            deltas
        };
        for u in selected {
            for (index, value) in [
                u.total_tokens,
                u.input_tokens,
                u.output_tokens,
                u.input_cache_hit_tokens,
            ]
            .into_iter()
            .enumerate()
            {
                if let Some(value) = value {
                    totals[index] = Some(
                        totals[index]
                            .unwrap_or(0)
                            .checked_add(value)
                            .ok_or_else(|| anyhow!("agent_logs.usage_overflow"))?,
                    );
                } else {
                    complete[index] = false;
                }
            }
        }
    }
    for index in 0..4 {
        if !complete[index] {
            totals[index] = None;
        }
    }
    anyhow::ensure!(!events.is_empty(), "agent_logs.empty_record");
    let (status, outcome, finished_at) = observed_task_settlement(
        terminal,
        final_output
            .as_ref()
            .map(|(_, _, timestamp)| timestamp.as_str()),
    );
    let final_text = final_output.as_ref().map(|(text, _, _)| text);
    sqlx::query("update application_run_log_tasks set user_input=$3,final_output=$4,title=coalesce(left($3,100),source_task_id),status=$5,outcome=$6,total_tokens=$7,input_tokens=$8,output_tokens=$9,input_cache_hit_tokens=$10,total_cost=$11::numeric,cost_breakdown=jsonb_build_object('total_cost',$11::text),finished_at=$12::timestamptz,updated_at=now(),parent_source_task_id=$13,requested_model_id=$14,reasoning_effort=$15 where application_id=$1 and id=$2")
        .bind(application_id).bind(record_id).bind(user).bind(final_text).bind(status).bind(outcome).bind(totals[0]).bind(totals[1]).bind(totals[2]).bind(totals[3]).bind(total_cost).bind(finished_at).bind(parent).bind(model_id).bind(reasoning_effort).execute(&mut **tx).await?;
    sqlx::query("delete from application_run_conversation_message_items where application_id=$1 and record_id=$2").bind(application_id).bind(record_id).execute(&mut **tx).await?;
    for m in messages {
        sqlx::query("insert into application_run_conversation_message_items(id,scope_id,application_id,record_id,display_sequence,source_kind,role,content,can_open_detail,is_current,status,started_at) select $1,scope_id,application_id,id,$3,'current_run',$4,$5,false,true,status,started_at from application_run_log_tasks where id=$2")
            .bind(Uuid::now_v7()).bind(record_id).bind(m.sequence).bind(m.role).bind(m.content).execute(&mut **tx).await?;
    }
    Ok(())
}

pub(super) mod conversation;
mod hierarchy;
pub(super) mod reads;
pub(super) mod trace;
pub(super) use reads::{overview, page, section};

/// Project only source-declared terminals; later usage/context does not move
/// the finish time. Outcome records observed answer presence independently of
/// the driver's status, matching the existing Native task projection contract.
fn observed_task_settlement<'a>(
    terminal: Option<(Option<&str>, &'a str)>,
    final_at: Option<&'a str>,
) -> (&'static str, &'static str, Option<&'a str>) {
    let status = match terminal.map(|(phase, _)| phase) {
        Some(Some("error" | "failed")) => "failed",
        Some(Some("cancelled" | "aborted")) => "cancelled",
        Some(
            None
            | Some(
                "completed" | "final_answer" | "end_turn" | "stop_sequence" | "turn_duration"
                | "stop",
            ),
        ) => "succeeded",
        Some(Some(_)) => "incomplete",
        None if final_at.is_some() => "succeeded",
        None => "running",
    };
    let outcome = if final_at.is_some() {
        "final_answer_observed"
    } else if terminal.is_some() {
        "no_final_answer"
    } else {
        "in_progress"
    };
    let finished_at = terminal.map(|(_, timestamp)| timestamp).or(final_at);
    (status, outcome, finished_at)
}

#[cfg(test)]
#[path = "_tests/agent_log_terminal_projection.rs"]
mod terminal_projection_tests;
