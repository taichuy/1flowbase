use super::*;

fn node(id: Uuid, locator: &str, parent: Option<Uuid>) -> ApplicationRunTraceNodeProjectionInput {
    let mut node = super::trace_shared_payload::trace_node(id);
    node.stable_locator = locator.into();
    node.parent_trace_node_id = parent;
    node.metrics_payload = exceptional();
    node.content_ref = Some("ref\0with\\escape".into());
    node
}

fn content(id: Uuid, payload: Value) -> ApplicationRunTraceNodeContentProjectionInput {
    ApplicationRunTraceNodeContentProjectionInput {
        trace_node_id: id,
        content_kind: "tool_callback".into(),
        payload: payload.into(),
        source_refs: exceptional(),
    }
}

fn projection(run: Uuid, ids: &[Uuid]) -> ReplaceApplicationRunTraceProjectionInput {
    ReplaceApplicationRunTraceProjectionInput {
        flow_run_id: run,
        projection_version: 15,
        source_watermark: "before".into(),
        nodes: ids
            .iter()
            .enumerate()
            .map(|(index, id)| node(*id, &format!("node:{index}"), None))
            .collect(),
        contents: ids.iter().map(|id| content(*id, exceptional())).collect(),
    }
}

async fn physical_contents(store: &PgControlPlaneStore, run: Uuid) -> Vec<(Uuid, Uuid, String)> {
    sqlx::query_as("select trace_node_id, id, ctid::text from application_run_trace_node_contents where flow_run_id=$1 order by trace_node_id")
        .bind(run).fetch_all(store.pool()).await.unwrap()
}

#[tokio::test]
async fn trace_projection_variable_batches_do_not_accumulate_prepared_statement_shapes() {
    use sqlx::Connection;
    let (guard, run, _, _) = seed().await;
    let pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(guard.pool().connect_options().as_ref().clone())
        .await
        .unwrap();
    let store = PgControlPlaneStore::new(pool.clone());
    let ids: Vec<_> = (0..8).map(|_| Uuid::now_v7()).collect();
    store
        .replace_application_run_trace_projection(&projection(run, &ids[..1]))
        .await
        .unwrap();
    let baseline = pool.acquire().await.unwrap().cached_statements_size();
    for count in 2..=ids.len() {
        store
            .replace_application_run_trace_projection(&projection(run, &ids[..count]))
            .await
            .unwrap();
    }
    assert_eq!(
        pool.acquire().await.unwrap().cached_statements_size(),
        baseline,
        "dynamic tuple lengths must not populate the persistent statement cache"
    );
    pool.close().await;
}

#[tokio::test]
async fn trace_projection_batches_keep_unchanged_contents_and_public_generation_times() {
    let (store, run, _, _) = seed().await;
    let ids: Vec<_> = (0..256).map(|_| Uuid::now_v7()).collect();
    let mut input = projection(run, &ids);
    for item in &mut input.contents {
        item.payload = json!({"body": "界😀\n\\\"\0".repeat(128)}).into();
    }
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    let before = physical_contents(&store, run).await;
    assert_eq!(before.len(), ids.len());
    // Use an explicit old generation so this does not depend on clock spacing
    // between two publications or pass if both public readers stay stale.
    sqlx::query(
        "update application_run_trace_nodes set created_at=$2, updated_at=$2 where flow_run_id=$1",
    )
    .bind(run)
    .bind(time::OffsetDateTime::UNIX_EPOCH)
    .execute(store.pool())
    .await
    .unwrap();
    let xmins = || {
        sqlx::query_as::<_, (Uuid, String)>(
        "select trace_node_id, xmin::text from application_run_trace_nodes where flow_run_id=$1 order by trace_node_id",
    ).bind(run).fetch_all(store.pool())
    };
    let before_xmins = xmins().await.unwrap();
    input.source_watermark = "after".into();
    input.projection_version += 1;
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    assert_eq!(
        physical_contents(&store, run).await,
        before,
        "unchanged bodies must not be rewritten"
    );
    assert_eq!(xmins().await.unwrap(), before_xmins);
    for (index, id) in ids.iter().enumerate() {
        let saved = store
            .get_application_run_trace_node(run, *id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(saved.projection_version, input.projection_version);
        assert_eq!(saved.source_watermark, input.source_watermark);
        assert_eq!(saved.metrics_payload, input.nodes[index].metrics_payload);
        assert_eq!(saved.content_ref, input.nodes[index].content_ref);
        assert!(saved.created_at > time::OffsetDateTime::UNIX_EPOCH);
        assert!(saved.updated_at > time::OffsetDateTime::UNIX_EPOCH);
        let body = store
            .get_application_run_trace_node_content(run, *id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            body.payload,
            serde_json::to_value(&input.contents[index].payload).unwrap()
        );
        assert_eq!(body.source_refs, input.contents[index].source_refs);
        assert_eq!(body.created_at, saved.created_at);
        assert_eq!(body.updated_at, saved.updated_at);
    }
    // A failed attempt is diagnostic state, not a newly materialized generation.
    store
        .upsert_application_run_trace_projection_status(
            &UpsertApplicationRunTraceProjectionStatusInput {
                flow_run_id: run,
                projection_version: input.projection_version,
                source_watermark: "unpublished".into(),
                status: domain::ApplicationRunTraceProjectionStatus::Failed,
                attempt_count: 2,
                last_attempt_at: None,
                last_success_at: None,
                diagnostic: None,
            },
        )
        .await
        .unwrap();
    let roots = store.list_application_run_trace_roots(run).await.unwrap();
    assert_eq!(roots.len(), ids.len());
    assert!(
        roots
            .iter()
            .all(|n| n.source_watermark == "after"
                && n.projection_version == input.projection_version)
    );
    // Same query projection, different original: equality must include the raw
    // sidecar rather than comparing only the JSONB business column.
    input.contents[0].payload = json!("before\0after").into();
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    let nul = physical_contents(&store, run).await;
    input.contents[0].payload = json!("before\\u0000after").into();
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    let literal = physical_contents(&store, run).await;
    assert_ne!(
        nul.iter().find(|row| row.0 == ids[0]).unwrap().2,
        literal.iter().find(|row| row.0 == ids[0]).unwrap().2
    );
    assert_eq!(
        nul.iter().filter(|row| row.0 != ids[0]).collect::<Vec<_>>(),
        literal
            .iter()
            .filter(|row| row.0 != ids[0])
            .collect::<Vec<_>>()
    );
    assert_eq!(
        store
            .get_application_run_trace_node_content(run, ids[0])
            .await
            .unwrap()
            .unwrap()
            .payload,
        json!("before\\u0000after")
    );
}

#[tokio::test]
async fn trace_projection_reparent_locator_changes_content_removal_and_empty_are_atomic() {
    let (store, run, _, _) = seed().await;
    let [a, b, c] = [Uuid::now_v7(), Uuid::now_v7(), Uuid::now_v7()];
    let mut input = projection(run, &[a, b, c]);
    input.nodes[1].parent_trace_node_id = Some(a);
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    let initial = physical_contents(&store, run).await;
    input.nodes.remove(0);
    input.contents.remove(0);
    input.nodes[0].parent_trace_node_id = Some(c);
    input.source_watermark = "reparent".into();
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    assert_eq!(
        physical_contents(&store, run).await,
        initial
            .into_iter()
            .filter(|row| row.0 != a)
            .collect::<Vec<_>>(),
        "deleting the old parent must preserve retained child bodies"
    );
    assert_eq!(
        store
            .get_application_run_trace_node(run, b)
            .await
            .unwrap()
            .unwrap()
            .parent_trace_node_id,
        Some(c)
    );
    let first_locator = input.nodes[0].stable_locator.clone();
    input.nodes[0].stable_locator = input.nodes[1].stable_locator.clone();
    input.nodes[1].stable_locator = first_locator;
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    assert_eq!(
        store
            .get_application_run_trace_node_by_locator(run, &input.nodes[0].stable_locator)
            .await
            .unwrap()
            .unwrap()
            .trace_node_id,
        b
    );
    let replacement = Uuid::now_v7();
    input.nodes[0].trace_node_id = replacement;
    input.contents[0].trace_node_id = replacement;
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    assert!(store
        .get_application_run_trace_node(run, b)
        .await
        .unwrap()
        .is_none());
    input.nodes[0].has_content = false;
    input.contents.remove(0);
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    assert!(store
        .get_application_run_trace_node_content(run, replacement)
        .await
        .unwrap()
        .is_none());
    assert!(store
        .get_application_run_trace_node_content(run, c)
        .await
        .unwrap()
        .is_some());
    input.nodes.clear();
    input.contents.clear();
    input.source_watermark = "empty".into();
    store
        .replace_application_run_trace_projection(&input)
        .await
        .unwrap();
    assert!(store
        .list_application_run_trace_roots(run)
        .await
        .unwrap()
        .is_empty());
    assert!(physical_contents(&store, run).await.is_empty());
    assert_eq!(
        store
            .get_application_run_trace_projection_status(run, 15)
            .await
            .unwrap()
            .unwrap()
            .source_watermark,
        "empty"
    );
}

#[tokio::test]
async fn trace_projection_failed_refresh_rolls_back_detach_delete_payload_and_status() {
    let (store, run, _, _) = seed().await;
    let [a, b] = [Uuid::now_v7(), Uuid::now_v7()];
    let mut original = projection(run, &[a, b]);
    original.nodes[1].parent_trace_node_id = Some(a);
    store
        .replace_application_run_trace_projection(&original)
        .await
        .unwrap();
    let before = physical_contents(&store, run).await;
    let mut invalid = original.clone();
    invalid.nodes.remove(0);
    invalid.contents.remove(0);
    invalid.nodes[0].parent_trace_node_id = Some(Uuid::now_v7());
    invalid.contents[0].payload = json!({"must": "roll back"}).into();
    invalid.source_watermark = "failed".into();
    assert!(store
        .replace_application_run_trace_projection(&invalid)
        .await
        .is_err());
    assert_eq!(physical_contents(&store, run).await, before);
    assert_eq!(
        store
            .get_application_run_trace_node(run, b)
            .await
            .unwrap()
            .unwrap()
            .parent_trace_node_id,
        Some(a)
    );
    assert_eq!(
        store
            .get_application_run_trace_projection_status(run, 15)
            .await
            .unwrap()
            .unwrap()
            .source_watermark,
        "before"
    );
    let mut duplicate = original.clone();
    duplicate.nodes.push(duplicate.nodes[0].clone());
    assert!(store
        .replace_application_run_trace_projection(&duplicate)
        .await
        .is_err());
    duplicate = original.clone();
    duplicate.nodes[1].stable_locator = duplicate.nodes[0].stable_locator.clone();
    assert!(store
        .replace_application_run_trace_projection(&duplicate)
        .await
        .is_err());
    duplicate = original.clone();
    duplicate.contents.push(duplicate.contents[0].clone());
    assert!(store
        .replace_application_run_trace_projection(&duplicate)
        .await
        .is_err());
    assert_eq!(physical_contents(&store, run).await, before);

    let other = Uuid::now_v7();
    sqlx::query("insert into flow_runs(id,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by) select $1,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by from flow_runs where id=$2")
        .bind(other).bind(run).execute(store.pool()).await.unwrap();
    let mut collision = original.clone();
    collision.flow_run_id = other;
    assert_eq!(
        store
            .replace_application_run_trace_projection(&collision)
            .await
            .unwrap_err()
            .to_string(),
        "trace node belongs to another flow run"
    );
    assert_eq!(physical_contents(&store, run).await, before);
    assert!(physical_contents(&store, other).await.is_empty());
}

#[tokio::test]
async fn trace_projection_revision_and_lease_recovery_keep_new_work_after_old_finish() {
    let (store, run, _, _) = seed().await;
    // Seed one owned queue item after formal migrations; no polling or wall-clock
    // sleeps are needed to exercise the production claim/finish state machine.
    sqlx::query("delete from application_run_trace_refresh_queue")
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query("insert into application_run_trace_refresh_queue(flow_run_id) values($1)")
        .bind(run)
        .execute(store.pool())
        .await
        .unwrap();
    let old = store
        .claim_application_run_trace_refresh()
        .await
        .unwrap()
        .unwrap();
    assert!(store
        .claim_application_run_trace_refresh()
        .await
        .unwrap()
        .is_none());
    sqlx::query(
        "update application_run_trace_refresh_queue set revision=revision+1 where flow_run_id=$1",
    )
    .bind(run)
    .execute(store.pool())
    .await
    .unwrap();
    store
        .finish_application_run_trace_refresh(&old, true)
        .await
        .unwrap();
    let remaining: i64 = sqlx::query_scalar(
        "select revision from application_run_trace_refresh_queue where flow_run_id=$1",
    )
    .bind(run)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(remaining, old.revision + 1);
    sqlx::query(
        "update application_run_trace_refresh_queue set available_at=now() where flow_run_id=$1",
    )
    .bind(run)
    .execute(store.pool())
    .await
    .unwrap();
    let failed = store
        .claim_application_run_trace_refresh()
        .await
        .unwrap()
        .unwrap();
    store
        .finish_application_run_trace_refresh(&failed, false)
        .await
        .unwrap();
    let retry: (Option<OffsetDateTime>, bool) = sqlx::query_as("select lease_until, available_at>now() from application_run_trace_refresh_queue where flow_run_id=$1")
        .bind(run).fetch_one(store.pool()).await.unwrap();
    assert_eq!(retry, (None, true));
    sqlx::query("update application_run_trace_refresh_queue set available_at=now(), lease_until=now()-interval '1 second' where flow_run_id=$1")
        .bind(run).execute(store.pool()).await.unwrap();
    let recovered = store
        .claim_application_run_trace_refresh()
        .await
        .unwrap()
        .unwrap();
    store
        .replace_application_run_trace_projection(&projection(run, &[Uuid::now_v7()]))
        .await
        .unwrap();
    // Publication triggers may enqueue a new revision; finish must honor it.
    store
        .finish_application_run_trace_refresh(&recovered, true)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar("select count(*) from application_run_trace_refresh_queue where flow_run_id=$1 and revision=$2")
        .bind(run).bind(recovered.revision).fetch_one(store.pool()).await.unwrap();
    assert_eq!(count, 0);
}

// Materialize only live rows with identical ordering, indexes and TOAST.
async fn trace_relation_bytes(pool: &sqlx::PgPool, run: Uuid) -> anyhow::Result<i64> {
    let mut tx = pool.begin().await?;
    sqlx::query("create temporary table trace_live (like application_run_trace_node_contents including all) on commit drop").execute(&mut *tx).await?;
    sqlx::query("insert into trace_live select * from application_run_trace_node_contents where flow_run_id=$1 order by trace_node_id").bind(run).execute(&mut *tx).await?;
    let size = sqlx::query_scalar("select pg_total_relation_size('pg_temp.trace_live')")
        .fetch_one(&mut *tx)
        .await?;
    tx.rollback().await?;
    Ok(size)
}

#[tokio::test]
async fn trace_pages_idle_replay_backup_privacy_and_refresh() -> anyhow::Result<()> {
    let (store, run, app, scope) = seed().await;
    let pool = store.pool();
    let ids: Vec<_> = (0..131).map(|_| Uuid::now_v7()).collect();
    let mut input = projection(run, &ids);
    for (i, item) in input.contents.iter_mut().enumerate().skip(1) {
        item.source_refs = json!([]);
        item.payload =
            json!({"output_payload": {"text": "secret界".repeat(90), "i": i}, "a": "\\u0000"})
                .into();
    }
    // The first row has NUL sidecars; the last is a Merkle-owned original.
    input.contents.last_mut().unwrap().payload = json!({"body":"large".repeat(4096)}).into();
    store
        .replace_application_run_trace_projection(&input)
        .await?;
    let read = |id| store.get_application_run_trace_node_content(run, id);
    let mut originals = Vec::new();
    for id in &ids {
        originals.push(serde_json::to_vec(&read(*id).await?.unwrap())?);
    }
    let size = || {
        sqlx::query_scalar::<_,i64>("select sum(pg_column_size(payload) + coalesce(pg_column_size(trace_page),0) + coalesce(pg_column_size(trace_anchor),0) + coalesce(pg_column_size(trace_digest),0)) from application_run_trace_node_contents where flow_run_id=$1").bind(run).fetch_one(pool)
    };
    let refs = || {
        sqlx::query_scalar::<_,Uuid>("select content_id from flow_run_canonical_content_refs where flow_run_id=$1 order by content_id").bind(run).fetch_all(pool)
    };
    let owners = refs().await?;
    assert!(!owners.is_empty());
    let before = size().await?;
    let physical_before = trace_relation_bytes(pool, run).await?;
    assert_eq!(store.compact_idle_trace_pages(run).await?, 0);
    sqlx::query("update flow_runs set status='succeeded' where id=$1")
        .bind(run)
        .execute(pool)
        .await?;
    sqlx::query("with head as (insert into flow_run_checkpoints(id,flow_run_id,scope_id,status,reason,locator_payload,variable_snapshot) select gen_random_uuid(),id,scope_id,'waiting','human','{}','{}' from flow_runs where id=$1 returning id,scope_id) insert into flow_run_resume_claims(id,scope_id,application_id,flow_run_id,checkpoint_id,resume_kind,status,request_payload,claim_token,lease_expires_at) select gen_random_uuid(),scope_id,$2,$1,id,'human','processing','{}',gen_random_uuid(),now()+interval '1 hour' from head").bind(run).bind(app).execute(pool).await?;
    assert_eq!(store.compact_idle_trace_pages(run).await?, 0);
    sqlx::query("delete from flow_run_resume_claims where flow_run_id=$1")
        .bind(run)
        .execute(pool)
        .await?;
    assert_eq!(store.compact_idle_trace_pages(run).await?, 129);
    let after = size().await?;
    let physical_after = trace_relation_bytes(pool, run).await?;
    eprintln!("trace columns: before={before} after={after}; trace live table+TOAST+indexes: before={physical_before} after={physical_after}");
    assert!(physical_after < physical_before);
    assert_eq!(refs().await?, owners);
    assert!(
        after * 3 < before,
        "trace column bytes: {before} -> {after}"
    );
    assert_eq!(store.compact_idle_trace_pages(run).await?, 0);
    // Neither deletion of one member nor corruption may silently publish a
    // placeholder. Corrupt the final page to exercise multi-page rollback.
    let (anchor, page): (Uuid, Vec<u8>) = sqlx::query_as(
        "select trace_node_id,trace_page from application_run_trace_node_contents
         where flow_run_id=$1 and trace_page is not null order by trace_node_id desc limit 1",
    )
    .bind(run)
    .fetch_one(pool)
    .await?;
    assert!(read(ids[0]).await?.is_some());
    assert!(store
        .get_application_run_trace_node_content(Uuid::now_v7(), anchor)
        .await?
        .is_none());
    assert!(store
        .mask_privacy_run_inputs(Uuid::now_v7(), run, &|_| {})
        .await
        .is_err());
    let mut partial = pool.begin().await?;
    assert_eq!(sqlx::query("delete from application_run_trace_node_contents where trace_node_id=(
        select trace_node_id from application_run_trace_node_contents where flow_run_id=$1 and trace_anchor<>trace_node_id limit 1)")
        .bind(run).execute(&mut *partial).await?.rows_affected(),1);
    let error = sqlx::query("set constraints trace_page_removal immediate")
        .execute(&mut *partial)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("partial trace page replacement"));
    partial.rollback().await?;
    sqlx::query(
        "update application_run_trace_node_contents set trace_page='\\x00' where trace_node_id=$1",
    )
    .bind(anchor)
    .execute(pool)
    .await?;
    assert!(read(anchor).await.is_err());
    assert!(store
        .replace_application_run_trace_projection(&input)
        .await
        .is_err());
    assert!(store
        .mask_privacy_run_inputs(scope, run, &|_| {})
        .await
        .is_err());
    sqlx::query(
        "update application_run_trace_node_contents set trace_page=$2 where trace_node_id=$1",
    )
    .bind(anchor)
    .bind(page)
    .execute(pool)
    .await?;
    assert_eq!(size().await?, after);
    // Same record conversion as selective backup, including bytea and nulls.
    let mut tx = pool.begin().await?;
    sqlx::query("create temporary table trace_copy on commit drop as select to_jsonb(c) body from application_run_trace_node_contents c where flow_run_id=$1").bind(run).execute(&mut *tx).await?;
    sqlx::query("delete from application_run_trace_node_contents where flow_run_id=$1")
        .bind(run)
        .execute(&mut *tx)
        .await?;
    sqlx::query("insert into application_run_trace_node_contents select r.* from trace_copy cross join lateral jsonb_populate_record(null::application_run_trace_node_contents,body) r").execute(&mut *tx).await?;
    tx.commit().await?;
    for (id, body) in ids.iter().zip(&originals) {
        assert_eq!(&serde_json::to_vec(&read(*id).await?.unwrap())?, body);
    }
    store
        .mask_privacy_run_inputs(scope, run, &|v| {
            if v.get("text").is_some() {
                v["text"] = json!("masked");
            }
        })
        .await?;
    assert_eq!(
        read(ids[1]).await?.unwrap().payload["output_payload"]["text"],
        "masked"
    );
    assert_eq!(sqlx::query_scalar::<_,i64>("select count(*) from application_run_trace_node_contents where flow_run_id=$1 and trace_anchor is not null").bind(run).fetch_one(pool).await?,0);
    store
        .replace_application_run_trace_projection(&input)
        .await?;
    assert_eq!(store.compact_idle_trace_pages(run).await?, 129);
    input.contents.remove(1);
    input.contents[1].payload = exceptional().into();
    store
        .replace_application_run_trace_projection(&input)
        .await?;
    assert!(read(ids[1]).await?.is_none());
    assert_eq!(read(ids[2]).await?.unwrap().payload, exceptional());
    assert!(store.compact_idle_trace_pages(run).await? > 0);
    sqlx::query("delete from flow_runs where id=$1")
        .bind(run)
        .execute(pool)
        .await?;
    assert_eq!(
        sqlx::query_scalar::<_, i64>(
            "select count(*) from application_run_trace_node_contents where flow_run_id=$1"
        )
        .bind(run)
        .fetch_one(pool)
        .await?,
        0
    );
    Ok(())
}

#[tokio::test]
async fn trace_version_miss_is_read_only_and_worker_enqueue_is_idempotent() {
    use domain::ApplicationRunTraceProjectionStatus as Status;
    let (store, run, app, _) = seed().await;
    let mut hints = store.subscribe_trace_misses();
    let old = projection(run, &[Uuid::now_v7()]);
    store
        .replace_application_run_trace_projection(&old)
        .await
        .unwrap();
    sqlx::query("delete from application_run_trace_refresh_queue where flow_run_id=$1")
        .bind(run)
        .execute(store.pool())
        .await
        .unwrap();
    let reader = store.clone();
    let read = |version| reader.get_application_run_trace_read_status(app, run, version);
    assert_eq!(read(15).await.unwrap().unwrap().status, Status::Succeeded);
    assert!(reader
        .get_application_run_trace_read_status(Uuid::now_v7(), run, 16)
        .await
        .unwrap()
        .is_none());
    assert!(hints.try_recv().is_err());
    assert_eq!(read(16).await.unwrap().unwrap().status, Status::Pending);
    assert_eq!(hints.try_recv().unwrap(), (app, run, 16));
    assert!(store
        .claim_application_run_trace_refresh()
        .await
        .unwrap()
        .is_none());
    assert!(!store
        .enqueue_missing_trace(Uuid::now_v7(), run, 16)
        .await
        .unwrap());
    let (a, b) = tokio::join!(
        store.enqueue_missing_trace(app, run, 16),
        store.enqueue_missing_trace(app, run, 16)
    );
    assert_ne!(a.unwrap(), b.unwrap());
    assert_eq!(read(16).await.unwrap().unwrap().status, Status::Pending);
    let job = store
        .claim_application_run_trace_refresh()
        .await
        .unwrap()
        .unwrap();
    assert_eq!(read(16).await.unwrap().unwrap().status, Status::Running);
    assert!(hints.try_recv().is_err());
    assert!(!store.enqueue_missing_trace(app, run, 16).await.unwrap());
    store
        .replace_application_run_trace_projection(&ReplaceApplicationRunTraceProjectionInput {
            projection_version: 16,
            ..old
        })
        .await
        .unwrap();
    store
        .finish_application_run_trace_refresh(&job, true)
        .await
        .unwrap();
    assert!(!store.enqueue_missing_trace(app, run, 16).await.unwrap());
    assert_eq!(read(16).await.unwrap().unwrap().status, Status::Succeeded);
    assert!(hints.try_recv().is_err());
}

#[tokio::test]
async fn trace_miss_does_not_downgrade_or_erase_nodes_without_source() {
    use domain::ApplicationRunTraceProjectionStatus as Status;
    let (store, run, app, _) = seed().await;
    let mut hints = store.subscribe_trace_misses();
    let mut old = projection(run, &[Uuid::now_v7()]);
    old.nodes[0].node_kind = "node_run".into();
    store
        .replace_application_run_trace_projection(&old)
        .await
        .unwrap();
    sqlx::query("delete from application_run_trace_refresh_queue where flow_run_id=$1")
        .bind(run)
        .execute(store.pool())
        .await
        .unwrap();
    for (version, code) in [
        (14, "trace_projection_newer_version"),
        (16, "trace_projection_source_missing"),
    ] {
        let status = store
            .get_application_run_trace_read_status(app, run, version)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(status.status, Status::Failed);
        assert_eq!(status.last_error_code.as_deref(), Some(code));
        assert!(!status.retriable);
        assert!(!store
            .enqueue_missing_trace(app, run, version)
            .await
            .unwrap());
    }
    assert!(hints.try_recv().is_err());
    assert_eq!(physical_contents(&store, run).await.len(), 1);
}
