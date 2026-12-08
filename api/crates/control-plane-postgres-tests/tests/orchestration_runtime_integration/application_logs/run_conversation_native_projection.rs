use super::*;
use control_plane_contracts::application_public_runtime::ApplicationPublishedFlowRunRepository;
use control_plane_contracts::ports::ApplicationRunLogContext;

// #2090: the native (client protocol) projection path. A native call keeps its
// request facts in `log_context`, so these tests exercise the projection that
// serves a running call rather than the retained-payload path.

#[tokio::test]
async fn native_running_run_projects_prompt_context_and_completed_output_items() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 09:00:00 UTC);
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "native-running",
        started_at,
        json!({
            "__native_model_prompt_context": {
                "system": [{ "text": "Codex desktop context." }],
                "messages": []
            },
            "node-start": {
                "system": "Codex desktop context.",
                "query": "old question",
                "model": "gpt-native"
            }
        }),
        Some(json!({
            "role": "user",
            "type": "message",
            "content": [{ "text": "current question" }]
        })),
    )
    .await;
    append_provider_output_item(
        &store,
        run.id,
        json!({
            "type": "custom_tool_call",
            "call_id": "call-1",
            "name": "exec",
            "input": "ls"
        }),
    )
    .await;
    append_provider_output_item(
        &store,
        run.id,
        json!({
            "type": "message",
            "id": "message-1",
            "role": "assistant",
            "phase": "final_answer",
            "content": [{ "type": "output_text", "text": "done" }]
        }),
    )
    .await;

    // Running tasks expose the current input and context; completed provider
    // facts remain available in output state without becoming extra turns.
    let page = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items[0].query.as_deref(), Some("current question"));
    assert_eq!(page.items[0].model.as_deref(), Some("gpt-native"));
    assert_eq!(page.items[0].status, "running");
    assert!(
        page.items[0].answer.is_none(),
        "a running task does not claim a final answer"
    );
    assert_eq!(page.items[0].detail_run_id, Some(run.id));
    assert_eq!(
        page.contexts
            .iter()
            .map(|context| (
                context.role.as_str(),
                context.context_source.as_str(),
                context.content.as_str(),
            ))
            .collect::<Vec<_>>(),
        vec![("system", "client_request", "Codex desktop context.")],
        "only the client-submitted context is projected"
    );
    let output_state = page.output_state.as_ref().unwrap();
    assert_eq!(output_state.status, "running");
    assert_eq!(output_state.output_source, "provider_output_item");
    assert_eq!(output_state.output_item_count, 2);
    assert_eq!(page.newest_sequence, Some(0));

    // #2090 AC-001: the task row carries the same observed prompt while running,
    // without waiting for the run projection to be rebuilt.
    let task = store
        .get_application_run_log_task(seeded.application_id, run.id)
        .await
        .unwrap()
        .expect("task row");
    assert_eq!(task.user_input.as_deref(), Some("current question"));
    assert_eq!(task.outcome, "in_progress");
}

#[tokio::test]
async fn native_projection_keeps_client_context_and_excludes_execution_context() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 09:30:00 UTC);
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "native-context-sources",
        started_at,
        json!({
            "__native_model_prompt_context": {
                "system": [{ "text": "client system" }],
                "messages": [
                    {
                        "role": "developer",
                        "content": [{ "type": "input_text", "text": "developer instructions" }]
                    }
                ]
            },
            "node-start": { "system": "application system", "query": "q" }
        }),
        Some(json!({ "role": "user", "content": "q" })),
    )
    .await;
    let node_run = <PgControlPlaneStore as OrchestrationRuntimeRepository>::create_node_run(
        &store,
        &CreateNodeRunInput {
            flow_run_id: run.id,
            node_id: "node-llm".to_string(),
            node_type: "llm".to_string(),
            node_alias: "LLM".to_string(),
            status: NodeRunStatus::Running,
            input_payload: json!({
                "prompt_messages": [{ "role": "system", "content": "effective system" }]
            }),
            debug_payload: json!({}),
            started_at,
        },
    )
    .await
    .unwrap();
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::complete_node_run(
        &store,
        &CompleteNodeRunInput {
            node_run_id: node_run.id,
            status: NodeRunStatus::Succeeded,
            output_payload: json!({ "answer": "current answer" }),
            error_payload: None,
            metrics_payload: json!({}),
            debug_payload: json!({
                "llm_context": { "effective_system": "effective system" }
            }),
            finished_at: started_at + Duration::seconds(1),
        },
    )
    .await
    .unwrap();

    let persisted_effective: Option<String> = sqlx::query_scalar(
        "select content from application_run_conversation_message_items where flow_run_id=$1 and context_source='effective_prompt'")
        .bind(run.id).fetch_optional(store.pool()).await.unwrap();
    assert!(
        persisted_effective.is_none(),
        "node completion must not invent request context"
    );
    let retained: Value =
        sqlx::query_scalar("select input_payload from node_run_records where id=$1")
            .bind(node_run.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(
        retained["prompt_messages"][0]["content"],
        "effective system"
    );

    let page = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(
        page.contexts
            .iter()
            .map(|context| (
                context.role.as_str(),
                context.context_source.as_str(),
                context.content.as_str(),
            ))
            .collect::<Vec<_>>(),
        vec![
            ("system", "client_request", "client system"),
            ("developer", "client_request", "developer instructions"),
        ]
    );
    assert!(
        page.items
            .iter()
            .all(|item| item.role.as_deref() != Some("system")
                && item.role.as_deref() != Some("developer")),
        "context never becomes part of the paged conversation stream"
    );
}

#[tokio::test]
async fn native_node_updates_do_not_invent_request_prompts_or_compaction() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 09:45:00 UTC);
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "node-context-writes",
        started_at,
        json!({"node-start": {"query": "q"}}),
        Some(json!({"role": "user", "content": "q"})),
    )
    .await;
    let node = store
        .create_node_run(&CreateNodeRunInput {
            flow_run_id: run.id,
            node_id: "node-llm".into(),
            node_type: "llm".into(),
            node_alias: "LLM".into(),
            status: NodeRunStatus::Running,
            input_payload: json!({"prompt_messages": [
                {"role": "system", "content": "中文回复"},
                {"role": "user", "content": "internal compacted summary"}
            ]}),
            debug_payload: json!({}),
            started_at,
        })
        .await
        .unwrap();
    // Identical explicit timestamps must not hide changed node debug facts.
    for effective in ["first effective system", "second effective system"] {
        store
            .update_node_run(&UpdateNodeRunInput {
                node_run_id: node.id,
                status: NodeRunStatus::Running,
                output_payload: json!({}),
                error_payload: None,
                metrics_payload: json!({}),
                debug_payload: json!({"llm_context": {"effective_system": effective}}),
                finished_at: Some(started_at),
            })
            .await
            .unwrap();
        let invented: i64 = sqlx::query_scalar("select count(*) from application_run_conversation_message_items where flow_run_id=$1 and context_source is not null")
            .bind(run.id).fetch_one(store.pool()).await.unwrap();
        assert_eq!(invented, 0);
        let retained: Value =
            sqlx::query_scalar("select debug_payload from node_run_records where id=$1")
                .bind(node.id)
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(retained["llm_context"]["effective_system"], effective);
    }
    store.complete_node_run(&CompleteNodeRunInput {
        node_run_id: node.id, status: NodeRunStatus::Succeeded,
        output_payload: json!({}), error_payload: None, metrics_payload: json!({}),
        debug_payload: json!({"llm_context": {"effective_system": "completed effective system"}}),
        finished_at: started_at,
    }).await.unwrap();
    let page = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert!(page.contexts.is_empty());
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].query.as_deref(), Some("q"));
    let retained: Value =
        sqlx::query_scalar("select input_payload from node_run_records where id=$1")
            .bind(node.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(
        retained["prompt_messages"][1]["content"],
        "internal compacted summary"
    );
}

#[tokio::test]
async fn native_persisted_answer_is_projected_with_its_source_and_replaced_by_a_formal_item() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 10:00:00 UTC);
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "native-persisted-answer",
        started_at,
        json!({
            "__native_model_prompt_context": { "system": [], "messages": [] },
            "node-start": { "system": "title system", "query": "title question" }
        }),
        Some(json!({ "role": "user", "content": "title question" })),
    )
    .await;
    // The title-call shape: a task anchor whose answer is persisted on the run
    // without any provider output item.
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run_payloads(
        &store,
        &UpdateFlowRunPayloadsInput {
            flow_run_id: run.id,
            input_payload: run.input_payload.clone(),
            output_payload: json!({
                "answer": "{\"title\":\"Review quality gates\"}",
                "answer_segments": [{ "kind": "message", "text": "review" }]
            }),
            error_payload: None,
        },
    )
    .await
    .unwrap();

    // An in-flight payload stays in the original record, not the visible answer projection.
    let page = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items[0].query.as_deref(), Some("title question"));
    assert!(
        page.items[0].answer.is_none(),
        "a persisted in-flight payload is not a completed business answer"
    );
    let retained: serde_json::Value =
        sqlx::query_scalar("select output_payload from flow_runs where id=$1")
            .bind(run.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(retained["answer"], "{\"title\":\"Review quality gates\"}");
    assert_eq!(
        page.output_state.as_ref().unwrap().output_source,
        "none",
        "a retained in-flight payload is not the source of a visible final answer"
    );
    let running_task = store
        .get_application_run_log_task(seeded.application_id, run.id)
        .await
        .unwrap()
        .expect("task row");
    assert!(
        running_task.final_output.is_none(),
        "persisted output requires successful completion"
    );
    assert_eq!(
        running_task.outcome, "in_progress",
        "an observed answer does not claim completion while the call runs"
    );

    // #2090 AC-002: a formal output item that arrives later owns the answer, and
    // the persisted fallback is not counted twice.
    append_provider_output_item(
        &store,
        run.id,
        json!({
            "type": "message",
            "id": "message-formal",
            "role": "assistant",
            "phase": "final_answer",
            "content": [{ "type": "output_text", "text": "formal answer" }]
        }),
    )
    .await;
    let replaced =
        run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(replaced.total_count, 1);
    assert_eq!(replaced.items[0].id, page.items[0].id);
    assert!(replaced.items[0].answer.is_none());
    assert_eq!(replaced.output_state.as_ref().unwrap().output_item_count, 1);

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "formal answer" }),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(2)),
        },
    )
    .await
    .unwrap();
    let finished_task = store
        .get_application_run_log_task(seeded.application_id, run.id)
        .await
        .unwrap()
        .expect("task row");
    assert_eq!(finished_task.outcome, "final_answer_observed");
    assert_eq!(finished_task.final_output.as_deref(), Some("formal answer"));
    let final_page =
        run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(final_page.items[0].id, page.items[0].id);
    assert_eq!(final_page.items[0].answer.as_deref(), Some("formal answer"));
}

#[tokio::test]
async fn native_tool_call_items_do_not_hide_a_persisted_answer() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 10:15:00 UTC);
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "native-tool-call-with-answer",
        started_at,
        json!({
            "__native_model_prompt_context": { "system": [], "messages": [] },
            "node-start": { "query": "q" }
        }),
        Some(json!({ "role": "user", "content": "run it" })),
    )
    .await;
    // A tool-call round is a formal output item, but it is not the answer.
    append_provider_output_item(
        &store,
        run.id,
        json!({
            "type": "custom_tool_call",
            "call_id": "call-1",
            "name": "exec",
            "input": "date"
        }),
    )
    .await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "the final answer" }),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(4)),
        },
    )
    .await
    .unwrap();

    let page = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].query.as_deref(), Some("run it"));
    assert_eq!(page.items[0].answer.as_deref(), Some("the final answer"));
    let tool_name: String = sqlx::query_scalar("select payload#>>'{item,name}' from runtime_events where flow_run_id=$1 and event_type='provider_output_item_done'")
        .bind(run.id).fetch_one(store.pool()).await.unwrap();
    assert_eq!(
        tool_name, "exec",
        "tool execution remains retained outside chat"
    );
    assert_eq!(
        page.output_state.as_ref().unwrap().output_source,
        "persisted_answer",
        "the state names where the visible answer came from"
    );
}

#[tokio::test]
async fn native_projection_refreshes_when_late_facts_arrive() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 10:30:00 UTC);
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "native-late-facts",
        started_at,
        json!({
            "__native_model_prompt_context": { "system": [], "messages": [] },
            "node-start": { "query": "q" }
        }),
        None,
    )
    .await;

    let first = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(first.total_count, 1);
    assert_eq!(first.items[0].role, None);
    assert_eq!(first.items[0].output_source.as_deref(), Some("none"));

    // The client prompt and a completed output item arrive after the first read.
    sqlx::query(
        "update flow_runs set log_context = log_context || jsonb_build_object('prompt', $2::jsonb) where id = $1",
    )
    .bind(run.id)
    .bind(json!({ "role": "user", "content": "late question" }).to_string())
    .execute(store.pool())
    .await
    .unwrap();
    append_provider_output_item(
        &store,
        run.id,
        json!({
            "type": "message",
            "id": "message-late",
            "role": "assistant",
            "phase": "final_answer",
            "content": [{ "type": "output_text", "text": "late answer" }]
        }),
    )
    .await;

    let refreshed =
        run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(refreshed.items.len(), 1);
    assert_eq!(refreshed.items[0].id, first.items[0].id);
    assert_eq!(refreshed.items[0].query.as_deref(), Some("late question"));
    assert!(refreshed.items[0].answer.is_none());
    let task = store
        .get_application_run_log_task(seeded.application_id, run.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.final_output.as_deref(), Some("late answer"));
    assert_eq!(task.outcome, "in_progress");
    store
        .update_flow_run(&UpdateFlowRunInput {
            flow_run_id: run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({"answer":"late answer"}),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(2)),
        })
        .await
        .unwrap();
    let complete =
        run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(complete.items[0].id, first.items[0].id);
    assert_eq!(complete.items[0].answer.as_deref(), Some("late answer"));
}

#[tokio::test]
async fn run_conversation_keeps_message_ids_and_reports_updated_existing_items() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 11:00:00 UTC);
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "native-updated-item",
        started_at,
        json!({
            "__native_model_prompt_context": { "system": [], "messages": [] },
            "node-start": { "query": "q" }
        }),
        Some(json!({ "role": "user", "content": "current question" })),
    )
    .await;

    let running = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    let prompt_id = running.items[0].id;
    assert_eq!(running.items[0].status, "running");

    <PgControlPlaneStore as OrchestrationRuntimeRepository>::update_flow_run(
        &store,
        &UpdateFlowRunInput {
            flow_run_id: run.id,
            status: FlowRunStatus::Succeeded,
            output_payload: json!({ "answer": "final answer" }),
            error_payload: None,
            finished_at: Some(started_at + Duration::seconds(3)),
        },
    )
    .await
    .unwrap();

    // #2090 AC-004: an updated item keeps its identity so a client can replace
    // the stale copy instead of showing both.
    let finished =
        run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(finished.items[0].id, prompt_id);
    assert_eq!(finished.items[0].status, "succeeded");
    assert_eq!(finished.items.len(), 1);
    assert_eq!(finished.items[0].query.as_deref(), Some("current question"));
    assert_eq!(finished.items[0].answer.as_deref(), Some("final answer"));
    assert_eq!(
        finished.items[0].output_source.as_deref(),
        Some("persisted_answer")
    );
}

#[tokio::test]
async fn run_conversation_after_cursor_drains_a_backlog_larger_than_one_page() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-06-26 11:30:00 UTC);
    let api_key_id = seed_application_api_key(&store, &seeded).await;
    let mut ids = Vec::new();
    let mut conversation_id = None;
    let mut watermark = None;
    for index in 0..13 {
        let debug_session_id = format!("native-backlog-{index}");
        let run = ApplicationPublishedFlowRunRepository::create_published_flow_run(
            &store,
            &CreateFlowRunInput {
                application_run_log_context: Some(ApplicationRunLogContext {
                    identity_status: "identified".into(),
                    protocol: Some("openai_responses".into()),
                    thread_id: Some("thread-native-cursor-backlog".into()),
                    turn_id: Some(format!("turn-{debug_session_id}")),
                    prompt: Some(json!({"role": "user", "content": format!("question-{index}")})),
                    ..Default::default()
                }),
                actor_user_id: seeded.actor_user_id,
                application_id: seeded.application_id,
                flow_id: seeded.flow_id,
                flow_draft_id: seeded.draft_id,
                compiled_plan_id: compiled.id,
                debug_session_id: debug_session_id.to_string(),
                flow_schema_version: compiled.schema_version.clone(),
                document_hash: compiled.document_hash.clone(),
                run_mode: FlowRunMode::PublishedApiRun,
                target_node_id: None,
                title: "native run conversation".into(),
                status: FlowRunStatus::Running,
                input_payload: json!({"node-start": {"query": format!("question-{index}")}}),
                started_at: started_at + Duration::seconds(index * 2),
                api_key_id: Some(api_key_id),
                publication_version_id: Some(Uuid::now_v7()),
                assistant_conversation_id: None,
                external_user: None,
                external_conversation_id: None,
                external_trace_id: None,
                compatibility_mode: Some("openai-responses".into()),
                idempotency_key: Some(format!("native-{debug_session_id}")),
            },
        )
        .await
        .unwrap()
        .flow_run;
        append_provider_output_item(&store, run.id, json!({
            "type": "custom_tool_call", "call_id": format!("call-{index}"), "name": "exec", "input": "ls"
        })).await;
        store
            .update_flow_run(&UpdateFlowRunInput {
                flow_run_id: run.id,
                status: FlowRunStatus::Succeeded,
                output_payload: json!({"answer": format!("answer-{index}")}),
                error_payload: None,
                finished_at: Some(started_at + Duration::seconds(index * 2 + 1)),
            })
            .await
            .unwrap();
        ids.push(run.id);
        if index == 0 {
            conversation_id = store
                .get_application_run_log_task(seeded.application_id, run.id)
                .await
                .unwrap()
                .unwrap()
                .log_conversation_id;
        }
        if index == 5 {
            let first = store
                .list_application_conversation_runs_page(
                    seeded.application_id,
                    ListApplicationConversationRunsPageInput {
                        external_conversation_id: conversation_id.unwrap().to_string(),
                        around_run_id: None,
                        before_run_id: None,
                        after_run_id: None,
                        limit: 5,
                    },
                )
                .await
                .unwrap();
            assert_eq!(
                first.items.iter().map(|item| item.id).collect::<Vec<_>>(),
                ids[1..]
            );
            assert!(first.has_before);
            assert!(!first.has_after);
            watermark = first.after_cursor;
        }
    }
    let mut collected = Vec::new();
    let mut after = Some(watermark.expect("latest business turn cursor"));
    let mut pages = 0;
    while let Some(cursor) = after {
        let page = store
            .list_application_conversation_runs_page(
                seeded.application_id,
                ListApplicationConversationRunsPageInput {
                    external_conversation_id: conversation_id.unwrap().to_string(),
                    around_run_id: None,
                    before_run_id: None,
                    after_run_id: Some(cursor),
                    limit: 5,
                },
            )
            .await
            .unwrap();
        for item in &page.items {
            let index = ids.iter().position(|id| *id == item.id).unwrap();
            assert_eq!(
                item.query.as_deref(),
                Some(format!("question-{index}").as_str())
            );
            assert_eq!(
                item.answer.as_deref(),
                Some(format!("answer-{index}").as_str())
            );
        }
        collected.extend(page.items.iter().map(|item| item.id));
        after = page.has_after.then_some(page.after_cursor).flatten();
        pages += 1;
        assert!(pages <= 2, "catch-up must terminate after two pages");
    }
    assert_eq!(pages, 2);
    assert_eq!(
        collected,
        ids[6..],
        "catch-up yields every new task exactly once, in order"
    );
    let wrong_scope = store
        .list_application_conversation_runs_page(
            Uuid::now_v7(),
            ListApplicationConversationRunsPageInput {
                external_conversation_id: conversation_id.unwrap().to_string(),
                around_run_id: None,
                before_run_id: None,
                after_run_id: watermark,
                limit: 5,
            },
        )
        .await
        .unwrap();
    assert!(wrong_scope.items.is_empty());
}

#[tokio::test]
async fn request_history_migration_removes_derived_context_and_preserves_facts_and_cursors() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "request-provenance-migration",
        datetime!(2026-09-29 09:00:00 UTC),
        json!({"__native_model_prompt_context": {"system": [{"text": "client system"}]}}),
        Some(json!({"role": "user", "content": "client summary\u{0000} and literal \\u0000"})),
    )
    .await;
    append_provider_output_item(
        &store,
        run.id,
        json!({
            "id": "compaction-result", "type": "compaction", "summary": "actual compaction output",
            "_log_source_revision": "v5:provider-owned-field", "opaque": "output\u{0000}value"
        }),
    )
    .await;
    let original_page =
        run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    // Recreate v5 with both fabricated layers. Only the version changes for
    // real facts; opaque source items and raw NUL-bearing content must survive.
    sqlx::query("update application_run_conversation_message_items set projection_version=5, source_revision=regexp_replace(source_revision,'^v7:','v5:'), native_message=jsonb_set(native_message,'{_log_source_revision}',to_jsonb(regexp_replace(native_message->>'_log_source_revision','^v7:','v5:'))), raw_json_payloads=case when raw_json_payloads ? 'native_message' then jsonb_set(raw_json_payloads,'{native_message}',to_jsonb(replace(runtime_original_json(native_message,raw_json_payloads,'native_message')::text,'v7:','v5:'))) else raw_json_payloads end where flow_run_id=$1")
        .bind(run.id).execute(store.pool()).await.unwrap();
    let before = sqlx::query_as::<_, (Uuid, i64, Value)>(
        "select id,display_sequence,runtime_original_json(native_message,raw_json_payloads,'native_message') from application_run_conversation_message_items where flow_run_id=$1 order by display_sequence"
    ).bind(run.id).fetch_all(store.pool()).await.unwrap();
    for (index, source) in ["application_config", "effective_prompt"]
        .iter()
        .enumerate()
    {
        sqlx::query("insert into application_run_conversation_message_items(id,scope_id,application_id,flow_run_id,display_sequence,source_kind,role,content,can_open_detail,is_current,status,started_at,projection_version,context_source,source_revision) select $2,scope_id,application_id,flow_run_id,$3,source_kind,'system','fabricated context',false,false,status,started_at,5,$4,source_revision from application_run_conversation_message_items where flow_run_id=$1 and context_source='client_request'")
            .bind(run.id).bind(Uuid::now_v7()).bind(1_000_001_i64 + index as i64)
            .bind(source).execute(store.pool()).await.unwrap();
    }
    let migration = include_str!("../../../../storage/durable/postgres/migrations/20260929190000_request_history_context_provenance.sql");
    sqlx::raw_sql(migration)
        .execute(store.pool())
        .await
        .unwrap();
    let after = sqlx::query_as::<_, (Uuid, i64, Value)>(
        "select id,display_sequence,runtime_original_json(native_message,raw_json_payloads,'native_message') from application_run_conversation_message_items where flow_run_id=$1 order by display_sequence"
    ).bind(run.id).fetch_all(store.pool()).await.unwrap();
    assert_eq!(after.len(), before.len());
    for ((id, sequence, mut original), (new_id, new_sequence, restored)) in
        before.into_iter().zip(after)
    {
        assert_eq!((id, sequence), (new_id, new_sequence));
        let revision = original["_log_source_revision"]
            .as_str()
            .unwrap()
            .replacen("v5:", "v6:", 1);
        original["_log_source_revision"] = json!(revision);
        assert_eq!(original, restored, "only the derived revision may change");
    }
    // The historical migration upgrades to v6. The current writer owns the
    // subsequent v7 rebuild; GET intentionally never repairs stored facts.
    let retained = store
        .get_flow_run(seeded.application_id, run.id)
        .await
        .unwrap()
        .unwrap();
    store
        .update_flow_run(&UpdateFlowRunInput {
            flow_run_id: retained.id,
            status: retained.status,
            output_payload: retained.output_payload,
            error_payload: retained.error_payload,
            finished_at: retained.finished_at,
        })
        .await
        .unwrap();
    let page = run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
    assert_eq!(page.contexts.len(), 1);
    assert_eq!(page.contexts[0].content, "client system");
    assert_eq!(
        page.items[0].query.as_deref(),
        original_page.items[0].query.as_deref()
    );
    // A real compaction output remains formal output evidence, unlike an
    // internally restored summary inserted into a model prompt.
    let outputs: i64 = sqlx::query_scalar("select count(*) from application_run_conversation_message_items where flow_run_id=$1 and native_message->'_source_item'->>'type'='compaction' and source_revision like 'v7:%'")
        .bind(run.id).fetch_one(store.pool()).await.unwrap();
    assert_eq!(outputs, 1);
    sqlx::raw_sql(migration)
        .execute(store.pool())
        .await
        .unwrap();
    assert_eq!(
        run_conversation_page(&store, seeded.application_id, run.id, None, None, 5)
            .await
            .contexts
            .len(),
        1
    );
}

/// A native (client protocol) run keeps its request facts in `log_context`, so
/// it exercises the native projection rather than the retained-payload path.
async fn seed_native_run_conversation_flow_run(
    store: &PgControlPlaneStore,
    seeded: &RuntimeSeedState,
    compiled: &domain::CompiledPlanRecord,
    debug_session_id: &str,
    started_at: OffsetDateTime,
    input_payload: serde_json::Value,
    prompt: Option<serde_json::Value>,
) -> domain::FlowRunRecord {
    let api_key_id = seed_application_api_key(store, seeded).await;
    ApplicationPublishedFlowRunRepository::create_published_flow_run(
        store,
        &CreateFlowRunInput {
            application_run_log_context: Some(ApplicationRunLogContext {
                identity_status: "identified".into(),
                protocol: Some("openai_responses".into()),
                thread_id: Some(format!("thread-{debug_session_id}")),
                turn_id: Some(format!("turn-{debug_session_id}")),
                prompt,
                ..Default::default()
            }),
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            compiled_plan_id: compiled.id,
            debug_session_id: debug_session_id.to_string(),
            flow_schema_version: compiled.schema_version.clone(),
            document_hash: compiled.document_hash.clone(),
            run_mode: FlowRunMode::PublishedApiRun,
            target_node_id: None,
            title: "native run conversation".into(),
            status: FlowRunStatus::Running,
            input_payload,
            started_at,
            api_key_id: Some(api_key_id),
            publication_version_id: Some(Uuid::now_v7()),
            assistant_conversation_id: None,
            external_user: None,
            external_conversation_id: None,
            external_trace_id: None,
            compatibility_mode: Some("openai-responses".into()),
            idempotency_key: Some(format!("native-{debug_session_id}")),
        },
    )
    .await
    .unwrap()
    .flow_run
}

async fn append_provider_output_item(
    store: &PgControlPlaneStore,
    flow_run_id: Uuid,
    item: serde_json::Value,
) {
    store
        .append_runtime_event(&AppendRuntimeEventInput {
            flow_run_id,
            node_run_id: None,
            span_id: None,
            parent_span_id: None,
            event_type: "provider_output_item_done".into(),
            layer: domain::RuntimeEventLayer::AgentTransition,
            source: domain::RuntimeEventSource::Host,
            trust_level: domain::RuntimeTrustLevel::HostFact,
            item_id: None,
            ledger_ref: None,
            visibility: domain::RuntimeEventVisibility::Workspace,
            durability: domain::RuntimeEventDurability::Durable,
            payload: json!({ "item": item }),
        })
        .await
        .unwrap();
}

async fn run_conversation_page(
    store: &PgControlPlaneStore,
    application_id: Uuid,
    run_id: Uuid,
    before_sequence: Option<i64>,
    after_sequence: Option<i64>,
    limit: i64,
) -> control_plane::ports::ApplicationRunConversationMessageItemsPage {
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::list_application_run_conversation_message_items_page(
        store,
        application_id,
        run_id,
        ListApplicationRunConversationMessageItemsPageInput {
            before_sequence,
            after_sequence,
            limit,
        },
    )
    .await
    .unwrap()
}

#[path = "run_conversation_native_projection/incremental.rs"]
mod incremental;

#[tokio::test]
async fn issue_2674_anchor_prompt_falls_back_only_to_current_run_input() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    for (index, prompt) in [
        None,
        Some(json!({"type":"message","content_omitted":true})),
        Some(json!({"role":"user","content":""})),
        Some(json!({"role":"user","content":" \n\t "})),
    ]
    .into_iter()
    .enumerate()
    {
        let current = format!("\n  当前-{index}\u{0000} text; literal \\u0000\n  ");
        assert_ne!(
            current,
            current.trim(),
            "fixture must expose boundary trimming"
        );
        let run = seed_native_run_conversation_flow_run(
            &store, &seeded, &compiled, &format!("recover-current-{index}"),
            datetime!(2026-10-25 01:00:00 UTC),
            json!({
                "__native_model_prompt_context":{"system":[{"text":"client context"}]},
                "query":" \n\t ",
                "node-start":{"query":current,"history":[{"role":"user","content":"never recover history"}]}
            }), prompt,
        ).await;
        let page =
            run_conversation_page(&store, seeded.application_id, run.id, None, None, 5).await;
        assert_eq!(page.items.len(), 1);
        assert_eq!(page.items[0].query.as_deref(), Some(current.as_str()));
        assert_eq!(page.contexts[0].content, "client context");
        let (content, source_key): (String, Option<String>) = sqlx::query_as(
            "select coalesce(raw_json_payloads->>'content',to_json(content)::text),source_item_key from application_run_conversation_message_items where flow_run_id=$1 and role='user'"
        ).bind(run.id).fetch_one(store.pool()).await.unwrap();
        assert_eq!(serde_json::from_str::<String>(&content).unwrap(), current);
        assert_eq!(
            source_key.as_deref(),
            Some(format!("prompt:{}", run.id).as_str())
        );
        let task = store
            .get_application_run_log_task(seeded.application_id, run.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(task.user_input.as_deref(), Some(current.as_str()));
        assert_lossless_task_input_readers(&store, seeded.application_id, run.id, &current).await;
        assert_lossless_retained_input_without_message_projection(&store, run.id, &current).await;
    }
}

#[tokio::test]
async fn issue_2674_text_projection_preserves_whitespace_and_nul_and_non_anchor_has_no_prompt() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let current = "  原样\u{0000}\n literal \\u0000 text  ";
    let run = seed_native_run_conversation_flow_run(
        &store, &seeded, &compiled, "exact-current-input",
        datetime!(2026-10-25 02:00:00 UTC),
        json!({"node-start":{"query":"different current fallback","history":[{"role":"user","content":"history"}]}}),
        Some(json!({"role":"user","content":current,"_log_projection":"text"})),
    ).await;
    let content: String = sqlx::query_scalar(
        "select coalesce(raw_json_payloads->>'content',to_json(content)::text) from application_run_conversation_message_items where flow_run_id=$1 and role='user'"
    ).bind(run.id).fetch_one(store.pool()).await.unwrap();
    assert_eq!(serde_json::from_str::<String>(&content).unwrap(), current);

    assert_lossless_task_input_readers(&store, seeded.application_id, run.id, current).await;
    assert_lossless_retained_input_without_message_projection(&store, run.id, current).await;

    // A continuation may replay an omitted prompt and full history, but neither
    // becomes a second user fact for a task anchored by a different real run.
    let member = seed_native_run_conversation_flow_run(
        &store, &seeded, &compiled, "non-anchor-current-input",
        datetime!(2026-10-25 02:00:01 UTC),
        json!({"node-start":{"query":"must not duplicate","history":[{"role":"user","content":"history"}]}}),
        Some(json!({"type":"message","content_omitted":true})),
    ).await;
    sqlx::query("update flow_runs set log_context=jsonb_set(log_context,'{log_task_run_id}',$2::jsonb) where id=$1")
        .bind(member.id).bind(json!(run.id)).execute(store.pool()).await.unwrap();
    store
        .update_flow_run(&UpdateFlowRunInput {
            flow_run_id: member.id,
            status: member.status,
            output_payload: member.output_payload,
            error_payload: member.error_payload,
            finished_at: member.finished_at,
        })
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar(
        "select count(*) from application_run_conversation_message_items where flow_run_id=$1 and role='user'"
    ).bind(member.id).fetch_one(store.pool()).await.unwrap();
    assert_eq!(count, 0);
    let current_member = store
        .get_application_run_conversation_current_item(seeded.application_id, member.id)
        .await
        .unwrap()
        .unwrap();
    assert!(current_member.query.is_none());
    let content: String = sqlx::query_scalar(
        "select coalesce(raw_json_payloads->>'content',to_json(content)::text) from application_run_conversation_message_items where flow_run_id=$1 and role='user'"
    ).bind(run.id).fetch_one(store.pool()).await.unwrap();
    assert_eq!(serde_json::from_str::<String>(&content).unwrap(), current);
}

async fn assert_lossless_task_input_readers(
    store: &PgControlPlaneStore,
    application_id: Uuid,
    run_id: Uuid,
    expected: &str,
) {
    let task = store
        .get_application_run_log_task(application_id, run_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(task.user_input.as_deref(), Some(expected));
    let page = run_conversation_page(store, application_id, run_id, None, None, 5).await;
    assert_eq!(page.items[0].query.as_deref(), Some(expected));
    let current = store
        .get_application_run_conversation_current_item(application_id, run_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(current.query.as_deref(), Some(expected));
    let logs = store
        .list_application_run_logs_page(
            application_id,
            ListApplicationRunsPageInput {
                page: 1,
                page_size: 100,
                created_after: None,
                sort_by: None,
                sort_order: None,
            },
        )
        .await
        .unwrap();
    let summary = logs
        .items
        .iter()
        .find(|item| item.run.id == run_id)
        .unwrap();
    assert_eq!(summary.user_input.as_deref(), Some(expected));
    let turns = store
        .list_application_conversation_runs_page(
            application_id,
            ListApplicationConversationRunsPageInput {
                external_conversation_id: task.log_conversation_id.unwrap().to_string(),
                around_run_id: None,
                before_run_id: None,
                after_run_id: None,
                limit: 50,
            },
        )
        .await
        .unwrap();
    let turn = turns.items.iter().find(|item| item.id == run_id).unwrap();
    assert_eq!(turn.query.as_deref(), Some(expected));
    let overview = store
        .application_log_record(application_id, run_id)
        .await
        .unwrap()
        .unwrap();
    let user = overview
        .messages
        .iter()
        .find(|message| message.role == "user")
        .unwrap();
    assert_eq!(user.content, expected);
}

// Remove only this isolated fixture's derived rows, then exercise the real
// repository readers through their normal pooled connections. Restore identical
// saved rows afterward; neither source facts nor GET-driven projection writes
// are needed to recover the retained current input.
async fn assert_lossless_retained_input_without_message_projection(
    store: &PgControlPlaneStore,
    run_id: Uuid,
    expected: &str,
) {
    let mut tx = store.pool().begin().await.unwrap();
    sqlx::query("select application_run_lock_native_projection($1)")
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    let application_id: Uuid =
        sqlx::query_scalar("select application_id from flow_runs where id=$1")
            .bind(run_id)
            .fetch_one(&mut *tx)
            .await
            .unwrap();
    let saved: Vec<Value> = sqlx::query_scalar(
        "select to_jsonb(m) from application_run_conversation_message_items m where flow_run_id=$1 and is_current and (role='user' or query is not null)"
    ).bind(run_id).fetch_all(&mut *tx).await.unwrap();
    assert!(!saved.is_empty());
    sqlx::query("delete from application_run_conversation_message_items where flow_run_id=$1 and is_current and (role='user' or query is not null)")
        .bind(run_id).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();

    assert_lossless_task_input_readers(store, application_id, run_id, expected).await;
    let still_missing: i64 = sqlx::query_scalar(
        "select count(*) from application_run_conversation_message_items where flow_run_id=$1 and is_current and (role='user' or query is not null)"
    ).bind(run_id).fetch_one(store.pool()).await.unwrap();
    assert_eq!(
        still_missing, 0,
        "readers must not rebuild missing derived rows"
    );

    let mut tx = store.pool().begin().await.unwrap();
    sqlx::query("select application_run_lock_native_projection($1)")
        .bind(run_id)
        .execute(&mut *tx)
        .await
        .unwrap();
    sqlx::query("insert into application_run_conversation_message_items select * from jsonb_populate_recordset(null::application_run_conversation_message_items,$1)")
        .bind(json!(saved)).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
}

#[tokio::test]
async fn issue_2674_array_prompt_restores_nul_separately_from_literal_escape() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let expected = "\n 用户\u{0000} \n literal \\u0000  ";
    let run = seed_native_run_conversation_flow_run(
        &store,&seeded,&compiled,"array-original-current-input",
        datetime!(2026-10-25 03:00:00 UTC),
        json!({"node-start":{"query":"a different current fallback","history":[{"role":"user","content":"not current"}]}}),
        Some(json!({"role":"user","content":[
            {"type":"input_text","text":"\n 用户\u{0000} "},
            {"type":"input_text","text":" literal \\u0000  "}
        ]})),
    ).await;
    assert_lossless_task_input_readers(&store, seeded.application_id, run.id, expected).await;
    assert_lossless_retained_input_without_message_projection(&store, run.id, expected).await;

    let literal = "\n 字面 \\u0000  ";
    let literal_run = seed_native_run_conversation_flow_run(
        &store,
        &seeded,
        &compiled,
        "literal-only-current-input",
        datetime!(2026-10-25 03:00:01 UTC),
        json!({"node-start":{"query":"different fallback"}}),
        Some(json!({"role":"user","content":literal})),
    )
    .await;
    assert_lossless_task_input_readers(&store, seeded.application_id, literal_run.id, literal)
        .await;
    assert_lossless_retained_input_without_message_projection(&store, literal_run.id, literal)
        .await;
}

#[path = "run_conversation_native_projection/_tests/multi_table_dedup.rs"]
mod multi_table_dedup;
