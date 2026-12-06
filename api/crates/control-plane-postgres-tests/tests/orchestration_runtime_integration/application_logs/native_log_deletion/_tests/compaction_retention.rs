use super::*;

#[tokio::test]
async fn native_log_deletion_preserves_compaction_owned_shared_contents() {
    let (store, seeded, compiled, actor) = setup().await;
    let at = datetime!(2026-10-07 12:00 UTC);
    let first = run(&store, &seeded, &compiled, true, at).await;
    let second = run(&store, &seeded, &compiled, true, at).await;
    let third = run(&store, &seeded, &compiled, true, at).await;
    let first_body = context(
        &store,
        &seeded,
        first,
        json!({"compaction":"contents owner"}),
    )
    .await;
    let second_body = context(&store, &seeded, second, json!({"compaction":"head owner"})).await;
    let third_body = context(
        &store,
        &seeded,
        third,
        json!({"compaction":"checkpoint only"}),
    )
    .await;
    sqlx::query("insert into runtime_internal_compaction_contents(scope_id,application_id,session_key,content_id,content_kind) values($1,$2,'contents-only',$3,'source')")
        .bind(seeded.workspace_id).bind(seeded.application_id).bind(first_body).execute(store.pool()).await.unwrap();
    sqlx::query("insert into runtime_internal_compaction_heads(scope_id,application_id,session_key,source_content_id,source_hashes,prefix_hash,checkpoint_content_id) values($1,$2,'head-only',$3,array['hash'],'prefix',$4)")
        .bind(seeded.workspace_id).bind(seeded.application_id).bind(second_body).bind(third_body).execute(store.pool()).await.unwrap();
    // Controlled negative: reclaiming a body while ignoring its compaction
    // owner demonstrably cascades away that retained ownership row.
    let mut negative = store.pool().begin().await.unwrap();
    sqlx::query("delete from runtime_context_projections where actual_content_id=$1")
        .bind(first_body)
        .execute(&mut *negative)
        .await
        .unwrap();
    sqlx::query("delete from runtime_canonical_contents where id=$1")
        .bind(first_body)
        .execute(&mut *negative)
        .await
        .unwrap();
    let lost: i64 = sqlx::query_scalar(
        "select count(*) from runtime_internal_compaction_contents where content_id=$1",
    )
    .bind(first_body)
    .fetch_one(&mut *negative)
    .await
    .unwrap();
    assert_eq!(
        lost, 0,
        "controlled negative must demonstrate ownership loss"
    );
    negative.rollback().await.unwrap();
    let service = AgentLogsService::new(store.for_actor(actor.clone()));
    let job = service
        .start_deletion(&actor, seeded.application_id, input())
        .await
        .unwrap();
    assert_eq!(job.total_records, 3);
    store
        .advance_agent_logs_delete_job(job.job_id)
        .await
        .unwrap();
    store
        .advance_agent_logs_delete_job(job.job_id)
        .await
        .unwrap();
    store
        .advance_agent_logs_delete_job(job.job_id)
        .await
        .unwrap();
    assert!(
        !exists(&store, first).await
            && !exists(&store, second).await
            && !exists(&store, third).await
    );
    let bodies: i64 =
        sqlx::query_scalar("select count(*) from runtime_canonical_contents where id=any($1)")
            .bind(vec![first_body, second_body, third_body])
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(bodies, 3);
    let owners: i64 = sqlx::query_scalar(
        "select count(*) from runtime_internal_compaction_contents where content_id=$1",
    )
    .bind(first_body)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(owners, 1, "shared-body ownership must not cascade away");
    let head: (Uuid,Option<Uuid>) = sqlx::query_as("select source_content_id,checkpoint_content_id from runtime_internal_compaction_heads where application_id=$1 and session_key='head-only'")
        .bind(seeded.application_id).fetch_one(store.pool()).await.unwrap();
    assert_eq!(head, (second_body, Some(third_body)));
}

#[tokio::test]
async fn native_log_deletion_reclaims_packed_candidates_but_not_another_packed_owner() {
    let (store, seeded, compiled, actor) = setup().await;
    let at = datetime!(2026-10-07 12:00 UTC);
    let removed = run(&store, &seeded, &compiled, true, at).await;
    let retained = run(&store, &seeded, &compiled, false, at).await;
    // Pre-existing unmarked canonical rows: only deletion_jobs' candidate collection
    // can retire the exclusive body; an observation-only GC test cannot cover this.
    let mut bodies = Vec::new();
    for value in ["shared", "exclusive"] {
        let body = store
            .put_canonical_runtime_content(&PutCanonicalRuntimeContentInput {
                scope_id: seeded.workspace_id,
                application_id: seeded.application_id,
                content: json!(value),
            })
            .await
            .unwrap();
        bodies.push(body);
    }
    for flow in [removed, retained] {
        let request = Uuid::now_v7();
        sqlx::query("insert into client_trajectory_captures(request_id,flow_run_id,event_sequence,status) values($1,$2,1,'complete')").bind(request).bind(flow).execute(store.pool()).await.unwrap();
        sqlx::query("insert into client_trajectory_steps(id,request_id,flow_run_id,event_sequence,observed_at,semantic_metadata_restored,metadata,metadata_compact) values($1,$1,$2,2,'observed',true,$3,true)").bind(request).bind(flow).bind(json!({"category":"assistant","origin":"emitted","available_sections":["result"]})).execute(store.pool()).await.unwrap();
        for (sequence, body) in (3_i64..).zip(&bodies) {
            if flow == retained && body.id != bodies[0].id {
                continue;
            }
            sqlx::query("insert into client_trajectory_sections(id,request_id,step_id,flow_run_id,event_sequence,section,body_kind,content_id,value_hash,value_byte_size,observed_at) values($1,$2,$2,$3,$4,'result','content',$5,$6,$7,'observed')").bind(Uuid::now_v7()).bind(request).bind(flow).bind(sequence).bind(body.id).bind(&body.content_hash).bind(body.byte_size).execute(store.pool()).await.unwrap();
        }
        store
            .compact_retained_runtime_storage(&[flow], 10)
            .await
            .unwrap();
        let packed: bool = sqlx::query_scalar(
            "select directory_packed from client_trajectory_captures where request_id=$1",
        )
        .bind(request)
        .fetch_one(store.pool())
        .await
        .unwrap();
        assert!(packed);
    }
    let service = AgentLogsService::new(store.for_actor(actor.clone()));
    let job = service
        .start_deletion(&actor, seeded.application_id, input())
        .await
        .unwrap();
    assert_eq!(job.total_records, 1);
    store
        .advance_agent_logs_delete_job(job.job_id)
        .await
        .unwrap();
    let surviving: Vec<Uuid> =
        sqlx::query_scalar("select id from runtime_canonical_contents where id=any($1)")
            .bind(vec![bodies[0].id, bodies[1].id])
            .fetch_all(store.pool())
            .await
            .unwrap();
    assert_eq!(surviving, vec![bodies[0].id]);
    assert!(!exists(&store, removed).await && exists(&store, retained).await);
}
