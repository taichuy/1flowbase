use super::*;

#[path = "_tests/application_lifecycle.rs"]
mod application_lifecycle;

#[tokio::test]
async fn creates_flow_run_shell_and_attaches_compiled_plan() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;

    // Optional private sample: only the copied document/input are restored into
    // this disposable database. Its HTTP and cleanup nodes are never executed.
    let sample: Option<Value> = std::env::var("WORKFLOW_LOG_REPRO_FIXTURE")
        .ok()
        .map(|path| serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap());
    let document = sample.as_ref().map_or_else(
        || domain::default_flow_document_for_application(ApplicationType::Workflow, seeded.flow_id),
        |sample| sample["draft"]["document"].clone(),
    );
    assert!(document["graph"]["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .all(|node| node["type"] != "llm"));
    sqlx::query("update applications set application_type='workflow',workflow_trigger_type='schedule' where id=$1")
        .bind(seeded.application_id).execute(store.pool()).await.unwrap();
    sqlx::query("update flow_drafts set document=$2 where id=$1")
        .bind(seeded.draft_id)
        .bind(document)
        .execute(store.pool())
        .await
        .unwrap();

    let shell_input = CreateFlowRunShellInput {
        actor_user_id: seeded.actor_user_id,
        application_id: seeded.application_id,
        flow_id: seeded.flow_id,
        flow_draft_id: seeded.draft_id,
        debug_session_id: "test-debug-session".to_string(),
        flow_schema_version: "1flowbase.flow/v2".to_string(),
        document_hash: "test-document-hash".to_string(),
        run_mode: FlowRunMode::DebugFlowRun,
        target_node_id: None,
        title: "hello".to_string(),
        status: FlowRunStatus::Queued,
        input_payload: sample.as_ref().map_or_else(
            || json!({ "node-workflow-start": {} }),
            |sample| sample["run"]["input_payload"].clone(),
        ),
        started_at: OffsetDateTime::now_utc(),
        api_key_id: None,
        publication_version_id: None,
        external_user: None,
        external_conversation_id: None,
        external_trace_id: None,
        compatibility_mode: None,
        idempotency_key: None,
    };
    let shell = store.create_flow_run_shell(&shell_input).await.unwrap();

    assert_eq!(shell.compiled_plan_id, None);
    assert_eq!(shell.status, domain::FlowRunStatus::Queued);

    async fn assert_listed(
        store: &PgControlPlaneStore,
        application_id: Uuid,
        run_id: Uuid,
        status: FlowRunStatus,
    ) {
        let page = store
            .list_application_run_logs_page(
                application_id,
                ListApplicationRunsPageInput {
                    page: 1,
                    page_size: 20,
                    created_after: None,
                    sort_by: None,
                    sort_order: None,
                },
            )
            .await
            .unwrap();
        assert_eq!(
            page.total, 1,
            "accepted workflow must be discoverable before any LLM or terminal event"
        );
        assert_eq!(page.items[0].run.id, run_id);
        assert_eq!(page.items[0].run.status, status);
        assert_eq!(page.items[0].member_run_ids, vec![run_id]);

        // The current GUI reads this registered runtime model, not flow_runs.
        let metadata = store.list_runtime_model_metadata().await.unwrap();
        let model = metadata
            .iter()
            .find(|model| model.model_code == "application_run_log_tasks")
            .unwrap();
        let visible =
            storage_durable::runtime_record_repository::RuntimeRecordRepository::list_records(
                store,
                model,
                storage_durable::runtime_record_repository::RuntimeListQuery {
                    cursor: None,
                    scope_id: None,
                    owner_user_id: None,
                    filter: domain::ResourceFilterExpr::Field {
                        field: "application_id".into(),
                        operator: domain::ResourceFilterOperator::Eq,
                        value: json!(application_id),
                    },
                    sorts: vec![],
                    expand_relations: vec![],
                    page: 1,
                    page_size: 20,
                },
            )
            .await
            .unwrap();
        assert_eq!(visible.total, Some(1));
        assert_eq!(visible.items[0]["id"], json!(run_id));
        assert_eq!(visible.items[0]["status"], json!(status.as_str()));
    }
    assert_listed(
        &store,
        seeded.application_id,
        shell.id,
        FlowRunStatus::Queued,
    )
    .await;

    let compiled = <PgControlPlaneStore as OrchestrationRuntimeRepository>::upsert_compiled_plan(
        &store,
        &UpsertCompiledPlanInput {
            actor_user_id: seeded.actor_user_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            schema_version: "1flowbase.flow/v2".to_string(),
            document_hash: "test-document-hash".to_string(),
            document_updated_at: seeded.draft_updated_at,
            plan: json!({ "nodes": {}, "topological_order": [] }),
        },
    )
    .await
    .unwrap();

    // A failed projection must neither accept an invisible run nor advance its
    // canonical state. The fault is confined to this disposable fixture.
    sqlx::raw_sql("create function reject_workflow_log_projection() returns trigger language plpgsql as $$ begin raise exception 'test workflow projection failure'; end $$; create trigger reject_workflow_log_projection before insert or update on application_run_log_tasks for each row execute function reject_workflow_log_projection();")
        .execute(store.pool()).await.unwrap();
    assert!(store.create_flow_run_shell(&shell_input).await.is_err());
    let raw_count: i64 =
        sqlx::query_scalar("select count(*) from flow_runs where application_id=$1")
            .bind(seeded.application_id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(
        raw_count, 1,
        "failed acceptance must roll back the raw run too"
    );

    let attachment = AttachCompiledPlanToFlowRunInput {
        flow_run_id: shell.id,
        compiled_plan_id: compiled.id,
        flow_schema_version: compiled.schema_version.clone(),
        document_hash: "test-document-hash".to_string(),
        status: FlowRunStatus::Running,
    };
    assert!(store
        .attach_compiled_plan_to_flow_run(&attachment)
        .await
        .is_err());
    let unchanged = store
        .get_flow_run(seeded.application_id, shell.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(unchanged.status, FlowRunStatus::Queued);
    assert_eq!(unchanged.compiled_plan_id, None);
    assert_listed(
        &store,
        seeded.application_id,
        shell.id,
        FlowRunStatus::Queued,
    )
    .await;
    sqlx::query("drop trigger reject_workflow_log_projection on application_run_log_tasks")
        .execute(store.pool())
        .await
        .unwrap();

    let attached =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::attach_compiled_plan_to_flow_run(
            &store,
            &attachment,
        )
        .await
        .unwrap();

    assert_eq!(attached.compiled_plan_id, Some(compiled.id));
    assert_eq!(attached.status, FlowRunStatus::Running);
    assert_listed(
        &store,
        seeded.application_id,
        shell.id,
        FlowRunStatus::Running,
    )
    .await;

    store
        .update_flow_run(&UpdateFlowRunInput {
            flow_run_id: shell.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "done": true }),
            error_payload: None,
            finished_at: Some(OffsetDateTime::now_utc()),
        })
        .await
        .unwrap();
    assert_listed(
        &store,
        seeded.application_id,
        shell.id,
        FlowRunStatus::Succeeded,
    )
    .await;
}

#[tokio::test]
async fn compiled_plan_rows_are_immutable_per_compile_and_attach_checks_document_scope() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;

    let first = <PgControlPlaneStore as OrchestrationRuntimeRepository>::upsert_compiled_plan(
        &store,
        &UpsertCompiledPlanInput {
            actor_user_id: seeded.actor_user_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            schema_version: "1flowbase.flow/v2".to_string(),
            document_hash: "document-hash-a".to_string(),
            document_updated_at: seeded.draft_updated_at,
            plan: json!({ "marker": "a", "nodes": {}, "topological_order": [] }),
        },
    )
    .await
    .unwrap();
    let second = <PgControlPlaneStore as OrchestrationRuntimeRepository>::upsert_compiled_plan(
        &store,
        &UpsertCompiledPlanInput {
            actor_user_id: seeded.actor_user_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            schema_version: "1flowbase.flow/v2".to_string(),
            document_hash: "document-hash-b".to_string(),
            document_updated_at: seeded.draft_updated_at + time::Duration::seconds(1),
            plan: json!({ "marker": "b", "nodes": {}, "topological_order": [] }),
        },
    )
    .await
    .unwrap();

    assert_ne!(first.id, second.id);
    let stored_first = <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_compiled_plan(
        &store, first.id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(stored_first.document_hash, "document-hash-a");
    assert_eq!(stored_first.plan["marker"], "a");

    let shell = <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_flow_run_shell(
        &store,
        &CreateFlowRunShellInput {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            debug_session_id: "test-debug-session".to_string(),
            flow_schema_version: "1flowbase.flow/v2".to_string(),
            document_hash: "document-hash-a".to_string(),
            run_mode: FlowRunMode::DebugFlowRun,
            target_node_id: None,
            title: "hello".to_string(),
            status: FlowRunStatus::Queued,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            started_at: OffsetDateTime::now_utc(),
            api_key_id: None,
            publication_version_id: None,
            external_user: None,
            external_conversation_id: None,
            external_trace_id: None,
            compatibility_mode: None,
            idempotency_key: None,
        },
    )
    .await
    .unwrap();

    let err =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::attach_compiled_plan_to_flow_run(
            &store,
            &AttachCompiledPlanToFlowRunInput {
                flow_run_id: shell.id,
                compiled_plan_id: second.id,
                flow_schema_version: second.schema_version.clone(),
                document_hash: second.document_hash.clone(),
                status: FlowRunStatus::Running,
            },
        )
        .await
        .unwrap_err();

    assert!(err
        .to_string()
        .contains("flow run compiled plan cannot be attached"));
}

#[tokio::test]
async fn creates_flow_run_shell_and_attaches_compiled_plan_rejects_already_attached_shell() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;

    let shell = <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_flow_run_shell(
        &store,
        &CreateFlowRunShellInput {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            debug_session_id: "test-debug-session".to_string(),
            flow_schema_version: "1flowbase.flow/v2".to_string(),
            document_hash: "test-document-hash".to_string(),
            run_mode: FlowRunMode::DebugFlowRun,
            target_node_id: None,
            title: "hello".to_string(),
            status: FlowRunStatus::Queued,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            started_at: OffsetDateTime::now_utc(),
            api_key_id: None,
            publication_version_id: None,
            external_user: None,
            external_conversation_id: None,
            external_trace_id: None,
            compatibility_mode: None,
            idempotency_key: None,
        },
    )
    .await
    .unwrap();
    let compiled = seed_compiled_plan(&store, &seeded).await;

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::attach_compiled_plan_to_flow_run(
        &store,
        &AttachCompiledPlanToFlowRunInput {
            flow_run_id: shell.id,
            compiled_plan_id: compiled.id,
            flow_schema_version: compiled.schema_version.clone(),
            document_hash: "test-document-hash".to_string(),
            status: FlowRunStatus::Running,
        },
    )
    .await
    .unwrap();

    let err =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::attach_compiled_plan_to_flow_run(
            &store,
            &AttachCompiledPlanToFlowRunInput {
                flow_run_id: shell.id,
                compiled_plan_id: compiled.id,
                flow_schema_version: compiled.schema_version.clone(),
                document_hash: "test-document-hash".to_string(),
                status: FlowRunStatus::Running,
            },
        )
        .await
        .unwrap_err();

    assert!(err
        .to_string()
        .contains("flow run compiled plan cannot be attached"));
    let stored = <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_flow_run(
        &store,
        seeded.application_id,
        shell.id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(stored.compiled_plan_id, Some(compiled.id));
    assert_eq!(stored.status, FlowRunStatus::Running);
}

#[tokio::test]
async fn creates_flow_run_shell_and_attaches_compiled_plan_rejects_mismatched_compiled_plan() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let other_seeded = seed_runtime_base_with_workspace_name(&store, "Runtime Other").await;

    let shell = <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_flow_run_shell(
        &store,
        &CreateFlowRunShellInput {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            debug_session_id: "test-debug-session".to_string(),
            flow_schema_version: "1flowbase.flow/v2".to_string(),
            document_hash: "test-document-hash".to_string(),
            run_mode: FlowRunMode::DebugFlowRun,
            target_node_id: None,
            title: "hello".to_string(),
            status: FlowRunStatus::Queued,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            started_at: OffsetDateTime::now_utc(),
            api_key_id: None,
            publication_version_id: None,
            external_user: None,
            external_conversation_id: None,
            external_trace_id: None,
            compatibility_mode: None,
            idempotency_key: None,
        },
    )
    .await
    .unwrap();
    let other_compiled = seed_compiled_plan(&store, &other_seeded).await;

    let err =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::attach_compiled_plan_to_flow_run(
            &store,
            &AttachCompiledPlanToFlowRunInput {
                flow_run_id: shell.id,
                compiled_plan_id: other_compiled.id,
                flow_schema_version: other_compiled.schema_version.clone(),
                document_hash: "test-document-hash".to_string(),
                status: FlowRunStatus::Running,
            },
        )
        .await
        .unwrap_err();

    assert!(err
        .to_string()
        .contains("flow run compiled plan cannot be attached"));
    let stored = <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_flow_run(
        &store,
        seeded.application_id,
        shell.id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(stored.compiled_plan_id, None);
    assert_eq!(stored.status, FlowRunStatus::Queued);
}

#[tokio::test]
async fn update_flow_run_if_status_does_not_overwrite_cancelled_run() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        OffsetDateTime::now_utc(),
        FlowRunMode::DebugFlowRun,
        None,
    )
    .await;

    let cancelled = <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: run.id,
            status: FlowRunStatus::Cancelled,
            output_payload: json!({}),
            error_payload: None,
            finished_at: Some(OffsetDateTime::now_utc()),
        },
    )
    .await
    .unwrap();
    assert_eq!(cancelled.status, FlowRunStatus::Cancelled);

    let updated =
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run_if_status(
            &store,
            &UpdateFlowRunInput {
                flow_run_id: run.id,
                status: FlowRunStatus::Succeeded,
                output_payload: json!({ "answer": "done" }),
                error_payload: None,
                finished_at: Some(OffsetDateTime::now_utc()),
            },
            FlowRunStatus::Running,
        )
        .await
        .unwrap();

    assert!(updated.is_none());
    let stored = <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_flow_run(
        &store,
        seeded.application_id,
        run.id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(stored.status, FlowRunStatus::Cancelled);
    assert_eq!(stored.output_payload, json!({}));
}

/// BE-001 AC-004: the cancellation terminal owns unfinished node finalization, preserves completed
/// traces, and fences late node creation/completion against the terminal flow row.
#[tokio::test]
async fn cancelled_terminal_finalizes_unfinished_nodes_and_fences_late_writes() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        OffsetDateTime::now_utc(),
        FlowRunMode::AssistantExecution,
        None,
    )
    .await;
    let completed_tool = <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_node_run(
        &store,
        &CreateNodeRunInput {
            flow_run_id: run.id,
            node_id: "tool".to_string(),
            node_type: "tool".to_string(),
            node_alias: "Tool".to_string(),
            status: NodeRunStatus::Running,
            input_payload: json!({}),
            debug_payload: json!({ "call_id": "kept" }),
            started_at: OffsetDateTime::now_utc(),
        },
    )
    .await
    .unwrap();
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::complete_node_run(
        &store,
        &CompleteNodeRunInput {
            node_run_id: completed_tool.id,
            status: NodeRunStatus::Succeeded,
            output_payload: json!({ "result": "kept" }),
            error_payload: None,
            metrics_payload: json!({}),
            debug_payload: json!({ "call_id": "kept" }),
            finished_at: OffsetDateTime::now_utc(),
        },
    )
    .await
    .unwrap();
    let running_llm = <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_node_run(
        &store,
        &CreateNodeRunInput {
            flow_run_id: run.id,
            node_id: "llm".to_string(),
            node_type: "llm".to_string(),
            node_alias: "LLM".to_string(),
            status: NodeRunStatus::Streaming,
            input_payload: json!({}),
            debug_payload: json!({}),
            started_at: OffsetDateTime::now_utc(),
        },
    )
    .await
    .unwrap();

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::commit_flow_run_terminal(
        &store,
        &CommitFlowRunTerminalInput {
            flow_run_id: run.id,
            expected_status: FlowRunStatus::Running,
            require_initial_execution: false,
            tool_delivery_events: Vec::new(),
            result: CommitFlowRunTerminalResult::Cancelled {
                output_payload: json!({ "answer": "partial" }),
                error_payload: None,
            },
            flow_run_event_payload: json!({ "reason": "manual_stop" }),
            terminal_event_payload: json!({ "type": "flow_cancelled", "status": "cancelled" }),
            finished_at: OffsetDateTime::now_utc(),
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
        .unwrap();
    assert_eq!(
        detail
            .node_runs
            .iter()
            .find(|node| node.id == completed_tool.id)
            .unwrap()
            .status,
        NodeRunStatus::Succeeded
    );
    assert_eq!(
        detail
            .node_runs
            .iter()
            .find(|node| node.id == running_llm.id)
            .unwrap()
            .status,
        NodeRunStatus::Cancelled
    );
    assert!(
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_node_run(
            &store,
            &CreateNodeRunInput {
                flow_run_id: run.id,
                node_id: "late".to_string(),
                node_type: "tool".to_string(),
                node_alias: "Late".to_string(),
                status: NodeRunStatus::Running,
                input_payload: json!({}),
                debug_payload: json!({}),
                started_at: OffsetDateTime::now_utc(),
            },
        )
        .await
        .is_err()
    );
    assert!(
        <PgControlPlaneStore as OrchestrationRuntimeRepository>::complete_node_run(
            &store,
            &CompleteNodeRunInput {
                node_run_id: running_llm.id,
                status: NodeRunStatus::Succeeded,
                output_payload: json!({ "answer": "late" }),
                error_payload: None,
                metrics_payload: json!({}),
                debug_payload: json!({}),
                finished_at: OffsetDateTime::now_utc(),
            },
        )
        .await
        .is_err()
    );
}

#[tokio::test]
async fn update_flow_run_if_status_returns_not_found_for_missing_run() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);

    let error = <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run_if_status(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: Uuid::now_v7(),
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "done" }),
            error_payload: None,
            finished_at: Some(OffsetDateTime::now_utc()),
        },
        FlowRunStatus::Running,
    )
    .await
    .unwrap_err();

    assert!(matches!(
        error.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::NotFound("flow_run"))
    ));
}

/// #1366 AC-001: PostgreSQL CAS chooses one terminal owner, and only that owner's result and
/// canonical durable terminal are committed.
#[tokio::test]
async fn competing_terminal_commits_persist_exactly_one_winner() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = Arc::new(PgControlPlaneStore::new(pool));
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        OffsetDateTime::now_utc(),
        FlowRunMode::DebugFlowRun,
        None,
    )
    .await;
    let flow_run_id = run.id;
    let barrier = Arc::new(Barrier::new(2));
    let finished_at = OffsetDateTime::now_utc();

    let succeeded = {
        let store = Arc::clone(&store);
        let barrier = Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            <PgControlPlaneStore as OrchestrationRuntimeRepository>::commit_flow_run_terminal(
                &store,
                &CommitFlowRunTerminalInput {
                    flow_run_id,
                    expected_status: FlowRunStatus::Running,
                    require_initial_execution: false,
                    tool_delivery_events: Vec::new(),
                    result: CommitFlowRunTerminalResult::Succeeded {
                        output_payload: json!({ "answer": "succeeded winner" }),
                    },
                    flow_run_event_payload: json!({ "answer": "succeeded winner" }),
                    terminal_event_payload: json!({
                        "type": "flow_finished",
                        "run_id": flow_run_id,
                        "status": "succeeded",
                        "output": { "answer": "succeeded winner" }
                    }),
                    finished_at,
                },
            )
            .await
            .unwrap()
        })
    };
    let failed = {
        let store = Arc::clone(&store);
        let barrier = Arc::clone(&barrier);
        tokio::spawn(async move {
            barrier.wait().await;
            <PgControlPlaneStore as OrchestrationRuntimeRepository>::commit_flow_run_terminal(
                &store,
                &CommitFlowRunTerminalInput {
                    flow_run_id,
                    expected_status: FlowRunStatus::Running,
                    require_initial_execution: false,
                    tool_delivery_events: Vec::new(),
                    result: CommitFlowRunTerminalResult::Failed {
                        output_payload: json!({ "partial": "failed winner" }),
                        error_payload: json!({ "code": "fixture_failure" }),
                    },
                    flow_run_event_payload: json!({ "code": "fixture_failure" }),
                    terminal_event_payload: json!({
                        "type": "flow_failed",
                        "run_id": flow_run_id,
                        "error_payload": { "code": "fixture_failure" }
                    }),
                    finished_at,
                },
            )
            .await
            .unwrap()
        })
    };

    let succeeded = succeeded.await.unwrap();
    let failed = failed.await.unwrap();
    let winner = match (succeeded, failed) {
        (CommitFlowRunTerminalReceipt::Winner(winner), CommitFlowRunTerminalReceipt::Loser)
        | (
            CommitFlowRunTerminalReceipt::WinnerWithPostCommitProjectionWarning(winner),
            CommitFlowRunTerminalReceipt::Loser,
        )
        | (CommitFlowRunTerminalReceipt::Loser, CommitFlowRunTerminalReceipt::Winner(winner))
        | (
            CommitFlowRunTerminalReceipt::Loser,
            CommitFlowRunTerminalReceipt::WinnerWithPostCommitProjectionWarning(winner),
        ) => winner,
        receipts => panic!("expected one terminal winner and one loser, got {receipts:?}"),
    };

    let stored = <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_flow_run(
        &store,
        seeded.application_id,
        flow_run_id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(stored.status, winner.status);
    assert_eq!(stored.output_payload, winner.output_payload);
    assert_eq!(stored.error_payload, winner.error_payload);

    let flow_events = sqlx::query_as::<_, (String, serde_json::Value)>(
        "select event_type, payload from flow_run_events where flow_run_id = $1",
    )
    .bind(flow_run_id)
    .fetch_all(store.pool())
    .await
    .unwrap();
    let runtime_events = sqlx::query_as::<_, (String, serde_json::Value)>(
        "select event_type, payload from runtime_events where flow_run_id = $1",
    )
    .bind(flow_run_id)
    .fetch_all(store.pool())
    .await
    .unwrap();
    assert_eq!(flow_events.len(), 1);
    assert_eq!(runtime_events.len(), 1);

    match winner.status {
        FlowRunStatus::Succeeded => {
            assert_eq!(flow_events[0].0, "flow_run_completed");
            assert_eq!(runtime_events[0].0, "flow_finished");
            assert_eq!(runtime_events[0].1["status"], "succeeded");
            assert!(stored.error_payload.is_none());
        }
        FlowRunStatus::Failed => {
            assert_eq!(flow_events[0].0, "flow_run_failed");
            assert_eq!(runtime_events[0].0, "flow_failed");
            assert_eq!(runtime_events[0].1["type"], "flow_failed");
            assert_eq!(
                stored.error_payload,
                Some(json!({ "code": "fixture_failure" }))
            );
        }
        status => panic!("unexpected competing terminal winner: {status:?}"),
    }
}

/// #1366 AC-001 authenticity: a real database failure after the CAS/update statement rolls the
/// result and both terminal facts back instead of leaving a half-committed winner.
#[tokio::test]
async fn terminal_commit_rolls_back_state_result_and_events_when_terminal_insert_fails() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        OffsetDateTime::now_utc(),
        FlowRunMode::DebugFlowRun,
        None,
    )
    .await;
    sqlx::query(
        r#"
        create function reject_terminal_commit_fixture() returns trigger
        language plpgsql as $$
        begin
            raise exception 'forced terminal insert failure';
        end;
        $$;
        "#,
    )
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query(
        r#"
        create trigger reject_terminal_commit_fixture
        before insert on runtime_events
        for each row execute function reject_terminal_commit_fixture()
        "#,
    )
    .execute(store.pool())
    .await
    .unwrap();

    let error = <PgControlPlaneStore as OrchestrationRuntimeRepository>::commit_flow_run_terminal(
        &store,
        &CommitFlowRunTerminalInput {
            flow_run_id: run.id,
            expected_status: FlowRunStatus::Running,
            require_initial_execution: false,
            tool_delivery_events: Vec::new(),
            result: CommitFlowRunTerminalResult::Failed {
                output_payload: json!({ "partial": "must roll back" }),
                error_payload: json!({ "code": "must_roll_back" }),
            },
            flow_run_event_payload: json!({ "code": "must_roll_back" }),
            terminal_event_payload: json!({
                "type": "flow_failed",
                "run_id": run.id,
                "error_payload": { "code": "must_roll_back" }
            }),
            finished_at: OffsetDateTime::now_utc(),
        },
    )
    .await
    .unwrap_err();
    assert!(error.to_string().contains("forced terminal insert failure"));

    let stored = <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_flow_run(
        &store,
        seeded.application_id,
        run.id,
    )
    .await
    .unwrap()
    .unwrap();
    assert_eq!(stored.status, FlowRunStatus::Running);
    assert_eq!(stored.output_payload, json!({}));
    assert!(stored.error_payload.is_none());
    assert!(stored.finished_at.is_none());

    let flow_event_count: i64 =
        sqlx::query_scalar("select count(*) from flow_run_events where flow_run_id = $1")
            .bind(run.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    let runtime_event_count: i64 =
        sqlx::query_scalar("select count(*) from runtime_events where flow_run_id = $1")
            .bind(run.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(flow_event_count, 0);
    assert_eq!(runtime_event_count, 0);
}

// Executable native output and its successful sampling terminal share one CAS transaction.
#[tokio::test]
async fn terminal_tool_delivery_is_atomic_and_cas_loser_cannot_publish() {
    use control_plane::ports::{
        AppendRuntimeEventInput, ClaimRuntimeEventDeliveriesInput, RuntimeEventDeliveryScope,
    };
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        OffsetDateTime::now_utc(),
        FlowRunMode::DebugFlowRun,
        None,
    )
    .await;
    let delivery = |marker: &str| AppendRuntimeEventInput {
        flow_run_id: run.id,
        node_run_id: None,
        span_id: None,
        parent_span_id: None,
        event_type: "provider_output_item_done".into(),
        layer: domain::RuntimeEventLayer::RuntimeItem,
        source: domain::RuntimeEventSource::Host,
        trust_level: domain::RuntimeTrustLevel::HostFact,
        item_id: None,
        ledger_ref: None,
        payload: json!({"type":"provider_output_item_done","committed_delivery":true,
            "item":{"type":"custom_tool_call","call_id":marker,"name":"exec","input":"read\0opaque"}}),
        visibility: domain::RuntimeEventVisibility::Workspace,
        durability: domain::RuntimeEventDurability::Durable,
    };
    let input = |marker: &str| CommitFlowRunTerminalInput {
        flow_run_id: run.id,
        expected_status: FlowRunStatus::Running,
        require_initial_execution: false,
        tool_delivery_events: vec![delivery(marker)],
        result: CommitFlowRunTerminalResult::Succeeded {
            output_payload: json!({"answer":"tool sampling"}),
        },
        flow_run_event_payload: json!({"answer":"tool sampling"}),
        terminal_event_payload: json!({"type":"flow_finished","run_id":run.id}),
        finished_at: OffsetDateTime::now_utc(),
    };
    sqlx::query(r#"create function reject_native_terminal_fixture() returns trigger language plpgsql as $$
        begin
            if new.event_type = 'flow_finished' then raise exception 'native terminal failure'; end if;
            return new;
        end; $$;"#).execute(store.pool()).await.unwrap();
    sqlx::query("create trigger reject_native_terminal_fixture before insert on runtime_events for each row execute function reject_native_terminal_fixture()")
        .execute(store.pool()).await.unwrap();
    let error =
        OrchestrationRuntimeRepository::commit_flow_run_terminal(&store, &input("rolled-back"))
            .await
            .unwrap_err();
    assert!(error.to_string().contains("native terminal failure"));
    let stored =
        OrchestrationRuntimeRepository::get_flow_run(&store, seeded.application_id, run.id)
            .await
            .unwrap()
            .unwrap();
    assert_eq!(stored.status, FlowRunStatus::Running);
    let count: i64 = sqlx::query_scalar("select count(*) from runtime_events where flow_run_id=$1")
        .bind(run.id)
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(
        count, 0,
        "tool delivery must roll back with the rejected terminal"
    );
    sqlx::query("drop trigger reject_native_terminal_fixture on runtime_events")
        .execute(store.pool())
        .await
        .unwrap();
    let receipt =
        OrchestrationRuntimeRepository::commit_flow_run_terminal(&store, &input("winner"))
            .await
            .unwrap();
    assert!(matches!(
        receipt,
        CommitFlowRunTerminalReceipt::Winner(_)
            | CommitFlowRunTerminalReceipt::WinnerWithPostCommitProjectionWarning(_)
    ));
    let receipt = OrchestrationRuntimeRepository::commit_flow_run_terminal(&store, &input("loser"))
        .await
        .unwrap();
    assert!(matches!(receipt, CommitFlowRunTerminalReceipt::Loser));
    let rows:Vec<(String,i64,Option<String>)> = sqlx::query_as("select event_type,sequence,delivery_status from runtime_events where flow_run_id=$1 order by sequence")
        .bind(run.id).fetch_all(store.pool()).await.unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].0, "provider_output_item_done");
    assert_eq!(rows[0].2.as_deref(), Some("pending"));
    assert_eq!(rows[1].0, "flow_finished");
    assert!(rows[0].1 < rows[1].1);
    let batch = OrchestrationRuntimeRepository::claim_runtime_event_deliveries(
        &store,
        &ClaimRuntimeEventDeliveriesInput {
            flow_run_id: run.id,
            scope: RuntimeEventDeliveryScope::Start,
            include_membership: true,
            limit: 8,
            lease_seconds: 30,
        },
    )
    .await
    .unwrap();
    let proof = batch
        .closed_proof
        .as_ref()
        .expect("successful native tool terminal must close membership");
    assert!(matches!(
        proof.upper,
        control_plane::ports::RuntimeEventDeliveryUpperBoundary::SuccessfulTerminal { .. }
    ));
    assert!(batch
        .events
        .iter()
        .all(|event| event.sequence < proof.upper.event_sequence()));
    assert_eq!(batch.claims.len(), 1);
    assert_eq!(batch.events.len(), 1);
    assert_eq!(batch.claims[0].event.payload["item"]["call_id"], "winner");
    assert_eq!(
        batch.claims[0].event.payload["item"]["input"],
        "read\0opaque"
    );
}

#[tokio::test]
async fn interrupted_execution_terminal_closes_nodes_only_for_cas_winner() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    // Ordinary Failed keeps its existing semantics; only the explicit root-loss
    // result owns unfinished nodes, and a losing CAS owns no node writes.
    for scenario in ["interrupted_winner", "interrupted_loser", "ordinary_failed"] {
        let run = seed_flow_run_with_mode(
            &store,
            &seeded,
            &compiled,
            OffsetDateTime::now_utc(),
            FlowRunMode::PublishedApiRun,
            None,
        )
        .await;
        let node_started = run.started_at + Duration::seconds(1);
        for (index, status) in [
            NodeRunStatus::Running,
            NodeRunStatus::WaitingCallback,
            NodeRunStatus::Failed,
            NodeRunStatus::Succeeded,
        ]
        .into_iter()
        .enumerate()
        {
            let node = <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_node_run(
                &store,
                &CreateNodeRunInput {
                    flow_run_id: run.id,
                    node_id: format!("node-{index}"),
                    node_type: "llm".into(),
                    node_alias: format!("Node {index}"),
                    status: NodeRunStatus::Running,
                    input_payload: json!({"input": "retained\u{0000}input"}),
                    debug_payload: json!({"debug": "retained\u{0000}debug"}),
                    started_at: node_started,
                },
            )
            .await
            .unwrap();
            <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_node_run(
                &store,
                &UpdateNodeRunInput {
                    node_run_id: node.id,
                    status,
                    output_payload: json!({"partial": "retained\u{0000}output"}),
                    error_payload: Some(
                        json!({"code": "upstream_original", "message": "retained\u{0000}error"}),
                    ),
                    metrics_payload: json!({"tokens": 7}),
                    debug_payload: json!({"debug": "retained\u{0000}debug"}),
                    finished_at: matches!(status, NodeRunStatus::Failed | NodeRunStatus::Succeeded)
                        .then_some(node_started),
                },
            )
            .await
            .unwrap();
        }
        let before =
            <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_application_run_detail(
                &store,
                seeded.application_id,
                run.id,
            )
            .await
            .unwrap()
            .unwrap();
        let error_payload = json!({"code": "stream_terminal_missing"});
        let result = if scenario == "ordinary_failed" {
            CommitFlowRunTerminalResult::Failed {
                output_payload: json!({"partial": true}),
                error_payload: error_payload.clone(),
            }
        } else {
            CommitFlowRunTerminalResult::InterruptedExecution {
                output_payload: json!({"partial": true}),
                error_payload: error_payload.clone(),
            }
        };
        let finished_at = node_started + Duration::seconds(1);
        let receipt = <PgControlPlaneStore as OrchestrationRuntimeRepository>::commit_flow_run_terminal(&store, &CommitFlowRunTerminalInput {
            flow_run_id: run.id,
            expected_status: if scenario == "interrupted_loser" { FlowRunStatus::Queued }
                else { FlowRunStatus::Running },
            require_initial_execution: false,
            tool_delivery_events: Vec::new(),
            result,
            flow_run_event_payload: error_payload.clone(),
            terminal_event_payload: json!({"type": "flow_failed", "run_id": run.id, "error_payload": error_payload}),
            finished_at,
        }).await.unwrap();
        let after =
            <PgControlPlaneStore as OrchestrationRuntimeRepository>::get_application_run_detail(
                &store,
                seeded.application_id,
                run.id,
            )
            .await
            .unwrap()
            .unwrap();
        if scenario == "interrupted_loser" {
            assert!(matches!(receipt, CommitFlowRunTerminalReceipt::Loser));
            assert_eq!(after.flow_run, before.flow_run);
        } else {
            assert!(matches!(
                receipt,
                CommitFlowRunTerminalReceipt::Winner(_)
                    | CommitFlowRunTerminalReceipt::WinnerWithPostCommitProjectionWarning(_)
            ));
            assert_eq!(after.flow_run.status, FlowRunStatus::Failed);
            assert_eq!(after.flow_run.finished_at, Some(finished_at));
        }
        assert_eq!(after.node_runs.len(), before.node_runs.len());
        for mut expected in before.node_runs {
            if scenario == "interrupted_winner"
                && matches!(
                    expected.status,
                    NodeRunStatus::Running | NodeRunStatus::WaitingCallback
                )
            {
                expected.status = NodeRunStatus::Failed;
                expected.finished_at = Some(finished_at);
            }
            let actual = after
                .node_runs
                .iter()
                .find(|node| node.id == expected.id)
                .unwrap();
            assert_eq!(actual, &expected, "node mutation violated {scenario}");
        }
        let terminal_count: i64 = sqlx::query_scalar(
            "select count(*) from runtime_events where flow_run_id = $1 and event_type = 'flow_failed'",
        ).bind(run.id).fetch_one(store.pool()).await.unwrap();
        assert_eq!(
            terminal_count,
            if scenario == "interrupted_loser" {
                0
            } else {
                1
            }
        );
    }
}
