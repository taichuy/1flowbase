use std::sync::Arc;

use control_plane_contracts::billing::PricingRule;
use control_plane_contracts::ports::{
    BillingRepository, CreditCommandInput, ReserveCreditInput, UpsertPricingRuleInput,
};
use rust_decimal::Decimal;
use serde_json::json;
use storage_durable_postgres::{run_migrations, PgControlPlaneStore};
use time::{Duration, OffsetDateTime};
use tokio::sync::Barrier;
use uuid::Uuid;

fn base_database_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:1flowbase@127.0.0.1:35432/1flowbase".into())
}

async fn seeded_store() -> (PgControlPlaneStore, Uuid, Uuid) {
    let database = postgres_test_support::PostgresTestSchema::create(&base_database_url())
        .await
        .unwrap();
    let pool = database.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let tenant = store.upsert_root_tenant().await.unwrap();
    let workspace = store.upsert_workspace(tenant.id, "Billing").await.unwrap();
    let user_id = Uuid::now_v7();
    sqlx::query(
        r#"insert into users
        (id,account,email,password_hash,name,nickname,introduction,email_login_enabled,phone_login_enabled,status,session_version)
        values ($1,$2,$3,'hash','Billing User','Billing','',true,false,'active',1)"#,
    )
    .bind(user_id)
    .bind(format!("billing-{}", user_id.simple()))
    .bind(format!("{}@example.test", user_id.simple()))
    .execute(store.pool())
    .await
    .unwrap();
    (store, workspace.id, user_id)
}

#[tokio::test]
async fn credit_command_is_idempotent_and_updates_projection_with_ledger() {
    let (store, workspace_id, user_id) = seeded_store().await;
    let input = CreditCommandInput {
        workspace_id,
        user_id,
        amount: "10.25".into(),
        credit_unit: "USD".into(),
        command: "grant".into(),
        reason: "test_grant".into(),
        source_type: Some("test".into()),
        source_id: Some("one".into()),
        idempotency_key: "grant:test:one".into(),
        actor_user_id: Some(user_id),
        actor_plugin_id: None,
        metadata: json!({}),
    };
    let first = store.execute_credit_command(&input).await.unwrap();
    let repeated = store.execute_credit_command(&input).await.unwrap();
    assert_eq!(first.id, repeated.id);
    let account = store
        .get_credit_account(workspace_id, user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(account.current_balance, "10.250000000000000000");
    assert_eq!(account.available_balance, "10.250000000000000000");
    assert!(!account.credit_insufficient);
    let outbox_count: i64 =
        sqlx::query_scalar("select count(*) from credit_event_outbox where account_id=$1")
            .bind(account.id)
            .fetch_one(store.pool())
            .await
            .unwrap();
    // Optional-zero notifications create no ownerless transport work. Monetary
    // truth and command idempotency remain in the real account/ledger.
    assert_eq!(outbox_count, 0);
    let ledger: (i64, String, Uuid) = sqlx::query_as(
        "select count(*) over(),amount::text,account_id from runtime_credit_ledger where workspace_id=$1 and user_id=$2 and idempotency_key=$3",
    ).bind(workspace_id).bind(user_id).bind(&input.idempotency_key).fetch_one(store.pool()).await.unwrap();
    assert_eq!(ledger.0, 1);
    assert_eq!(ledger.1.parse::<Decimal>().unwrap(), Decimal::new(1025, 2));
    assert_eq!(ledger.2, account.id);
    let transport: (i64,i64) = sqlx::query_as(
        "select (select count(*) from lifecycle_outbox where contract_id='credit.integration_notification'),(select count(*) from lifecycle_outbox_deliveries d join lifecycle_outbox f using(event_id) where f.contract_id='credit.integration_notification')",
    ).fetch_one(store.pool()).await.unwrap();
    assert_eq!(transport, (0, 0));
}

#[tokio::test]
async fn zero_balance_rejects_all_concurrent_boundary_reservations() {
    let (store, workspace_id, user_id) = seeded_store().await;
    let store = Arc::new(store);
    let barrier = Arc::new(Barrier::new(2));
    let mut tasks = Vec::new();
    for _ in 0..2 {
        let store = store.clone();
        let barrier = barrier.clone();
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            store
                .reserve_credit(&ReserveCreditInput {
                    workspace_id,
                    user_id,
                    amount: "1".into(),
                    flow_run_id: None,
                    provider_invocation_id: Uuid::now_v7(),
                    pricing_rule_id: Uuid::now_v7(),
                    charge_enabled_default: true,
                    reservation_expires_at: OffsetDateTime::now_utc() + Duration::minutes(15),
                })
                .await
        }));
    }
    let mut accepted = 0;
    let mut rejected = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(_) => accepted += 1,
            Err(error) if error.to_string().contains("credit_insufficient") => rejected += 1,
            Err(error) => panic!("unexpected reservation error: {error}"),
        }
    }
    assert_eq!((accepted, rejected), (0, 2));
}

#[tokio::test]
async fn expired_reservation_with_rated_cost_is_settled_instead_of_released() {
    let (store, workspace_id, user_id) = seeded_store().await;
    store
        .execute_credit_command(&CreditCommandInput {
            workspace_id,
            user_id,
            amount: "10".into(),
            credit_unit: "USD".into(),
            command: "grant".into(),
            reason: "recovery_fixture".into(),
            source_type: Some("test".into()),
            source_id: Some("recovery".into()),
            idempotency_key: "grant:recovery".into(),
            actor_user_id: Some(user_id),
            actor_plugin_id: None,
            metadata: json!({}),
        })
        .await
        .unwrap();
    let reservation = store
        .reserve_credit(&ReserveCreditInput {
            workspace_id,
            user_id,
            amount: "3".into(),
            flow_run_id: None,
            provider_invocation_id: Uuid::now_v7(),
            pricing_rule_id: Uuid::now_v7(),
            charge_enabled_default: true,
            reservation_expires_at: OffsetDateTime::now_utc() - Duration::minutes(1),
        })
        .await
        .unwrap();
    sqlx::query(
        r#"insert into runtime_cost_ledger
           (id,billing_session_id,workspace_id,price_snapshot,raw_cost,normalized_cost,
            settlement_currency,cost_source,cost_status)
           values ($1,$2,$3,$4,2,2,'USD','local_token_pricing','rated')"#,
    )
    .bind(Uuid::now_v7())
    .bind(reservation.billing_session_id)
    .bind(workspace_id)
    .bind(json!({"pricing_rule_id":"fixture"}))
    .execute(store.pool())
    .await
    .unwrap();

    assert_eq!(
        store
            .recover_expired_credit_reservations(OffsetDateTime::now_utc(), 10)
            .await
            .unwrap(),
        1
    );
    let account = store
        .get_credit_account(workspace_id, user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(account.current_balance, "8.000000000000000000");
    assert_eq!(account.reserved_amount, "0.000000000000000000");
    let status: String = sqlx::query_scalar("select status from billing_sessions where id=$1")
        .bind(reservation.billing_session_id)
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(status, "settled");
}

#[tokio::test]
async fn expired_reservation_without_cost_is_released() {
    let (store, workspace_id, user_id) = seeded_store().await;
    store
        .execute_credit_command(&CreditCommandInput {
            workspace_id,
            user_id,
            amount: "1".into(),
            credit_unit: "USD".into(),
            command: "grant".into(),
            reason: "expiry_fixture".into(),
            source_type: None,
            source_id: None,
            idempotency_key: "expiry_fixture".into(),
            actor_user_id: Some(user_id),
            actor_plugin_id: None,
            metadata: json!({}),
        })
        .await
        .unwrap();
    let reservation = store
        .reserve_credit(&ReserveCreditInput {
            workspace_id,
            user_id,
            amount: "1".into(),
            flow_run_id: None,
            provider_invocation_id: Uuid::now_v7(),
            pricing_rule_id: Uuid::now_v7(),
            charge_enabled_default: true,
            reservation_expires_at: OffsetDateTime::now_utc() - Duration::minutes(1),
        })
        .await
        .unwrap();
    assert_eq!(
        store
            .recover_expired_credit_reservations(OffsetDateTime::now_utc(), 10)
            .await
            .unwrap(),
        1
    );
    let status: String = sqlx::query_scalar("select status from billing_sessions where id=$1")
        .bind(reservation.billing_session_id)
        .fetch_one(store.pool())
        .await
        .unwrap();
    assert_eq!(status, "released");
}

#[tokio::test]
async fn plugin_credit_command_round_trips_actor_and_enforces_idempotency() {
    let (store, workspace_id, user_id) = seeded_store().await;
    let command = CreditCommandInput {
        workspace_id,
        user_id,
        amount: "2.50".into(),
        credit_unit: "USD".into(),
        command: "grant".into(),
        reason: "daily_checkin".into(),
        source_type: Some("checkin".into()),
        source_id: Some("2026-08-17".into()),
        idempotency_key: "checkin:user:2026-08-17".into(),
        actor_user_id: None,
        actor_plugin_id: Some("checkin-plugin".into()),
        metadata: json!({}),
    };
    let first = store.execute_credit_command(&command).await.unwrap();
    let repeated = store.execute_credit_command(&command).await.unwrap();
    assert_eq!(first.id, repeated.id);
    assert_eq!(first.actor_plugin_id.as_deref(), Some("checkin-plugin"));

    let conflicting = CreditCommandInput {
        amount: "9.00".into(),
        idempotency_key: "checkin:user:2026-08-17".into(),
        ..CreditCommandInput {
            workspace_id,
            user_id,
            amount: "2.50".into(),
            credit_unit: "USD".into(),
            command: "grant".into(),
            reason: "daily_checkin".into(),
            source_type: Some("checkin".into()),
            source_id: Some("2026-08-17".into()),
            idempotency_key: String::new(),
            actor_user_id: None,
            actor_plugin_id: Some("checkin-plugin".into()),
            metadata: json!({}),
        }
    };
    let conflict = store
        .execute_credit_command(&conflicting)
        .await
        .unwrap_err();
    assert!(conflict
        .to_string()
        .contains("credit_idempotency_payload_mismatch"));

    let account = store
        .get_credit_account(workspace_id, user_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(account.current_balance, "2.500000000000000000");
    let ledger_count: i64 = sqlx::query_scalar(
        r#"select count(*) from runtime_credit_ledger
           where workspace_id=$1 and user_id=$2 and idempotency_key=$3"#,
    )
    .bind(workspace_id)
    .bind(user_id)
    .bind("checkin:user:2026-08-17")
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(ledger_count, 1);
}

#[tokio::test]
async fn pricing_candidates_include_exact_rule_and_global_fallback() {
    let (store, _workspace_id, user_id) = seeded_store().await;
    let exact_id = Uuid::now_v7();
    sqlx::query(
        r#"insert into model_pricing_rules
        (id,provider_code,upstream_model_id,input_token_unit_size,input_token_unit_price,
         output_token_unit_size,output_token_unit_price,cache_hit_token_unit_size,
         cache_hit_token_unit_price,currency_code,effective_from,timezone,weekday_mask,
         priority,enabled,source_kind,extensions,created_by)
        values ($1,'fixture-provider','fixture-model',1000000,1,1000000,2,1000000,0.5,
                'USD',now()-interval '1 hour','UTC',127,0,true,'manual','{}',$2)"#,
    )
    .bind(exact_id)
    .bind(user_id)
    .execute(store.pool())
    .await
    .unwrap();

    let candidates = store
        .match_pricing_rules(
            "fixture-provider",
            "fixture-model",
            OffsetDateTime::now_utc(),
        )
        .await
        .unwrap();
    assert!(candidates.iter().any(|rule| rule.id == exact_id));
    assert!(candidates
        .iter()
        .any(|rule| { rule.provider_code == "zero" && rule.upstream_model_id == "any" }));
}

#[tokio::test]
async fn concurrent_pricing_rule_writes_cannot_create_an_overlapping_schedule() {
    let (store, _workspace_id, user_id) = seeded_store().await;
    let store = Arc::new(store);
    let barrier = Arc::new(Barrier::new(2));
    let effective_from = OffsetDateTime::now_utc() - Duration::hours(1);
    let mut tasks = Vec::new();
    for _ in 0..2 {
        let store = store.clone();
        let barrier = barrier.clone();
        let rule = PricingRule {
            id: Uuid::now_v7(),
            provider_code: "concurrent-provider".into(),
            upstream_model_id: "concurrent-model".into(),
            input_token_unit_size: 1_000_000,
            input_token_unit_price: Decimal::ONE,
            output_token_unit_size: 1_000_000,
            output_token_unit_price: Decimal::ONE,
            cache_hit_token_unit_size: 1_000_000,
            cache_hit_token_unit_price: Decimal::ZERO,
            cache_write_token_unit_size: 1_000_000,
            cache_write_token_unit_price: Decimal::ONE,
            currency_code: "USD".into(),
            effective_from,
            effective_to: None,
            timezone: "UTC".into(),
            weekday_mask: 127,
            local_time_start: None,
            local_time_end: None,
            priority: 0,
            enabled: true,
            rules: serde_json::json!([]),
            source_kind: "manual".into(),
            source_catalog_id: None,
            source_version: None,
            source_checksum: None,
            extensions: json!({}),
            created_by: Some(user_id),
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        };
        tasks.push(tokio::spawn(async move {
            barrier.wait().await;
            store
                .upsert_pricing_rule(&UpsertPricingRuleInput { rule })
                .await
        }));
    }

    let mut accepted = 0;
    let mut conflicts = 0;
    for task in tasks {
        match task.await.unwrap() {
            Ok(_) => accepted += 1,
            Err(error) if error.to_string().contains("pricing_rule_conflict") => conflicts += 1,
            Err(error) => panic!("unexpected pricing rule error: {error}"),
        }
    }
    assert_eq!((accepted, conflicts), (1, 1));
}

#[tokio::test]
async fn model_pricing_install_skips_existing_rule_without_overwriting_user_values() {
    let (store, _workspace_id, user_id) = seeded_store().await;
    let rule_id = Uuid::now_v7();
    let source_catalog_id = rule_id.to_string();
    let mut catalog_rule = PricingRule {
        id: rule_id,
        provider_code: "install-only-provider".into(),
        upstream_model_id: "install-only-model".into(),
        input_token_unit_size: 1_000_000,
        input_token_unit_price: Decimal::ONE,
        output_token_unit_size: 1_000_000,
        output_token_unit_price: Decimal::from(2),
        cache_hit_token_unit_size: 1_000_000,
        cache_hit_token_unit_price: Decimal::ZERO,
        cache_write_token_unit_size: 1_000_000,
        cache_write_token_unit_price: Decimal::ONE,
        currency_code: "USD".into(),
        effective_from: OffsetDateTime::now_utc() - Duration::hours(1),
        effective_to: None,
        timezone: "UTC".into(),
        weekday_mask: 127,
        local_time_start: None,
        local_time_end: None,
        priority: 0,
        enabled: true,
        rules: serde_json::json!([]),
        source_kind: "official".into(),
        source_catalog_id: Some(source_catalog_id),
        source_version: Some("fixture-v1".into()),
        source_checksum: Some("sha256:fixture-v1".into()),
        extensions: json!({}),
        created_by: Some(user_id),
        created_at: OffsetDateTime::now_utc(),
        updated_at: OffsetDateTime::now_utc(),
    };

    let inserted = store
        .insert_pricing_rule_if_absent(&UpsertPricingRuleInput {
            rule: catalog_rule.clone(),
        })
        .await
        .unwrap();
    assert!(inserted.is_some());

    catalog_rule.input_token_unit_price = Decimal::from(9);
    store
        .upsert_pricing_rule(&UpsertPricingRuleInput {
            rule: catalog_rule.clone(),
        })
        .await
        .unwrap();

    let mut stale_catalog_rule = catalog_rule;
    stale_catalog_rule.input_token_unit_price = Decimal::ONE;
    let skipped = store
        .insert_pricing_rule_if_absent(&UpsertPricingRuleInput {
            rule: stale_catalog_rule,
        })
        .await
        .unwrap();
    assert!(skipped.is_none());
    assert_eq!(
        store
            .get_pricing_rule(rule_id)
            .await
            .unwrap()
            .unwrap()
            .input_token_unit_price,
        Decimal::from(9)
    );
}

#[tokio::test]
async fn nonpositive_available_credit_blocks_only_charge_enabled_accounts() {
    for (balance, reserved, charge_enabled, blocked) in [
        ("0", "0", true, true),
        ("1", "1", true, true),
        ("-1", "0", true, true),
        ("1", "0", true, false),
        ("0", "0", false, false),
        ("-1", "0", false, false),
    ] {
        let (store, workspace_id, user_id) = seeded_store().await;
        store
            .execute_credit_command(&CreditCommandInput {
                workspace_id,
                user_id,
                amount: balance.into(),
                credit_unit: "USD".into(),
                command: "adjustment".into(),
                reason: "boundary_fixture".into(),
                source_type: None,
                source_id: None,
                idempotency_key: "boundary_fixture".into(),
                actor_user_id: Some(user_id),
                actor_plugin_id: None,
                metadata: json!({}),
            })
            .await
            .unwrap();
        sqlx::query("update user_credit_accounts set reserved_amount=$3::numeric, charge_enabled=$4 where workspace_id=$1 and user_id=$2")
            .bind(workspace_id).bind(user_id).bind(reserved).bind(charge_enabled)
            .execute(store.pool()).await.unwrap();
        let account = store
            .get_credit_account(workspace_id, user_id)
            .await
            .unwrap()
            .unwrap();
        let expected_insufficient = balance.parse::<Decimal>().unwrap()
            - reserved.parse::<Decimal>().unwrap()
            <= Decimal::ZERO;
        assert_eq!(account.credit_insufficient, expected_insufficient);
        let listed = store
            .list_credit_accounts(workspace_id, 10, 0)
            .await
            .unwrap();
        assert_eq!(listed[0].credit_insufficient, expected_insufficient);
        let result = store
            .reserve_credit(&ReserveCreditInput {
                workspace_id,
                user_id,
                amount: "2".into(),
                flow_run_id: None,
                provider_invocation_id: Uuid::now_v7(),
                pricing_rule_id: Uuid::now_v7(),
                charge_enabled_default: true,
                reservation_expires_at: OffsetDateTime::now_utc() + Duration::minutes(15),
            })
            .await;
        if blocked {
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("credit_insufficient"));
            let count: i64 =
                sqlx::query_scalar("select count(*) from billing_sessions where workspace_id=$1")
                    .bind(workspace_id)
                    .fetch_one(store.pool())
                    .await
                    .unwrap();
            assert_eq!(count, 0);
            let after = store
                .get_credit_account(workspace_id, user_id)
                .await
                .unwrap()
                .unwrap();
            assert_eq!(after.current_balance, account.current_balance);
            assert_eq!(after.reserved_amount, account.reserved_amount);
        } else {
            let reservation = result.unwrap();
            assert_eq!(reservation.charge_skipped, !charge_enabled);
            assert_eq!(
                reservation.reserved_amount.parse::<Decimal>().unwrap(),
                if charge_enabled {
                    Decimal::from(2)
                } else {
                    Decimal::ZERO
                }
            );
        }
    }
}

// AC4: official id changes must not create a second standard, while manual schedules remain allowed.
#[tokio::test]
async fn official_pricing_import_deduplicates_model_identity_and_preserves_manual_rules() {
    let (store, _, user_id) = seeded_store().await;
    let base = PricingRule {
        id: Uuid::now_v7(),
        provider_code: "standard-identity".into(),
        upstream_model_id: "model".into(),
        input_token_unit_size: 1_000_000,
        input_token_unit_price: Decimal::ONE,
        output_token_unit_size: 1_000_000,
        output_token_unit_price: Decimal::from(2),
        cache_hit_token_unit_size: 1_000_000,
        cache_hit_token_unit_price: Decimal::ZERO,
        cache_write_token_unit_size: 1_000_000,
        cache_write_token_unit_price: Decimal::ONE,
        currency_code: "USD".into(),
        effective_from: OffsetDateTime::now_utc() - Duration::hours(1),
        effective_to: None,
        timezone: "UTC".into(),
        weekday_mask: 127,
        local_time_start: None,
        local_time_end: None,
        priority: 10,
        enabled: true,
        rules: json!([]),
        source_kind: "manual".into(),
        source_catalog_id: None,
        source_version: None,
        source_checksum: None,
        extensions: json!({}),
        created_by: Some(user_id),
        created_at: OffsetDateTime::now_utc(),
        updated_at: OffsetDateTime::now_utc(),
    };
    store
        .upsert_pricing_rule(&UpsertPricingRuleInput { rule: base.clone() })
        .await
        .unwrap();
    let mut official = base.clone();
    official.id = Uuid::now_v7();
    official.priority = 0;
    official.source_kind = "official".into();
    official.source_catalog_id = Some(official.id.to_string());
    official.rules = json!([{"when":{"cache_write_ttl_seconds":3600},"overrides":{"cache_write_token_unit_price":"2"}}]);
    let inserted = store
        .insert_pricing_rule_if_absent(&UpsertPricingRuleInput {
            rule: official.clone(),
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(inserted.rules, official.rules);
    assert_eq!(inserted.cache_write_token_unit_price, Decimal::ONE);
    // Two concurrent pulls with different new source IDs must both skip.
    let mut revision_a = official.clone();
    revision_a.id = Uuid::now_v7();
    revision_a.source_catalog_id = Some(revision_a.id.to_string());
    let mut revision_b = revision_a.clone();
    revision_b.id = Uuid::now_v7();
    revision_b.source_catalog_id = Some(revision_b.id.to_string());
    let input_a = UpsertPricingRuleInput { rule: revision_a };
    let input_b = UpsertPricingRuleInput { rule: revision_b };
    let (a, b) = tokio::join!(
        store.insert_pricing_rule_if_absent(&input_a),
        store.insert_pricing_rule_if_absent(&input_b)
    );
    assert!(a.unwrap().is_none());
    assert!(b.unwrap().is_none());
    let candidates = store
        .match_pricing_rules("standard-identity", "model", OffsetDateTime::now_utc())
        .await
        .unwrap();
    let matches = candidates
        .iter()
        .filter(|rule| rule.provider_code == "standard-identity")
        .collect::<Vec<_>>();
    assert_eq!(matches.len(), 2);
    assert_eq!(
        matches
            .iter()
            .filter(|rule| rule.source_kind == "official")
            .count(),
        1
    );
    assert_eq!(
        store
            .get_pricing_rule(base.id)
            .await
            .unwrap()
            .unwrap()
            .priority,
        10
    );
}

// AC: atomic overwrite, manual preservation, stable IDs, deduplication and retries.
#[tokio::test]
async fn official_pricing_sync_merges_atomically_and_preserves_manual_rules() {
    let (store, _, user_id) = seeded_store().await;
    let base = official_sync_fixture(user_id);
    let manual = store
        .upsert_pricing_rule(&UpsertPricingRuleInput { rule: base.clone() })
        .await
        .unwrap();
    let mut official = base.clone();
    official.id = Uuid::now_v7();
    official.priority = 0;
    official.source_kind = "official".into();
    official.source_catalog_id = Some(official.id.to_string());
    let first = store
        .sync_official_pricing_rules(&[official.clone()])
        .await
        .unwrap();
    assert_eq!(first.inserted, 1);
    let original_id = official.id;
    let mut duplicate = official.clone();
    duplicate.id = Uuid::now_v7();
    duplicate.source_catalog_id = Some(duplicate.id.to_string());
    duplicate.priority = 2;
    store
        .upsert_pricing_rule(&UpsertPricingRuleInput {
            rule: duplicate.clone(),
        })
        .await
        .unwrap();
    official.id = Uuid::now_v7();
    official.source_catalog_id = Some(official.id.to_string());
    official.input_token_unit_price = Decimal::from(7);
    official.cache_write_token_unit_price = Decimal::from(3);
    official.rules = json!([{"when":{"cache_write_ttl_seconds":3600},"overrides":{"cache_write_token_unit_price":"8"}}]);
    let summary = store
        .sync_official_pricing_rules(&[official.clone()])
        .await
        .unwrap();
    assert_eq!(
        (summary.inserted, summary.updated, summary.retired),
        (0, 1, 1)
    );
    let updated = store.get_pricing_rule(original_id).await.unwrap().unwrap();
    assert_eq!(updated.input_token_unit_price, Decimal::from(7));
    assert_eq!(updated.rules, official.rules);
    assert!(
        !store
            .get_pricing_rule(duplicate.id)
            .await
            .unwrap()
            .unwrap()
            .enabled
    );
    assert_eq!(
        store.get_pricing_rule(base.id).await.unwrap().unwrap(),
        manual
    );
    let repeated = store
        .sync_official_pricing_rules(&[official.clone()])
        .await
        .unwrap();
    assert_eq!(
        (
            repeated.inserted,
            repeated.updated,
            repeated.unchanged,
            repeated.retired
        ),
        (0, 0, 1, 0)
    );
    // A local edit must be overwritten even when the catalog checksum hasn't changed.
    let mut edited = updated.clone();
    edited.input_token_unit_price = Decimal::from(99);
    store
        .upsert_pricing_rule(&UpsertPricingRuleInput { rule: edited })
        .await
        .unwrap();
    assert_eq!(
        store
            .sync_official_pricing_rules(&[official.clone()])
            .await
            .unwrap()
            .updated,
        1
    );
    let before = store.get_pricing_rule(original_id).await.unwrap().unwrap();
    // A later conflicting model must roll back earlier updates in this batch.
    let mut conflict = official.clone();
    conflict.id = Uuid::now_v7();
    conflict.source_catalog_id = Some(conflict.id.to_string());
    conflict.upstream_model_id = "conflicting".into();
    let mut manual_conflict = conflict.clone();
    manual_conflict.id = Uuid::now_v7();
    manual_conflict.source_kind = "manual".into();
    manual_conflict.source_catalog_id = None;
    store
        .upsert_pricing_rule(&UpsertPricingRuleInput {
            rule: manual_conflict.clone(),
        })
        .await
        .unwrap();
    official.input_token_unit_price = Decimal::from(55);
    assert!(store
        .sync_official_pricing_rules(&[official.clone(), conflict])
        .await
        .unwrap_err()
        .to_string()
        .contains("pricing_rule_conflict"));
    assert_eq!(
        store.get_pricing_rule(original_id).await.unwrap().unwrap(),
        before
    );
    assert!(store
        .get_pricing_rule(manual_conflict.id)
        .await
        .unwrap()
        .is_some());
    let mut collision = official.clone();
    collision.id = base.id;
    collision.source_catalog_id = Some(base.id.to_string());
    collision.upstream_model_id = "id-collision".into();
    assert!(store
        .sync_official_pricing_rules(&[collision])
        .await
        .is_err());
    assert_eq!(
        store.get_pricing_rule(base.id).await.unwrap().unwrap(),
        manual
    );
}

fn official_sync_fixture(user_id: Uuid) -> PricingRule {
    PricingRule {
        id: Uuid::now_v7(),
        provider_code: "standard-identity".into(),
        upstream_model_id: "model".into(),
        input_token_unit_size: 1_000_000,
        input_token_unit_price: Decimal::ONE,
        output_token_unit_size: 1_000_000,
        output_token_unit_price: Decimal::from(2),
        cache_hit_token_unit_size: 1_000_000,
        cache_hit_token_unit_price: Decimal::ZERO,
        cache_write_token_unit_size: 1_000_000,
        cache_write_token_unit_price: Decimal::ONE,
        currency_code: "USD".into(),
        effective_from: OffsetDateTime::now_utc() - Duration::hours(1),
        effective_to: None,
        timezone: "UTC".into(),
        weekday_mask: 127,
        local_time_start: None,
        local_time_end: None,
        priority: 10,
        enabled: true,
        rules: json!([]),
        source_kind: "manual".into(),
        source_catalog_id: None,
        source_version: None,
        source_checksum: None,
        extensions: json!({}),
        created_by: Some(user_id),
        created_at: OffsetDateTime::now_utc(),
        updated_at: OffsetDateTime::now_utc(),
    }
}

#[tokio::test]
async fn official_pricing_sync_stages_multiple_pages_and_discards_failed_or_abandoned_sessions() {
    let (store, _, user_id) = seeded_store().await;
    let mut first = official_sync_fixture(user_id);
    first.source_kind = "official".into();
    first.source_catalog_id = Some(first.id.to_string());
    let mut second = first.clone();
    second.id = Uuid::now_v7();
    second.source_catalog_id = Some(second.id.to_string());
    second.upstream_model_id = "second".into();
    let mut session = store.begin_official_pricing_sync().await.unwrap();
    session.stage(&[first.clone()]).await.unwrap();
    assert!(
        store.get_pricing_rule(first.id).await.unwrap().is_none(),
        "staging must not publish partial prices"
    );
    session.stage(&[second.clone()]).await.unwrap();
    assert_eq!(session.finish().await.unwrap().inserted, 2);
    let mut repeat = store.begin_official_pricing_sync().await.unwrap();
    repeat.stage(&[second.clone()]).await.unwrap();
    repeat.stage(&[first.clone()]).await.unwrap();
    assert_eq!(repeat.finish().await.unwrap().unchanged, 2);
    let before = store.get_pricing_rule(first.id).await.unwrap().unwrap();
    first.input_token_unit_price = Decimal::from(77);
    // A target installed after the remote index was read must survive the commit too.
    let mut missing = store.begin_missing_pricing_sync().await.unwrap();
    missing.stage(&[first.clone()]).await.unwrap();
    assert_eq!(missing.finish().await.unwrap().unchanged, 1);
    assert_eq!(
        store.get_pricing_rule(first.id).await.unwrap().unwrap(),
        before
    );
    let mut failed = store.begin_official_pricing_sync().await.unwrap();
    failed.stage(&[first.clone()]).await.unwrap();
    assert!(
        failed.stage(&[first.clone()]).await.is_err(),
        "cross-batch duplicate ID must fail"
    );
    assert!(failed.finish().await.is_err());
    assert_eq!(
        store.get_pricing_rule(first.id).await.unwrap().unwrap(),
        before
    );
    let mut abandoned = store.begin_official_pricing_sync().await.unwrap();
    abandoned.stage(&[first.clone()]).await.unwrap();
    drop(abandoned);
    assert_eq!(
        store.get_pricing_rule(first.id).await.unwrap().unwrap(),
        before
    );
    let mut duplicate_target = store.begin_official_pricing_sync().await.unwrap();
    duplicate_target.stage(&[first.clone()]).await.unwrap();
    first.id = Uuid::now_v7();
    first.source_catalog_id = Some(first.id.to_string());
    assert!(
        duplicate_target.stage(&[first]).await.is_err(),
        "cross-batch duplicate target must fail"
    );
    assert!(duplicate_target.finish().await.is_err());
}

#[tokio::test]
async fn official_pricing_sync_late_merge_batch_conflict_rolls_back_all_installed_batches() {
    let (store, _, user_id) = seeded_store().await;
    let mut template = official_sync_fixture(user_id);
    template.source_kind = "official".into();
    template.priority = 0;
    let mut batches = Vec::new();
    for number in 0..101 {
        let mut rule = template.clone();
        rule.id = Uuid::now_v7();
        rule.source_catalog_id = Some(rule.id.to_string());
        rule.upstream_model_id = format!("model-{number:04}");
        batches.push(rule);
    }
    let mut conflict = batches[100].clone();
    conflict.id = Uuid::now_v7();
    conflict.source_kind = "manual".into();
    conflict.source_catalog_id = None;
    store
        .upsert_pricing_rule(&UpsertPricingRuleInput {
            rule: conflict.clone(),
        })
        .await
        .unwrap();
    let mut session = store.begin_official_pricing_sync().await.unwrap();
    for batch in batches.chunks(17) {
        session.stage(batch).await.unwrap();
    }
    assert!(session.finish().await.is_err());
    for rule in &batches {
        assert!(store.get_pricing_rule(rule.id).await.unwrap().is_none());
    }
    assert!(store.get_pricing_rule(conflict.id).await.unwrap().is_some());
}
