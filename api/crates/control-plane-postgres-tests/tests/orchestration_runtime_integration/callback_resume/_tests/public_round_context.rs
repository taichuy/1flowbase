use super::*;
use control_plane::application_public_api::{
    api_keys::ApplicationApiKeyActor,
    compat::openai::{
        translate_response_request_with_context_and_previous, OpenAiPreviousResponseContext,
        OpenAiResponsesEnvelope, OpenAiResponsesRequestContext,
    },
    native::ApplicationNativeRunService,
    native_tool_resume::correlate_semantic_responses_callback,
    protocol_translation::TranslationProtocol,
};
use control_plane_contracts::{
    application_public_api::ApplicationApiMappingConfig,
    application_public_runtime::ApplicationPublishedRunControlRepository,
    ports::{
        ApplicationPublicationRepository, CreateApplicationPublicationVersionInput,
        ProviderProtocolContextSlotId, ProviderProtocolContextValue, ProviderTransportStore,
    },
};
use plugin_framework::provider_contract::{
    ProviderFinishReason, ProviderInvocationResult, ProviderToolCall,
};

async fn actor(
    store: &PgControlPlaneStore,
    seeded: &RuntimeSeedState,
    key: Uuid,
) -> ApplicationApiKeyActor {
    ApplicationApiKeyActor {
        api_key_id: key,
        application_id: seeded.application_id,
        creator_user_id: seeded.actor_user_id,
        tenant_id: root_tenant_id(store).await,
        workspace_id: seeded.workspace_id,
        actor: store
            .load_actor_context_for_user(seeded.actor_user_id)
            .await
            .unwrap(),
    }
}

async fn runtime_evidence(store: &PgControlPlaneStore, flow_run_id: Uuid) -> Vec<Value> {
    sqlx::query_scalar("select jsonb_build_object('sequence', sequence, 'event_type', event_type, 'payload', payload) from runtime_events where flow_run_id=$1 order by sequence")
        .bind(flow_run_id).fetch_all(store.pool()).await.unwrap()
}

// The full producer chain is intentional: a seeded responses_round would miss the bug.
#[tokio::test]
async fn semantic_cursor_producer_persists_discoverable_tool_round() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let (runtime, provider, _package) =
        semantic_runtime::seed_runtime_consumer(&store, &seeded, &compiled, None).await;
    // Fresh generation needs the complete executable start -> llm -> answer graph.
    // The checkpoint-only helper intentionally has no start; borrowing that graph
    // made node-start.query a reference to a nonexistent compiled node.
    let mut plan: Value = sqlx::query_scalar("select plan from flow_compiled_plans where id=$1")
        .bind(compiled.id)
        .fetch_one(store.pool())
        .await
        .unwrap();
    plan["topological_order"] = json!(["node-start", "node-llm", "node-answer"]);
    plan["nodes"]["node-start"] = json!({
        "node_id":"node-start","node_type":"start","alias":"Start","container_id":null,
        "dependency_node_ids":[],"downstream_node_ids":["node-llm"],"bindings":{},
        "outputs":[{"key":"query","title":"Query","value_type":"string","selector":[]}],"config":{}
    });
    plan["nodes"]["node-llm"]["dependency_node_ids"] = json!(["node-start"]);
    plan["nodes"]["node-llm"]["downstream_node_ids"] = json!(["node-answer"]);
    plan["nodes"]["node-llm"]["bindings"]["prompt_messages"] = json!({
        "kind":"prompt_messages", "selector_paths":[["node-start","query"]],
        "raw_value":[{"id":"user","role":"user","content":{"kind":"templated_text","value":"{{node-start.query}}"}}]
    });
    plan["nodes"]["node-answer"] = json!({
        "node_id":"node-answer","node_type":"answer","alias":"Answer","container_id":null,
        "dependency_node_ids":["node-llm"],"downstream_node_ids":[],
        "bindings":{"answer_template":{"kind":"selector","selector_paths":[["node-llm","text"]],"raw_value":["node-llm","text"]}},
        "outputs":[{"key":"answer","title":"Answer","value_type":"string","selector":[]}],"config":{}
    });
    // The real runtime below parses and validates this plan before execution.
    sqlx::query("update flow_compiled_plans set plan=$2 where id=$1")
        .bind(compiled.id)
        .bind(&plan)
        .execute(store.pool())
        .await
        .unwrap();
    let document = json!({"schema_version":"1flowbase.flow/v2","graph":{
        "nodes":[
            {"id":"node-start","type":"start","config":{"model_list":["1flowbase"]}},
            {"id":"node-llm","type":"llm","config":plan["nodes"]["node-llm"]["config"]},
            {"id":"node-answer","type":"answer","config":{"answer_template":{"kind":"selector","value":["node-llm","text"]}}}
        ],
        "edges":[{"id":"start-llm","source":"node-start","target":"node-llm"},
            {"id":"llm-answer","source":"node-llm","target":"node-answer"}]
    }});
    let version = Uuid::now_v7();
    sqlx::query("insert into flow_versions (id,flow_id,sequence,trigger,change_kind,summary,document,created_by,scope_id) select $1,$2,coalesce(max(sequence),0)+1,'autosave','logical','round fixture',$5,$3,$4 from flow_versions where flow_id=$2")
        .bind(version).bind(seeded.flow_id).bind(seeded.actor_user_id).bind(seeded.workspace_id)
        .bind(&document).execute(store.pool()).await.unwrap();
    store
        .create_active_application_publication_version(&CreateApplicationPublicationVersionInput {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            mapping_snapshot: ApplicationApiMappingConfig::default_native(),
            extension_slug: None,
            api_enabled: true,
            compiled_plan_id: compiled.id,
            flow_id: seeded.flow_id,
            flow_version_id: version,
            flow_schema_version: compiled.schema_version.clone(),
            document_hash: compiled.document_hash.clone(),
            document_snapshot: document,
            runtime_profile_snapshot: json!({}),
            output_selector: json!({}),
            dependency_snapshot: vec![],
        })
        .await
        .unwrap();
    let key = seed_application_api_key(&store, &seeded).await;
    let actor = actor(&store, &seeded, key).await;
    let native = ApplicationNativeRunService::new(store.clone());
    let tools = json!([{"type":"function","name":"Bash","parameters":{"type":"object"}},{"type":"namespace","name":"multi_agent_v1","tools":[{"type":"function","name":"spawn_agent","parameters":{"type":"object"}}]}]);
    let first = translate_response_request_with_context_and_previous(
        json!({"model":"1flowbase","input":[{"role":"user","content":"first"}],"tools":tools}),
        OpenAiResponsesRequestContext::responses(),
        None,
    )
    .unwrap();
    let first_protocol_context = first.request.client_protocol_envelope.clone();
    let first_run = native
        .create_native_run_for_actor(
            actor.clone(),
            first.request,
            TranslationProtocol::OpenAiResponses,
        )
        .await
        .unwrap();
    assert_eq!(
        first_run
            .node_input_payload
            .pointer("/node-start/query")
            .and_then(Value::as_str),
        Some("first")
    );
    assert_eq!(
        first_run
            .node_input_payload
            .pointer("/sys/responses_input_history/item_count"),
        Some(&json!(1))
    );
    if let Some(envelope) = first_protocol_context {
        provider
            .transport_store
            .put_protocol_context(
                ProviderProtocolContextSlotId::for_original_flow_run(first_run.id),
                ProviderProtocolContextValue::from_envelope(envelope).unwrap(),
            )
            .await
            .unwrap();
    }
    provider.release.add_permits(1);
    let result = runtime
        .start_published_flow_run(
            control_plane::orchestration_runtime::StartPublishedFlowRunCommand {
                application_id: seeded.application_id,
                flow_run_id: first_run.id,
                provider_transport_slot: None,
                transport_connection_scope: None,
                observation_context: None,
            },
        )
        .await
        .unwrap();
    let first_events = if result.flow_run.status != FlowRunStatus::Succeeded {
        runtime_evidence(&store, first_run.id).await
    } else {
        vec![]
    };
    assert_eq!(
        result.flow_run.status,
        FlowRunStatus::Succeeded,
        "fresh producer failed: error={:?}; output={:?}; nodes={:?}; provider_inputs={:?}; runtime_events={:?}",
        result.flow_run.error_payload,
        result.flow_run.output_payload,
        result
            .node_runs
            .iter()
            .map(|node| (&node.node_id, &node.error_payload, &node.debug_payload))
            .collect::<Vec<_>>(),
        provider.inputs.lock().unwrap(), first_events
    );
    let first_id = format!("resp_{}", first_run.id);
    let mut contexts = store
        .find_published_responses_contexts(
            seeded.workspace_id,
            seeded.application_id,
            key,
            seeded.actor_user_id,
            &first_id,
        )
        .await
        .unwrap();
    let context = contexts.pop().unwrap();
    let original_proof = context
        .history
        .clone()
        .expect("full producer persisted compact proof");
    let mapped = |key, user, proof| {
        store.load_mapped_responses_inputs(
            seeded.workspace_id,
            seeded.application_id,
            key,
            user,
            first_run.id,
            &first_id,
            proof,
        )
    };
    assert_eq!(
        mapped(key, seeded.actor_user_id, &original_proof)
            .await
            .unwrap(),
        Some((vec![], "first".to_owned()))
    );
    assert!(mapped(Uuid::nil(), seeded.actor_user_id, &original_proof)
        .await
        .unwrap()
        .is_none());
    assert!(mapped(key, Uuid::nil(), &original_proof)
        .await
        .unwrap()
        .is_none());
    let mut stale = original_proof.clone();
    stale.item_count += 1;
    assert!(mapped(key, seeded.actor_user_id, &stale)
        .await
        .unwrap()
        .is_none());
    let second = translate_response_request_with_context_and_previous(
        json!({"model":"1flowbase","previous_response_id":first_id,"input":[{"role":"user","content":"use child"}],"tools":tools}),
        OpenAiResponsesRequestContext::responses(),
        Some(OpenAiPreviousResponseContext {
            history: context.history, provider_continuation: None, response_id: first_id.clone(),
            external_user: context.external_user, external_conversation_id: context.external_conversation_id,
            answer: context.answer,
        }),
    ).unwrap();
    let second_protocol_context = second.request.client_protocol_envelope.clone();
    let second_run = native
        .create_native_run_for_actor(
            actor.clone(),
            second.request,
            TranslationProtocol::OpenAiResponses,
        )
        .await
        .unwrap();
    assert_eq!(
        second_run
            .node_input_payload
            .pointer("/node-start/query")
            .and_then(Value::as_str),
        Some("use child")
    );
    if let Some(envelope) = second_protocol_context {
        provider
            .transport_store
            .put_protocol_context(
                ProviderProtocolContextSlotId::for_original_flow_run(second_run.id),
                ProviderProtocolContextValue::from_envelope(envelope).unwrap(),
            )
            .await
            .unwrap();
    }
    provider
        .results
        .lock()
        .unwrap()
        .push_back(ProviderInvocationResult {
            finish_reason: Some(ProviderFinishReason::ToolCall),
            tool_calls: vec![ProviderToolCall {
                namespace: Some("multi_agent_v1".into()),
                id: "call-child-original".into(),
                name: "spawn_agent".into(),
                arguments: json!({}),
                provider_metadata: json!({}),
            }],
            ..Default::default()
        });
    provider.release.add_permits(1);
    let waiting = runtime
        .start_published_flow_run(
            control_plane::orchestration_runtime::StartPublishedFlowRunCommand {
                application_id: seeded.application_id,
                flow_run_id: second_run.id,
                provider_transport_slot: None,
                transport_connection_scope: None,
                observation_context: None,
            },
        )
        .await
        .unwrap();
    let second_events = if waiting.flow_run.status != FlowRunStatus::WaitingCallback {
        runtime_evidence(&store, second_run.id).await
    } else {
        vec![]
    };
    assert_eq!(
        waiting.flow_run.status,
        FlowRunStatus::WaitingCallback,
        "semantic delta failed: error={:?}; output={:?}; nodes={:?}; provider_inputs={:?}; runtime_events={:?}",
        waiting.flow_run.error_payload,
        waiting.flow_run.output_payload,
        waiting
            .node_runs
            .iter()
            .map(|node| (&node.node_id, &node.error_payload, &node.debug_payload))
            .collect::<Vec<_>>(),
        provider.inputs.lock().unwrap(), second_events
    );
    let callbacks = store
        .find_semantic_responses_callbacks_by_call_ids(
            seeded.workspace_id,
            seeded.application_id,
            key,
            seeded.actor_user_id,
            &["call-child-original".into()],
        )
        .await
        .unwrap();
    assert_eq!(callbacks.len(), 1);
    let callback = &callbacks[0];
    assert_eq!(
        callback.request_payload["tool_calls"][0]["namespace"],
        "multi_agent_v1"
    );
    let item = &callback.request_payload["responses_round"]["output"][0];
    assert_eq!(item["namespace"], "multi_agent_v1");
    assert_eq!(item["name"], "spawn_agent");
    let proof = &callback.request_payload["responses_round"]["history"];
    assert_eq!(proof["version"], 3);
    assert_eq!(
        proof["item_count"].as_u64().unwrap(),
        original_proof.item_count as u64 + 2
    );
    assert_eq!(proof["digest"].as_str().unwrap().len(), 64);
    let envelope = OpenAiResponsesEnvelope::capture(json!({"model":"1flowbase","previous_response_id":format!("resp_{}",second_run.id),
        "input":[{"type":"function_call_output","call_id":"call-child-original","output":"child started"}],"tools":tools})).unwrap();
    let grant = correlate_semantic_responses_callback(&store, &actor, &envelope)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(grant.callback_task_id(), callback.id);
    assert!(provider
        .inputs
        .lock()
        .unwrap()
        .iter()
        .all(|input| input.native_transport.is_none()));

    // Exercise both storage representations after the producer chain has finished.
    let query = "  查询\0\\u0000\n";
    let messages = vec![
        json!({"role":"user","content":"x".repeat(256 * 1024)}),
        json!({"role":"assistant","content":[{"text":"\0\\u0000🦀"}]}),
    ];
    let original = json!({
        "node-start":{"query":query, "history":messages},
        "__native_model_prompt_context":{"messages":messages},
        "sys": {"responses_input_history":original_proof},
    });
    sqlx::query("update flow_runs set input_payload=$2, raw_json_payloads=jsonb_set(coalesce(raw_json_payloads,'{}'::jsonb),'{input_payload}',to_jsonb($3::text)) where id=$1")
        .bind(first_run.id)
        .bind(json!({"node-start":{"query":"lossy"},"sys":{"responses_input_history":original_proof}}))
        .bind(original.to_string()).execute(store.pool()).await.unwrap();
    assert_eq!(
        mapped(key, seeded.actor_user_id, &original_proof)
            .await
            .unwrap(),
        Some((messages.clone(), query.to_owned()))
    );
    assert!(mapped(key, seeded.actor_user_id, &stale)
        .await
        .unwrap()
        .is_none());

    // Exercise the real object-page encoder, including shared large subtrees.
    let mut tx = store.pool().begin().await.unwrap();
    let scope = sqlx::query_scalar::<_, Uuid>("select scope_id from flow_runs where id=$1")
        .bind(first_run.id)
        .fetch_one(&mut *tx)
        .await
        .unwrap();
    let packet = PgControlPlaneStore::merkle_json_parameter_in_tx(
        &mut tx,
        scope,
        seeded.application_id,
        first_run.id,
        &original,
        &["sys"],
    )
    .await
    .unwrap();
    sqlx::query("update flow_runs set input_payload=$2, raw_json_payloads=jsonb_set(raw_json_payloads,'{input_payload}',$3) where id=$1")
        .bind(first_run.id).bind(&packet[0]).bind(&packet[1]).execute(&mut *tx).await.unwrap();
    tx.commit().await.unwrap();
    assert_eq!(
        mapped(key, seeded.actor_user_id, &original_proof)
            .await
            .unwrap(),
        Some((messages, query.to_owned()))
    );
    sqlx::query("update flow_runs set raw_json_payloads=jsonb_set(raw_json_payloads,'{input_payload,scope_id}',to_jsonb($2::uuid)) where id=$1")
        .bind(first_run.id).bind(Uuid::nil()).execute(store.pool()).await.unwrap();
    assert!(mapped(key, seeded.actor_user_id, &original_proof)
        .await
        .unwrap()
        .is_none());

    let projected = vec![json!({"role":"user","content":"literal \\u0000"})];
    sqlx::query("update flow_runs set input_payload=$2, raw_json_payloads=raw_json_payloads - 'input_payload' where id=$1")
        .bind(first_run.id)
        .bind(json!({"node-start":{"query":"projected"},"sys":{"responses_input_history":original_proof},"__native_model_prompt_context":{"messages":projected}}))
        .execute(store.pool()).await.unwrap();
    assert_eq!(
        mapped(key, seeded.actor_user_id, &original_proof)
            .await
            .unwrap(),
        Some((projected, "projected".to_owned()))
    );
}

#[tokio::test]
async fn compact_previous_context_reads_exact_round_without_large_payloads() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seeded = seed_runtime_base(&store).await;
    let compiled = seed_compiled_plan(&store, &seeded).await;
    let run = seed_flow_run_with_mode(
        &store,
        &seeded,
        &compiled,
        OffsetDateTime::now_utc(),
        FlowRunMode::PublishedApiRun,
        None,
    )
    .await;
    let node = seed_node_run(&store, &run, OffsetDateTime::now_utc()).await;
    let key = seed_application_api_key(&store, &seeded).await;
    let response_id = format!("resp_{}", run.id);
    let proof = current_callback_history_fixture();
    let answer = "preserve\0answer";
    let large_output = json!({"answer":answer,"responses_round":{"response_id":response_id,"history":proof,"output":[{"text":"z".repeat(2*1024*1024)}]},"irrelevant":"x".repeat(2*1024*1024)});
    let mut projection = large_output.clone();
    projection["answer"] = json!("lossy projection");
    sqlx::query("update flow_runs set api_key_id=$2,status='succeeded',output_payload=$3,raw_json_payloads=$4 where id=$1")
        .bind(run.id).bind(key).bind(projection).bind(json!({"output_payload":large_output.to_string()})).execute(store.pool()).await.unwrap();
    let lookup = || {
        store.find_published_responses_contexts(
            seeded.workspace_id,
            seeded.application_id,
            key,
            seeded.actor_user_id,
            &response_id,
        )
    };
    let contexts = lookup().await.unwrap();
    assert_eq!(contexts.len(), 1);
    assert_eq!(contexts[0].answer.as_deref(), Some(answer));
    // EXPLAIN the adapter's actual statement. Public IDs must not execute historical
    // provider/node/span locator discovery, regardless of application history size.
    let adapter = include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
        "/../storage/durable/postgres/src/orchestration_runtime_repository/repository_ports/responses_context.rs"));
    let raw_adapter = include_str!(concat!(env!("CARGO_MANIFEST_DIR"),
        "/../storage/durable/postgres/src/orchestration_runtime_repository/repository_ports/responses_raw_answer.rs"));
    let raw_statement = raw_adapter
        .split_once("sqlx::query(r#\"")
        .unwrap()
        .1
        .split_once("\"#)")
        .unwrap()
        .0;
    let raw_plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "explain (analyze, verbose, format json) {raw_statement}"
    )))
    .bind(run.id)
    .bind(seeded.workspace_id)
    .bind(seeded.application_id)
    .bind(key)
    .bind(seeded.actor_user_id)
    .bind(64 * 1024_i32)
    .fetch_one(store.pool())
    .await
    .unwrap();
    fn assert_only_offsets_sorted(node: &Value) -> bool {
        if node.get("Node Type").and_then(Value::as_str) == Some("Sort") {
            let output = node["Output"].as_array().expect("verbose sort output");
            assert!(
                output.iter().all(|expression| {
                    let expression = expression.as_str().unwrap();
                    !expression.contains("substring") && !expression.contains("body")
                }),
                "raw output chunk bodies must be projected after the offset sort: {node}"
            );
            return true;
        }
        match node {
            Value::Object(fields) => fields.values().any(assert_only_offsets_sorted),
            Value::Array(items) => items.iter().any(assert_only_offsets_sorted),
            _ => false,
        }
    }
    assert!(
        assert_only_offsets_sorted(&raw_plan),
        "raw stream must order byte offsets explicitly"
    );
    let statement = adapter
        .split_once("const CONTEXT_SQL: &str = r#\"")
        .unwrap()
        .1
        .split_once("\"#;")
        .unwrap()
        .0;
    // Audited: statement comes only from compile-time adapter source; values stay bound.
    let plan: Value = sqlx::query_scalar(sqlx::AssertSqlSafe(format!(
        "explain (analyze, format json) {statement}"
    )))
    .bind(seeded.workspace_id)
    .bind(seeded.application_id)
    .bind(key)
    .bind(seeded.actor_user_id)
    .bind(&response_id)
    .bind(Some(run.id))
    .fetch_one(store.pool())
    .await
    .unwrap();
    fn assert_provider_fallback_skipped(value: &Value) -> bool {
        if value.get("Subplan Name").and_then(Value::as_str) == Some("CTE provider_run_ids") {
            assert_eq!(value["Actual Rows"].as_f64(), Some(0.0));
            fn assert_no_historical_reads(node: &Value) {
                if node
                    .get("Relation Name")
                    .and_then(Value::as_str)
                    .is_some_and(|relation| {
                        matches!(
                            relation,
                            "flow_runs" | "node_runs" | "node_run_details" | "runtime_spans"
                        )
                    })
                {
                    assert_eq!(
                        node["Actual Loops"].as_u64(),
                        Some(0),
                        "a scoped public PK match must skip historical provider discovery: {node}"
                    );
                }
                if let Some(children) = node.get("Plans").and_then(Value::as_array) {
                    for child in children {
                        assert_no_historical_reads(child);
                    }
                }
            }
            assert_no_historical_reads(value);
            return true;
        }
        match value {
            Value::Object(fields) => fields.values().any(assert_provider_fallback_skipped),
            Value::Array(items) => items.iter().any(assert_provider_fallback_skipped),
            _ => false,
        }
    }
    assert!(
        assert_provider_fallback_skipped(&plan),
        "EXPLAIN must include the actual fallback branch"
    );
    assert_eq!(
        serde_json::to_value(contexts[0].history.as_ref().unwrap()).unwrap(),
        proof
    );
    assert!(
        format!("{:?}", contexts).len() < 1024,
        "only identity, answer scalar and three-field proof cross the repository boundary"
    );
    assert!(store
        .find_published_responses_contexts(
            seeded.workspace_id,
            seeded.application_id,
            Uuid::now_v7(),
            seeded.actor_user_id,
            &response_id
        )
        .await
        .unwrap()
        .is_empty());
    assert!(store
        .find_published_responses_contexts(
            Uuid::now_v7(),
            seeded.application_id,
            key,
            seeded.actor_user_id,
            &response_id
        )
        .await
        .unwrap()
        .is_empty());
    assert!(store
        .find_published_responses_contexts(
            seeded.workspace_id,
            seeded.application_id,
            key,
            Uuid::now_v7(),
            &response_id
        )
        .await
        .unwrap()
        .is_empty());
    assert!(store
        .find_published_responses_contexts(
            seeded.workspace_id,
            seeded.application_id,
            key,
            seeded.actor_user_id,
            "resp_missing"
        )
        .await
        .unwrap()
        .is_empty());
    // Legacy rows stay explicit missing evidence; no reconstruction from the huge output.
    sqlx::query(
        "update flow_runs set output_payload=output_payload #- '{responses_round}' where id=$1",
    )
    .bind(run.id)
    .execute(store.pool())
    .await
    .unwrap();
    assert!(lookup().await.unwrap()[0].history.is_none());
    // Native terminal proof is selected only for this exact public round.
    sqlx::query("update node_run_records set output_payload=$2 where id=$1").bind(node.id)
        .bind(json!({"provider_metadata":{"native_response":{"response_id":response_id,"history":proof}}})).execute(store.pool()).await.unwrap();
    let native_context = lookup().await.unwrap().pop().unwrap();
    assert!(native_context.history.is_some());
    translate_response_request_with_context_and_previous(
        json!({"model":"1flowbase","previous_response_id":response_id,"input":[{"role":"user","content":"semantic successor"}]}),
        OpenAiResponsesRequestContext::responses(),
        Some(OpenAiPreviousResponseContext {
            history: native_context.history, provider_continuation: None, response_id: response_id.clone(),
            external_user: None, external_conversation_id: None, answer: native_context.answer,
        }),
    ).expect("a native predecessor's compact public proof also supports the semantic successor");
    // Historical callback proof takes precedence over mutable flow/native output.
    let callback_id = Uuid::now_v7();
    sqlx::query("insert into flow_run_callback_tasks(id,flow_run_id,node_run_id,callback_kind,status,request_payload,scope_id) values($1,$2,$3,'llm_tool_calls','pending',$4,$5)")
        .bind(callback_id).bind(run.id).bind(node.id).bind(json!({"responses_round":{"response_id":response_id,"history":proof,"output":[]}})).bind(seeded.workspace_id).execute(store.pool()).await.unwrap();
    sqlx::query("update node_run_records set output_payload='{}'::jsonb where id=$1")
        .bind(node.id)
        .execute(store.pool())
        .await
        .unwrap();
    assert_eq!(
        serde_json::to_value(lookup().await.unwrap()[0].history.as_ref().unwrap()).unwrap(),
        proof
    );
    sqlx::query("update flow_run_callback_tasks set request_payload=jsonb_set(request_payload, '{responses_round,history,version}', '2'::jsonb) where id=$1")
        .bind(callback_id).execute(store.pool()).await.unwrap();
    assert!(
        lookup().await.is_err(),
        "invalid proof versions must not enter the translator"
    );
    sqlx::query("update flow_run_callback_tasks set request_payload=jsonb_set(request_payload, '{responses_round,history,version}', '3'::jsonb) where id=$1")
        .bind(callback_id).execute(store.pool()).await.unwrap();
    sqlx::query("insert into flow_run_callback_tasks(id,flow_run_id,node_run_id,callback_kind,status,request_payload,scope_id) select $2,flow_run_id,node_run_id,callback_kind,status,request_payload,scope_id from flow_run_callback_tasks where id=$1")
        .bind(callback_id).bind(Uuid::now_v7()).execute(store.pool()).await.unwrap();
    assert_eq!(
        lookup().await.unwrap().len(),
        2,
        "ambiguity must reach the admission owner, not disappear behind LIMIT 1"
    );
}
