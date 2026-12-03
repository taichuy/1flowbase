use super::*;

#[tokio::test]
async fn application_run_log_list_uses_summary_projection_without_raw_payload() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-20 09:00:00 UTC);
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "ok" }),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(2)),
        },
    )
    .await
    .unwrap();
    sqlx::query(
        r#"
        update application_run_log_summaries
        set title = '',
            input_payload = '{"query":"raw summary payload must not affect list title"}'::jsonb
        where flow_run_id = $1
        "#,
    )
    .bind(run.id)
    .execute(store.pool())
    .await
    .unwrap();
    // The raw edit bypassed the projection writer; re-run the task refresh the
    // writer would have performed so the list row mirrors the edited summary.
    sqlx::query("select application_run_log_task_refresh($1)")
        .bind(run.id)
        .execute(store.pool())
        .await
        .unwrap();

    let logs =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::list_application_run_logs_page(
            &store,
            seeded.application_id,
            ListApplicationRunsPageInput {
                page: 1,
                page_size: 20,
                created_after: None,
                sort_by: Some("created_at".to_string()),
                sort_order: Some("desc".to_string()),
            },
        )
        .await
        .unwrap();

    assert_eq!(logs.total, 1);
    assert_eq!(logs.items[0].run.id, run.id);
    assert_eq!(logs.items[0].run.title, "Untitled run");
}

#[tokio::test]
async fn application_run_log_list_projects_count_tokens_result_without_usage() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-08-02 08:00:00 UTC);
    let count_tokens_run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    let generate_run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        started_at + Duration::seconds(1),
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: count_tokens_run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({
                "semantic_terminal": "count_tokens",
                "result": {
                    "operation": "count_tokens",
                    "input_tokens": 6_956,
                    "method": "provider_estimate",
                    "coverage": "partial",
                    "unknown_block_count": 1
                }
            }),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(2)),
        },
    )
    .await
    .unwrap();
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: generate_run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "generated answer" }),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(3)),
        },
    )
    .await
    .unwrap();

    let logs =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::list_application_run_logs_page(
            &store,
            seeded.application_id,
            ListApplicationRunsPageInput {
                page: 1,
                page_size: 20,
                created_after: None,
                sort_by: Some("created_at".to_string()),
                sort_order: Some("asc".to_string()),
            },
        )
        .await
        .unwrap();

    let count_tokens = logs
        .items
        .iter()
        .find(|item| item.run.id == count_tokens_run.id)
        .unwrap();
    let generate = logs
        .items
        .iter()
        .find(|item| item.run.id == generate_run.id)
        .unwrap();
    assert_eq!(count_tokens.count_tokens_input_tokens, Some(6_956));
    assert_eq!(generate.count_tokens_input_tokens, None);
    assert_eq!(count_tokens.input_tokens, None);
    assert_eq!(count_tokens.output_tokens, None);

    let second_page = ListApplicationRunsPageInput {
        page: 2,
        page_size: 1,
        created_after: None,
        sort_by: Some("started_at".into()),
        sort_order: Some("desc".into()),
    };
    let runs = store
        .list_application_runs_page(seeded.application_id, second_page.clone())
        .await
        .unwrap();
    assert_eq!(runs.total, 2);
    assert_eq!(runs.items.len(), 1);
    assert_eq!(runs.items[0].id, count_tokens_run.id);

    let task_logs = store
        .list_application_run_logs_page(seeded.application_id, second_page)
        .await
        .unwrap();
    assert_eq!(task_logs.total, 2);
    assert_eq!(task_logs.items.len(), 1);
    assert_eq!(task_logs.items[0].run.id, count_tokens_run.id);
}

#[tokio::test]
async fn application_run_detail_returns_raw_payload_only_for_matching_application_scope() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let other_seeded = seed_runtime_base_with_workspace_name(&store, "Other Runtime").await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-20 10:00:00 UTC);
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        started_at,
        FlowRunMode::DebugFlowRun,
        None,
    )
    .await;
    let node = seed_node_run_for(
        &store,
        &run,
        "node-raw",
        "llm",
        "Raw Node",
        json!({
            "prompt_messages": [
                { "role": "user", "content": "full raw node input" }
            ],
            "raw_marker": "node-input"
        }),
        started_at + Duration::seconds(1),
    )
    .await;

    sqlx::query(
        r#"
        update flow_runs
        set input_payload = $2,
            output_payload = $3,
            error_payload = $4
        where id = $1
        "#,
    )
    .bind(run.id)
    .bind(json!({
        "query": "full raw flow input",
        "history": [
            { "role": "user", "content": "long history item" }
        ],
        "raw_marker": "flow-input"
    }))
    .bind(json!({
        "answer": "full raw flow output",
        "raw_marker": "flow-output"
    }))
    .bind(Some(json!({
        "code": "RAW_FLOW_ERROR",
        "raw_marker": "flow-error"
    })))
    .execute(store.pool())
    .await
    .unwrap();

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_node_run(
        &store,
        &UpdateNodeRunInput {
            node_run_id: node.id,
            status: NodeRunStatus::Failed,
            output_payload: json!({
                "text": "full raw node output",
                "raw_marker": "node-output"
            }),
            error_payload: Some(json!({
                "code": "RAW_NODE_ERROR",
                "raw_marker": "node-error"
            })),
            metrics_payload: json!({ "usage": { "total_tokens": 9 } }),
            debug_payload: json!({
                "trace": [
                    { "event": "provider_call", "raw_marker": "node-debug" }
                ]
            }),
            finished_at: Some(started_at + Duration::seconds(3)),
        },
    )
    .await
    .unwrap();

    let detail =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_application_run_detail(
            &store,
            seeded.application_id,
            run.id,
        )
        .await
        .unwrap()
        .expect("matching application scope should read run detail");

    assert_eq!(
        detail.flow_run.input_payload["raw_marker"],
        json!("flow-input")
    );
    assert_eq!(
        detail.flow_run.output_payload["raw_marker"],
        json!("flow-output")
    );
    assert_eq!(
        detail.flow_run.error_payload.as_ref().unwrap()["raw_marker"],
        json!("flow-error")
    );
    assert_eq!(detail.node_runs.len(), 1);
    assert_eq!(
        detail.node_runs[0].input_payload["raw_marker"],
        json!("node-input")
    );
    assert_eq!(
        detail.node_runs[0].output_payload["raw_marker"],
        json!("node-output")
    );
    assert_eq!(
        detail.node_runs[0].error_payload.as_ref().unwrap()["raw_marker"],
        json!("node-error")
    );
    assert_eq!(
        detail.node_runs[0].debug_payload["trace"][0]["raw_marker"],
        json!("node-debug")
    );

    let cross_application_detail =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_application_run_detail(
            &store,
            other_seeded.application_id,
            run.id,
        )
        .await
        .unwrap();
    assert!(cross_application_detail.is_none());
}

#[tokio::test]
async fn terminal_flow_run_counts_external_and_host_internal_tool_calls() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-05-24 09:00:00 UTC);
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        started_at,
        FlowRunMode::DebugFlowRun,
        None,
    )
    .await;
    let first_node = seed_node_run_for(
        &store,
        &run,
        "node-llm",
        "llm",
        "LLM",
        json!({ "prompt": "总结退款政策" }),
        started_at + Duration::seconds(1),
    )
    .await;
    let _second_node = seed_node_run_for(
        &store,
        &run,
        "node-tool",
        "tool",
        "Tool",
        json!({ "tool_name": "lookup_order" }),
        started_at + Duration::seconds(2),
    )
    .await;

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_node_run(
        &store,
        &UpdateNodeRunInput {
            node_run_id: first_node.id,
            status: NodeRunStatus::Succeeded,
            output_payload: json!({ "answer": "ok" }),
            error_payload: None,
            metrics_payload: json!({
                "internal_tool_call_count": 3,
                "usage": {
                    "input_tokens": 13,
                    "input_cache_miss_tokens": 13,
                    "output_tokens": 9,
                    "cache_read_tokens": 250,
                    "cache_write_tokens": 37,
                    "total_tokens": 309
                }
            }),
            debug_payload: json!({}),
            finished_at: Some(started_at + Duration::seconds(3)),
        },
    )
    .await
    .unwrap();
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_callback_task(
        &store,
        &CreateCallbackTaskInput {
            flow_run_id: run.id,
            node_run_id: first_node.id,
            callback_kind: "llm_tool_calls".to_string(),
            request_payload: json!({
                "tool_calls": [
                    { "id": "call-1" },
                    { "id": "call-2" }
                ]
            }),
            external_ref_payload: None,
        },
    )
    .await
    .unwrap();

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "完成" }),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(5)),
        },
    )
    .await
    .unwrap();

    sqlx::query(
        r#"
        update node_run_records
        set metrics_payload = '{"usage":{"total_tokens":999}}'::jsonb
        where id = $1
        "#,
    )
    .bind(first_node.id)
    .execute(store.pool())
    .await
    .unwrap();

    let logs =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::list_application_run_logs_page(
            &store,
            seeded.application_id,
            ListApplicationRunsPageInput {
                page: 1,
                page_size: 20,
                created_after: None,
                sort_by: Some("created_at".to_string()),
                sort_order: Some("desc".to_string()),
            },
        )
        .await
        .unwrap();

    assert_eq!(logs.total, 1);
    assert_eq!(logs.items[0].run.id, run.id);
    assert_eq!(logs.items[0].total_tokens, Some(309));
    assert_eq!(logs.items[0].input_tokens, Some(300));
    assert_eq!(logs.items[0].output_tokens, Some(9));
    assert_eq!(logs.items[0].input_cache_hit_tokens, Some(250));
    let cache_hit_rate = logs.items[0].input_cache_hit_rate.unwrap();
    assert!((cache_hit_rate - (250.0 / 300.0)).abs() < f64::EPSILON);
    assert_eq!(logs.items[0].unique_node_count, 2);
    assert_eq!(logs.items[0].tool_callback_count, 5);
}

#[tokio::test]
async fn failed_imported_runs_stay_in_logs_and_monitoring_but_not_stitched_detail() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let conversation_id = "conversation-import-visibility-fixture";
    let external_user = "claude-code-import-user-fixture";
    let visible_started_at = datetime!(2026-06-24 09:00:00 UTC);
    let hidden_boundary_started_at = datetime!(2026-06-24 09:00:02 UTC);
    let hidden_prior_started_at = datetime!(2026-06-24 09:00:04 UTC);
    let current_started_at = datetime!(2026-06-24 09:00:06 UTC);

    let visible_prior = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        visible_started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    set_run_external_context(&store, visible_prior.id, external_user, conversation_id).await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: visible_prior.id,
            status: FlowRunStatus::Cancelled,
            output_payload: json!({}),
            error_payload: None,
            finished_at: Some(visible_started_at + Duration::seconds(1)),
        },
    )
    .await
    .unwrap();

    let hidden_boundary = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        hidden_boundary_started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    set_run_external_context(&store, hidden_boundary.id, external_user, conversation_id).await;
    attach_import_job_to_run(&store, &seeded, hidden_boundary.id, "failed").await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: hidden_boundary.id,
            status: FlowRunStatus::Failed,
            output_payload: json!({}),
            error_payload: Some(json!({ "message": "hidden imported boundary" })),
            finished_at: Some(hidden_boundary_started_at + Duration::seconds(1)),
        },
    )
    .await
    .unwrap();

    let hidden_prior = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        hidden_prior_started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    set_run_external_context(&store, hidden_prior.id, external_user, conversation_id).await;
    attach_import_job_to_run(&store, &seeded, hidden_prior.id, "failed").await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: hidden_prior.id,
            status: FlowRunStatus::Cancelled,
            output_payload: json!({}),
            error_payload: None,
            finished_at: Some(hidden_prior_started_at + Duration::seconds(1)),
        },
    )
    .await
    .unwrap();

    let current_run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        current_started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    set_run_external_context(&store, current_run.id, external_user, conversation_id).await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: current_run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "visible current" }),
            error_payload: None,
            finished_at: Some(current_started_at + Duration::seconds(1)),
        },
    )
    .await
    .unwrap();

    let detail =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_application_run_detail(
            &store,
            seeded.application_id,
            current_run.id,
        )
        .await
        .unwrap()
        .unwrap();
    let stitched_source_ids = detail
        .stitched_trace
        .iter()
        .map(|trace| trace.source_flow_run.id)
        .collect::<Vec<_>>();

    assert_eq!(stitched_source_ids, vec![visible_prior.id]);

    let logs =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::list_application_run_logs_page(
            &store,
            seeded.application_id,
            ListApplicationRunsPageInput {
                page: 1,
                page_size: 20,
                created_after: Some(visible_started_at - Duration::seconds(1)),
                sort_by: Some("created_at".to_string()),
                sort_order: Some("asc".to_string()),
            },
        )
        .await
        .unwrap();
    let log_ids = logs
        .items
        .iter()
        .map(|summary| summary.run.id)
        .collect::<Vec<_>>();
    assert_eq!(
        log_ids,
        vec![
            visible_prior.id,
            hidden_boundary.id,
            hidden_prior.id,
            current_run.id
        ]
    );

    let report =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_application_run_monitoring_report(
            &store,
            seeded.application_id,
            GetApplicationRunMonitoringReportInput {
                started_from: Some(visible_started_at - Duration::seconds(1)),
                started_to: Some(current_started_at + Duration::seconds(2)),
                bucket: "hour".to_string(),
                slow_run_threshold_ms: 30_000,
            },
        )
        .await
        .unwrap();
    assert_eq!(report.overview.total_count, 4);
}

#[tokio::test]
async fn application_run_trace_projection_watermark_hides_failed_imported_stitched_sources() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let conversation_id = "conversation-watermark-import-visibility";
    let external_user = "claude-code-watermark-user-fixture";
    let hidden_started_at = datetime!(2026-06-24 10:00:00 UTC);
    let current_started_at = datetime!(2026-06-24 10:00:05 UTC);

    let hidden_prior = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        hidden_started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    set_run_external_context(&store, hidden_prior.id, external_user, conversation_id).await;
    attach_import_job_to_run(&store, &seeded, hidden_prior.id, "failed").await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: hidden_prior.id,
            status: FlowRunStatus::Cancelled,
            output_payload: json!({}),
            error_payload: None,
            finished_at: Some(hidden_started_at + Duration::seconds(1)),
        },
    )
    .await
    .unwrap();

    let current_run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        current_started_at,
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    set_run_external_context(&store, current_run.id, external_user, conversation_id).await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: current_run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "watermark current" }),
            error_payload: None,
            finished_at: Some(current_started_at + Duration::seconds(1)),
        },
    )
    .await
    .unwrap();

    let source_watermark =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_application_run_trace_projection_source_watermark(
            &store,
            seeded.application_id,
            current_run.id,
        )
        .await
        .unwrap()
        .unwrap();

    assert!(
        source_watermark.ends_with("/stitched:0/subagents:0"),
        "failed imported source must not change projection source watermark: {source_watermark}"
    );
}

async fn set_run_external_context(
    store: &PgControlPlaneStore,
    run_id: Uuid,
    external_user: &str,
    conversation_id: &str,
) {
    sqlx::query(
        r#"
        update flow_runs
        set external_user = $2,
            external_conversation_id = $3,
            compatibility_mode = 'anthropic-messages-v1'
        where id = $1
        "#,
    )
    .bind(run_id)
    .bind(external_user)
    .bind(conversation_id)
    .execute(store.pool())
    .await
    .unwrap();
}

async fn attach_import_job_to_run(
    store: &PgControlPlaneStore,
    seeded: &RuntimeSeedState,
    run_id: Uuid,
    status: &str,
) {
    let upload_session_id = Uuid::now_v7();
    let import_job_id = Uuid::now_v7();

    sqlx::query(
        r#"
        insert into run_archive_upload_sessions (
            id,
            scope_id,
            application_id,
            actor_user_id,
            original_filename,
            total_size_bytes,
            received_bytes,
            expected_sha256,
            chunk_size_bytes,
            status,
            completed_at,
            created_by,
            updated_by
        ) values ($1, $2, $3, $4, 'fixture.zip', 8, 8, $5, 8, 'completed', now(), $4, $4)
        "#,
    )
    .bind(upload_session_id)
    .bind(seeded.workspace_id)
    .bind(seeded.application_id)
    .bind(seeded.actor_user_id)
    .bind("0".repeat(64))
    .execute(store.pool())
    .await
    .unwrap();

    sqlx::query(
        r#"
        insert into run_archive_import_jobs (
            id,
            scope_id,
            application_id,
            actor_user_id,
            upload_session_id,
            status,
            archive_version,
            archive_sha256,
            run_count,
            imported_run_count,
            error_payload,
            result_payload,
            started_at,
            finished_at,
            created_by,
            updated_by
        ) values ($1, $2, $3, $4, $5, $6, 1, $7, 1, 1, '{}', '{}', now(), now(), $4, $4)
        "#,
    )
    .bind(import_job_id)
    .bind(seeded.workspace_id)
    .bind(seeded.application_id)
    .bind(seeded.actor_user_id)
    .bind(upload_session_id)
    .bind(status)
    .bind("1".repeat(64))
    .execute(store.pool())
    .await
    .unwrap();

    sqlx::query(
        r#"
        update flow_runs
        set import_job_id = $2,
            import_source_run_id = $3
        where id = $1
        "#,
    )
    .bind(run_id)
    .bind(import_job_id)
    .bind(run_id.to_string())
    .execute(store.pool())
    .await
    .unwrap();
}

#[path = "run_detail_summary/lightweight_summary.rs"]
mod lightweight_summary;
mod stitched_trace;
