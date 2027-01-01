use super::projection_cost::event;
use super::*;

async fn strict_projection_store(
    db: &postgres_test_support::PostgresTestSchema,
) -> PgControlPlaneStore {
    let pool = sqlx::postgres::PgPoolOptions::new()
        .after_connect(|conn, _| {
            Box::pin(async move {
                sqlx::query("set oneflowbase.strict_canonical_lock_order='on'")
                    .execute(conn)
                    .await?;
                Ok(())
            })
        })
        .connect(db.database_url())
        .await
        .unwrap();
    run_migrations(&pool).await.unwrap();
    PgControlPlaneStore::new(pool)
}

// Observe real transaction locks after source and projection writes, before commit.
async fn install_lock_probe(store: &PgControlPlaneStore) {
    sqlx::raw_sql(r#"
        create table projection_locks(owner uuid, n bigint);
        create function measure_projection_locks() returns trigger language plpgsql as $$
        begin
            insert into projection_locks select new.flow_run_id, count(*) from pg_locks
              where pid=pg_backend_pid() and locktype='advisory' and granted;
            return new;
        end $$;
        create trigger measure_projection_locks after insert or update on application_run_native_projection_progress
            for each row execute function measure_projection_locks();
    "#).execute(store.pool()).await.unwrap();
}

async fn lock_count(store: &PgControlPlaneStore, run: Uuid) -> i64 {
    sqlx::query_scalar("select max(n) from projection_locks where owner=$1")
        .bind(run)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn unrelated_history_does_not_increase_native_projection_locks() {
    let db = isolated_database().await;
    let store = strict_projection_store(&db).await;
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let key = seed_application_api_key(&store, &seeded).await;
    install_lock_probe(&store).await;
    let mut counts = Vec::new();
    let mut owners = Vec::new();
    for index in 0..4 {
        let run = native_member(
            &store,
            &seeded,
            &compiled,
            key,
            index,
            "lock-footprint",
            vec![],
        )
        .await;
        let text = format!("{index}{}", "q".repeat(2048));
        store
            .append_runtime_event(&event(run.id, format!("out-{index}"), text))
            .await
            .unwrap();
        counts.push(lock_count(&store, run.id).await);
        owners.push(run.id);
    }
    assert!(counts[0] > 0);
    assert_eq!(
        counts,
        vec![counts[0]; owners.len()],
        "stable history must not consume lock slots"
    );
    // A late conflict moves an older owner's key. Its other large body must still
    // be rewritten under the original ordered lock discipline.
    let retained = "kept".repeat(512);
    store
        .append_runtime_event(&event(owners[3], "retained".into(), retained.clone()))
        .await
        .unwrap();
    store
        .append_runtime_event(&event(owners[0], "out-3".into(), "conflict".repeat(512)))
        .await
        .unwrap();
    assert!(canonical(&store, owners[3], "output:message:out-3")
        .await
        .is_none());
    assert_eq!(
        canonical(&store, owners[0], "output:message:out-3")
            .await
            .unwrap()["_log_conflicting"],
        true
    );
    assert_eq!(
        canonical(&store, owners[3], "output:message:retained")
            .await
            .unwrap()["_source_item"]["content"],
        retained
    );
}
