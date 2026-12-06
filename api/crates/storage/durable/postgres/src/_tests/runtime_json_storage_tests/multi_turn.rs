//! Matched physical A/B: both arms start with the same historical inline rows.
//! The control seals standalone wire blocks; the treatment also shares a thread
//! dictionary and runs the operator mover. No logical/allocated byte mixing.
use super::*;
mod directory;
use anyhow::{ensure, Result};
use sha2::{Digest, Sha256};
use sqlx::PgPool;

fn records(seed: usize, size: usize) -> String {
    let mut text = String::new();
    for i in seed.. {
        text.push_str(&format!(
            "Validate resource {:x} against the tenant catalog before returning results.\n",
            base16ct::HexDisplay(&Sha256::digest(i.to_be_bytes()))
        ));
        if text.len() >= size {
            text.truncate(size);
            return text;
        }
    }
    unreachable!()
}

// The original and optimized schemas have the same relation set. Measure all
// runtime/trajectory/trace heaps, their indexes, and their TOAST forks; do not
// charge unrelated system, template, or tooling tables to the conversation.
const RELATIONS:&str="select oid,relname from pg_class where relnamespace=current_schema()::regnamespace and relkind='r' and relname ~ '^(flow_run|flow_container|node_run|runtime_|client_trajectory|application_run_|application_log_|provider_protocol_|provider_semantic_|native_trajectory_)'";
async fn size(pool: &PgPool) -> Result<i64> {
    // VACUUM FULL is not a deterministic oracle: old snapshots can retain
    // recently dead archive staging tuples even if the table is logically
    // empty. Physically materialize the visible rows using identical column
    // storage/compression, table options and indexes, then roll the copy back.
    let mut tx = pool.begin().await?;
    sqlx::query("set transaction isolation level repeatable read")
        .execute(&mut *tx)
        .await?;
    let isolated: bool = sqlx::query_scalar(
        "select current_database() like 'test_backup_%' and current_schema() like 'test_%'",
    )
    .fetch_one(&mut *tx)
    .await?;
    ensure!(
        isolated,
        "physical fixture requires its isolated PostgreSQL schema"
    );
    sqlx::query("create schema d4_measure")
        .execute(&mut *tx)
        .await?;
    let tables:Vec<(String,String,String)>=sqlx::query_as(sqlx::AssertSqlSafe(format!("select quote_ident(w.relname),coalesce(array_to_string(c.reloptions,','),''),(select string_agg(quote_ident(attname),',' order by attnum) from pg_attribute where attrelid=w.oid and attnum>0 and not attisdropped and attgenerated='') from ({RELATIONS}) w join pg_class c on c.oid=w.oid order by w.relname"))).fetch_all(&mut *tx).await?;
    let mut total = 0;
    for (t, options, cols) in tables {
        let layout = if options.is_empty() {
            String::new()
        } else {
            format!(" with ({options})")
        };
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "create table d4_measure.{t} (like {t} including all){layout}"
        )))
        .execute(&mut *tx)
        .await?;
        sqlx::query(sqlx::AssertSqlSafe(format!(
            "insert into d4_measure.{t} ({cols}) overriding system value select {cols} from {t}"
        )))
        .execute(&mut *tx)
        .await?;
        sqlx::query(sqlx::AssertSqlSafe(format!("reindex table d4_measure.{t}")))
            .execute(&mut *tx)
            .await?;
        total += sqlx::query_scalar::<_, i64>("select pg_total_relation_size($1::regclass)")
            .bind(format!("d4_measure.{t}"))
            .fetch_one(&mut *tx)
            .await?;
    }
    tx.rollback().await?;
    Ok(total)
}

async fn arm(compact: bool, raw_baseline: bool) -> Result<[i64; 3]> {
    let sizes = measure(compact, raw_baseline, false, [1, 2, 19, 20]).await?;
    Ok([sizes[3], sizes[1] - sizes[0], sizes[3] - sizes[2]])
}

async fn measure(
    compact: bool,
    raw_baseline: bool,
    stateful: bool,
    heights: [usize; 4],
) -> Result<[i64; 4]> {
    let (store, first, app, scope) = seed().await;
    let pool = store.pool();
    if raw_baseline {
        // AC-007's unshared RAW/standalone comparator: physical PostgreSQL
        // pages, not a sum of JSON lengths. EXTERNAL permits TOAST but keeps
        // the original JSONB uncompressed. Wire blocks remain standalone zstd.
        // We separately measure the identical legacy workload with native
        // TOAST compression enabled; never label these baselines as equivalent.
        for (table, columns) in [
            ("flow_runs", &["input_payload"][..]),
            ("node_run_details", &["payload"]),
            ("flow_container_checkpoints", &["checkpoint"]),
            ("flow_run_tool_callback_inbox", &["result_payload"]),
            (
                "flow_run_callback_tasks",
                &["request_payload", "response_payload"],
            ),
            ("application_run_trace_node_contents", &["payload"]),
            (
                "application_run_conversation_message_items",
                &["native_message"],
            ),
        ] {
            for column in columns {
                sqlx::query(sqlx::AssertSqlSafe(format!(
                    "alter table {table} alter column {column} set storage external"
                )))
                .execute(pool)
                .await?;
            }
        }
    }
    let empty = size(pool).await?;
    let system = records(0, 40 * 1024);
    let tools:Vec<Value>=(0..30).map(|i| json!({"type":"function","name":format!("lookup_{i}"),"description":records(1000+20*i,1024),"parameters":{"type":"object","required":["record"],"properties":{"record":{"type":"string"}}}})).collect();
    let mut history = Vec::new();
    let mut previous_edges = 0;
    let mut second = (0, 0);
    let mut sizes = [0; 4];
    let mut previous = None;
    for turn in 1..=heights[3] {
        let run = if turn == 1 {
            first
        } else {
            let id = Uuid::now_v7();
            sqlx::query("insert into flow_runs(id,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,status,created_by) select $2,application_id,flow_id,flow_draft_id,compiled_plan_id,run_mode,'running',created_by from flow_runs where id=$1").bind(first).bind(id).execute(pool).await?;
            id
        };
        let delta = json!({"role":"tool","call_id":format!("call_{turn}"),"content":records(10000+turn*50,2048)});
        let call = json!({"type":"function_call","id":format!("call_{turn}"),"name":"lookup","arguments":format!("{{\"record\":{turn}}}")});
        history.push(
            json!({"role":"user","content":format!("Check record {turn} in the tenant catalog.")}),
        );
        history.push(call.clone());
        history.push(delta.clone());
        let request =
            json!({"model":"agent","instructions":system,"tools":tools,"messages":history});
        let capture_request = if stateful {
            let mut input = vec![history[history.len() - 3].clone()];
            if previous.is_none() {
                input.push(call.clone());
            }
            input.push(json!({"type":"function_call_output","call_id":delta["call_id"],"output":delta["content"]}));
            let mut packet = json!({"model":"agent","input":input});
            if let Some(id) = previous {
                packet["previous_response_id"] = json!(format!("resp_{id}"));
            }
            packet
        } else {
            request.clone()
        };
        previous = Some(run);
        let native = if stateful { &request } else { &delta };
        let trace = Uuid::now_v7();
        store
            .replace_application_run_trace_projection(&ReplaceApplicationRunTraceProjectionInput {
                flow_run_id: run,
                projection_version: 15,
                source_watermark: format!("turn-{turn}"),
                nodes: vec![super::trace_shared_payload::trace_node(trace)],
                contents: vec![ApplicationRunTraceNodeContentProjectionInput {
                    trace_node_id: trace,
                    content_kind: "tool_callback".into(),
                    payload: json!({}).into(),
                    source_refs: json!([]),
                }],
            })
            .await?;
        let trace_body = json!({"request":request,"response":delta});
        sqlx::query(
            "update application_run_trace_node_contents set payload=$2 where trace_node_id=$1",
        )
        .bind(trace)
        .bind(&trace_body)
        .execute(pool)
        .await?;
        let node = Uuid::now_v7();
        let task = Uuid::now_v7();
        sqlx::query("insert into node_runs(id,flow_run_id,scope_id,node_id,node_type,node_alias,status) values($1,$2,$3,'dispatch','tool','dispatch','succeeded')").bind(node).bind(run).bind(scope).execute(pool).await?;
        sqlx::query("insert into node_run_details(node_run_id,section,payload) values($1,'input_payload',$2) on conflict(node_run_id,section) do update set payload=excluded.payload").bind(node).bind(&request).execute(pool).await?;
        sqlx::query("insert into flow_run_callback_tasks(id,flow_run_id,node_run_id,scope_id,callback_kind,status,request_payload,response_payload) values($1,$2,$3,$4,'tool','completed',$5,$6)").bind(task).bind(run).bind(node).bind(scope).bind(json!({"tool_calls":[{"id":format!("call_{turn}"),"name":"lookup"}]})).bind(&delta).execute(pool).await?;
        sqlx::query("insert into application_run_conversation_message_items(id,scope_id,application_id,flow_run_id,display_sequence,source_kind,role,is_current,can_open_detail,status,started_at,native_message,source_occurrence_sequence) values($1,$2,$3,$4,1,'current_run','assistant',true,true,'succeeded',now(),$5,1)").bind(Uuid::now_v7()).bind(scope).bind(app).bind(run).bind(native).execute(pool).await?;
        sqlx::query("update flow_runs set input_payload=$2,external_conversation_id=$3,status='succeeded' where id=$1").bind(run).bind(&request).bind(if compact{Some("thread")}else{None}).execute(pool).await?;
        // Reproduce the pre-D1 terminal image (rather than letting today's
        // transition trigger erase the control arm's leaked waiting state).
        // ContainerCheckpoint retains both the root variable pool and the
        // frozen input of the waiting node; these are distinct recovery owners.
        let checkpoint = json!({"version":1,"root_next_node_index":1,
            "root_variable_pool":{"start":request},"root_active_node_ids":["dispatch"],
            "root_nodes":{"dispatch":{"identity":{"execution_id":node,"node_id":"dispatch","parent_execution_id":null,"round_path":[]},"input_payload":request,"terminal_trace":null}},
            "root_waiting":{"kind":"callback","node_id":"dispatch","node_alias":"dispatch","callback_kind":"tool","request_payload":{"tool_calls":[call]}},"frames":{},"execution_budget":1});
        sqlx::query("insert into flow_container_checkpoints(flow_run_id,checkpoint) values($1,$2)")
            .bind(run)
            .bind(checkpoint)
            .execute(pool)
            .await?;
        sqlx::query("insert into flow_run_tool_callback_inbox(id,scope_id,application_id,flow_run_id,callback_task_id,tool_call_id,tool_ordinal,status,result_payload,result_fingerprint,received_at) values($1,$2,$3,$4,$5,$6,0,'received',$7,$8,now())").bind(Uuid::now_v7()).bind(scope).bind(app).bind(run).bind(task).bind(format!("call_{turn}")).bind(native).bind(format!("{:x}",base16ct::HexDisplay(&Sha256::digest(serde_json::to_vec(native)?)))).execute(pool).await?;
        let capture = Uuid::now_v7();
        super::super::client_trajectory::begin(&store, run, None, capture).await;
        let entries = directory::historical(&store, run, capture, &capture_request).await?;
        if stateful {
            assert_eq!(entries.len(), if turn == 1 { 4 } else { 3 });
        }
        let wire = serde_json::to_vec(&capture_request)?;
        store
            .append_client_trajectory_archive(&AppendClientTrajectoryArchiveInput {
                request_id: capture,
                part_id: Uuid::now_v7(),
                transport: ClientTrajectoryTransport::Http,
                frames: vec![ClientTrajectoryArchiveFrame {
                    sequence: 0,
                    kind: ClientTrajectoryFrameKind::Request,
                    bytes: wire.clone(),
                    observed_at: "2026-09-22T00:00:00Z".into(),
                }],
            })
            .await?;
        sqlx::query("update client_trajectory_captures set status='complete' where request_id=$1")
            .bind(capture)
            .execute(pool)
            .await?;
        if compact {
            let receipt = store.compact_retained_runtime_storage(&[run], 10).await?;
            assert_eq!(
                (receipt.checkpoints_removed, receipt.inbox_payloads_removed),
                (1, 1)
            );
        } else {
            store
                .seal_client_trajectory_archive_request(capture)
                .await?;
            store.publish_client_archive_segments(capture).await?;
            sqlx::query("update flow_runs set external_conversation_id='thread' where id=$1")
                .bind(run)
                .execute(pool)
                .await?;
        }
        assert_eq!(
            store.read_client_trajectory_archive(capture, 0, 1).await?[0].bytes,
            wire
        );
        assert_eq!(
            store.get_flow_run(app, run).await?.unwrap().input_payload,
            request
        );
        assert_eq!(
            store
                .get_application_run_trace_node_content(run, trace)
                .await?
                .unwrap()
                .payload,
            trace_body
        );
        directory::verify(&store, run, &entries).await?;
        let details = store
            .list_application_run_trace_node_run_details(run, vec![node])
            .await?;
        assert_eq!(details[0].input_payload, request);
        let messages = store
            .read_native_agent_log_messages(scope, app, run)
            .await?;
        assert_eq!(&messages[0]["native_message"], native);
        let saved = store.get_callback_task(task).await?.unwrap();
        assert_eq!(saved.response_payload.as_ref(), Some(&delta));
        if !stateful {
            history.push(json!({"role":"assistant","content":format!("Record {turn} validated.")}));
        }

        if compact && !stateful {
            let (roots,total):(i64,i64)=sqlx::query_as("select (select count(*) from flow_run_canonical_content_refs where flow_run_id=$1), (select count(*) from flow_run_canonical_content_refs)+(select count(*) from runtime_canonical_content_edges)").bind(run).fetch_one(pool).await?;
            // Request, trace and callback retain wrapper roots; the native slot owns content directly.
            assert_eq!(roots, 4, "direct root count on turn {turn}");
            let delta = total - previous_edges;
            if turn == 2 {
                second = (roots, delta);
            }
            if turn == 20 {
                eprintln!("turn 2 roots/delta={second:?}; turn 20 roots/delta=({roots},{delta})");
                assert_eq!(roots, second.0);
                assert!(delta <= 2 * second.1);
            }
            previous_edges = total;
        }
        if let Some(i) = heights.iter().position(|t| *t == turn) {
            sizes[i] = size(pool).await? - empty;
        }
    }
    Ok(sizes)
}

#[tokio::test]
async fn twenty_turn_physical_growth() -> Result<()> {
    let baseline = arm(false, true).await?;
    let native = arm(false, false).await?;
    let shared = arm(true, false).await?;
    eprintln!(
        "native-TOAST control={native:?}, physical reduction vs native TOAST={:.2}%",
        100. * (1. - shared[0] as f64 / native[0] as f64)
    );
    eprintln!(
        "20 turns: raw/standalone baseline={baseline:?} shared={shared:?} reduction={:.2}%",
        100. * (1. - shared[0] as f64 / baseline[0] as f64)
    );
    ensure!(
        baseline[0] > 0 && shared[0] > 0 && 5 * shared[0] <= baseline[0],
        "physical reduction below 80 percent: {shared:?} vs {baseline:?}"
    );
    ensure!(
        shared[1] > 0 && shared[2] >= 0 && shared[2] <= 2 * shared[1],
        "per-turn growth exceeded 2x: {shared:?}"
    );
    Ok(())
}

#[tokio::test]
async fn stateful_previous_response_multi_height_physical_growth() -> Result<()> {
    let heights = [16, 32, 64, 128];
    let inline = measure(false, false, true, heights).await?;
    let shared = measure(true, false, true, heights).await?;
    for ((n, bytes), baseline) in heights.into_iter().zip(shared).zip(inline) {
        eprintln!(
            "stateful turns={n} total_bytes={bytes} bytes/turn={} inline_bytes={baseline}",
            bytes / n as i64
        );
    }
    for (n, bytes) in heights.into_iter().zip(shared) {
        ensure!(
            bytes > 0 && bytes * 16 <= 2 * shared[0] * n as i64,
            "unbounded physical bytes per turn: {shared:?}"
        );
    }
    ensure!(
        5 * shared[3] <= inline[3],
        "128-turn reduction below 80%: {shared:?} vs {inline:?}"
    );
    Ok(())
}
