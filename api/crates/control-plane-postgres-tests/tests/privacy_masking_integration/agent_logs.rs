#[tokio::test]
async fn protected_agent_logs_keep_source_receipts_but_never_persist_matching_content() {
    use control_plane::{
        agent_logs::AgentLogsService,
        ports::{
            AgentLogsBatch, ApplicationPublicationRepository, CreateApplicationInput,
            OrchestrationRuntimeRepository, SetApplicationApiEnabledInput,
            AGENT_LOGS_SCHEMA_VERSION,
        },
    };
    let (base, kernel, actor, ws, _other) = setup_store_and_workspaces().await;
    let store = base.clone().with_agent_log_privacy(kernel.clone());
    let (installation, _) = seed_active_privacy_plugin(&store, actor, "0.1.0").await;
    let app = store
        .create_application(&CreateApplicationInput {
            actor_user_id: actor,
            workspace_id: ws,
            application_type: domain::ApplicationType::AgentLogs,
            workflow_trigger_type: None,
            workflow_trigger_config: None,
            name: "test".into(),
            description: String::new(),
            icon: None,
            icon_type: None,
            icon_background: None,
        })
        .await
        .unwrap();
    store
        .set_application_api_enabled(&SetApplicationApiEnabledInput {
            actor_user_id: actor,
            application_id: app.id,
            api_enabled: true,
        })
        .await
        .unwrap();
    let mut policy = sample_policy_for_instance(app.id, false);
    policy.subject_bindings[0].subject_kind = PrivacyMaskingSubjectKind::AgentLogs;
    policy.subject_bindings[0].subject_id = "all".into();
    // A configured rule matches the exact billing model in arbitrary content,
    // but must not change the protocol identity used by future re-pricing.
    policy.rules.push(PrivacyMaskingRuleDto {
        rule_id: "model-name".into(),
        name: "model-name".into(),
        kind: PrivacyMaskingRuleKind::CustomRegex,
        builtin_code: None,
        placeholder_kind: "MODEL".into(),
        pattern: Some("priced-model".into()),
        enabled: true,
        priority: 2,
    });
    kernel
        .sync_workspace_policy(installation, ws, Some(actor), &policy)
        .await
        .unwrap();
    sqlx::query("insert into model_pricing_rules(id, provider_code, upstream_model_id,
        input_token_unit_size,input_token_unit_price,output_token_unit_size,output_token_unit_price,
        cache_hit_token_unit_size,cache_hit_token_unit_price,cache_write_token_unit_size,cache_write_token_unit_price,
        currency_code,effective_from,timezone,weekday_mask,priority,enabled,source_kind,extensions,rules)
        values($1,'fixture','priced-model',1000,1.25,1000,2.5,1000,0.1,1000,1.5,'USD','2026-01-01','UTC',127,1,true,'manual','{}','[]')")
        .bind(Uuid::now_v7()).execute(store.pool()).await.unwrap();
    let secret = "original@acme.org";
    let mut batch: AgentLogsBatch = serde_json::from_value(json!({
        "schema_version":AGENT_LOGS_SCHEMA_VERSION, "source_id":"test", "source_client":"qa",
        "events":[{
            "kind":"user", "content":secret, "name":secret, "event_id":"a",
            "source_task_id":"b", "source_session_id":"c", "sequence":1,
            "occurred_at":"2026-12-12T12:00:00Z", "model_id":"priced-model",
            "usage":{"basis":"delta","input_tokens":100,"output_tokens":40,
                     "input_cache_hit_tokens":20,"cache_write_tokens":10,"total_tokens":140},
            "raw":{"model_id":"priced-model","extra":[{"text":secret,"event_id":secret}]}
        }]
    }))
    .unwrap();
    let key = Uuid::now_v7();
    assert!(AgentLogsService::new(base)
        .ingest(app.id, ws, key, batch.clone())
        .await
        .is_err());
    let service = AgentLogsService::new(store.clone());
    let receipt = service
        .ingest(app.id, ws, key, batch.clone())
        .await
        .unwrap();
    assert_eq!(receipt.accepted_events, 1);
    let reprice = service
        .reprice_next_record(app.id, ws, None)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(reprice.usage_events, 1);
    assert_eq!(reprice.changed_events, 0);
    assert!(sqlx::query_scalar::<_, bool>(
        "select total_cost=0.2045 from application_run_log_tasks where id=$1"
    )
    .bind(receipt.record_ids[0])
    .fetch_one(store.pool())
    .await
    .unwrap());
    let exported = store
        .read_imported_agent_logs(app.id, ws, &receipt.record_ids)
        .await
        .unwrap();
    let event = &exported[0].events[0];
    assert_eq!(event.model_id.as_deref(), Some("priced-model"));
    assert_ne!(event.raw["model_id"], "priced-model");
    assert!(event.content.as_ref().unwrap().starts_with("{{EMAIL_"));
    assert_eq!(
        event.raw["extra"][0]["text"],
        event.content.as_deref().unwrap()
    );
    assert!(!serde_json::to_string(&exported).unwrap().contains(secret));
    let found: bool = sqlx::query_scalar(
        "select exists(select from (
        select to_jsonb(t) as data from application_run_log_tasks t
        union all select to_jsonb(t) from client_trajectory_steps t
        union all select to_jsonb(t) from runtime_canonical_contents t
        union all select to_jsonb(t) from application_run_conversation_message_items t
        union all select to_jsonb(t) from application_log_upload_receipts t
    ) stored where strpos(data::text,$1)>0)",
    )
    .bind(secret)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert!(!found, "plaintext reached the database");
    let mut instructions = batch.clone();
    instructions.source_client = "codex".into();
    let meta = &mut instructions.events[0];
    meta.event_id = "meta".into();
    meta.source_task_id = "turn".into();
    meta.kind = control_plane::ports::AgentLogEventKind::Context;
    meta.content = None;
    meta.usage = None;
    meta.raw = json!({"type":"session_meta","payload":{"base_instructions":{"text":secret}}});
    let turn = service
        .ingest(app.id, ws, key, instructions)
        .await
        .unwrap()
        .record_ids[0];
    policy.enabled = false;
    kernel
        .sync_workspace_policy(installation, ws, Some(actor), &policy)
        .await
        .unwrap();
    assert_eq!(
        service
            .ingest(app.id, ws, key, batch.clone())
            .await
            .unwrap()
            .duplicate_events,
        1
    );
    let items = store
        .agent_log_instructions(app.id, turn)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].content, event.content.as_deref().unwrap());
    batch.events[0].content = Some("changed@acme.org".into());
    assert!(service.ingest(app.id, ws, key, batch).await.is_err());
}
