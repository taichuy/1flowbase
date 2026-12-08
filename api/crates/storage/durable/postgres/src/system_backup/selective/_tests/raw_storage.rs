use super::*;
use control_plane_contracts::ports::*;

#[tokio::test]
async fn selective_application_backup_restores_sealed_raw_blocks_and_original_part_receipts() {
    let (db, run) = crate::_tests::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let store = crate::PgControlPlaneStore::new(db.clone());
    let request = Uuid::now_v7();
    let integrity = |status: &str| AppendClientTrajectoryInput {
        flow_run_id: run,
        node_run_id: None,
        request_id: request,
        observed_at: "original\0timestamp".into(),
        fact: ClientTrajectoryFact::Integrity {
            status: status.into(),
            dropped_count: 0,
            persist_failed_count: 0,
        },
    };
    store
        .append_client_trajectory(&integrity("pending"))
        .await
        .unwrap();
    let mut input = AppendClientTrajectoryArchiveInput {
        request_id: request,
        part_id: Uuid::now_v7(),
        transport: ClientTrajectoryTransport::Http,
        frames: vec![ClientTrajectoryArchiveFrame {
            sequence: 0,
            kind: ClientTrajectoryFrameKind::ResponseSse,
            observed_at: "exact timestamp".into(),
            bytes: b"data: {\"n\":9007199254740993}\n\n\0\xff".to_vec(),
        }],
    };
    use sha2::{Digest, Sha256};
    for i in 0..512u32 {
        input.frames[0]
            .bytes
            .extend(Sha256::digest(i.to_be_bytes()));
    }
    sqlx::query("update flow_runs set external_conversation_id='backup-thread' where id=$1")
        .bind(run)
        .execute(&db)
        .await
        .unwrap();
    let seed = Uuid::now_v7();
    store
        .append_client_trajectory(&AppendClientTrajectoryInput {
            request_id: seed,
            ..integrity("pending")
        })
        .await
        .unwrap();
    store
        .append_client_trajectory_archive(&AppendClientTrajectoryArchiveInput {
            request_id: seed,
            part_id: Uuid::now_v7(),
            ..input.clone()
        })
        .await
        .unwrap();
    sqlx::query("update client_trajectory_captures set status='complete' where request_id=$1")
        .bind(seed)
        .execute(&db)
        .await
        .unwrap();
    store.seal_and_publish_client_archive(seed).await.unwrap();
    let receipt = store
        .append_client_trajectory_archive(&input)
        .await
        .unwrap();
    sqlx::query("update client_trajectory_captures set status='complete' where request_id=$1")
        .bind(request)
        .execute(&db)
        .await
        .unwrap();
    store
        .seal_and_publish_client_archive(request)
        .await
        .unwrap();
    let before = store
        .read_client_trajectory_archive(request, 0, 128)
        .await
        .unwrap();
    let count: i64 = sqlx::query_scalar(
        "select count(*) from client_trajectory_archive_segments where request_id=$1",
    )
    .bind(request)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(count, 1);
    assert_eq!(
        sqlx::query_scalar::<_, i16>(
            "select codec_version from client_trajectory_archive_blocks where request_id=$1"
        )
        .bind(request)
        .fetch_one(&db)
        .await
        .unwrap(),
        3
    );
    let repo = PgSelectiveBackupRepository::new(db.clone());
    let bytes = capture(&repo, select("applications", true, true)).await;
    repo.restore(reader(bytes.clone()), "key", "key", true)
        .await
        .unwrap();
    sqlx::query("delete from client_trajectory_archive_heads where request_id in ($1,$2)")
        .bind(request)
        .bind(seed)
        .execute(&db)
        .await
        .unwrap();
    let empty: (i64,i64) = sqlx::query_as("select (select count(*) from client_trajectory_archive_parts),(select count(*) from client_trajectory_archive_blocks)").fetch_one(&db).await.unwrap();
    assert_eq!(empty, (0, 0));
    let preview = repo
        .preflight(reader(bytes.clone()), "key", "key")
        .await
        .unwrap();
    assert!(preview.failures.is_empty(), "{:?}", preview.failures);
    repo.restore(reader(bytes), "key", "key", true)
        .await
        .unwrap();
    let after = store
        .read_client_trajectory_archive(request, 0, 128)
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(before).unwrap(),
        serde_json::to_value(after).unwrap()
    );
    assert_eq!(
        store
            .append_client_trajectory_archive(&input)
            .await
            .unwrap()
            .persisted_through,
        receipt.persisted_through
    );
}
