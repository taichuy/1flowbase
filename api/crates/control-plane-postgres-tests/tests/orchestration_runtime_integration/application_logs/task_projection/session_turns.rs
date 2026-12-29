use super::*;

#[tokio::test]
async fn session_turns_preserve_input_group_and_bound_history_by_owner() {
    let db = isolated_database().await;
    let store = PgControlPlaneStore::new(db.connect().await.unwrap());
    let seed = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seed).await;
    let key = seed_application_api_key(&store, &seed).await;
    let mut input = task_fixture_input(&seed, &compiled, key, "chat");
    let mut ids = vec![];
    for index in 0..9 {
        let protocol = if index == 1 {
            "anthropic-messages-v1"
        } else {
            "openai-chat-completions-v1"
        };
        input.compatibility_mode = Some(protocol.into());
        input.external_user = Some(if index == 2 { "other" } else { "owner" }.into());
        input.application_run_log_context = Some(ApplicationRunLogContext {
            protocol: Some(protocol.into()),
            identity_status: "unknown_turn".into(),
            thread_id: Some("session-A".into()),
            request_kind: (index == 3).then(|| "compaction".into()),
            ..Default::default()
        });
        input.input_payload = json!({"node-start":{"query":"client addition","history":[
            {"role":"user","content":"older question"},{"role":"assistant","content":"older answer"},
            {"role":"user","content":format!("question {index}")},{"role":"user","content":"extra context"}]},
            "__native_model_prompt_context":{"system":[{"text":"session instructions"}]}});
        input.idempotency_key = Some(format!("log-{index}"));
        let run = ApplicationPublishedFlowRunRepository::create_published_flow_run(&store, &input)
            .await
            .unwrap()
            .flow_run;
        finish(&store, run.id, 1).await;
        ids.push(run.id);
    }
    let cid = store
        .get_application_run_overview(seed.application_id, ids[7])
        .await
        .unwrap()
        .unwrap()
        .log_conversation_id
        .unwrap();
    let read = |before| {
        store.list_application_conversation_runs_page(
            seed.application_id,
            ListApplicationConversationRunsPageInput {
                external_conversation_id: cid.to_string(),
                around_run_id: Some(ids[7]),
                before_run_id: before,
                after_run_id: None,
                limit: 3,
            },
        )
    };
    let page = read(None).await.unwrap();
    assert_eq!(
        page.items.iter().map(|r| r.id).collect::<Vec<_>>(),
        ids[5..8]
    );
    assert!(page.has_before);
    assert_eq!(page.opening_contexts.len(), 1);
    assert_eq!(page.opening_contexts[0].flow_run_id, ids[0]);
    let native_rows: i64 = sqlx::query_scalar(
        "select count(*) from application_run_native_projection_progress where flow_run_id=any($1)",
    )
    .bind(&ids)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(
        native_rows, 0,
        "a log identity must not switch the projection writer"
    );
    assert_eq!(page.items[2].answer.as_deref(), Some("done"));
    let prev = read(page.before_cursor).await.unwrap();
    assert_eq!(
        prev.items.iter().map(|r| r.id).collect::<Vec<_>>(),
        vec![ids[0], ids[4]]
    );
    assert!(!prev.has_before);
    assert!(prev.opening_contexts.is_empty());
    let turn = store
        .list_application_run_conversation_message_items_page(
            seed.application_id,
            ids[7],
            ListApplicationRunConversationMessageItemsPageInput {
                before_sequence: None,
                after_sequence: None,
                limit: 1,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        turn.items[0].query.as_deref(),
        Some("question 7\nextra context\nclient addition")
    );
    assert_eq!(turn.items[0].answer.as_deref(), Some("done"));
    assert_eq!(turn.contexts[0].content, "session instructions");
    assert!(read(Some(ids[2])).await.unwrap().items.is_empty());
}
