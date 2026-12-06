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
    let (stored, dependent):(i64,i64)=sqlx::query_as("select sum(octet_length(bytes))::bigint,count(*) filter(where codec_version=3) from client_trajectory_archive_blocks").fetch_one(&pool).await.unwrap();
    assert_eq!(dependent, 9);
    let (dictionary_count,dictionary_bytes):(i64,i64)=sqlx::query_as("select count(*),sum(octet_length(bytes))::bigint from client_trajectory_archive_dictionaries").fetch_one(&pool).await.unwrap();
    assert_eq!(dictionary_count, 1);
    eprintln!(
        "ten turns: {baseline} standalone bytes / {stored} stored block bytes = {:.2}x; dictionary = {dictionary_bytes} bytes",
        baseline as f64 / stored as f64
    );
    assert!(baseline as i64 > 5 * stored);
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
async fn drift_promotes_standalone_and_single_run_gc_reclaims_unused_seed() {
    let (pool, run) = super::super::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let store = PgControlPlaneStore::new(pool.clone());
    sqlx::query("update flow_runs set external_conversation_id='drift' where id=$1")
        .bind(run)
        .execute(&pool)
        .await
        .unwrap();
    for (seed, want_version, want_dictionaries) in [(0, 2i16, 1i64), (1000, 2, 2), (1000, 3, 2)] {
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
        let actual:(i16,i64)=sqlx::query_as("select codec_version,(select count(*) from client_trajectory_archive_dictionaries) from client_trajectory_archive_blocks where request_id=$1").bind(request).fetch_one(&pool).await.unwrap();
        assert_eq!(actual, (want_version, want_dictionaries));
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
