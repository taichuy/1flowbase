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

#[tokio::test]
async fn selective_merkle_restore_keeps_recoded_target_and_rejects_mutations() -> anyhow::Result<()>
{
    use serde_json::{json, Value};
    use std::io::{Read, Write};
    let (db, run) = crate::_tests::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let (app, scope): (Uuid, Uuid) =
        sqlx::query_as("select application_id, scope_id from flow_runs where id=$1")
            .bind(run)
            .fetch_one(&db)
            .await?;
    let id = Uuid::now_v7();
    let tree = json!({"o":[["zz",{"l":1.25}],["a",{"l":"\\u0000"}]]});
    let sidecar = json!({"content":{"v":1,"scope_id":scope,"application_id":app,"tree":tree}});
    sqlx::query("insert into runtime_canonical_contents(id,scope_id,application_id,content_hash,content,byte_size,raw_json_payloads) values($1,$2,$3,'sha256:f9f74df1c2defd25f1465e8dcacc02f68f712de0c7eb703e3103f4285a3da3af','null',25,$4)")
        .bind(id).bind(scope).bind(app).bind(sidecar).execute(&db).await?;
    let root = json!({"v":1,"scope_id":scope,"application_id":app,"tree":{"r":id}});
    sqlx::query("update flow_runs set input_payload='null',raw_json_payloads=jsonb_build_object('input_payload',$2::jsonb) where id=$1")
        .bind(run).bind(root).execute(&db).await?;
    let repo = PgSelectiveBackupRepository::new(db.clone());
    let legacy = capture(&repo, select("applications", true, true)).await;
    assert!(
        sqlx::query_scalar::<_, bool>("select runtime_recode_merkle_metadata($1,$2,$3)")
            .bind(id)
            .bind(scope)
            .bind(app)
            .fetch_one(&db)
            .await?
    );
    let snapshot = "select to_jsonb(c)::text from runtime_canonical_contents c where id=$1";
    let packed: String = sqlx::query_scalar(snapshot).bind(id).fetch_one(&db).await?;
    let mut text = String::new();
    flate2::read::GzDecoder::new(legacy.as_slice()).read_to_string(&mut text)?;
    let rewrite = |path: &str, replacement: Value| {
        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        let mut found = false;
        for line in text.lines() {
            let mut record: Value = serde_json::from_str(line).unwrap();
            if record["table"] == "runtime_canonical_contents" && record["row"]["id"] == json!(id) {
                *record["row"].pointer_mut(path).unwrap() = replacement.clone();
                found = true;
            }
            writeln!(encoder, "{record}").unwrap();
        }
        assert!(found);
        encoder.finish().unwrap()
    };
    let rust = rewrite(
        "/raw_json_payloads/content",
        json!(["m2", scope, app, tree.to_string()]),
    );
    for bytes in [&legacy, &legacy, &rust] {
        let preview = repo
            .preflight(reader(bytes.clone()), "key", "key")
            .await
            .unwrap();
        assert!(preview.failures.is_empty(), "{:?}", preview.failures);
        repo.restore(reader(bytes.clone()), "key", "key", true)
            .await
            .unwrap();
        assert_eq!(
            sqlx::query_scalar::<_, String>(snapshot)
                .bind(id)
                .fetch_one(&db)
                .await?,
            packed
        );
    }
    // Exercise ON CONFLICT independently of validation: malformed compact
    // trees must reach the immutable trigger, not become unconditional skips.
    let header: Header = serde_json::from_str(text.lines().next().unwrap())?;
    let table = header
        .tables
        .iter()
        .find(|t| t.name == "runtime_canonical_contents")
        .unwrap();
    let upsert = schema::upsert_sql(table)?;
    for invalid in [
        tree.to_string().replace("1.25", "1.250"),
        tree.to_string().replace("1.25", r#"0,"l":1.25"#),
        "not JSON".to_owned(),
    ] {
        let mut row: Value = serde_json::from_str(&packed)?;
        row["raw_json_payloads"]["content"][3] = json!(invalid);
        let error = sqlx::query(sqlx::AssertSqlSafe(upsert.as_str()))
            .bind(row)
            .execute(&db)
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("runtime canonical content is immutable"),
            "{error}"
        );
    }
    let mut reversed = tree.clone();
    reversed["o"].as_array_mut().unwrap().reverse();
    for (path, value) in [
        ("/byte_size", json!(26)),
        ("/content", json!({})),
        ("/content_hash", json!(format!("sha256:{}", "1".repeat(64)))),
        ("/raw_json_payloads/content/scope_id", json!(Uuid::now_v7())),
        ("/raw_json_payloads/content/tree", reversed),
        ("/raw_json_payloads/content/tree/o/0/1/l", json!(1.5)),
        (
            "/raw_json_payloads/content",
            json!(["p2", scope, app, tree.to_string()]),
        ),
    ] {
        let bytes = rewrite(path, value);
        let preview = repo
            .preflight(reader(bytes.clone()), "key", "key")
            .await
            .unwrap();
        assert!(
            preview
                .failures
                .iter()
                .any(|f| f.contains("immutable row conflict: runtime_canonical_contents")),
            "{path}: {:?}",
            preview.failures
        );
        assert!(
            repo.restore(reader(bytes), "key", "key", true)
                .await
                .is_err(),
            "{path}"
        );
    }
    Ok(())
}
