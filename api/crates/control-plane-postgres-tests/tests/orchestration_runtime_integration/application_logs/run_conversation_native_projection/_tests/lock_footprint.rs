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

#[tokio::test]
#[ignore = "long-session acceptance: 764 sequential native turns on a dedicated PostgreSQL"]
async fn native_long_session_lock_footprint() {
    let db = isolated_database().await;
    let store = strict_projection_store(&db).await;
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let key = seed_application_api_key(&store, &seeded).await;
    install_lock_probe(&store).await;
    let started = std::time::Instant::now();
    let mut turns = Vec::new();
    let mut durations = Vec::new();
    for index in 0..764 {
        let start = std::time::Instant::now();
        let run = native_member(
            &store,
            &seeded,
            &compiled,
            key,
            index,
            "native-lock-scale",
            vec![],
        )
        .await;
        let mut delivery = event(run.id, format!("output-{index}"), format!("answer-{index}"));
        // Independent leaves, not a repeated value deduplicated into one hash.
        delivery.payload["item"]["parts"] = json!((0..43)
            .map(|part| format!("{index}-{part}-{}", "d".repeat(512)))
            .collect::<Vec<_>>());
        store.append_runtime_event(&delivery).await.unwrap();
        store
            .complete_flow_run(&control_plane_contracts::ports::CompleteFlowRunInput {
                flow_run_id: run.id,
                status: FlowRunStatus::Succeeded,
                output_payload: json!({}),
                error_payload: None,
                finished_at: OffsetDateTime::now_utc(),
            })
            .await
            .unwrap();
        durations.push(start.elapsed().as_millis());
        turns.push(run.id);
    }
    let (members,successful,projected,hashes):(i64,i64,i64,i64)=sqlx::query_as(r#"
        with members as materialized (
           select run_id from flow_runs f cross join lateral application_run_log_conversation_runs(
               f.application_id,(f.log_context->>'log_conversation_id')::uuid) where f.id=$1
        ) select (select count(*) from members),
                 (select count(*) from flow_runs where id in (select run_id from members) and status='succeeded'),
                 (select count(*) from application_run_conversation_message_items where flow_run_id in (select run_id from members) and source_item_key like 'output:%'),
                 (select count(distinct content_hash) from runtime_canonical_contents where id in (
                    select runtime_merkle_closure(array(select content_id from flow_run_canonical_content_refs where flow_run_id in (select run_id from members)))))
    "#).bind(turns[0]).fetch_one(store.pool()).await.unwrap();
    assert_eq!((members, successful, projected), (764, 764, 764));
    assert!(hashes >= 32183);
    let (min,max,n):(i64,i64,i64)=sqlx::query_as("select min(peak),max(peak),count(*) from (select max(n) peak from projection_locks group by owner) p").fetch_one(store.pool()).await.unwrap();
    let first = durations[0];
    let last = durations[turns.len() - 1];
    durations.sort_unstable();
    eprintln!("native turns={members} hashes={hashes} locks={min}..{max} first_ms={first} last_ms={last} median_ms={} p95_ms={} elapsed_ms={}",durations[durations.len()/2],durations[durations.len()*95/100],started.elapsed().as_millis());
    assert_eq!(n, members);
    assert!(min > 0);
    assert_eq!(
        min, max,
        "equivalent writes must have the same lock footprint"
    );
}
