use super::*;

#[tokio::test]
async fn agent_logs_native_model_snapshot_keeps_the_native_summary_owner() {
    let db = isolated_database().await;
    let store = PgControlPlaneStore::new(db.connect().await.unwrap());
    run_migrations(store.pool()).await.unwrap();
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        OffsetDateTime::now_utc(),
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    sqlx::query("update application_run_log_summaries set requested_model_id='native-model',reasoning_effort='high' where flow_run_id=$1")
        .bind(run.id).execute(store.pool()).await.unwrap();
    // A direct task write cannot override the native anchor's request snapshot.
    sqlx::query("update application_run_log_tasks set requested_model_id='other-model',reasoning_effort='low' where id=$1")
        .bind(run.id).execute(store.pool()).await.unwrap();
    let fields: (Option<String>, Option<String>) = sqlx::query_as(
        "select requested_model_id,reasoning_effort from application_run_log_tasks where id=$1",
    )
    .bind(run.id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(fields, (Some("native-model".into()), Some("high".into())));
}

#[tokio::test]
async fn agent_logs_project_source_model_effort_and_one_compressed_turn() {
    let (store, scope, app) = setup().await;
    let service = AgentLogsService::new(store.clone());
    let key = Uuid::now_v7();
    let mut context = event("context", 4, AgentLogEventKind::Context, None);
    context.model_id = Some("gpt-6.1-sol".into());
    context.reasoning_effort = Some("medium".into());
    let mut inherited = event("inherited", 8, AgentLogEventKind::Context, None);
    inherited.model_id = Some("parent-model".into());
    inherited.reasoning_effort = Some("high".into());
    inherited.inherited = true;
    let mut final_answer = event(
        "final",
        7,
        AgentLogEventKind::Assistant,
        Some("final reply"),
    );
    final_answer.phase = Some("final_answer".into());
    final_answer.model_id = None;
    let mut interim = event(
        "interim",
        5,
        AgentLogEventKind::Assistant,
        Some("progress only"),
    );
    interim.model_id = None;
    let first = service
        .ingest(
            app,
            scope,
            key,
            batch(vec![
                event("system-a", 1, AgentLogEventKind::System, Some("system one")),
                event("system-b", 2, AgentLogEventKind::System, Some("system two")),
                event("user", 3, AgentLogEventKind::User, Some("question")),
                context,
            ]),
        )
        .await
        .unwrap();
    let id = first.record_ids[0];
    // Later transport batches and out-of-order inheritance must not erase source fields.
    service
        .ingest(
            app,
            scope,
            key,
            batch(vec![inherited, final_answer, interim]),
        )
        .await
        .unwrap();
    let fields: (Option<String>, Option<String>) = sqlx::query_as(
        "select requested_model_id,reasoning_effort from application_run_log_tasks where id=$1",
    )
    .bind(id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(fields, (Some("gpt-6.1-sol".into()), Some("medium".into())));
    let roles: Vec<String> = sqlx::query_scalar("select role from application_run_conversation_message_items where record_id=$1 order by display_sequence")
        .bind(id).fetch_all(store.pool()).await.unwrap();
    assert_eq!(roles, ["user", "assistant"]);
    // Simulate a pre-existing projection; reads must not require a migration.
    sqlx::query("insert into application_run_conversation_message_items(id,scope_id,application_id,record_id,display_sequence,source_kind,role,content,can_open_detail,is_current,status,started_at) select $1,scope_id,application_id,id,1,'current_run','system','legacy context',false,true,status,started_at from application_run_log_tasks where id=$2")
        .bind(Uuid::now_v7()).bind(id).execute(store.pool()).await.unwrap();
    let record = store
        .application_log_record(app, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        record
            .messages
            .iter()
            .map(|m| m.role.as_str())
            .collect::<Vec<_>>(),
        vec!["user", "assistant"]
    );
    assert_eq!(record.messages[0].content, "question");
    assert_eq!(record.messages[1].content, "final reply");
    assert_eq!(record.total_tokens, None);
    assert_eq!(record.cost_breakdown.total_cost, None);
    let trajectory = store
        .record_client_trajectory_page(app, id, None, 20)
        .await
        .unwrap();
    assert_eq!(trajectory.items.len(), 7);
    for (event_id, content) in [("system-a", "system one"), ("system-b", "system two")] {
        let step = trajectory
            .items
            .iter()
            .find(|s| s.item_id.as_deref() == Some(event_id))
            .unwrap();
        let raw = store
            .record_client_trajectory_section(app, id, step.id, "raw", None, 20)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(raw.items[0].value["content"], content);
    }
    let interim_step = trajectory
        .items
        .iter()
        .find(|s| s.item_id.as_deref() == Some("interim"))
        .unwrap();
    let raw = store
        .record_client_trajectory_section(app, id, interim_step.id, "raw", None, 20)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(raw.items[0].value["content"], "progress only");
}

#[tokio::test]
async fn agent_logs_duplicate_only_replay_preserves_repaired_task_and_message_identity() {
    let (store, scope, app) = setup().await;
    let service = AgentLogsService::new(store.clone());
    let mut final_answer = event(
        "duplicate-final",
        2,
        AgentLogEventKind::Assistant,
        Some("original final"),
    );
    final_answer.phase = Some("final_answer".into());
    let input = batch(vec![
        event(
            "duplicate-user",
            1,
            AgentLogEventKind::User,
            Some("original question"),
        ),
        final_answer,
    ]);
    let key = Uuid::now_v7();
    let first = service
        .ingest(app, scope, key, input.clone())
        .await
        .unwrap();
    let id = first.record_ids[0];
    // The maintenance owner has corrected a terminated historical snapshot.
    // An unchanged source receipt must not derive it again from old declarations.
    sqlx::query("update application_run_log_tasks set requested_model_id='repaired-model',reasoning_effort='high',title='repaired title',updated_at='2026-10-09T00:00:00Z' where id=$1").bind(id).execute(store.pool()).await.unwrap();
    let snapshot_sql = "select jsonb_build_object('task',to_jsonb(t),'messages',(select jsonb_agg(to_jsonb(m) order by m.id) from application_run_conversation_message_items m where m.application_id=t.application_id and m.record_id=t.id)) from application_run_log_tasks t where t.id=$1";
    let before: Value = sqlx::query_scalar(snapshot_sql)
        .bind(id)
        .fetch_one(store.pool())
        .await
        .unwrap();
    let replay = service.ingest(app, scope, key, input).await.unwrap();
    assert_eq!(replay.accepted_events, 0);
    assert_eq!(replay.duplicate_events, 2);
    assert_eq!(replay.record_ids, first.record_ids);
    let after: Value = sqlx::query_scalar(snapshot_sql)
        .bind(id)
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(
        after, before,
        "pure replay must preserve repaired fields, updated_at and projected message UUIDs"
    );
}
