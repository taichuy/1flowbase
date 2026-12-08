use super::*;
use control_plane_contracts::{
    application_public_runtime::ApplicationPublishedFlowRunRepository,
    ports::ApplicationRunLogContext,
};
async fn strict_store(
    db: &postgres_test_support::PostgresTestSchema,
) -> anyhow::Result<PgControlPlaneStore> {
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
        .await?;
    Ok(PgControlPlaneStore::new(pool))
}
#[tokio::test]
async fn waiting_commit_large_native_delivery() -> anyhow::Result<()> {
    let db = isolated_database().await;
    let store = strict_store(&db).await?;
    run_migrations(store.pool()).await?;
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let key = seed_application_api_key(&store, &seeded).await;
    let mut witnessed_inversion = false;
    let mut waiting_predecessor = None;
    for turn in 0..4 {
        let input = json!({"node-start":{"query":"inspect the record"}});
        let now = OffsetDateTime::now_utc();
        let create = CreateFlowRunInput {
            application_run_log_context: Some(ApplicationRunLogContext {
                identity_status: "identified".into(),
                protocol: Some("openai_responses".into()),
                thread_id: Some("shared-thread".into()),
                turn_id: Some("shared-turn".into()),
                ..Default::default()
            }),
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_id: seeded.flow_id,
            flow_draft_id: seeded.draft_id,
            compiled_plan_id: compiled.id,
            debug_session_id: format!("multi-{turn}"),
            flow_schema_version: compiled.schema_version.clone(),
            document_hash: compiled.document_hash.clone(),
            run_mode: FlowRunMode::PublishedApiRun,
            target_node_id: None,
            title: format!("turn {turn}"),
            status: FlowRunStatus::Running,
            input_payload: json!({"request":input,"salt":format!("{turn}{}","z".repeat(3072))}),
            started_at: now,
            api_key_id: Some(key),
            publication_version_id: Some(Uuid::now_v7()),
            assistant_conversation_id: None,
            external_user: None,
            external_conversation_id: None,
            external_trace_id: None,
            compatibility_mode: Some("openai-responses-v1".into()),
            idempotency_key: None,
        };
        let run=if turn==2 { ApplicationPublishedFlowRunRepository::create_published_flow_run_superseding_callback_predecessors(&store,&create).await? } else {ApplicationPublishedFlowRunRepository::create_published_flow_run(&store,&create).await?}.flow_run;
        if turn == 2 {
            let predecessor = store
                .get_flow_run(seeded.application_id, waiting_predecessor.unwrap())
                .await?
                .unwrap();
            assert_eq!(predecessor.status, FlowRunStatus::Cancelled);
        }

        let node = seed_node_run(&store, &run, now).await;
        let mut value = callback_wait_input(&seeded, &run, &node, 1, None, None, 1);
        let args = json!({"query": "x".repeat(if turn==0{8}else{3072}), "record":turn});
        value.tool_delivery_events[0].payload = json!({"committed_delivery":true,"output_index":0,"item":{"id":format!("out-{turn}"),"type":"function_call","name":format!("lookup{}", "n".repeat(180)),"call_id":format!("call-{turn}"),"arguments":args.to_string()}});
        if let PersistWaitingKind::Callback(ref mut cb) = value.kind {
            cb.request_payload =
                json!({"tool_calls":[{"id":"call-1-0","name":"lookup","arguments":args}]});
        }
        let result = store
            .persist_waiting_state(&value)
            .await?
            .expect("winning callback wait");
        assert_eq!(result.flow_run.status, FlowRunStatus::WaitingCallback);
        assert_eq!(
            result.tool_delivery_events[0].payload,
            value.tool_delivery_events[0].payload
        );
        let item:Value=sqlx::query_scalar("select runtime_original_json(native_message,raw_json_payloads,'native_message') from application_run_conversation_message_items where flow_run_id=$1 and source_occurrence_sequence is not null").bind(run.id).fetch_one(store.pool()).await?;
        assert_eq!(
            item["_source_item"],
            value.tool_delivery_events[0].payload["item"]
        );
        // Prove this fixture exercises a genuinely new, lower lock key (not
        // just two differently sized JSON values sharing the same leaf).
        witnessed_inversion |= sqlx::query_scalar::<_,bool>(r#"
            with slots(kind, tree) as (
                select 'event',raw_json_payloads#>'{payload,tree}' from runtime_events where id=$1
                union all select 'projection',raw_json_payloads#>'{native_message,tree}' from application_run_conversation_message_items where flow_run_id=$2 and source_occurrence_sequence is not null
            ), keys as (
                select kind,c.content_hash from slots cross join lateral runtime_merkle_closure(array(select (v#>>'{}')::uuid from jsonb_path_query(tree,'$.**.r') v)) ref(id) join runtime_canonical_contents c on c.id=ref.id
            ) select exists(select 1 from keys p where p.kind='projection' and p.content_hash<(select max(content_hash) from keys where kind='event') and not exists(select 1 from keys e where e.kind='event' and e.content_hash=p.content_hash))
            "#).bind(result.tool_delivery_events[0].id).bind(run.id).fetch_one(store.pool()).await?;
        if turn == 1 {
            waiting_predecessor = Some(run.id);
            continue;
        }
        let output_payload = json!({"answer":format!("{turn}{}","a".repeat(3072))});
        if turn == 0 {
            let r = store
                .complete_flow_run(&control_plane_contracts::ports::CompleteFlowRunInput {
                    flow_run_id: run.id,
                    status: FlowRunStatus::Succeeded,
                    output_payload,
                    error_payload: None,
                    finished_at: OffsetDateTime::now_utc(),
                })
                .await?;
            assert_eq!(r.status, FlowRunStatus::Succeeded);
            continue;
        }
        let terminal = if turn == 3 {
            CommitFlowRunTerminalResult::Failed {
                output_payload,
                error_payload: json!({"error":"e".repeat(3072)}),
            }
        } else {
            CommitFlowRunTerminalResult::Succeeded { output_payload }
        };
        let status = terminal.status();
        let receipt = store
            .commit_flow_run_terminal(&CommitFlowRunTerminalInput {
                flow_run_id: run.id,
                expected_status: FlowRunStatus::WaitingCallback,
                require_initial_execution: false,
                tool_delivery_events: vec![],
                result: terminal,
                flow_run_event_payload: json!({}),
                terminal_event_payload: json!({}),
                finished_at: OffsetDateTime::now_utc(),
            })
            .await?;
        assert!(matches!(receipt,CommitFlowRunTerminalReceipt::Winner(r) if r.status==status));
    }
    assert!(
        witnessed_inversion,
        "expected a projection-only key below the event high-water"
    );
    Ok(())
}

#[tokio::test]
async fn waiting_commit_large_native_delivery_supersession_order() -> anyhow::Result<()> {
    let db = isolated_database().await;
    let store = strict_store(&db).await?;
    run_migrations(store.pool()).await?;
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let key = seed_application_api_key(&store, &seeded).await;
    let mut inversion = false;
    for status in [FlowRunStatus::Running, FlowRunStatus::Queued] {
        for reversed in [false, true] {
            let thread = format!("order-{}-{reversed}", status.as_str());
            let output = "q".repeat(3072);
            let fact = if reversed {
                json!({"output":[{"text":output},{"text":"second"}],"call_id":"call-0","type":"function_call_output"})
            } else {
                json!({"type":"function_call_output","call_id":"call-0","output":[{"text":output},{"text":"second"}]})
            };
            let mut predecessors = Vec::new();
            for turn in 0..3 {
                let now = OffsetDateTime::now_utc();
                let create = CreateFlowRunInput {
                    application_run_log_context: Some(ApplicationRunLogContext {
                        identity_status: "identified".into(),
                        protocol: Some("openai_responses".into()),
                        thread_id: Some(thread.clone()),
                        turn_id: Some("shared-turn".into()),
                        tool_results: if turn == 2 {
                            vec![fact.clone()]
                        } else {
                            vec![]
                        },
                        ..Default::default()
                    }),
                    actor_user_id: seeded.actor_user_id,
                    application_id: seeded.application_id,
                    flow_id: seeded.flow_id,
                    flow_draft_id: seeded.draft_id,
                    compiled_plan_id: compiled.id,
                    debug_session_id: format!("multi-{turn}"),
                    flow_schema_version: compiled.schema_version.clone(),
                    document_hash: compiled.document_hash.clone(),
                    run_mode: FlowRunMode::PublishedApiRun,
                    target_node_id: None,
                    title: format!("turn {turn}"),
                    status: if turn == 2 {
                        status
                    } else {
                        FlowRunStatus::Running
                    },
                    // The salt hashes to ffcb… so the inversion is independent of run UUIDs.
                    input_payload: json!({"request":{"node-start":{"query":"inspect the record"}},"salt":format!("322{}","z".repeat(3072))}),
                    started_at: now,
                    api_key_id: Some(key),
                    publication_version_id: Some(Uuid::now_v7()),
                    assistant_conversation_id: None,
                    external_user: None,
                    external_conversation_id: None,
                    external_trace_id: None,
                    compatibility_mode: Some("openai-responses-v1".into()),
                    idempotency_key: None,
                };

                if turn < 2 {
                    let run = store.create_published_flow_run(&create).await?.flow_run;
                    let node = seed_node_run(&store, &run, now).await;
                    let mut wait = callback_wait_input(&seeded, &run, &node, 1, None, None, 1);
                    let call_id = format!("call-{turn}");
                    wait.tool_delivery_events[0].payload = json!({"committed_delivery":true,"output_index":0,"item":{"type":"function_call","name":"lookup","call_id":call_id,"arguments":"{}"}});
                    if let PersistWaitingKind::Callback(cb) = &mut wait.kind {
                        cb.request_payload =
                            json!({"tool_calls":[{"id":call_id,"name":"lookup","arguments":{}}]});
                    }
                    let waiting = store
                        .persist_waiting_state(&wait)
                        .await?
                        .expect("winning wait");
                    assert_eq!(waiting.flow_run.status, FlowRunStatus::WaitingCallback);
                    predecessors.push(run.id);
                    continue;
                }
                let successor = store
                    .create_published_flow_run_superseding_callback_predecessors(&create)
                    .await?
                    .flow_run;
                assert_eq!(successor.status, status);
                for &id in &predecessors {
                    assert_eq!(
                        store
                            .get_flow_run(seeded.application_id, id)
                            .await?
                            .expect("predecessor")
                            .status,
                        FlowRunStatus::Cancelled
                    );
                }
                let (item, lower): (Value, bool) = sqlx::query_as(r#"
            with projected as (
                select runtime_original_json(native_message,raw_json_payloads,'native_message')->'_source_item' item,
                       raw_json_payloads#>'{native_message,tree}' tree
                from application_run_conversation_message_items where flow_run_id=$1
            ), slots(kind,tree) as (
                select 'projection',tree from projected where item->>'type'='function_call_output'
                union all select 'source',raw_json_payloads#>array[field,'tree']
                from flow_runs cross join unnest(array['input_payload','log_context']) field where id=$1
            ), keys as (
                select kind,c.content_hash from slots cross join lateral runtime_merkle_closure(array(select (v#>>'{}')::uuid from jsonb_path_query(tree,'$.**.r') v)) r(id) join runtime_canonical_contents c on c.id=r.id
            ) select item,exists(select 1 from keys p where kind='projection' and content_hash<(select max(content_hash) from keys where kind='source') and not exists(select 1 from keys s where s.kind='source' and s.content_hash=p.content_hash)) from projected where item->>'type'='function_call_output'
        "#).bind(successor.id).fetch_one(store.pool()).await?;
                assert_eq!(
                    item.to_string(),
                    fact.to_string(),
                    "JSON equality ignores member order"
                );
                inversion |= lower;
            }
        }
    }
    assert!(
        inversion,
        "expected a projection-only hash below the input/context high-water"
    );
    Ok(())
}

#[tokio::test]
async fn native_llm_node_succeeds_after_published_output() -> anyhow::Result<()> {
    let db = isolated_database().await;
    let store = strict_store(&db).await?;
    run_migrations(store.pool()).await?;
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let key = seed_application_api_key(&store, &seeded).await;
    let prompt = json!("s".repeat(2048));
    sqlx::raw_sql(r#"create function check_start_locks() returns trigger language plpgsql as $$
        declare locks bigint; begin
        select count(*) into locks from pg_locks where pid=pg_backend_pid() and locktype='advisory' and granted;
        if locks<>1 then raise exception 'start expected only its one scalar payload lock, got %',locks; end if;
        return new; end $$;
        create trigger check_start_locks before insert on node_runs for each row when (new.node_type='start') execute function check_start_locks();"#).execute(store.pool()).await?;
    for turn in 0..33 {
        let input = json!({"node-start":{"query":prompt}});
        let now = OffsetDateTime::now_utc();
        let mut writer = store.pool().begin().await?;
        if turn == 32 {
            let conversation:String=sqlx::query_scalar("select log_context->>'log_conversation_id' from flow_runs where application_id=$1 and api_key_id=$2 limit 1").bind(seeded.application_id).bind(key).fetch_one(&mut *writer).await?;
            let plan: Value = sqlx::query_scalar("explain (analyze, format json) select (log_context->>'log_task_run_id')::uuid from flow_runs where application_id=$1 and api_key_id=$2 and log_context->>'log_conversation_id'=$3 and log_context->>'turn_id'=$4 and log_context->>'log_task_run_id' is not null order by id limit 1")
                .bind(seeded.application_id).bind(key).bind(conversation).bind("turn-32").fetch_one(&mut *writer).await?;
            let scan = &plan[0]["Plan"]["Plans"][0];
            assert_eq!(scan["Node Type"], "Index Scan", "{plan}");
            assert_eq!(scan["Index Name"], "flow_runs_log_conversation", "{plan}");
            assert!(
                scan["Index Cond"]
                    .as_str()
                    .is_some_and(|cond| cond.contains("turn_id")),
                "{plan}"
            );
            assert_eq!(scan["Rows Removed by Filter"].as_f64(), Some(0.0), "{plan}");
            assert_eq!(scan["Actual Rows"].as_f64(), Some(0.0), "{plan}");
            sqlx::query("select lock_runtime_canonical_hashes($1,array['sha256:'||encode(sha256(convert_to($2::jsonb::text,'UTF8')),'hex')])").bind(seeded.application_id).bind(&prompt).execute(&mut *writer).await?;
        }
        let create_and_start = async {
            let run = ApplicationPublishedFlowRunRepository::create_published_flow_run(
                &store,
                &CreateFlowRunInput {
                    application_run_log_context: Some(ApplicationRunLogContext {
                        identity_status: "identified".into(),
                        protocol: Some("openai_responses".into()),
                        thread_id: Some("shared-thread".into()),
                        turn_id: Some(format!("turn-{turn}")),
                        prompt: Some(json!({"kind":"user","text":"p".repeat(2048)})),
                        ..Default::default()
                    }),
                    actor_user_id: seeded.actor_user_id,
                    application_id: seeded.application_id,
                    flow_id: seeded.flow_id,
                    flow_draft_id: seeded.draft_id,
                    compiled_plan_id: compiled.id,
                    debug_session_id: format!("multi-{turn}"),
                    flow_schema_version: compiled.schema_version.clone(),
                    document_hash: compiled.document_hash.clone(),
                    run_mode: FlowRunMode::PublishedApiRun,
                    target_node_id: None,
                    title: format!("turn {turn}"),
                    status: FlowRunStatus::Running,
                    input_payload: input.clone(),
                    started_at: now,
                    api_key_id: Some(key),
                    publication_version_id: Some(Uuid::now_v7()),
                    assistant_conversation_id: None,
                    external_user: None,
                    external_conversation_id: None,
                    external_trace_id: None,
                    compatibility_mode: Some("openai-responses".into()),
                    idempotency_key: None,
                },
            )
            .await
            .unwrap()
            .flow_run;
            if turn == 32 {
                use super::super::runtime_events::runtime_event_input;
                store
                    .append_runtime_events(&[
                        runtime_event_input(run.id, "runtime_stream_opened"),
                        runtime_event_input(run.id, "flow_started"),
                    ])
                    .await?;
                for kind in ["start", "if_else"] {
                    let node =
                        seed_node_run_for(&store, &run, kind, kind, kind, prompt.clone(), now)
                            .await;
                    store
                        .update_node_run(&UpdateNodeRunInput {
                            node_run_id: node.id,
                            status: NodeRunStatus::Succeeded,
                            output_payload: json!({}),
                            error_payload: None,
                            metrics_payload: json!({}),
                            debug_payload: json!({}),
                            finished_at: Some(now),
                        })
                        .await?;
                }
            }
            anyhow::Ok(run)
        };
        let run = if turn == 32 {
            tokio::time::timeout(std::time::Duration::from_secs(2), create_and_start).await??
        } else {
            create_and_start.await?
        };
        writer.rollback().await?;
        let node = seed_node_run(&store, &run, now).await;
        let mut value = callback_wait_input(&seeded, &run, &node, 1, None, None, 1);
        let args = json!({"query": "x".repeat(3072), "record":turn});
        value.tool_delivery_events[0].payload = json!({"committed_delivery":true,"output_index":0,"item":{"id":format!("out-{turn}"),"type":"function_call","name":"lookup","call_id":format!("call-{turn}"),"arguments":args.to_string()}});
        store
            .append_runtime_events(&value.tool_delivery_events[..1])
            .await?;
        let facts:(i64,i64,bool)=sqlx::query_as("select message_projection_revision,(select count(*) from application_run_conversation_message_items where flow_run_id=$1 and source_occurrence_sequence is not null),raw_json_payloads ? 'log_context' from flow_runs where id=$1").bind(run.id).fetch_one(store.pool()).await?;
        let res = store
            .update_node_run(&UpdateNodeRunInput {
                node_run_id: node.id,
                status: NodeRunStatus::Succeeded,
                output_payload: json!({"text":"w".repeat(3072)}),
                error_payload: None,
                metrics_payload: json!({}),
                debug_payload: json!({}),
                finished_at: Some(OffsetDateTime::now_utc()),
            })
            .await;
        assert_eq!(facts.1, 1);
        assert!(
            facts.2,
            "large prompt must exercise the sidecar projection path"
        );
        assert_eq!(res?.status, NodeRunStatus::Succeeded);
        let after: (String, i64) = sqlx::query_as("select n.status,f.message_projection_revision from node_runs n join flow_runs f on f.id=n.flow_run_id where n.id=$1")
            .bind(node.id).fetch_one(store.pool()).await?;
        store
            .update_flow_run(&UpdateFlowRunInput {
                flow_run_id: run.id,
                status: FlowRunStatus::Succeeded,
                output_payload: json!({"text":format!("turn {turn}: {}","w".repeat(2048))}),
                error_payload: None,
                finished_at: Some(now),
            })
            .await?;
        assert_eq!(after.0, "succeeded");
        assert!(
            after.1 > facts.0,
            "the revision trigger must actually advance"
        );
    }
    Ok(())
}

#[tokio::test]
async fn cold_create_node_run_reversed_slots() -> anyhow::Result<()> {
    let db = isolated_database().await;
    let store = strict_store(&db).await?;
    run_migrations(store.pool()).await?;
    let s = seed_runtime_base(&store).await;
    let c = seed_compiled_plan(&store, &s).await;
    let now = OffsetDateTime::now_utc();
    let mut args = Vec::new();
    for (x, y) in [("a", "b"), ("b", "a")] {
        let r = seed_flow_run(&store, &s, &c, now).await;
        args.push(CreateNodeRunInput {
            flow_run_id: r.id,
            node_id: "qa".into(),
            node_type: "start".into(),
            node_alias: "qa".into(),
            status: NodeRunStatus::Running,
            input_payload: json!(x.repeat(2048)),
            debug_payload: json!(y.repeat(2048)),
            started_at: now,
        });
    }
    // Release once both writers reach the insert, or the second writer waits
    // for the first writer’s cold prelock. The barrier itself never upgrades.
    let mut gate = store.pool().begin().await?;
    let coord: i32 =
        sqlx::query_scalar("select pg_backend_pid() from pg_advisory_xact_lock(3037,44001)")
            .fetch_one(&mut *gate)
            .await?;
    sqlx::raw_sql("create function qa_barrier() returns trigger language plpgsql as $$begin perform pg_advisory_xact_lock_shared(3037,44001);return new;end$$;create trigger qa_barrier after insert on runtime_canonical_contents for each row execute function qa_barrier();").execute(store.pool()).await?;
    let drive = async {
        let ready = tokio::time::timeout(std::time::Duration::from_secs(5), async {
            loop {
                let ready: bool = sqlx::query_scalar(
                    r#"with at_gate as materialized (
                select pid from pg_locks where locktype='advisory' and classid=3037 and objid=44001
                  and objsubid=2 and not granted and $1=any(pg_blocking_pids(pid)))
                select (select count(*) from at_gate)=2 or exists (
                    select 1 from pg_locks l join at_gate g on g.pid=any(pg_blocking_pids(l.pid))
                    where l.locktype='advisory' and l.objsubid=1 and not l.granted)"#,
                )
                .bind(coord)
                .fetch_one(&mut *gate)
                .await?;
                if ready {
                    return anyhow::Ok(());
                }
                tokio::time::sleep(std::time::Duration::from_millis(10)).await;
            }
        })
        .await;
        gate.rollback().await?;
        ready??;
        anyhow::Ok(())
    };
    let (gate, a, b) = tokio::join!(
        drive,
        store.create_node_run(&args[0]),
        store.create_node_run(&args[1])
    );
    gate?;
    for (node, input) in [a?, b?].iter().zip(&args) {
        assert_eq!(node.input_payload, input.input_payload);
        assert_eq!(node.debug_payload, input.debug_payload);
    }
    Ok(())
}
