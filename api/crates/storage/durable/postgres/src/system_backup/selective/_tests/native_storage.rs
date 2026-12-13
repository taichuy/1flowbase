use super::*;
use control_plane_contracts::ports::{AppendRuntimeEventInput, OrchestrationRuntimeRepository};
use serde_json::json;
use std::io::{Read, Write};

fn invalid_identity_archive(bytes: &[u8], remove_executor: bool) -> Vec<u8> {
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_string(&mut text)
        .unwrap();
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
    for line in text.lines() {
        let mut record: serde_json::Value = serde_json::from_str(line).unwrap();
        if record["table"] == "workflow_run_identity_snapshots" {
            if remove_executor {
                record["row"]
                    .as_object_mut()
                    .unwrap()
                    .remove("executor_identity");
            } else {
                record["row"]["created_at"] = serde_json::Value::Null;
            }
        }
        writeln!(encoder, "{record}").unwrap();
    }
    encoder.finish().unwrap()
}

#[tokio::test]
async fn selective_application_backup_restores_exact_native_snapshot_and_owners() {
    let (db, run) = crate::_tests::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let store = crate::PgControlPlaneStore::new(db.clone());
    let body = " {\"messages\":[{\"text\":\"original\\u0000value\"},{\"n\":9007199254740993}],\"tools\":[{\"schema\":{\"nul\\u0000key\":null}}]} ";
    let event = store.append_runtime_event(&AppendRuntimeEventInput {
        flow_run_id: run,
        node_run_id: None,
        span_id: None,
        parent_span_id: None,
        event_type: "provider_semantic_step".into(),
        layer: domain::RuntimeEventLayer::RuntimeItem,
        source: domain::RuntimeEventSource::Host,
        trust_level: domain::RuntimeTrustLevel::HostFact,
        item_id: None,
        ledger_ref: None,
        payload: json!({"source":"ai_native","kind":"model_call","step_key":Uuid::now_v7(),"body":body}),
        visibility: domain::RuntimeEventVisibility::User,
        durability: domain::RuntimeEventDurability::Durable,
    }).await.unwrap();
    let repo = PgSelectiveBackupRepository::new(db.clone());
    let identity = json!({"user_id":Uuid::now_v7(),"name":"Historical creator"});
    sqlx::query("insert into workflow_run_identity_snapshots(flow_run_id,creator_identity,executor_identity) values($1,$2,'null'::jsonb)")
        .bind(run).bind(&identity).execute(&db).await.unwrap();
    sqlx::query("insert into application_run_native_projection_progress(flow_run_id,projection_version,output_sequence,result_count,source_revision,conflicting_source_keys) values($1,1,0,0,0,array['retained-conflict']) on conflict(flow_run_id) do update set conflicting_source_keys=excluded.conflicting_source_keys")
        .bind(run)
        .execute(&db)
        .await
        .unwrap();
    let (scope, app): (Uuid, Uuid) =
        sqlx::query_as("select scope_id,application_id from flow_runs where id=$1")
            .bind(run)
            .fetch_one(&db)
            .await
            .unwrap();
    let original = json!({"messages":vec![json!({"text":"shared\0value".repeat(32)});100]});
    let mut tx = db.begin().await.unwrap();
    let packet = crate::PgControlPlaneStore::merkle_json_parameter_in_tx(
        &mut tx,
        scope,
        app,
        run,
        &original,
        &[],
    )
    .await
    .unwrap();
    sqlx::query("update flow_runs set input_payload=$2::jsonb->0, raw_json_payloads=raw_json_payloads || jsonb_build_object('input_payload',$2::jsonb->1) where id=$1").bind(run).bind(packet).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    let bytes = capture(&repo, select("applications", true, true)).await;
    let configuration = capture(&repo, select("applications", true, false)).await;
    let configuration_preview = repo
        .preflight(reader(configuration), "key", "key")
        .await
        .unwrap();
    assert!(!configuration_preview
        .selected_tables
        .contains(&"workflow_run_identity_snapshots".into()));
    for remove_executor in [true, false] {
        let invalid = invalid_identity_archive(&bytes, remove_executor);
        let preview = repo
            .preflight(reader(invalid.clone()), "key", "key")
            .await
            .unwrap();
        assert!(
            !preview.failures.is_empty(),
            "missing JSON keys and non-JSON required nulls must fail"
        );
        assert!(repo
            .restore(reader(invalid), "key", "key", true)
            .await
            .is_err());
        let unchanged: (serde_json::Value, serde_json::Value) = sqlx::query_as("select creator_identity,executor_identity from workflow_run_identity_snapshots where flow_run_id=$1")
            .bind(run).fetch_one(&db).await.unwrap();
        assert_eq!(unchanged, (identity.clone(), serde_json::Value::Null));
    }
    // Identical immutable rows must permit restoration, including repeated restore.
    let preview = repo
        .preflight(reader(bytes.clone()), "key", "key")
        .await
        .unwrap();
    assert!(preview.failures.is_empty(), "{:?}", preview.failures);
    repo.restore(reader(bytes.clone()), "key", "key", true)
        .await
        .unwrap();
    sqlx::query("delete from runtime_events where id=$1")
        .bind(event.id)
        .execute(&db)
        .await
        .unwrap();
    let emptied: (i64, i64, i64) = sqlx::query_as("select (select count(*) from runtime_native_snapshot_manifests),(select count(*) from runtime_native_snapshot_items),(select count(*) from runtime_native_snapshot_references)").fetch_one(&db).await.unwrap();
    assert_eq!(emptied, (0, 0, 0));
    sqlx::query("delete from application_run_native_projection_progress where flow_run_id=$1")
        .bind(run)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("delete from workflow_run_identity_snapshots where flow_run_id=$1")
        .bind(run)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("delete from flow_run_canonical_content_refs where flow_run_id=$1")
        .bind(run)
        .execute(&db)
        .await
        .unwrap();
    repo.restore(reader(bytes), "key", "key", true)
        .await
        .unwrap();
    let restored: serde_json::Value = sqlx::query_scalar("select runtime_event_original_payload(payload,raw_json_payloads,flow_run_id) from runtime_events where id=$1").bind(event.id).fetch_one(&db).await.unwrap();
    let merkle:serde_json::Value=sqlx::query_scalar("select runtime_original_json(input_payload,raw_json_payloads,'input_payload') from flow_runs where id=$1").bind(run).fetch_one(&db).await.unwrap();
    assert_eq!(merkle, original);
    let refs: i64 = sqlx::query_scalar(
        "select count(*) from flow_run_canonical_content_refs where flow_run_id=$1",
    )
    .bind(run)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(refs, 1);
    assert_eq!(restored, event.payload);
    assert_eq!(restored["body"], body);
    let owners: (i64, i64, i64) = sqlx::query_as("select (select count(*) from runtime_native_snapshot_manifests),(select count(*) from runtime_native_snapshot_items),(select count(*) from runtime_native_snapshot_references)").fetch_one(&db).await.unwrap();
    assert_eq!(owners, (1, 3, 0));
    let conflicts: Vec<String> = sqlx::query_scalar(
        "select conflicting_source_keys from application_run_native_projection_progress where flow_run_id=$1",
    )
    .bind(run)
    .fetch_one(&db)
    .await
    .unwrap();
    assert_eq!(conflicts, vec!["retained-conflict"]);
    let restored_identity: (serde_json::Value, serde_json::Value) = sqlx::query_as("select creator_identity,executor_identity from workflow_run_identity_snapshots where flow_run_id=$1")
        .bind(run).fetch_one(&db).await.unwrap();
    assert_eq!(restored_identity, (identity, serde_json::Value::Null));
    let executor_is_json_null: bool = sqlx::query_scalar("select executor_identity is not null and jsonb_typeof(executor_identity)='null' from workflow_run_identity_snapshots where flow_run_id=$1")
        .bind(run).fetch_one(&db).await.unwrap();
    assert!(executor_is_json_null, "JSON null must not become SQL NULL");
}

#[tokio::test]
async fn selective_legacy_trace_restore_requires_exact_shape_and_whole_pages() -> Result<()> {
    use super::notification_compaction::rewrite;
    const TABLE: &str = "application_run_trace_node_contents";
    const PAGE: [&str; 3] = ["trace_anchor", "trace_digest", "trace_page"];
    let (db, run) = crate::_tests::provider_protocol_capsule_store_tests::seeded_flow_run().await;
    let repo = PgSelectiveBackupRepository::new(db.clone());
    let store = crate::PgControlPlaneStore::new(db.clone());
    sqlx::query("update flow_runs set status='succeeded' where id=$1")
        .bind(run)
        .execute(&db)
        .await?;
    sqlx::query(r#"with nodes as (
        insert into application_run_trace_nodes(id,scope_id,flow_run_id,trace_node_id,stable_locator,
            node_kind,order_key,node_alias,status,started_at,has_content,projection_version,source_watermark)
        select gen_random_uuid(),scope_id,id,gen_random_uuid(),i::text,'node_run',i::text,'trace',
            'succeeded',now(),true,1,'fixture' from flow_runs cross join generate_series(1,4) i where id=$1
        returning scope_id,flow_run_id,trace_node_id,order_key)
        insert into application_run_trace_node_contents(id,scope_id,flow_run_id,trace_node_id,content_kind,payload)
        select gen_random_uuid(),scope_id,flow_run_id,trace_node_id,'tool_callback',
            jsonb_build_object('body',repeat(order_key,800)) from nodes"#).bind(run).execute(&db).await?;
    let snapshot = || {
        sqlx::query_scalar::<_,serde_json::Value>(
        "select to_jsonb(c) from application_run_trace_node_contents c where flow_run_id=$1 order by trace_node_id"
    ).bind(run).fetch_all(&db)
    };
    let inline = snapshot().await?;
    assert_eq!(inline.len(), 4);
    let current = capture(&repo, select("applications", true, true)).await;
    let strip = |columns: &[&str], fields: &[&str]| {
        rewrite(&current, |index, item| {
            if index == 0 {
                let table = item["tables"]
                    .as_array_mut()
                    .unwrap()
                    .iter_mut()
                    .find(|t| t["name"] == TABLE)
                    .unwrap();
                table["columns"]
                    .as_array_mut()
                    .unwrap()
                    .retain(|c| !columns.contains(&c["name"].as_str().unwrap()));
            } else if item["table"] == TABLE {
                for field in fields {
                    item["row"].as_object_mut().unwrap().remove(*field);
                }
            }
            true
        })
    };
    let legacy = strip(&PAGE, &PAGE);
    let preview = repo.preflight(reader(legacy.clone()), "key", "key").await?;
    assert!(preview.failures.is_empty(), "{:?}", preview.failures);
    for bad in [
        strip(&PAGE[..2], &PAGE[..2]),
        strip(&[], &PAGE),
        strip(&PAGE, &PAGE[..2]),
        strip(
            &PAGE,
            &["trace_anchor", "trace_digest", "trace_page", "payload"],
        ),
    ] {
        assert!(!repo
            .preflight(reader(bad), "key", "key")
            .await?
            .failures
            .is_empty());
    }
    assert_eq!(store.compact_idle_trace_pages(run).await?, 4);
    let compact = snapshot().await?;
    let paged = capture(&repo, select("applications", true, true)).await;
    let partial = rewrite(&legacy, |_, item| {
        item["table"] != TABLE || item["row"]["trace_node_id"] != inline[0]["trace_node_id"]
    });
    let error = repo
        .restore(reader(partial), "key", "key", true)
        .await
        .err()
        .expect("partial replacement must roll back");
    assert!(
        format!("{error:#}").contains("partial trace page replacement"),
        "{error:#}"
    );
    assert_eq!(snapshot().await?, compact);
    repo.restore(reader(legacy), "key", "key", true).await?;
    assert_eq!(snapshot().await?, inline);
    // No OLD page exists in this target. Removal triggers cannot protect the
    // incoming archive, even if every replacement row passes its shape check.
    let anchor = &compact[0]["trace_node_id"];
    let member = &compact[1]["trace_node_id"];
    assert_eq!(compact[1]["trace_anchor"], *anchor);
    for damage in [
        "missing anchor",
        "missing member",
        "corrupt body",
        "foreign scope",
        "wrong digest",
        "wrong node owner",
        "duplicate id",
    ] {
        let bad = rewrite(&paged, |_, item| {
            let id = &item["row"]["trace_node_id"];
            if item["table"] == TABLE {
                match damage {
                    "missing anchor" if id == anchor => return false,
                    "missing member" if id == member => return false,
                    "corrupt body" if id == anchor => item["row"]["trace_page"] = json!(r"\x0102"),
                    "foreign scope" if id == member => {
                        item["row"]["scope_id"] = json!(Uuid::now_v7())
                    }
                    "wrong digest" if id == member => {
                        item["row"]["trace_digest"] = json!(format!(r"\x{}", "01".repeat(32)))
                    }
                    "duplicate id" if id == member => item["row"] = compact[2].clone(),
                    _ => (),
                }
            } else if item["table"] == "application_run_trace_nodes"
                && damage == "wrong node owner"
                && id == member
            {
                item["row"]["scope_id"] = json!(Uuid::now_v7());
            }
            true
        });
        let preview = repo.preflight(reader(bad.clone()), "key", "key").await?;
        assert!(
            preview.failures.iter().any(|m| m.contains("trace page")),
            "{damage} was not rejected as a trace page error: {:?}",
            preview.failures
        );
        let error = repo
            .restore(reader(bad), "key", "key", true)
            .await
            .err()
            .expect(damage);
        assert!(
            format!("{error:#}").contains("trace page"),
            "{damage}: {error:#}"
        );
        assert_eq!(snapshot().await?, inline, "{damage} changed the target");
    }
    repo.restore(reader(paged.clone()), "key", "key", true)
        .await?;
    assert_eq!(snapshot().await?, compact);
    repo.restore(reader(paged), "key", "key", true).await?;
    assert_eq!(snapshot().await?, compact);
    Ok(())
}
