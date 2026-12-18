use super::*;
use AgentLogEventKind::{Context, System, User};

#[tokio::test]
async fn agent_log_instructions_project_masked_facts_through_selected_turn() {
    let (store, scope, app) = setup().await;
    let service = AgentLogsService::new(store.clone());
    let key = Uuid::now_v7();
    let mut base = event("base", 1, Context, None);
    base.raw = json!({"type":"session_meta","payload":{"base_instructions":{"text":"base"},"other":"private"}});
    let mut legacy = event("legacy", 2, User, Some("project\nhuman"));
    legacy.raw = json!({"type":"response_item","payload":{"type":"message","role":"user",
        "content":[{"text":"project"},{"text":"human"}],
        "internal_chat_message_metadata_passthrough":{"content_item_kinds":["agents_md.instructions","user.text"]}}});
    let first = service
        .ingest(app, scope, key, batch(vec![legacy, base]))
        .await
        .unwrap()
        .record_ids[0];
    for (name, client, session, second) in [
        ("future", "codex", "session", 3),
        ("child", "codex", "child-session", 1),
        ("other", "generic", "session", 1),
    ] {
        let mut e = event(name, 1, System, Some(name));
        e.source_task_id = name.into();
        e.source_session_id = session.into();
        if name == "child" {
            e.parent_source_task_id = Some("actual-turn".into());
        }
        e.occurred_at = format!("2026-10-07T08:00:0{second}Z");
        let mut input = batch(vec![e]);
        input.source_client = client.into();
        let id = service
            .ingest(app, scope, key, input)
            .await
            .unwrap()
            .record_ids[0];
        if client == "generic" {
            let rows = store
                .agent_log_instructions(app, id)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(
                json!(rows),
                json!([{"record_id":id,"sequence":1,"kind":"system","content":"other"}])
            );
        }
    }
    let mut dev = event("dev", 3, System, Some("developer"));
    dev.raw = json!({"type":"response_item","payload":{"type":"message","role":"developer","content":[{"text":"developer"}]}});
    let mut split = event("context", 4, Context, Some("environment\nextra"));
    split.raw = json!({"type":"response_item","payload":{"type":"message","role":"user",
        "content":[{"text":"environment"},{"text":"answer"},{"text":"extra"}],
        "internal_chat_message_metadata_passthrough":{"content_item_kinds":["environments.environment_context","user.answered_question","skills.skill"]}}});
    let mut human = event("human", 5, User, Some("answer"));
    human.raw = split.raw.clone();
    let mut system = event("system", 6, System, None);
    system.raw = json!({"type":"response_item","payload":{"type":"message","role":"system","content":[{"text":"system"}]}});
    let mut input = batch(vec![system, human, split, dev]);
    for e in &mut input.events {
        e.source_task_id = "selected".into();
        e.occurred_at = "2026-10-07T08:00:02Z".into();
    }
    let id = service
        .ingest(app, scope, key, input)
        .await
        .unwrap()
        .record_ids[0];
    // Project only the page's own events; one context event with two
    // fragments is one bubble, and a late system event stays after the user.
    let mut page = store
        .application_log_record_conversation_page(app, first, None, None, 5)
        .await
        .unwrap();
    let plain = page.items.clone();
    store
        .include_agent_log_instructions(app, &mut page.items)
        .await
        .unwrap();
    let messages = |id| {
        page.items
            .iter()
            .find(|r| r.record_id == id)
            .unwrap()
            .messages
            .iter()
            .map(|m| json!([m.role, m.content]))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        json!(messages(first)),
        json!([
            ["system", "base"],
            ["context", "project"],
            ["user", "human"]
        ])
    );
    assert_eq!(
        json!(messages(id)),
        json!([
            ["developer", "developer"],
            ["context", "environment\nextra"],
            ["user", "answer"],
            ["system", "system"]
        ])
    );
    assert!(plain
        .iter()
        .flat_map(|r| &r.messages)
        .all(|m| m.role == "user" || m.role == "assistant"));
    let mut selected = vec![plain.into_iter().find(|r| r.record_id == id).unwrap()];
    store
        .include_agent_log_instructions(app, &mut selected)
        .await
        .unwrap();
    assert_eq!(
        json!(selected[0].messages),
        json!(
            page.items
                .iter()
                .find(|r| r.record_id == id)
                .unwrap()
                .messages
        )
    );
    let rows = store
        .agent_log_instructions(app, id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        json!(rows),
        json!([
            {"record_id":first,"sequence":1,"kind":"base","content":"base"},
            {"record_id":first,"sequence":2,"kind":"project","content":"project"},
            {"record_id":id,"sequence":3,"kind":"developer","content":"developer"},
            {"record_id":id,"sequence":4,"kind":"environment","content":"environment"},
            {"record_id":id,"sequence":4,"kind":"context","content":"extra"},
            {"record_id":id,"sequence":6,"kind":"system","content":"system"}
        ])
    );
    assert!(store
        .agent_log_instructions(Uuid::now_v7(), id)
        .await
        .unwrap()
        .is_none());
}

#[tokio::test]
async fn agent_log_instructions_never_infer_context_from_prompt_text() {
    let (store, scope, app) = setup().await;
    let mut human = event("human", 1, User, Some("# AGENTS.md instructions"));
    human.raw = json!({"type":"response_item","payload":{"type":"message","role":"user","content":[{"text":"# AGENTS.md instructions"}]}});
    let id = AgentLogsService::new(store.clone())
        .ingest(app, scope, Uuid::now_v7(), batch(vec![human]))
        .await
        .unwrap()
        .record_ids[0];
    assert!(store
        .agent_log_instructions(app, id)
        .await
        .unwrap()
        .unwrap()
        .is_empty());
}

#[tokio::test]
async fn agent_log_instructions_upgraded_collector_replay_keeps_receipt_identity() {
    let (store, scope, app) = setup().await;
    let service = AgentLogsService::new(store);
    let key = Uuid::now_v7();
    let mut base = event("base", 1, Context, None);
    base.raw = json!({"type":"session_meta","payload":{"base_instructions":{"text":"base"}}});
    let mut dev = event("dev", 2, System, Some("dev"));
    dev.raw = json!({"type":"response_item","payload":{"type":"message","role":"developer","content":"dev"}});
    service
        .ingest(app, scope, key, batch(vec![base.clone(), dev.clone()]))
        .await
        .unwrap();
    base.name = Some("base_instructions".into());
    base.kind = System;
    base.content = Some("base".into());
    dev.name = Some("developer".into());
    assert_eq!(
        service
            .ingest(app, scope, key, batch(vec![base.clone(), dev]))
            .await
            .unwrap()
            .duplicate_events,
        2
    );
    base.content = Some("different".into());
    assert!(service
        .ingest(app, scope, key, batch(vec![base]))
        .await
        .is_err());
}
