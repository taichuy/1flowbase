use super::*;
use control_plane_contracts::ports::{
    ApplicationRunTraceNodeContentProjectionInput, ApplicationRunTraceNodeProjectionInput,
    ReplaceApplicationRunTraceProjectionInput, RunArchiveRepository,
};

fn trace_node(trace: Uuid) -> ApplicationRunTraceNodeProjectionInput {
    ApplicationRunTraceNodeProjectionInput {
        trace_node_id: trace,
        parent_trace_node_id: None,
        stable_locator: "run:shared-write-fixture".into(),
        node_kind: "tool_callback".into(),
        owner_kind: Some("tool_call".into()),
        owner_id: Some("call-shared".into()),
        order_key: "000001".into(),
        node_id: None,
        node_type: Some("tool".into()),
        node_mode: None,
        node_alias: "Shared write fixture".into(),
        status: "returned".into(),
        started_at: OffsetDateTime::UNIX_EPOCH,
        finished_at: None,
        duration_ms: None,
        metrics_payload: json!({}),
        has_children: false,
        child_count: 0,
        has_content: true,
        content_ref: None,
        source_flow_run_id: None,
        source_trace_node_id: None,
        parent_callback_task_id: None,
        parent_tool_call_id: None,
        trace_relation_kind: None,
    }
}

#[tokio::test]
async fn five_turns_share_prompt_schemas_and_callback_without_changing_read_models() {
    let store = PgControlPlaneStore::new(isolated_database().await.connect().await.unwrap());
    run_migrations(store.pool()).await.unwrap();
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let key = seed_application_api_key(&store, &seeded).await;
    let system = json!("s".repeat(32 * 1024));
    let schemas:Vec<_>=(0..20).map(|i|json!({"name":format!("tool-{i}"),"parameters":{"description":format!("schema-{i}:{}","d".repeat(512))}})).collect();
    let callback = json!({"tool_results":[{"content":"x".repeat(24*1024)}]});
    let mut runs = Vec::new();
    for turn in 0..5 {
        let input = json!({"node-start":{"query":format!("turn {turn}"),"model":"test","messages":[{"role":"system","content":system}],"tools":schemas}});
        let now = datetime!(2026-06-26 09:00:00 UTC) + Duration::minutes(turn);
        let run = ApplicationPublishedFlowRunRepository::create_published_flow_run(
            &store,
            &CreateFlowRunInput {
                application_run_log_context: Some(ApplicationRunLogContext {
                    identity_status: "identified".into(),
                    protocol: Some("openai_responses".into()),
                    thread_id: Some("one-thread".into()),
                    turn_id: Some(format!("turn-{turn}")),
                    ..Default::default()
                }),
                actor_user_id: seeded.actor_user_id,
                application_id: seeded.application_id,
                flow_id: seeded.flow_id,
                flow_draft_id: seeded.draft_id,
                compiled_plan_id: compiled.id,
                debug_session_id: format!("multi-{turn}"),
                flow_schema_version: compiled.schema_version.clone(),
                document_hash: compiled.document_hash.clone(),
                run_mode: FlowRunMode::PublishedApiRun,
                target_node_id: None,
                title: format!("turn {turn}"),
                status: FlowRunStatus::Running,
                input_payload: input.clone(),
                started_at: now,
                api_key_id: Some(key),
                publication_version_id: Some(Uuid::now_v7()),
                assistant_conversation_id: None,
                external_user: None,
                external_conversation_id: None,
                external_trace_id: None,
                compatibility_mode: Some("openai-responses".into()),
                idempotency_key: None,
            },
        )
        .await
        .unwrap()
        .flow_run;
        runs.push(run.id);
        assert_eq!(
            store
                .get_flow_run(seeded.application_id, run.id)
                .await
                .unwrap()
                .unwrap()
                .input_payload,
            input
        );
        let node = store
            .create_node_run(&CreateNodeRunInput {
                flow_run_id: run.id,
                node_id: "llm".into(),
                node_type: "llm".into(),
                node_alias: "Llm".into(),
                status: NodeRunStatus::Running,
                input_payload: input.clone(),
                debug_payload: json!({}),
                started_at: now,
            })
            .await
            .unwrap();
        assert_eq!(node.input_payload, input);
        let updated = store
            .update_node_run_payloads(&UpdateNodeRunPayloadsInput {
                node_run_id: node.id,
                input_payload: input.clone(),
                output_payload: callback.clone(),
                error_payload: None,
                metrics_payload: json!({"total_tokens":5}),
                debug_payload: json!({"llm_rounds":[input.clone()]}),
            })
            .await
            .unwrap();
        assert_eq!(updated.output_payload, callback);
        assert_eq!(updated.metrics_payload, json!({"total_tokens":5}));
        let flow = store
            .update_flow_run_payloads(&UpdateFlowRunPayloadsInput {
                flow_run_id: run.id,
                input_payload: input.clone(),
                output_payload: callback.clone(),
                error_payload: None,
            })
            .await
            .unwrap();
        assert_eq!(flow.output_payload, callback);
        let item = json!({"id":format!("msg-{turn}"),"type":"message","role":"assistant","content":[{"type":"output_text","text":system}],"schemas":schemas,"result":callback});
        append_provider_output_item(&store, run.id, item.clone()).await;
        let messages = store
            .read_native_agent_log_messages(seeded.workspace_id, seeded.application_id, run.id)
            .await
            .unwrap();
        assert!(messages
            .iter()
            .any(|m| m.pointer("/native_message/_source_item") == Some(&item)));
        let checkpoint = store
            .create_checkpoint(&CreateCheckpointInput {
                flow_run_id: run.id,
                node_run_id: Some(node.id),
                status: "waiting".into(),
                reason: "callback".into(),
                locator_payload: json!({}),
                variable_snapshot: json!({}),
                external_ref_payload: None,
            })
            .await
            .unwrap();
        let task=store.create_callback_task(&CreateCallbackTaskInput{flow_run_id:run.id,node_run_id:node.id,callback_kind:"llm_tool_calls".into(),request_payload:json!({"tool_calls":[{"call_id":"call","name":"tool"}],"schemas":schemas}),external_ref_payload:None}).await.unwrap();
        let completed = store
            .complete_callback_task(&CompleteCallbackTaskInput {
                callback_task_id: task.id,
                response_payload: callback.clone(),
                completed_at: now,
            })
            .await
            .unwrap();
        assert_eq!(completed.response_payload.as_ref(), Some(&callback));
        let attempt = store
            .record_flow_run_callback_resume_attempt(&RecordFlowRunCallbackResumeAttemptInput {
                flow_run_id: run.id,
                callback_task_id: task.id,
                source: "fixture".into(),
                response_payload: callback.clone(),
                idempotency_key: format!("key-{turn}"),
            })
            .await
            .unwrap();
        assert_eq!(attempt.attempt.response_payload, callback);
        sqlx::query("update flow_runs set status='waiting_callback' where id=$1")
            .bind(run.id)
            .execute(store.pool())
            .await
            .unwrap();
        let claim = store
            .acquire_resume_claim(&AcquireResumeClaimInput {
                scope_id: seeded.workspace_id,
                application_id: seeded.application_id,
                flow_run_id: run.id,
                checkpoint_id: checkpoint.id,
                callback_task_id: Some(task.id),
                kind: ResumeClaimKind::Callback,
                request_payload: callback.clone(),
            })
            .await
            .unwrap();
        assert_eq!(claim.claim.request_payload, callback);
        let archive = store
            .load_run_archive_export_context_rows(run.id)
            .await
            .unwrap();
        assert_eq!(archive.resume_claims[0]["request_payload"], callback);
        let trace = Uuid::now_v7();
        store
            .replace_application_run_trace_projection(&ReplaceApplicationRunTraceProjectionInput {
                flow_run_id: run.id,
                projection_version: 15,
                source_watermark: "fixture".into(),
                nodes: vec![trace_node(trace)],
                contents: vec![ApplicationRunTraceNodeContentProjectionInput {
                    trace_node_id: trace,
                    content_kind: "tool_callback".into(),
                    payload: callback.clone().into(),
                    source_refs: json!({}),
                }],
            })
            .await
            .unwrap();
        assert_eq!(
            store
                .get_application_run_trace_node_content(run.id, trace)
                .await
                .unwrap()
                .unwrap()
                .payload,
            callback
        );
        let roots:Vec<Uuid>=sqlx::query_scalar("select (slot#>>'{tree,r}')::uuid from (select raw_json_payloads->'output_payload' slot from flow_runs where id=$1 union all select raw_json_payloads->'output_payload' from node_run_records where flow_run_id=$1 union all select raw_json_payloads->'response_payload' from flow_run_callback_tasks where flow_run_id=$1 union all select raw_json_payloads->'request_payload' from flow_run_resume_claims where flow_run_id=$1 union all select raw_json_payloads->'response_payload' from flow_run_callback_resume_attempts where flow_run_id=$1 union all select raw_json_payloads->'payload' from application_run_trace_node_contents where flow_run_id=$1) slots").bind(run.id).fetch_all(store.pool()).await.unwrap();
        assert_eq!(roots.len(), 6);
        assert!(roots.iter().all(|id| *id == roots[0]));
        let offloaded:i64=sqlx::query_scalar("select count(*) from (select raw_json_payloads->'input_payload' slot from flow_runs where id=$1 union all select d.raw_json_payloads->d.section from node_run_details d where node_run_id=$2 and section='input_payload' union all select raw_json_payloads->'payload' from runtime_events where flow_run_id=$1 and event_type='provider_output_item_done' union all select raw_json_payloads->'native_message' from application_run_conversation_message_items where flow_run_id=$1 and source_occurrence_sequence is not null) sources where slot->'v'='1'").bind(run.id).bind(node.id).fetch_one(store.pool()).await.unwrap();
        assert_eq!(offloaded, 4);
    }
    let canonical:Vec<(Uuid,Value)>=sqlx::query_as("select id,runtime_original_json(content,raw_json_payloads,'content') from runtime_canonical_contents where application_id=$1").bind(seeded.application_id).fetch_all(store.pool()).await.unwrap();
    let mut shared = Vec::new();
    for expected in std::iter::once(&system)
        .chain(schemas.iter())
        .chain(std::iter::once(&callback))
    {
        let ids: Vec<_> = canonical
            .iter()
            .filter(|(_, v)| v == expected)
            .map(|(id, _)| *id)
            .collect();
        assert_eq!(ids.len(), 1);
        shared.push(ids[0]);
        let owners:i64=sqlx::query_scalar("select count(*) from unnest($1::uuid[]) run where $2=any(array(select runtime_run_merkle_contents(run)))").bind(&runs).bind(ids[0]).fetch_one(store.pool()).await.unwrap();
        assert_eq!(owners, 5);
    }
    for run in &runs {
        let refs: i64 = sqlx::query_scalar(
            "select count(*) from flow_run_canonical_content_refs where flow_run_id=$1",
        )
        .bind(run)
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert!(refs > 0 && refs <= 10);
    }
    for (i, run) in runs.iter().enumerate() {
        sqlx::query("delete from flow_runs where id=$1")
            .bind(run)
            .execute(store.pool())
            .await
            .unwrap();
        let remaining: i64 =
            sqlx::query_scalar("select count(*) from runtime_canonical_contents where id=any($1)")
                .bind(&shared)
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(
            remaining,
            if i + 1 == runs.len() {
                0
            } else {
                shared.len() as i64
            }
        );
    }
}
