use super::*;
use sqlx::Row;

pub(super) fn request_log(
    scope_id: Uuid,
    attempt_id: Uuid,
    started_at: OffsetDateTime,
    status: &str,
    output_tokens: Option<i64>,
) -> ProviderRequestLogTask {
    ProviderRequestLogTask {
        scope_id,
        attempt_id,
        flow_run_id: Uuid::now_v7(),
        node_run_id: None,
        user_id: Uuid::now_v7(),
        user_account: Some("runtime-user".into()),
        application_id: Some(Uuid::now_v7()),
        conversation_id: Some("conversation-1".into()),
        application_name: "Runtime App Snapshot".into(),
        attempt_index: 1,
        is_retry: false,
        retry_reason: None,
        provider_instance_id: Some(Uuid::now_v7()),
        provider_instance_display_name: Some("Provider Snapshot".into()),
        provider_code: "fixture_provider".into(),
        plugin_id: Some("fixture_provider@1.0.0".into()),
        protocol: "openai_compatible".into(),
        upstream_model_id: "gpt-5.4-mini".into(),
        pricing_provider_code: Some("openai".into()),
        pricing_model_id: Some("gpt-5.4-mini".into()),
        total_cost: Some("0.001250000000000000".into()),
        currency_code: Some("USD".into()),
        billing_status: Some("settled".into()),
        reasoning_effort: Some("high".into()),
        status: status.into(),
        error_code: None,
        failed_after_first_token: false,
        input_tokens: Some(120),
        output_tokens,
        total_tokens: output_tokens.map(|v| v + 120),
        input_cache_hit_tokens: Some(60),
        cache_write_tokens: Some(5000),
        input_cache_hit_rate: Some(0.5),
        started_at,
        first_token_at: output_tokens
            .filter(|v| *v > 0)
            .map(|_| started_at + Duration::milliseconds(80)),
        finished_at: Some(started_at + Duration::milliseconds(250)),
        time_to_first_token_ms: output_tokens.filter(|v| *v > 0).map(|_| 80),
        total_duration_ms: Some(250),
        provider_timing_receipt: None,
    }
}

fn query(scope_id: Uuid, page: i64, page_size: i64) -> ListModelProviderRequestLogsPageInput {
    ListModelProviderRequestLogsPageInput {
        scope_id,
        flow_run_id: None,
        user_id: None,
        application_name: None,
        provider_instance_id: None,
        model_id: None,
        status: None,
        zero_output_only: false,
        started_after: None,
        started_before: None,
        page,
        page_size,
    }
}

#[tokio::test]
async fn provider_request_log_user_projection_keeps_legacy_rows_null_and_rejects_partial_pairs() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let scope_id = Uuid::now_v7();
    let legacy_attempt_id = Uuid::now_v7();
    sqlx::query(
        r#"
        insert into model_provider_request_logs (
            id, scope_id, attempt_id, flow_run_id, application_name, attempt_index,
            provider_code, protocol, upstream_model_id, status,
            failed_after_first_token, started_at
        ) values ($1, $2, $3, $4, 'Legacy request', 1,
            'fixture', 'openai_chat', 'fixture-model', 'succeeded', false, now())
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(scope_id)
    .bind(legacy_attempt_id)
    .bind(Uuid::now_v7())
    .execute(&pool)
    .await
    .unwrap();

    let legacy = sqlx::query(
        "select cache_write_tokens, user_id, user_account, pricing_provider_code, pricing_model_id, total_cost::text as total_cost, currency_code from model_provider_request_logs where attempt_id = $1",
    )
    .bind(legacy_attempt_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert!(legacy.get::<Option<i64>, _>("cache_write_tokens").is_none());
    assert!(legacy.get::<Option<Uuid>, _>("user_id").is_none());
    assert!(legacy.get::<Option<String>, _>("user_account").is_none());
    assert!(legacy
        .get::<Option<String>, _>("pricing_provider_code")
        .is_none());
    assert!(legacy
        .get::<Option<String>, _>("pricing_model_id")
        .is_none());
    assert!(legacy.get::<Option<String>, _>("total_cost").is_none());
    assert!(legacy.get::<Option<String>, _>("currency_code").is_none());

    let partial = sqlx::query(
        r#"
        insert into model_provider_request_logs (
            id, scope_id, attempt_id, flow_run_id, user_id, application_name, attempt_index,
            provider_code, protocol, upstream_model_id, status,
            failed_after_first_token, started_at
        ) values ($1, $2, $3, $4, $5, 'Invalid request', 1,
            'fixture', 'openai_chat', 'fixture-model', 'succeeded', false, now())
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(scope_id)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .execute(&pool)
    .await;
    assert!(partial.is_err());

    let partial_billing = sqlx::query(
        r#"
        insert into model_provider_request_logs (
            id, scope_id, attempt_id, flow_run_id, application_name, attempt_index,
            provider_code, protocol, upstream_model_id, pricing_provider_code, status,
            failed_after_first_token, started_at
        ) values ($1, $2, $3, $4, 'Invalid billing snapshot', 1,
            'fixture', 'openai_chat', 'fixture-model', 'zero', 'succeeded', false, now())
        "#,
    )
    .bind(Uuid::now_v7())
    .bind(scope_id)
    .bind(Uuid::now_v7())
    .bind(Uuid::now_v7())
    .execute(&pool)
    .await;
    assert!(partial_billing.is_err());
}

#[tokio::test]
async fn provider_request_logs_filter_flow_run_within_workspace_and_return_node_run_ac_003() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let at = datetime!(2026-08-02 01:00:00 UTC);
    let flow_run = seed_flow_run(&store, &seeded, &compiled, at).await;
    let node_run = seed_node_run(&store, &flow_run, at).await;
    let scope_id = seeded.workspace_id;
    let other_scope_id = Uuid::now_v7();
    let flow_run_id = flow_run.id;
    let expected_user_account: String =
        sqlx::query_scalar("select account from users where id = $1")
            .bind(seeded.actor_user_id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    let other_flow_run_id = Uuid::now_v7();
    let node_run_id = node_run.id;
    let mut linked = request_log(scope_id, Uuid::now_v7(), at, "succeeded", Some(1));
    linked.flow_run_id = flow_run_id;
    linked.node_run_id = Some(node_run_id);
    linked.user_id = seeded.actor_user_id;
    linked.user_account = Some(expected_user_account.clone());
    let mut legacy = request_log(
        scope_id,
        Uuid::now_v7(),
        at + Duration::seconds(1),
        "succeeded",
        Some(1),
    );
    legacy.flow_run_id = flow_run_id;
    let mut other_flow = request_log(
        scope_id,
        Uuid::now_v7(),
        at + Duration::seconds(2),
        "succeeded",
        Some(1),
    );
    other_flow.flow_run_id = other_flow_run_id;
    let mut other_scope = request_log(
        other_scope_id,
        Uuid::now_v7(),
        at + Duration::seconds(3),
        "succeeded",
        Some(1),
    );
    other_scope.flow_run_id = flow_run_id;
    store
        .insert_model_provider_request_logs_batch(&[linked, legacy, other_flow, other_scope])
        .await
        .unwrap();

    let mut input = query(scope_id, 1, 20);
    input.flow_run_id = Some(flow_run_id);
    let page = store
        .list_model_provider_request_logs_page(input)
        .await
        .unwrap();

    assert_eq!(page.total_count, 2);
    assert!(page
        .items
        .iter()
        .all(|item| item.cache_write_tokens == Some(5000)));
    assert!(page
        .items
        .iter()
        .any(|item| item.node_run_id == Some(node_run_id)));
    assert!(page.items.iter().any(|item| item.node_run_id.is_none()));
    assert!(page
        .items
        .iter()
        .all(|item| item.flow_run_id == flow_run_id));
    let linked = page
        .items
        .iter()
        .find(|item| item.node_run_id == Some(node_run_id))
        .expect("linked request log");
    assert_eq!(linked.user_id, Some(seeded.actor_user_id));
    assert_eq!(
        linked.user_account.as_deref(),
        Some(expected_user_account.as_str())
    );
}

#[tokio::test]
async fn provider_request_logs_batch_insert_is_idempotent_and_queryable() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let scope_id = Uuid::now_v7();
    let attempt_id = Uuid::now_v7();
    let at = datetime!(2026-07-11 10:00:00 UTC);
    let row = request_log(scope_id, attempt_id, at, "empty_response", Some(0));
    store
        .insert_model_provider_request_logs_batch(&[row.clone(), row.clone()])
        .await
        .unwrap();
    let mut input = query(scope_id, 1, 20);
    input.provider_instance_id = row.provider_instance_id;
    input.user_id = Some(row.user_id);
    input.model_id = Some("gpt-5.4-mini".into());
    input.status = Some("empty_response".into());
    input.zero_output_only = true;
    input.started_after = Some(at - Duration::seconds(1));
    input.started_before = Some(at + Duration::seconds(1));
    let page=<PgControlPlaneStore as OrchestrationRuntimeRepository>::list_model_provider_request_logs_page(&store,input).await.unwrap();
    assert_eq!(page.total_count, 1);
    assert_eq!(page.items[0].attempt_id, attempt_id);
    assert_eq!(page.items[0].user_id, Some(row.user_id));
    assert_eq!(page.items[0].user_account.as_deref(), Some("runtime-user"));
    assert_eq!(page.items[0].application_id, row.application_id);
    assert_eq!(page.items[0].conversation_id, row.conversation_id);
    assert_eq!(page.items[0].application_name, "Runtime App Snapshot");
    assert_eq!(
        page.items[0].plugin_id.as_deref(),
        Some("fixture_provider@1.0.0")
    );
    assert_eq!(page.items[0].input_cache_hit_tokens, Some(60));
    assert_eq!(page.items[0].input_cache_hit_rate, Some(0.5));
    assert_eq!(
        page.items[0].pricing_provider_code.as_deref(),
        Some("openai")
    );
    assert_eq!(
        page.items[0].pricing_model_id.as_deref(),
        Some("gpt-5.4-mini")
    );
    assert_eq!(
        page.items[0].total_cost.as_deref(),
        Some("0.001250000000000000")
    );
    assert_eq!(page.items[0].currency_code.as_deref(), Some("USD"));
}

#[tokio::test]
async fn provider_request_logs_scope_filters_and_paginates_flat_records() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let scope = Uuid::now_v7();
    let other = Uuid::now_v7();
    let at = datetime!(2026-07-11 11:00:00 UTC);
    let first_attempt_id = Uuid::now_v7();
    store
        .insert_model_provider_request_logs_batch(&[
            request_log(scope, first_attempt_id, at, "succeeded", Some(8)),
            request_log(
                scope,
                Uuid::now_v7(),
                at + Duration::seconds(1),
                "failed",
                None,
            ),
            request_log(
                other,
                Uuid::now_v7(),
                at + Duration::seconds(2),
                "succeeded",
                Some(9),
            ),
        ])
        .await
        .unwrap();
    let page = store
        .list_model_provider_request_logs_page(query(scope, 2, 1))
        .await
        .unwrap();
    assert_eq!(page.total_count, 2);
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0].attempt_id, first_attempt_id);
    assert_eq!(page.items[0].status, "succeeded");
}

#[tokio::test]
async fn provider_request_logs_do_not_project_existing_attempt_ledgers() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let started_at = datetime!(2026-07-11 12:00:00 UTC);
    let run = seed_flow_run(&store, &seeded, &compiled, started_at).await;
    <PgControlPlaneStore as OrchestrationRuntimeRepository>::append_model_failover_attempt_ledger(
        &store,
        &AppendModelFailoverAttemptLedgerInput {
            flow_run_id: run.id,
            node_run_id: None,
            llm_turn_span_id: None,
            queue_snapshot_id: None,
            attempt_index: 1,
            provider_instance_id: None,
            provider_code: "legacy".into(),
            upstream_model_id: "legacy-model".into(),
            protocol: "openai_compatible".into(),
            request_ref: None,
            request_hash: None,
            started_at,
            first_token_at: None,
            finished_at: Some(started_at + Duration::seconds(1)),
            status: "succeeded".into(),
            failed_after_first_token: false,
            upstream_request_id: None,
            error_code: None,
            error_message_ref: None,
            usage_ledger_id: None,
            cost_ledger_id: None,
            response_ref: None,
        },
    )
    .await
    .unwrap();
    let page=<PgControlPlaneStore as OrchestrationRuntimeRepository>::list_model_provider_request_logs_page(&store,query(seeded.workspace_id,1,20)).await.unwrap();
    assert!(page.items.is_empty());
}

#[tokio::test]
async fn delete_selected_provider_request_logs_is_workspace_scoped() {
    // AC-003: selected deletion only affects matching attempt IDs in the requested workspace.
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let scope = Uuid::now_v7();
    let other_scope = Uuid::now_v7();
    let selected_attempt_id = Uuid::now_v7();
    let kept_attempt_id = Uuid::now_v7();
    let other_attempt_id = Uuid::now_v7();
    let at = datetime!(2026-07-13 01:00:00 UTC);
    store
        .insert_model_provider_request_logs_batch(&[
            request_log(scope, selected_attempt_id, at, "succeeded", Some(1)),
            request_log(scope, kept_attempt_id, at, "succeeded", Some(1)),
            request_log(other_scope, other_attempt_id, at, "succeeded", Some(1)),
        ])
        .await
        .unwrap();

    let deleted = store
        .delete_model_provider_request_logs(DeleteModelProviderRequestLogsInput {
            scope_id: scope,
            attempt_ids: vec![selected_attempt_id, other_attempt_id],
        })
        .await
        .unwrap();

    assert_eq!(deleted, 1);
    assert_eq!(query(scope, 1, 20).scope_id, scope);
    assert_eq!(
        store
            .list_model_provider_request_logs_page(query(scope, 1, 20))
            .await
            .unwrap()
            .items[0]
            .attempt_id,
        kept_attempt_id
    );
    assert_eq!(
        store
            .list_model_provider_request_logs_page(query(other_scope, 1, 20))
            .await
            .unwrap()
            .total_count,
        1
    );
}

#[tokio::test]
async fn clear_provider_request_logs_is_bounded_and_reuses_created_at_snapshot() {
    // AC-005/AC-006: no batch exceeds 500 and late-created rows stay outside the snapshot.
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let scope = Uuid::now_v7();
    let other_scope = Uuid::now_v7();
    let started_at = datetime!(2026-07-01 01:00:00 UTC);
    let snapshot_created_before = datetime!(2026-07-13 02:00:00 UTC);
    let mut rows = (0..501)
        .map(|_| request_log(scope, Uuid::now_v7(), started_at, "succeeded", Some(1)))
        .collect::<Vec<_>>();
    let late_attempt_id = Uuid::now_v7();
    rows.push(request_log(
        scope,
        late_attempt_id,
        started_at,
        "succeeded",
        Some(1),
    ));
    rows.push(request_log(
        other_scope,
        Uuid::now_v7(),
        started_at,
        "succeeded",
        Some(1),
    ));
    store
        .insert_model_provider_request_logs_batch(&rows)
        .await
        .unwrap();
    sqlx::query(
        "update model_provider_request_logs set created_at = $1 where scope_id = $2 and attempt_id <> $3",
    )
    .bind(snapshot_created_before - Duration::seconds(1))
    .bind(scope)
    .bind(late_attempt_id)
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query("update model_provider_request_logs set created_at = $1 where attempt_id = $2")
        .bind(snapshot_created_before + Duration::seconds(1))
        .bind(late_attempt_id)
        .execute(store.pool())
        .await
        .unwrap();

    let first = store
        .clear_model_provider_request_logs_batch(ClearModelProviderRequestLogsBatchInput {
            scope_id: scope,
            snapshot_created_before: Some(snapshot_created_before),
        })
        .await
        .unwrap();
    assert_eq!(first.deleted_count, 500);
    assert!(first.has_more);
    assert_eq!(first.snapshot_created_before, snapshot_created_before);
    let second = store
        .clear_model_provider_request_logs_batch(ClearModelProviderRequestLogsBatchInput {
            scope_id: scope,
            snapshot_created_before: Some(first.snapshot_created_before),
        })
        .await
        .unwrap();
    assert_eq!(second.deleted_count, 1);
    assert!(!second.has_more);
    let remaining = store
        .list_model_provider_request_logs_page(query(scope, 1, 20))
        .await
        .unwrap();
    assert_eq!(remaining.total_count, 1);
    assert_eq!(remaining.items[0].attempt_id, late_attempt_id);
    assert_eq!(
        store
            .list_model_provider_request_logs_page(query(other_scope, 1, 20))
            .await
            .unwrap()
            .total_count,
        1
    );
}
