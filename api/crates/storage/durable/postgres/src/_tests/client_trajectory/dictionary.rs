use super::*;
use sha2::{Digest, Sha256};

// High-entropy shared prompt and tool schema, then ten 2 KiB messages with
// both identifiers and repeated natural-language instructions.
fn text(n: usize, seed: usize) -> String {
    (seed..)
        .map(|i| {
            Sha256::digest(i.to_be_bytes())
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
        })
        .take(n.div_ceil(64))
        .collect::<String>()[..n]
        .to_owned()
}

async fn pages(
    store: &PgControlPlaneStore,
    request: Uuid,
    originals: &[ClientTrajectoryArchiveFrame],
) {
    for (cursor, want) in originals.iter().enumerate() {
        let got = store
            .read_client_trajectory_archive(request, cursor as i64, 1)
            .await
            .unwrap();
        assert_eq!(json!(got), json!([want]));
    }
}

#[tokio::test]
async fn ten_turn_dictionary_pages_and_seed_deletion() {
    let (pool, seed) = super::super::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let store = PgControlPlaneStore::new(pool.clone());
    let mut runs = Vec::new();
    let mut baseline = 0usize;
    let prefix = text(64 * 1024, 0);
    let mut history = String::new();
    for turn in 0..10 {
        let run = if turn == 0 {
            seed
        } else {
            let id = Uuid::now_v7();
            sqlx::query("insert into flow_runs(id,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by) select $2,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by from flow_runs where id=$1").bind(seed).bind(id).execute(&pool).await.unwrap();
            id
        };
        sqlx::query("update flow_runs set external_conversation_id='thread' where id=$1")
            .bind(run)
            .execute(&pool)
            .await
            .unwrap();
        let request = Uuid::now_v7();
        begin(&store, run, None, request).await;
        history.push_str(&text(1024, 10000 + turn * 16));
        history.push_str(&" read the above ".repeat(64));
        let body=serde_json::to_vec(&json!({"instructions":prefix,"tools":[{"type":"function","name":"lookup","parameters":{"type":"object"}}],"messages":[history]})).unwrap();
        let tail = b"data: DONE\n\n";
        let mut raw = body.clone();
        raw.extend_from_slice(tail);
        let frames = [
            (ClientTrajectoryFrameKind::Request, body),
            (ClientTrajectoryFrameKind::ResponseSse, tail.to_vec()),
        ]
        .into_iter()
        .map(|(kind, bytes)| ClientTrajectoryArchiveFrame {
            sequence: 0,
            kind,
            bytes,
            observed_at: AT.into(),
        })
        .collect();
        store
            .append_client_trajectory_archive(&AppendClientTrajectoryArchiveInput {
                request_id: request,
                part_id: Uuid::now_v7(),
                transport: ClientTrajectoryTransport::Http,
                frames,
            })
            .await
            .unwrap();
        let dir: Vec<u8> = sqlx::query_scalar(
            "select frame_directory from client_trajectory_archive_parts where request_id=$1",
        )
        .bind(request)
        .fetch_one(&pool)
        .await
        .unwrap();
        let directory_len = dir.len();
        raw.extend(dir);
        baseline += zstd::stream::encode_all(raw.as_slice(), 3).unwrap().len();
        let originals = store
            .read_client_trajectory_archive(request, 0, 2)
            .await
            .unwrap();
        assert_eq!(originals.len(), 2);
        assert_eq!(
            originals[0].bytes,
            raw[..raw.len() - directory_len - tail.len()]
        );
        assert_eq!(originals[1].bytes, tail);
        sqlx::query("update client_trajectory_captures set status='complete' where request_id=$1")
            .bind(request)
            .execute(&pool)
            .await
            .unwrap();
        store
            .seal_client_trajectory_archive_request(request)
            .await
            .unwrap();
        pages(&store, request, &originals).await;
        store
            .publish_client_archive_segments(request)
            .await
            .unwrap();
        pages(&store, request, &originals).await;
        runs.push((run, request, originals));
    }
    let (stored, dependent, seed_delta): (i64, i64, Option<i32>) = sqlx::query_as(
        "select sum(octet_length(bytes))::bigint,
        count(*) filter(where codec_version=3 and dictionary_id<>block_id),
        max(octet_length(bytes)) filter(where codec_version=3 and dictionary_id=block_id)
        from client_trajectory_archive_blocks",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(dependent, 9);
    let (dictionary_count,dictionary_bytes):(i64,i64)=sqlx::query_as("select count(*),sum(octet_length(bytes))::bigint from client_trajectory_archive_dictionaries").fetch_one(&pool).await.unwrap();
    assert_eq!(dictionary_count, 1);
    // The source and its one-hop seed used to retain two identical bodies.
    // Count the dictionary as well as all ten blocks, including its source.
    let delta = i64::from(seed_delta.expect("new standalone seed should not be stored twice"));
    assert!(delta < dictionary_bytes / 5);
    eprintln!(
        "ten turns blocks+seeds: duplicate={} one-hop={}",
        stored - delta + 2 * dictionary_bytes,
        stored + dictionary_bytes
    );
    eprintln!(
        "ten turns: {baseline} standalone bytes / {stored} stored block bytes = {:.2}x; dictionary = {dictionary_bytes} bytes",
        baseline as f64 / stored as f64
    );
    assert!(baseline as i64 > 5 * (stored + dictionary_bytes));
    sqlx::query("delete from flow_runs where id=$1")
        .bind(seed)
        .execute(&pool)
        .await
        .unwrap();
    for (_, request, originals) in &runs[1..] {
        pages(&store, *request, originals).await;
    }
    let request = runs[1].1;
    // Corrupt only the isolated fixture, bypassing its immutable-row trigger.
    sqlx::query(
        "alter table client_trajectory_archive_dictionaries disable trigger immutable_dictionary",
    )
    .execute(&pool)
    .await
    .unwrap();
    for (damage, repair) in [
        (
            "raw_byte_length=raw_byte_length+1",
            "raw_byte_length=raw_byte_length-1",
        ),
        (
            "raw_checksum=decode(repeat('00',32),'hex')",
            "raw_checksum=decode(substr(content_hash,8),'hex')",
        ),
    ] {
        for (sql, bad) in [(damage, true), (repair, false)] {
            sqlx::query(sqlx::AssertSqlSafe(format!(
                "update client_trajectory_archive_dictionaries set {sql}"
            )))
            .execute(&pool)
            .await
            .unwrap();
            assert_eq!(
                store
                    .read_client_trajectory_archive(request, 0, 1)
                    .await
                    .is_err(),
                bad
            );
        }
    }
    store
        .restore_client_trajectory_archive_directory(runs[1].0, request)
        .await
        .unwrap();
    pages(&store, request, &runs[1].2).await;
    for (run, _, _) in &runs[1..] {
        sqlx::query("delete from flow_runs where id=$1")
            .bind(run)
            .execute(&pool)
            .await
            .unwrap();
    }
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from client_trajectory_archive_dictionaries")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}

#[tokio::test]
async fn drift_rotates_independent_seeds_and_single_run_gc_reclaims_them() {
    let (pool, run) = super::super::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let store = PgControlPlaneStore::new(pool.clone());
    sqlx::query("update flow_runs set external_conversation_id='drift' where id=$1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    for (seed, is_seed, want_dictionaries) in [(0, true, 1i64), (1000, true, 2), (1000, false, 2)] {
        let request = Uuid::now_v7();
        begin(&store, run, None, request).await;
        store
            .append_client_trajectory_archive(&AppendClientTrajectoryArchiveInput {
                request_id: request,
                part_id: Uuid::now_v7(),
                transport: ClientTrajectoryTransport::Http,
                frames: vec![ClientTrajectoryArchiveFrame {
                    sequence: 0,
                    kind: ClientTrajectoryFrameKind::Request,
                    observed_at: AT.into(),
                    bytes: text(8192, seed).into_bytes(),
                }],
            })
            .await
            .unwrap();
        sqlx::query("update client_trajectory_captures set status='complete' where request_id=$1")
            .bind(request)
            .execute(&pool)
            .await
            .unwrap();
        store
            .seal_client_trajectory_archive_request(request)
            .await
            .unwrap();
        let actual:(i16,bool,i64)=sqlx::query_as("select codec_version,block_id=dictionary_id,(select count(*) from client_trajectory_archive_dictionaries) from client_trajectory_archive_blocks where request_id=$1").bind(request).fetch_one(&pool).await.unwrap();
        assert_eq!(actual, (3, is_seed, want_dictionaries));
    }
    sqlx::query("delete from flow_runs where id=$1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from client_trajectory_archive_dictionaries")
            .fetch_one(&pool)
            .await
            .unwrap(),
        0
    );
}

async fn historical_request(
    store: &PgControlPlaneStore,
    run: Uuid,
    seed: usize,
) -> (Uuid, Vec<ClientTrajectoryArchiveFrame>) {
    let request = Uuid::now_v7();
    begin(store, run, None, request).await;
    store
        .append_client_trajectory_archive(&AppendClientTrajectoryArchiveInput {
            request_id: request,
            part_id: Uuid::now_v7(),
            transport: ClientTrajectoryTransport::Http,
            frames: vec![ClientTrajectoryArchiveFrame {
                sequence: 0,
                kind: ClientTrajectoryFrameKind::Request,
                bytes: text(96 * 1024, seed).into_bytes(),
                observed_at: AT.into(),
            }],
        })
        .await
        .unwrap();
    let original = store
        .read_client_trajectory_archive(request, 0, 1)
        .await
        .unwrap();
    assert_eq!(original.len(), 1);
    sqlx::query("update client_trajectory_captures set status='complete' where request_id=$1")
        .bind(request)
        .execute(store.pool())
        .await
        .unwrap();
    store
        .seal_client_trajectory_archive_request(request)
        .await
        .unwrap();
    (request, original)
}

#[tokio::test]
async fn historical_pair_is_fenced_verified_and_replayable() -> anyhow::Result<()> {
    let (pool, run) = super::super::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let store = PgControlPlaneStore::new(pool.clone());
    let (a, first) = historical_request(&store, run, 0).await;
    let (b, second) = historical_request(&store, run, 0).await;
    sqlx::query("update flow_runs set external_conversation_id='history' where id=$1")
        .bind(run)
        .execute(&pool)
        .await?;
    assert_eq!(store.repack_idle_archive_blocks(run).await?, 0);
    sqlx::query("update flow_runs set status='succeeded' where id=$1")
        .bind(run)
        .execute(&pool)
        .await?;
    sqlx::query("with head as (insert into flow_run_checkpoints(id,flow_run_id,scope_id,status,reason,locator_payload,variable_snapshot) select gen_random_uuid(),id,scope_id,'waiting','human','{}','{}' from flow_runs where id=$1 returning id,scope_id) insert into flow_run_resume_claims(id,scope_id,application_id,flow_run_id,checkpoint_id,resume_kind,status,request_payload,claim_token,lease_expires_at) select gen_random_uuid(),head.scope_id,f.application_id,f.id,head.id,'human','processing','{}',gen_random_uuid(),now()+interval '1 hour' from head join flow_runs f on f.id=$1").bind(run).execute(&pool).await?;
    assert_eq!(store.repack_idle_archive_blocks(run).await?, 0);
    sqlx::query("delete from flow_run_resume_claims where flow_run_id=$1")
        .bind(run)
        .execute(&pool)
        .await?;
    let snapshot="select jsonb_agg(jsonb_build_array(to_jsonb(p),b.raw_byte_length,b.raw_checksum) order by p.part_id) from client_trajectory_archive_parts p join client_trajectory_archive_blocks b using(request_id,block_id)";
    let before: Value = sqlx::query_scalar(snapshot).fetch_one(&pool).await?;
    let checksum: Vec<u8> = sqlx::query_scalar(
        "select raw_checksum from client_trajectory_archive_blocks where request_id=$1",
    )
    .bind(b)
    .fetch_one(&pool)
    .await?;
    sqlx::query("update client_trajectory_archive_blocks set raw_checksum=decode(repeat('00',32),'hex') where request_id=$1").bind(b).execute(&pool).await?;
    assert!(store.repack_idle_archive_blocks(run).await.is_err());
    assert_eq!(
        sqlx::query_scalar::<_, i64>("select count(*) from client_trajectory_archive_dictionaries")
            .fetch_one(&pool)
            .await?,
        0
    );
    sqlx::query("update client_trajectory_archive_blocks set raw_checksum=$2 where request_id=$1")
        .bind(b)
        .bind(checksum)
        .execute(&pool)
        .await?;
    let stored = "select sum(octet_length(bytes))::bigint from (select bytes from client_trajectory_archive_blocks union all select bytes from client_trajectory_archive_dictionaries) x";
    let baseline: i64 = sqlx::query_scalar(stored).fetch_one(&pool).await?;
    assert_eq!(store.repack_idle_archive_blocks(run).await?, 2);
    assert_eq!(store.repack_idle_archive_blocks(run).await?, 0);
    assert_eq!(
        before,
        sqlx::query_scalar::<_, Value>(snapshot)
            .fetch_one(&pool)
            .await?
    );
    let changed: i64 = sqlx::query_scalar(stored).fetch_one(&pool).await?;
    eprintln!("historical pair blocks+seeds: before={baseline} after={changed}");
    assert!(changed + 1536 < baseline);
    pages(&store, a, &first).await;
    pages(&store, b, &second).await;
    let source: Uuid = sqlx::query_scalar(
        "select request_id from client_trajectory_archive_blocks where block_id=dictionary_id",
    )
    .fetch_one(&pool)
    .await?;
    sqlx::query("delete from client_trajectory_archive_heads where request_id=$1")
        .bind(source)
        .execute(&pool)
        .await?;
    if source == a {
        pages(&store, b, &second).await;
    } else {
        pages(&store, a, &first).await;
    }
    Ok(())
}

#[tokio::test]
async fn historical_reuse_respects_conversation_and_skips_no_gain() -> anyhow::Result<()> {
    let (pool, run) = super::super::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let store = PgControlPlaneStore::new(pool.clone());
    let (request, original) = historical_request(&store, run, 0).await;
    let (other, unrelated) = historical_request(&store, run, 9000).await;
    let seed = Uuid::now_v7();
    sqlx::query("insert into flow_runs(id,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by,external_conversation_id) select $2,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by,'seed' from flow_runs where id=$1").bind(run).bind(seed).execute(&pool).await?;
    historical_request(&store, seed, 0).await;
    sqlx::query(
        "update flow_runs set status='succeeded',external_conversation_id='other' where id=$1",
    )
    .bind(run)
    .execute(&pool)
    .await?;
    assert_eq!(store.repack_idle_archive_blocks(run).await?, 0);
    sqlx::query("update flow_runs set external_conversation_id='seed' where id=$1")
        .bind(run)
        .execute(&pool)
        .await?;
    assert_eq!(store.repack_idle_archive_blocks(run).await?, 1);
    assert_eq!(store.repack_idle_archive_blocks(run).await?, 0);
    sqlx::query("delete from flow_runs where id=$1")
        .bind(seed)
        .execute(&pool)
        .await?;
    pages(&store, request, &original).await;
    pages(&store, other, &unrelated).await;
    Ok(())
}
