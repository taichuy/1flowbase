use super::*;

async fn sibling(pool: &sqlx::PgPool, first: Uuid) -> anyhow::Result<Uuid> {
    let second = Uuid::now_v7();
    sqlx::query("insert into flow_runs(id,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by) select $2,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by from flow_runs where id=$1").bind(first).bind(second).execute(pool).await?;
    Ok(second)
}

#[tokio::test]
async fn merkle_roundtrip_order_sharing_and_reclamation() -> anyhow::Result<()> {
    let (store, first, app, scope) = seed().await;
    let pool = store.pool();
    let second = sibling(pool, first).await?;
    let message = json!({"zz": "m".repeat(300), "a": [null,"a\0b"]});
    let mut survivor = None;
    let mut counts = Vec::new();
    for run in [first, second] {
        let mut tx = pool.begin().await?;
        let values = [
            json!(null),
            json!([]),
            json!({}),
            exceptional(),
            json!({"x\0y":"z".repeat(1200)}),
            json!({"z": true,"messages":vec![message.clone();100],"tools":vec![json!({"t":"q".repeat(260)});50],"unique":run.to_string().repeat(30)}),
        ];
        let mut hashes = std::collections::BTreeSet::new();
        for x in &values {
            PgControlPlaneStore::plan_merkle_hashes(x, &mut hashes)?;
        }
        PgControlPlaneStore::lock_merkle_hashes(&mut tx, app, hashes).await?;
        for x in values {
            let packet = PgControlPlaneStore::merkle_json_parameter_in_tx(
                &mut tx,
                scope,
                app,
                run,
                &x,
                &["z"],
            )
            .await?;
            let actual: Value = sqlx::query_scalar("select runtime_original_json($1::jsonb->0,jsonb_build_object('x',$1::jsonb->1) - case when $1::jsonb->1='null' then 'x' else '' end,'x')").bind(&packet).fetch_one(&mut *tx).await?;
            assert_eq!(actual.to_string(), x.to_string());
            if x.get("messages").is_some() {
                if run == second {
                    survivor = Some((packet.clone(), x.clone()));
                }
                assert_eq!(packet[0]["z"], true);
                assert_eq!(packet[0]["messages"], json!([]));
                assert!(packet[1].to_string().len() < 4096);
            }
        }
        tx.commit().await?;
        counts.push(
            sqlx::query_scalar::<_, i64>(
                "select count(*) from runtime_canonical_contents where application_id=$1",
            )
            .bind(app)
            .fetch_one(pool)
            .await?,
        );
    }
    assert!(counts[1] > counts[0] && counts[1] < 2 * counts[0]);
    let (packet, original) = survivor.unwrap();
    let max_sidecar:i32=sqlx::query_scalar("select max(octet_length(raw_json_payloads::text)) from runtime_canonical_contents where application_id=$1").bind(app).fetch_one(pool).await?;
    assert!(max_sidecar < 4096);
    let mut foreign = packet[1].clone();
    foreign["scope_id"] = json!(Uuid::now_v7());
    let read = "select runtime_original_json(null,jsonb_build_object('body',$1::jsonb),'body')";
    let error = sqlx::query_scalar::<_, Value>(read)
        .bind(foreign)
        .fetch_one(pool)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("missing Merkle content"));
    for (run, expected) in [(first, counts[0]), (second, 0)] {
        sqlx::query("delete from flow_runs where id=$1")
            .bind(run)
            .execute(pool)
            .await?;
        assert_eq!(
            sqlx::query_scalar::<_, i64>(
                "select count(*) from runtime_canonical_contents where application_id=$1"
            )
            .bind(app)
            .fetch_one(pool)
            .await?,
            expected
        );
        if run == first {
            let restored: Value = sqlx::query_scalar(read)
                .bind(&packet[1])
                .fetch_one(pool)
                .await?;
            assert_eq!(restored.to_string(), original.to_string());
        }
    }
    Ok(())
}

#[tokio::test]
async fn merkle_inline_boundary_needs_no_owner_and_cas_needs_one() -> anyhow::Result<()> {
    let (store, _, app, scope) = seed().await;
    let mut tx = store.pool().begin().await?;
    let absent = Uuid::now_v7();
    let small = json!("x".repeat(1021));
    assert_eq!(
        PgControlPlaneStore::merkle_json_parameter_in_tx(&mut tx, scope, app, absent, &small, &[])
            .await?,
        json!([small, null])
    );
    let large = json!("x".repeat(1022));
    assert!(PgControlPlaneStore::merkle_json_parameter_in_tx(
        &mut tx,
        scope,
        app,
        absent,
        &large,
        &[]
    )
    .await
    .is_err());
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
async fn merkle_reverse_order_writer_racing_cascade_preserves_all_500_leaves() -> anyhow::Result<()>
{
    let (store, first, app, scope) = seed().await;
    let pool = store.pool();
    let second = sibling(pool, first).await?;
    let mut elements: Vec<_> = (0..500)
        .map(|n| json!(format!("{n}:{}", "x".repeat(256))))
        .collect();
    let mut tx = pool.begin().await?;
    PgControlPlaneStore::merkle_json_parameter_in_tx(
        &mut tx,
        scope,
        app,
        first,
        &json!(elements),
        &[],
    )
    .await?;
    tx.commit().await?;
    elements.reverse();
    let x = json!(elements);
    let barrier = tokio::sync::Barrier::new(2);
    let delete = async {
        let mut tx = pool.begin().await?;
        sqlx::query("set local lock_timeout='10s'")
            .execute(&mut *tx)
            .await?;
        barrier.wait().await;
        sqlx::query("delete from flow_runs where id=$1")
            .bind(first)
            .execute(&mut *tx)
            .await?;
        tx.commit().await?;
        anyhow::Ok(())
    };
    let write = async {
        let mut tx = pool.begin().await?;
        sqlx::query("set local lock_timeout='10s'")
            .execute(&mut *tx)
            .await?;
        barrier.wait().await;
        let packet =
            PgControlPlaneStore::merkle_json_parameter_in_tx(&mut tx, scope, app, second, &x, &[])
                .await?;
        tx.commit().await?;
        anyhow::Ok(packet)
    };
    let (_, packet) = tokio::try_join!(delete, write)?;
    let restored: Value = sqlx::query_scalar(
        "select runtime_original_json(null,jsonb_build_object('x',$1::jsonb),'x')",
    )
    .bind(&packet[1])
    .fetch_one(pool)
    .await?;
    assert_eq!(restored, x);
    let (count,sidecar):(i64,i32)=sqlx::query_as("select count(*),max(octet_length(c.raw_json_payloads::text)) from flow_run_canonical_content_refs r join runtime_canonical_contents c on c.id=r.content_id where flow_run_id=$1").bind(second).fetch_one(pool).await?;
    assert_eq!(count, 1); // Only the root belongs directly to this run.
    assert!(sidecar < 4096);
    Ok(())
}

#[tokio::test]
async fn privacy_reconciles_only_unreachable_merkle_leaves() -> anyhow::Result<()> {
    let (store, run, app, scope) = seed().await;
    let secret = json!("sensitive input".repeat(4096));
    let keep = json!("unmodified leaf".repeat(2048));
    let input = json!({"query":"search", "history":[secret], "files":[keep]});
    let saved = store
        .update_flow_run_payloads(&UpdateFlowRunPayloadsInput {
            flow_run_id: run,
            input_payload: input,
            output_payload: json!({}),
            error_payload: None,
        })
        .await?;
    store
        .mask_privacy_run_inputs(scope, run, &|v| {
            if v.get("history").is_some() {
                v["history"] = json!(["masked"]);
            }
        })
        .await?;
    let reread = store.get_flow_run(app, run).await?.unwrap();
    assert_eq!(reread.input_payload["history"], json!(["masked"]));
    assert_eq!(reread.input_payload["files"], saved.input_payload["files"]);
    let reachable: Vec<Uuid> = sqlx::query_scalar("select runtime_run_merkle_roots($1) order by 1")
        .bind(run)
        .fetch_all(store.pool())
        .await?;
    let retained: Vec<Uuid> = sqlx::query_scalar(
        "select content_id from flow_run_canonical_content_refs where flow_run_id=$1 order by 1",
    )
    .bind(run)
    .fetch_all(store.pool())
    .await?;
    assert!(!retained.is_empty());
    assert_eq!(retained, reachable);
    let leaves:Vec<Value>=sqlx::query_scalar("select content from runtime_canonical_contents where application_id=$1 and jsonb_typeof(content)='string'").bind(app).fetch_all(store.pool()).await?;
    assert!(!leaves.contains(&secret));
    assert!(leaves.contains(&keep));
    Ok(())
}

#[tokio::test]
async fn cross_field_lock_order_survives_concurrent_reversed_writes_and_delete(
) -> anyhow::Result<()> {
    let (store, first, app, _) = seed().await;
    let pool = store.pool();
    assert!(
        sqlx::query_scalar::<_, bool>(
            "select application_type <> 'agent_logs' from applications where id=$1"
        )
        .bind(app)
        .fetch_one(pool)
        .await?
    );
    let second = sibling(pool, first).await?;
    let [x, y, z] = ["x", "y", "z"].map(|s| json!({"value":s.repeat(2048)}));
    let write = |run, reverse| UpdateFlowRunPayloadsInput {
        flow_run_id: run,
        input_payload: if reverse { z.clone() } else { x.clone() },
        output_payload: y.clone(),
        error_payload: Some(if reverse { x.clone() } else { z.clone() }),
    };
    for _ in 0..20 {
        let victim = sibling(pool, first).await?;
        store
            .update_flow_run_payloads(&write(victim, false))
            .await?;
        let left = write(first, false);
        let right = write(second, true);
        tokio::try_join!(
            store.update_flow_run_payloads(&left),
            store.update_flow_run_payloads(&right),
            async {
                sqlx::query("delete from flow_runs where id=$1")
                    .bind(victim)
                    .execute(pool)
                    .await?;
                anyhow::Ok(())
            }
        )?;
    }
    Ok(())
}

#[tokio::test]
async fn merkle_lock_watermark_allows_only_held_smaller_keys() -> anyhow::Result<()> {
    let (store, _, app, _) = seed().await;
    let mut tx = store.pool().begin().await?;
    sqlx::query("select set_config('oneflowbase.strict_canonical_lock_order', 'off', true)")
        .execute(&mut *tx)
        .await?;
    let lock = "select lock_runtime_canonical_hashes($1, $2::text[])";
    for key in ["z", "a"] {
        sqlx::query(lock)
            .bind(app)
            .bind(vec![key])
            .execute(&mut *tx)
            .await?;
    }
    let high: String =
        sqlx::query_scalar("select current_setting('oneflowbase.max_canonical_lock_key')")
            .fetch_one(&mut *tx)
            .await?;
    assert_eq!(high, format!("{app}:z"));
    tx.commit().await?;
    let mut tx = store.pool().begin().await?;
    sqlx::query("set local oneflowbase.strict_canonical_lock_order = 'on'")
        .execute(&mut *tx)
        .await?;
    for keys in [vec!["z", "a"], vec!["a"]] {
        sqlx::query(lock)
            .bind(app)
            .bind(keys)
            .execute(&mut *tx)
            .await?;
    }
    let watermark: Option<String> =
        sqlx::query_scalar("select current_setting('oneflowbase.max_canonical_lock_key', true)")
            .fetch_one(&mut *tx)
            .await?;
    assert_eq!(watermark, Some(format!("{app}:z")));
    let error = sqlx::query(lock)
        .bind(app)
        .bind(vec!["m"])
        .execute(&mut *tx)
        .await
        .unwrap_err();
    assert_eq!(
        error.as_database_error().unwrap().message(),
        format!("canonical lock order violation: requested {app}:m after {app}:z")
    );
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
async fn merkle_postgres_retained_prefix_growth_and_gc() -> anyhow::Result<()> {
    let (store, first, app, scope) = seed().await;
    let pool = store.pool();
    let mut history = Vec::new();
    let mut counts = Vec::new();
    let mut intermediate = Vec::new();
    let mut final_run = first;
    let read = "select runtime_original_json(input_payload,raw_json_payloads,'input_payload') from flow_runs where id=$1";
    for turn in 1usize..=256 {
        let run = if turn == 1 {
            first
        } else {
            sibling(pool, first).await?
        };
        history.extend([
            json!(format!("q{turn}")),
            json!(format!("call{turn}")),
            json!({"tool":format!("{turn}{}", "x".repeat(2048))}),
        ]);
        let original = json!(history);
        let mut tx = pool.begin().await?;
        let packet = PgControlPlaneStore::merkle_json_parameter_in_tx(
            &mut tx,
            scope,
            app,
            run,
            &original,
            &[],
        )
        .await?;
        sqlx::query("update flow_runs set input_payload=$2::jsonb->0, raw_json_payloads=raw_json_payloads||jsonb_build_object('input_payload',$2::jsonb->1) where id=$1").bind(run).bind(&packet).execute(&mut *tx).await?;
        tx.commit().await?;
        if [16, 32, 64, 128, 256].contains(&turn) {
            let restored: Value = sqlx::query_scalar(read).bind(run).fetch_one(pool).await?;
            assert_eq!(restored, original);
            let (edges,roots):(i64,i64)=sqlx::query_as("select (select count(*) from runtime_canonical_content_edges),(select count(*) from flow_run_canonical_content_refs)").fetch_one(pool).await?;
            assert_eq!(roots, turn as i64);
            eprintln!(
                "retained turns={turn} edges={edges} roots={roots} edges_per_turn={:.5}",
                edges as f64 / turn as f64
            );
            counts.push((edges, edges + roots));
            if turn < 256 {
                intermediate.push(run);
            } else {
                final_run = run;
            }
        }
        if turn < 256 {
            history.push(json!(format!("answer{turn}")));
        }
    }
    assert!(counts[4].0 <= 16 * counts[0].0 + 512, "{counts:?}");
    assert!(
        counts[4].1 - counts[3].1 + 4 <= 8 * (counts[1].1 - counts[0].1 + 4),
        "{counts:?}"
    );
    for run in intermediate {
        sqlx::query("delete from flow_runs where id=$1")
            .bind(run)
            .execute(pool)
            .await?;
    }
    let edges: i64 = sqlx::query_scalar("select count(*) from runtime_canonical_content_edges")
        .fetch_one(pool)
        .await?;
    assert!(edges < counts[4].0);
    let restored: Value = sqlx::query_scalar(read)
        .bind(final_run)
        .fetch_one(pool)
        .await?;
    assert_eq!(restored, json!(history));
    Ok(())
}

#[tokio::test]
async fn repack_single_root_native_message_restores_task_final_answer() -> anyhow::Result<()> {
    let (store, run, app, scope) = seed().await;
    let pool = store.pool();
    sqlx::query("update flow_runs set status='succeeded' where id=$1")
        .bind(run)
        .execute(pool)
        .await?;
    sqlx::query("insert into application_run_log_summaries(flow_run_id,application_id,run_mode,status,title,input_payload,started_at,created_at,updated_at,scope_id) select id,application_id,run_mode,status,title,input_payload,started_at,created_at,updated_at,scope_id from flow_runs where id=$1").bind(run).execute(pool).await?;
    sqlx::query("select application_run_log_task_refresh($1)")
        .bind(run)
        .execute(pool)
        .await?;
    let members: Vec<Uuid> =
        sqlx::query_scalar("select member_run_ids from application_run_log_tasks where id=$1")
            .bind(run)
            .fetch_one(pool)
            .await?;
    let read = "select runtime_original_json(native_message,raw_json_payloads,'native_message')::text from application_run_conversation_message_items where id=$1";
    let answer = "the final answer";
    let lookup = "select content from application_run_log_task_final_output($1)";
    let mut cases = Vec::new();
    for (seq, answer) in [(1_i64, "earlier answer"), (2, answer)] {
        let mut value = json!({"_log_source_revision":seq, "_source_item":{"type":"message","role":"assistant","phase":"final_answer","content":answer}});
        // Both wrappers qualify for the old whole-object encoder. Only the
        // second has a child large enough to retain under the new policy.
        for i in 0..12 {
            value[format!("key{i}")] = json!("a".repeat(96));
        }
        if seq == 2 {
            value["_source_item"]["content"] =
                json!([{"type":"output_text","text":answer,"extra":"c".repeat(256)}]);
            value["large"] = json!("b".repeat(2048));
        }
        let mut tx = pool.begin().await?;
        let packet =
            PgControlPlaneStore::merkle_json_parameter_in_tx(&mut tx, scope, app, run, &value, &[])
                .await?;
        let root = Uuid::parse_str(packet[1]["tree"]["r"].as_str().unwrap())?;
        let id = Uuid::now_v7();
        let projection = json!({"_log_source_revision":seq,"_source_item":{"type":"message","role":"assistant","phase":"final_answer"}});
        sqlx::query("insert into application_run_conversation_message_items(id,scope_id,application_id,flow_run_id,display_sequence,source_kind,role,is_current,can_open_detail,status,started_at,native_message,source_occurrence_sequence,content,raw_json_payloads) values($1,$2,$3,$4,$5,'current_run','assistant',true,true,'succeeded',now(),$6,$5,$7,jsonb_build_object('native_message',$8::jsonb))").bind(id).bind(scope).bind(app).bind(run).bind(seq).bind(projection).bind(answer).bind(&packet[1]).execute(&mut *tx).await?;
        tx.commit().await?;
        let original: String = sqlx::query_scalar(read).bind(id).fetch_one(pool).await?;
        assert_eq!(serde_json::from_str::<Value>(&original)?, value);
        cases.push((id, root, original));
    }
    let child: Uuid = sqlx::query_scalar("select child_content_id from runtime_canonical_content_edges e join runtime_canonical_contents c on c.id=e.child_content_id where parent_content_id=$1 and c.content=to_jsonb(repeat('b',2048))").bind(cases[1].1).fetch_one(pool).await?;
    assert_eq!(
        sqlx::query_scalar::<_, String>(lookup)
            .bind(&members)
            .fetch_optional(pool)
            .await?,
        None
    );
    let first = store.compact_retained_runtime_storage(&[run], 100).await?;
    assert_eq!(first.merkle_fields, 2);
    assert!(first.orphan_contents_removed >= 2);
    for (index, (id, root, original)) in cases.into_iter().enumerate() {
        let sidecar: Option<Value> = sqlx::query_scalar("select raw_json_payloads->'native_message' from application_run_conversation_message_items where id=$1").bind(id).fetch_one(pool).await?;
        if index == 0 {
            assert!(sidecar.as_ref().is_some_and(Value::is_string));
        } else {
            let tree = &sidecar.unwrap()["tree"];
            assert!(tree.get("r").is_none() && tree["o"].is_array());
        }
        assert_eq!(
            sqlx::query_scalar::<_, String>(read)
                .bind(id)
                .fetch_one(pool)
                .await?,
            original
        );
        assert!(
            !sqlx::query_scalar::<_, bool>(
                "select exists(select from runtime_canonical_contents where id=$1)"
            )
            .bind(root)
            .fetch_one(pool)
            .await?
        );
    }
    assert!(sqlx::query_scalar::<_,bool>("select exists(select from flow_run_canonical_content_refs where flow_run_id=$1 and content_id=$2)").bind(run).bind(child).fetch_one(pool).await?);
    assert_eq!(
        sqlx::query_scalar::<_, String>(lookup)
            .bind(&members)
            .fetch_one(pool)
            .await?,
        answer
    );
    let again = store.compact_retained_runtime_storage(&[run], 100).await?;
    assert_eq!(
        serde_json::to_value(again)?,
        json!({"requested_runs":1,"merkle_fields":0,"orphan_contents_removed":0,"checkpoints_removed":0,"inbox_payloads_removed":0,"native_snapshot_events":0,"raw_archive_parts":0,"raw_archive_parts_sealed":0,"compact_directory_records":0})
    );
    Ok(())
}

#[tokio::test]
async fn canonical_writers_share_but_exclude_collectors() -> anyhow::Result<()> {
    let (store, _, app, scope) = seed().await;
    let warm = store
        .put_canonical_runtime_content(&PutCanonicalRuntimeContentInput {
            scope_id: scope,
            application_id: app,
            content: json!("shared system prompt"),
        })
        .await?;
    let mut first = store.pool().begin().await?;
    let mut peer = store.pool().begin().await?;
    let writer = "select lock_runtime_canonical_hashes($1,array[$2::text])";
    sqlx::query(writer)
        .bind(app)
        .bind(&warm.content_hash)
        .execute(&mut *first)
        .await?;
    let exclusive: bool = sqlx::query_scalar("select pg_try_advisory_xact_lock(hashtextextended('canonical-runtime:'||$1::uuid::text||':'||$2::text,0))").bind(app).bind(&warm.content_hash).fetch_one(&mut *peer).await?;
    assert!(!exclusive);
    tokio::time::timeout(std::time::Duration::from_secs(2), async {
        sqlx::query(writer)
            .bind(app)
            .bind(&warm.content_hash)
            .execute(&mut *peer)
            .await?;
        peer.commit().await
    })
    .await??;
    first.rollback().await?;
    Ok(())
}

#[tokio::test]
async fn concurrent_first_materialization_converges_on_winning_subtree() -> anyhow::Result<()> {
    let (store, first, app, scope) = seed().await;
    let pool = store.pool();
    let second = sibling(pool, first).await?;
    let shared = json!({"system":"s".repeat(4096)});
    let mut a = pool.begin().await?;
    let mut b = pool.begin().await?;
    let packet =
        PgControlPlaneStore::merkle_json_parameter_in_tx(&mut a, scope, app, first, &shared, &[])
            .await?;
    let pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *b)
        .await?;
    let value = shared.clone();
    let peer = tokio::spawn(async move {
        let result = PgControlPlaneStore::merkle_json_parameter_in_tx(
            &mut b,
            scope,
            app,
            second,
            &value,
            &[],
        )
        .await?;
        b.commit().await?;
        anyhow::Ok(result)
    });
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        while !sqlx::query_scalar::<_, bool>("select cardinality(pg_blocking_pids($1))>0")
            .bind(pid)
            .fetch_one(&mut *a)
            .await?
        {
            tokio::task::yield_now().await;
        }
        anyhow::Ok(())
    })
    .await??;
    a.commit().await?;
    assert_eq!(packet, peer.await??);
    Ok(())
}

#[tokio::test]
async fn recent_dictionary_lookup_uses_partial_index_with_generic_plan() -> anyhow::Result<()> {
    let (store, _, app, scope) = seed().await;
    let mut tx = store.pool().begin().await?;
    sqlx::query("insert into client_trajectory_archive_dictionaries(id,scope_id,application_id,conversation_key,content_hash,bytes,raw_byte_length,raw_checksum) select gen_random_uuid(),$1,$2,i::text,'sha256:'||lpad(to_hex(i),64,'0'),'x',1,decode(repeat('00',32),'hex') from generate_series(1,1024) i").bind(scope).bind(app).execute(&mut *tx).await?;
    sqlx::raw_sql("analyze client_trajectory_archive_dictionaries; set local plan_cache_mode=force_generic_plan; prepare recent_dictionary(uuid,text) as select id,bytes,raw_checksum,raw_byte_length from client_trajectory_archive_dictionaries where application_id=$1 and conversation_key=$2 and conversation_key is not null order by created_at desc,id desc limit 1 for key share").execute(&mut *tx).await?;
    sqlx::query("select set_config('fixture.dictionary_app',$1,true)")
        .bind(app.to_string())
        .execute(&mut *tx)
        .await?;
    for _ in 0..6 {
        sqlx::raw_sql(
            "execute recent_dictionary(current_setting('fixture.dictionary_app')::uuid,'1')",
        )
        .execute(&mut *tx)
        .await?;
    }
    let plan: Value = sqlx::query_scalar("explain (format json) execute recent_dictionary(current_setting('fixture.dictionary_app')::uuid,'1')")
        .fetch_one(&mut *tx)
        .await?;
    let scan = &plan[0]["Plan"]["Plans"][0]["Plans"][0];
    assert_eq!(scan["Node Type"], "Index Scan", "{plan}");
    assert_eq!(
        scan["Index Name"], "client_archive_dictionary_recent",
        "{plan}"
    );
    sqlx::query("deallocate recent_dictionary")
        .execute(&mut *tx)
        .await?;
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
async fn merkle_compact_transcript_matches_stored_v1_control() -> anyhow::Result<()> {
    let (store, run, app, scope) = seed().await;
    let mut tx = store.pool().begin().await?;
    let messages: Vec<_> = (0..257)
        .map(|n| {
            json!({
                "zz":n,"role":if n%2==0 {"user"} else {"assistant"},
                "body":format!("{n}: {}", "a line of message text ".repeat(9)),
                "a":[true, -1.25, u64::MAX, "literal\\u0000", "actual\0", null]
            })
        })
        .collect();
    let value = json!({"messages":messages,"content":["m2",scope,app,"not a tree"],
        "wide":(0..180).map(|i|(format!("key{i}"),json!(i))).collect::<serde_json::Map<_,_>>(),
        "literal":exceptional()});
    let packet =
        PgControlPlaneStore::merkle_json_parameter_in_tx(&mut tx, scope, app, run, &value, &[])
            .await?;
    assert_eq!(packet[1]["v"], 1);
    sqlx::query("update flow_runs set input_payload=$2::jsonb->0, raw_json_payloads=raw_json_payloads||jsonb_build_object('input_payload',$2::jsonb->1) where id=$1")
        .bind(run).bind(&packet).execute(&mut *tx).await?;
    let restored: Value = sqlx::query_scalar("select runtime_original_json(input_payload,raw_json_payloads,'input_payload') from flow_runs where id=$1")
        .bind(run).fetch_one(&mut *tx).await?;
    assert_eq!(restored.to_string(), value.to_string());
    // Materialize the same rows with v1 envelopes so TOAST and short varlena
    // headers apply to both samples. Include unchanged pages and leaves.
    sqlx::query(r#"create temporary table merkle_v1_control on commit drop as
        select id,scope_id,application_id,content_hash,content,byte_size,created_at,
            case when slot->>0 in ('m2','p2') then
                jsonb_build_object('content',jsonb_build_object('v',1,'scope_id',scope_id,
                    'application_id',application_id,'tree',(slot->>3)::jsonb)) ||
                case when slot->>0='p2' then '{"_merkle_descriptor_page":true}'::jsonb else '{}'::jsonb end
            else raw_json_payloads end raw_json_payloads
        from runtime_canonical_contents c cross join lateral (select c.raw_json_payloads->'content' slot) s
        where c.id in (select runtime_run_merkle_contents($1))"#)
        .bind(run).execute(&mut *tx).await?;
    let (old,new,pages,identical):(i64,i64,i64,bool)=sqlx::query_as(r#"
        select sum(pg_column_size(v.raw_json_payloads)), sum(pg_column_size(c.raw_json_payloads)),
            count(*) filter(where v.raw_json_payloads ? '_merkle_descriptor_page'),
            bool_and(runtime_original_json(v.content,v.raw_json_payloads,'content')::text
                is not distinct from runtime_original_json(c.content,c.raw_json_payloads,'content')::text)
        from merkle_v1_control v join runtime_canonical_contents c using(id)"#).fetch_one(&mut *tx).await?;
    eprintln!("Merkle transcript pg_column_size(raw_json_payloads): v1={old}, compact={new}");
    assert!(pages > 0 && identical && new < old);
    // Use the same schema and row order, including unchanged leaves and indexes.
    sqlx::raw_sql(r#"
        create temporary table old_live (like runtime_canonical_contents including all) on commit drop;
        create temporary table new_live (like runtime_canonical_contents including all) on commit drop;
        insert into old_live(id,scope_id,application_id,content_hash,content,byte_size,created_at,raw_json_payloads)
            select * from merkle_v1_control order by id;
        insert into new_live select c.* from runtime_canonical_contents c join merkle_v1_control using(id) order by c.id;
    "#).execute(&mut *tx).await?;
    let (physical_before,physical_after):(i64,i64)=sqlx::query_as("select pg_total_relation_size('pg_temp.old_live'),pg_total_relation_size('pg_temp.new_live')").fetch_one(&mut *tx).await?;
    eprintln!("Merkle live table+TOAST+indexes: v1={physical_before} compact={physical_after}");
    assert!(physical_after <= physical_before);
    tx.rollback().await?;
    Ok(())
}

#[tokio::test]
async fn merkle_v1_recode_is_exact_scoped_and_one_way() -> anyhow::Result<()> {
    let (store, run, app, scope) = seed().await;
    let pool = store.pool();
    let id = Uuid::now_v7();
    let sidecar = json!({"content":{"v":1,"scope_id":scope,"application_id":app,
        "tree":{"o":[["zz",{"l":1.25}],["a",{"l":"\\u0000"}]]}}});
    sqlx::query("insert into runtime_canonical_contents(id,scope_id,application_id,content_hash,content,byte_size,raw_json_payloads) values($1,$2,$3,'sha256:f9f74df1c2defd25f1465e8dcacc02f68f712de0c7eb703e3103f4285a3da3af','null',25,$4)")
        .bind(id).bind(scope).bind(app).bind(sidecar).execute(pool).await?;
    // An otherwise valid recode cannot smuggle an identity change.
    let error = sqlx::query("update runtime_canonical_contents c set raw_json_payloads=runtime_compact_merkle_v1(c), byte_size=0 where id=$1")
        .bind(id).execute(pool).await.unwrap_err();
    assert!(error
        .to_string()
        .contains("runtime canonical content is immutable"));
    let recode = "select runtime_recode_merkle_metadata($1,$2,$3)";
    for (s, a, expected) in [(Uuid::now_v7(), app, false), (scope, Uuid::now_v7(), false)] {
        assert_eq!(
            sqlx::query_scalar::<_, bool>(recode)
                .bind(id)
                .bind(s)
                .bind(a)
                .fetch_one(pool)
                .await?,
            expected
        );
    }
    let root = json!({"v":1,"scope_id":scope,"application_id":app,"tree":{"r":id}});
    sqlx::query("update flow_runs set input_payload='null',raw_json_payloads=jsonb_build_object('input_payload',$2::jsonb) where id=$1")
        .bind(run).bind(root).execute(pool).await?;
    assert_eq!(store.compact_idle_merkle_metadata(run, 1).await?, 0);
    sqlx::query("update flow_runs set status='succeeded' where id=$1")
        .bind(run)
        .execute(pool)
        .await?;
    assert_eq!(store.compact_idle_merkle_metadata(run, 1).await?, 1);
    assert_eq!(store.compact_idle_merkle_metadata(run, 1).await?, 0);
    assert!(
        !sqlx::query_scalar::<_, bool>(recode)
            .bind(id)
            .bind(scope)
            .bind(app)
            .fetch_one(pool)
            .await?
    );
    let (actual,search):(Value,Value)=sqlx::query_as("select runtime_original_json(content,raw_json_payloads,'content'), runtime_search_projection(content,raw_json_payloads,'content') from runtime_canonical_contents where id=$1").bind(id).fetch_one(pool).await?;
    assert_eq!(actual, search);
    assert_eq!(
        actual.to_string(),
        json!({"zz":1.25,"a":"\\u0000"}).to_string()
    );
    assert!(
        sqlx::query("update runtime_canonical_contents set byte_size=0 where id=$1")
            .bind(id)
            .execute(pool)
            .await
            .is_err()
    );
    Ok(())
}

#[tokio::test]
async fn native_sidecar_append_preserves_prior_rows() -> anyhow::Result<()> {
    let (store, run, _, _) = seed().await;
    let mut context = json!({
        "protocol":"openai_responses", "log_task_run_id":run, "prompt":"prompt\0exact",
        "tool_results":[{"type":"function_call_output","call_id":"tool1","output":"large\0".repeat(1000)}]
    });
    async fn write_context(
        store: &PgControlPlaneStore,
        run: Uuid,
        context: &Value,
    ) -> anyhow::Result<()> {
        let mut tx = store.pool().begin().await?;
        let packet = PgControlPlaneStore::run_json_parameter(&mut tx, run, "log_context", context)
            .await?
            .unwrap();
        assert_eq!(packet[0]["tool_results"], json!([]));
        assert!(!packet[1].is_null());
        sqlx::query("update flow_runs set log_context=$2,raw_json_payloads=jsonb_build_object('log_context',$3::jsonb) where id=$1")
            .bind(run).bind(&packet[0]).bind(&packet[1]).execute(&mut *tx).await?;
        tx.commit().await?;
        Ok(())
    }
    write_context(&store, run, &context).await?;
    let event = |id: &str| AppendRuntimeEventInput {
        flow_run_id: run,
        node_run_id: None,
        span_id: None,
        parent_span_id: None,
        event_type: "provider_output_item_done".into(),
        layer: domain::RuntimeEventLayer::ProviderRaw,
        source: domain::RuntimeEventSource::ProviderPlugin,
        trust_level: domain::RuntimeTrustLevel::ExternalOpaque,
        item_id: None,
        ledger_ref: None,
        payload: json!({"item":{"type":"reasoning","id":id,"encrypted_content":"x".repeat(3960)}}),
        visibility: domain::RuntimeEventVisibility::User,
        durability: domain::RuntimeEventDurability::Durable,
    };
    let rows = || {
        sqlx::query_as::<_,(String,Value)>("select xmin::text,runtime_original_json(native_message,raw_json_payloads,'native_message') from application_run_conversation_message_items where flow_run_id=$1 order by display_sequence").bind(run).fetch_all(store.pool())
    };
    store.append_runtime_event(&event("first")).await?;
    let before = rows().await?;
    assert_eq!(before.len(), 3);
    store
        .append_runtime_events(&[event("second"), event("third")])
        .await?;
    let after = rows().await?;
    assert_eq!(after.len(), 5);
    assert_eq!(before, after[..3]);
    assert_eq!(after[4].1["_source_item"]["id"], "third");

    // A different original with the same empty search stub must force repair.
    context["tool_results"][0]["output"] = json!("changed\0".repeat(1000));
    write_context(&store, run, &context).await?;
    store.append_runtime_event(&event("third")).await?;
    let repaired = rows().await?;
    assert_eq!(repaired.len(), after.len());
    assert_eq!(repaired[1].1["_source_item"], context["tool_results"][0]);
    for (i, ((_, mut a), (_, mut b))) in after.into_iter().zip(repaired).enumerate() {
        if i != 1 {
            for body in [&mut a, &mut b] {
                body.as_object_mut().unwrap().remove("_log_source_revision");
            }
            assert_eq!(a, b);
        }
    }
    Ok(())
}
