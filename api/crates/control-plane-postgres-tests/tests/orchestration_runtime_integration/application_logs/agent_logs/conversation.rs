use super::*;
use domain::ApplicationVisibilityPlan;

#[tokio::test]
async fn agent_logs_conversation_seven_turn_four_clients_cursor_isolation_and_locator() {
    let (store, scope, app) = setup().await;
    let service = AgentLogsService::new(store.clone());
    let mut clients = Vec::new();
    for client in ["codex", "claude_code", "dsh", "opencode"] {
        let mut ids = Vec::new();
        for turn in 0..7 {
            let mut events = Vec::new();
            for (sequence, kind, content) in [
                (1, AgentLogEventKind::System, "system"),
                (2, AgentLogEventKind::User, "question"),
                (3, AgentLogEventKind::Assistant, "progress"),
                (4, AgentLogEventKind::Assistant, "final"),
            ] {
                let mut e = event(
                    &format!("{client}-{turn}-{sequence}"),
                    sequence,
                    kind,
                    Some(content),
                );
                e.source_task_id = format!("{client}-turn-{turn}");
                e.occurred_at = format!("2026-10-07T08:00:{:02}Z", turn / 2);
                e.reasoning_effort = Some("high".into());
                if sequence == 4 {
                    e.phase = Some("final_answer".into());
                }
                events.push(e);
            }
            let mut input = batch(events);
            input.source_client = client.into();
            // Deliberately identical source/session labels across clients.
            // Existing ingestion identity forbids client changes on one source task.
            let id = service
                .ingest(app, scope, Uuid::now_v7(), input)
                .await
                .unwrap()
                .record_ids[0];
            ids.push(id);
        }
        // Adjacent pairs tie in time, all other groups progress chronologically.
        for pair in ids.chunks_mut(2) {
            pair.sort();
        }
        let initial = store
            .application_log_record_conversation_page(app, ids[5], None, None, 5)
            .await
            .unwrap();
        assert_eq!(
            initial
                .items
                .iter()
                .map(|i| i.record_id)
                .collect::<Vec<_>>(),
            ids[1..=5]
        );
        assert!(initial.page.has_before && initial.page.has_after);
        assert_eq!(initial.page.newest_cursor, Some(ids[5]));
        for item in &initial.items {
            assert_eq!(item.source_client.as_deref(), Some(client));
            assert_eq!(item.reasoning_effort.as_deref(), Some("high"));
            assert_eq!(
                item.messages
                    .iter()
                    .map(|m| m.content.as_str())
                    .collect::<Vec<_>>(),
                vec!["question", "final"]
            );
            let trace = store
                .record_client_trajectory_page(app, item.record_id, None, 20)
                .await
                .unwrap();
            assert_eq!(trace.items.len(), 4);
            assert!(trace.items.iter().all(|s| s.request_id == item.record_id));
        }
        let older = store
            .application_log_record_conversation_page(
                app,
                ids[5],
                initial.page.before_cursor,
                None,
                5,
            )
            .await
            .unwrap();
        assert_eq!(
            older.items.iter().map(|i| i.record_id).collect::<Vec<_>>(),
            ids[..1]
        );
        assert!(!older.page.has_before);
        let newer = store
            .application_log_record_conversation_page(
                app,
                ids[5],
                None,
                initial.page.after_cursor,
                5,
            )
            .await
            .unwrap();
        assert_eq!(
            newer.items.iter().map(|i| i.record_id).collect::<Vec<_>>(),
            ids[6..]
        );
        assert!(!newer.page.has_after);
        // A short anchored page never fills from later turns.
        let tied = store
            .application_log_record_conversation_page(app, ids[0], None, None, 5)
            .await
            .unwrap();
        assert_eq!(tied.items.len(), 1);
        assert_eq!(tied.items[0].record_id, ids[0]);
        let anchored = store
            .application_log_record_conversation_page(app, ids[1], None, None, 5)
            .await
            .unwrap();
        assert_eq!(
            anchored
                .items
                .iter()
                .map(|i| i.record_id)
                .collect::<Vec<_>>(),
            ids[..2]
        );
        assert!(!anchored.page.has_before && anchored.page.has_after);
        let mut cursor = anchored.page.after_cursor;
        let mut caught_up = Vec::new();
        loop {
            let page = store
                .application_log_record_conversation_page(app, ids[1], None, cursor, 2)
                .await
                .unwrap();
            caught_up.extend(page.items.iter().map(|i| i.record_id));
            assert_eq!(
                page.page.newest_cursor,
                page.items.last().map(|item| item.record_id)
            );
            if !page.page.has_after {
                break;
            }
            assert!(!page.items.is_empty());
            cursor = page.page.newest_cursor;
        }
        assert_eq!(caught_up, ids[2..]);
        let empty = store
            .application_log_record_conversation_page(app, ids[1], None, Some(ids[6]), 2)
            .await
            .unwrap();
        assert!(empty.items.is_empty());
        assert_eq!(empty.page.newest_cursor, None);
        clients.push(ids);
    }
    let conversations = store
        .query_application_log_conversations(
            scope,
            Uuid::nil(),
            &ApplicationVisibilityPlan::all(),
            Some(&[app]),
            &ApplicationLogConversationsQuery {
                filter: domain::ResourceFilterExpr::All(vec![]),
                sort_field: "started_at".into(),
                descending: true,
                page: 1,
                page_size: 50,
            },
        )
        .await
        .unwrap();
    assert_eq!(conversations.total, 4);
    let canonical_ids = conversations
        .items
        .iter()
        .map(|i| i.log_conversation_id.unwrap())
        .collect::<std::collections::BTreeSet<_>>();
    assert_eq!(canonical_ids.len(), 4);
    for ids in &clients {
        assert!(conversations
            .items
            .iter()
            .any(|item| item.record_id == ids[6]));
    }
    assert!(store
        .application_log_record_conversation_page(app, clients[0][5], Some(clients[1][0]), None, 5)
        .await
        .is_err());
    let mut foreign = event("foreign-source", 1, AgentLogEventKind::User, Some("secret"));
    foreign.source_task_id = "turn-0".into();
    let mut input = batch(vec![foreign]);
    input.source_id = "another-collector".into();
    let foreign_id = service
        .ingest(app, scope, Uuid::now_v7(), input)
        .await
        .unwrap()
        .record_ids[0];
    let mut different_session = event(
        "different-session",
        1,
        AgentLogEventKind::User,
        Some("different session secret"),
    );
    different_session.source_session_id = "another-session".into();
    let different_session_id = service
        .ingest(app, scope, Uuid::now_v7(), batch(vec![different_session]))
        .await
        .unwrap()
        .record_ids[0];
    assert!(store
        .application_log_record_conversation_page(
            app,
            clients[0][5],
            Some(different_session_id),
            None,
            5
        )
        .await
        .is_err());
    assert!(store
        .application_log_record_conversation_page(app, clients[0][5], Some(foreign_id), None, 5)
        .await
        .is_err());
    assert!(store
        .application_log_record_conversation_page(Uuid::now_v7(), clients[0][5], None, None, 5)
        .await
        .is_err());
    assert!(store
        .application_log_record_conversation_page(
            app,
            clients[0][5],
            Some(clients[0][0]),
            Some(clients[0][1]),
            5
        )
        .await
        .is_err());
    sqlx::query("update application_run_log_tasks set log_conversation_id=null where id=$1")
        .bind(foreign_id)
        .execute(store.pool())
        .await
        .unwrap();
    let single = store
        .application_log_record_conversation_page(app, foreign_id, None, None, 5)
        .await
        .unwrap();
    assert_eq!(single.items.len(), 1);
    assert!(!single.page.has_before && !single.page.has_after);
    assert_eq!(single.items[0].record_id, foreign_id);
    let foreign_cursor = store
        .application_log_record_conversation_page(app, foreign_id, Some(clients[0][0]), None, 5)
        .await
        .unwrap_err();
    assert!(matches!(
        foreign_cursor.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::InvalidInput(
            "record_conversation_cursor"
        ))
    ));

    // A child opens the main turns, but is not itself a main-turn cursor.
    let child = clients[0][0];
    sqlx::query("update application_run_log_tasks set parent_source_task_id='parent' where id=$1")
        .bind(child)
        .execute(store.pool())
        .await
        .unwrap();
    let main = store
        .application_log_record_conversation_page(app, child, None, None, 10)
        .await
        .unwrap();
    assert_eq!(
        main.items
            .iter()
            .map(|item| item.record_id)
            .collect::<Vec<_>>(),
        clients[0][1..]
    );
    assert!(store
        .application_log_record_conversation_page(app, child, None, Some(child), 5)
        .await
        .is_err());
    sqlx::query("update application_run_log_tasks set parent_source_task_id='parent' where id=$1")
        .bind(different_session_id)
        .execute(store.pool())
        .await
        .unwrap();
    let lone_child = store
        .application_log_record_conversation_page(app, different_session_id, None, None, 5)
        .await
        .unwrap();
    assert_eq!(lone_child.items.len(), 1);
    assert_eq!(lone_child.items[0].record_id, different_session_id);
    assert!(!lone_child.page.has_before && !lone_child.page.has_after);
}

#[tokio::test]
async fn agent_logs_record_conversation_native_uses_existing_business_reader() {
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
    let overview = store
        .application_log_record(seeded.application_id, run.id)
        .await
        .unwrap()
        .unwrap();
    let page = store
        .application_log_record_conversation_page(seeded.application_id, run.id, None, None, 5)
        .await
        .unwrap();
    assert_eq!(page.items.len(), 1);
    assert_eq!(
        serde_json::to_value(&page.items[0]).unwrap(),
        serde_json::to_value(&overview).unwrap()
    );
    assert_eq!(page.items[0].native_run_id, Some(run.id));
}

#[tokio::test]
async fn agent_logs_conversation_forward_catchup_uses_returned_edge_without_gaps() {
    let (store, scope, app) = setup().await;
    let mut ids = Vec::new();
    for index in 0..13 {
        let mut e = event(
            &format!("catchup-{index}"),
            1,
            AgentLogEventKind::User,
            Some("main question"),
        );
        e.source_task_id = format!("catchup-{index}");
        e.occurred_at = format!("2026-10-07T08:01:{index:02}Z");
        ids.push(
            AgentLogsService::new(store.clone())
                .ingest(app, scope, Uuid::now_v7(), batch(vec![e]))
                .await
                .unwrap()
                .record_ids[0],
        );
    }
    let initial = store
        .application_log_record_conversation_page(app, ids[0], None, None, 5)
        .await
        .unwrap();
    assert_eq!(
        initial
            .items
            .iter()
            .map(|i| i.record_id)
            .collect::<Vec<_>>(),
        ids[..1]
    );
    assert!(!initial.page.has_before && initial.page.has_after);
    let tail = store
        .application_log_record_conversation_page(app, ids[12], None, None, 5)
        .await
        .unwrap();
    assert!(!tail.page.has_after);
    assert_eq!(tail.page.before_cursor, Some(ids[8]));
    let older = store
        .application_log_record_conversation_page(app, ids[12], tail.page.before_cursor, None, 5)
        .await
        .unwrap();
    assert_eq!(older.page.newest_cursor, Some(ids[7]));
    let mut cursor = initial.page.after_cursor;
    let mut returned = Vec::new();
    let mut pages = 0;
    loop {
        let page = store
            .application_log_record_conversation_page(app, ids[0], None, cursor, 5)
            .await
            .unwrap();
        assert_eq!(
            page.page.newest_cursor,
            page.items.last().map(|i| i.record_id)
        );
        assert!(!page.items.is_empty());
        returned.extend(page.items.iter().map(|i| i.record_id));
        pages += 1;
        if !page.page.has_after {
            break;
        }
        cursor = page.page.newest_cursor;
    }
    assert_eq!(pages, 3);
    assert_eq!(returned, ids[1..]);
    assert_eq!(
        returned
            .iter()
            .copied()
            .collect::<std::collections::BTreeSet<_>>()
            .len(),
        12
    );
}
