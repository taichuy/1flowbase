#[tokio::test]
async fn debug_run_snapshot_and_legacy_event_sidecars_follow_restore_output() {
    use control_plane::orchestration_runtime::{
        OrchestrationRuntimeService, StartFlowDebugRunCommand,
    };
    use control_plane::ports::{
        AppendRunEventInput, CreateNodeRunInput, OrchestrationRuntimeRepository, UpdateFlowRunInput,
    };
    use domain::{FlowRunMode, FlowRunStatus, NodeRunStatus};
    use serde_json::Value;

    let (store, kernel, actor, workspace, _) = setup_store_and_workspaces().await;
    let (installation, _) = seed_active_privacy_plugin(&store, actor, "0.1.0").await;
    let app = create_privacy_fixture_app(&store, workspace, actor).await;
    let editor = store
        .get_or_create_editor_state(workspace, app.id, actor)
        .await
        .unwrap();
    sqlx::query("insert into roles (id, scope_kind, scope_id, code, name) values ($1, 'system', $2, 'root', 'Root') on conflict do nothing")
        .bind(Uuid::now_v7()).bind(domain::SYSTEM_SCOPE_ID).execute(store.pool()).await.unwrap();
    sqlx::query("insert into user_role_bindings (id, user_id, role_id, scope_id) select $1, $2, id, $3 from roles where code='root' and scope_kind='system' and scope_id=$3 on conflict do nothing")
        .bind(Uuid::now_v7()).bind(actor).bind(domain::SYSTEM_SCOPE_ID).execute(store.pool()).await.unwrap();
    let runtime = OrchestrationRuntimeService::new(
        store.clone(),
        debug_fixture::NoProvider,
        Arc::new(runtime_core::runtime_engine::RuntimeEngine::for_tests()),
        "privacy-fixture-key",
        Arc::new(storage_ephemeral::MemoryProviderTransportStore::new(
            time::Duration::minutes(5),
        )),
        false,
    );
    let document = json!({
        "schemaVersion":"1flowbase.flow/v2",
        "meta":{"flowId":editor.flow.id,"name":"Debug privacy fixture","description":"","tags":[]},
        "graph":{
            "nodes":[
                {"id":"start","type":"start","alias":"Start","description":"","containerId":null,"position":{"x":0,"y":0},"configVersion":1,"config":{},"bindings":{},"outputs":[]},
                {"id":"answer","type":"answer","alias":"Answer","description":"","containerId":null,"position":{"x":240,"y":0},"configVersion":1,"config":{},"bindings":{"answer_template":{"kind":"templated_text","value":"fixture"}},"outputs":[{"key":"answer","title":"Answer","valueType":"string"}]}
            ],
            "edges":[{"id":"edge","source":"start","target":"answer","sourceHandle":null,"targetHandle":null,"containerId":null,"points":[]}]
        },
        "editor":{"viewport":{"x":0,"y":0,"zoom":1},"annotations":[],"activeContainerPath":[]}
    });
    let instance = Uuid::now_v7();
    let email = "private-debug-fixture@acme.org";
    let stage_one_secret = "DEBUG_FLOW_SECRET";
    let input = format!("{stage_one_secret} {email}\0tail"); // Force the production lossless JSON sidecar.
    for restore_output in [false, true] {
        let mut policy = sample_policy_for_instance(instance, restore_output);
        let mut flow = policy.subject_bindings[0].clone();
        flow.binding_id = "debug-flow".into();
        flow.subject_kind = PrivacyMaskingSubjectKind::AgentFlow;
        flow.subject_id = app.id.to_string();
        flow.rule_mode = PrivacyMaskingRuleMode::SelectedRules;
        flow.rule_ids = vec!["debug_secret".into()];
        policy.subject_bindings.push(flow);
        policy.rules.push(PrivacyMaskingRuleDto {
            rule_id: "debug_secret".into(),
            name: "Debug fixture".into(),
            kind: PrivacyMaskingRuleKind::CustomRegex,
            builtin_code: None,
            placeholder_kind: "DEBUG_SECRET".into(),
            pattern: Some(stage_one_secret.into()),
            enabled: true,
            priority: 10,
        });
        kernel
            .sync_workspace_policy(installation, workspace, Some(actor), &policy)
            .await
            .unwrap();
        let started = runtime
            .start_flow_debug_run(StartFlowDebugRunCommand {
                actor_user_id: actor,
                application_id: app.id,
                input_payload: json!({"query": input}),
                document_snapshot: Some(document.clone()),
                debug_session_id: None,
            })
            .await
            .unwrap();
        let run = started.flow_run;
        assert_eq!(run.run_mode, FlowRunMode::DebugFlowRun);
        assert_eq!(started.events[0].event_type, "flow_run_started");
        let node = store
            .create_node_run(&CreateNodeRunInput {
                flow_run_id: run.id,
                node_id: "start".into(),
                node_type: "start".into(),
                node_alias: "Start".into(),
                status: NodeRunStatus::Running,
                input_payload: json!({"query": input}),
                debug_payload: json!({}),
                started_at: run.started_at,
            })
            .await
            .unwrap();
        // Debug startup wrote the first row. Seed legacy node events via the real
        // event writer; current node observation also has a runtime_events projection.
        let events = [
            (
                "flow_run_started",
                None,
                json!({"run_mode": "debug_flow_run", "input_payload": {"query": input}}),
                "input_payload",
                "query",
            ),
            (
                "node_started",
                Some(node.id),
                json!({"node_id": "start", "input_payload": {"prompt": input}}),
                "input_payload",
                "prompt",
            ),
            (
                "node_finished",
                Some(node.id),
                json!({"node_id": "start", "output_payload": {"answer": input}}),
                "output_payload",
                "answer",
            ),
            (
                "flow_run_resumed",
                None,
                json!({"response_payload": {"query": input}}),
                "response_payload",
                "query",
            ),
        ];
        for (event_type, node_run_id, payload, _, _) in &events[1..] {
            store
                .append_run_event(&AppendRunEventInput {
                    flow_run_id: run.id,
                    node_run_id: *node_run_id,
                    event_type: (*event_type).into(),
                    payload: payload.clone(),
                })
                .await
                .unwrap();
        }
        let read_events = || {
            sqlx::query_as::<_, (Uuid, i64, String, Value, Value)>(
            "select id, sequence, event_type, payload, raw_json_payloads from flow_run_events where flow_run_id=$1 and event_type <> 'gateway_billing_session_reserved' order by sequence",
        ).bind(run.id).fetch_all(store.pool())
        };
        let before = read_events().await.unwrap();
        assert_eq!(before.len(), events.len());
        for (_, _, _, payload, sidecar) in &before {
            assert!(payload.to_string().contains(email));
            assert!(sidecar["payload"].as_str().unwrap().contains(email));
        }

        let mut invocation = ProviderInvocationInput {
            messages: vec![ProviderMessage {
                role: ProviderMessageRole::User,
                // NUL exercises event storage; the provider prompt only needs the two secrets.
                content: format!("{stage_one_secret} {email}"),
                name: None,
                tool_call_id: None,
                is_error: None,
                tool_calls: None,
                content_blocks: None,
            }],
            ..Default::default()
        };
        let prepared = kernel
            .prepare_invocation(
                &PrivacyInvocationContext {
                    workspace_id: workspace,
                    flow_run_id: Some(run.id),
                    application_id: Some(app.id),
                    provider_instance_id: instance,
                    provider_instance_name: "fixture".into(),
                    model_id: "fixture".into(),
                    protocol: "openai_chat".into(),
                },
                &mut invocation,
            )
            .await
            .unwrap()
            .expect("policy must run");
        assert!(!invocation.messages[0].content.contains(email));
        assert!(!invocation.messages[0].content.contains(stage_one_secret));
        kernel.finalize_invocation(&prepared, None).await;
        let logs = store
            .list_privacy_masking_logs(&ListPrivacyMaskingLogsQuery {
                workspace_id: workspace,
                flow_run_id: Some(run.id),
                limit: 10,
                ..Default::default()
            })
            .await
            .unwrap()
            .items;
        assert_eq!(logs.len(), 2);
        assert_eq!(logs[1].subject_kind, PrivacyMaskingSubjectKind::AgentFlow);
        assert_eq!(
            logs[0].subject_kind,
            PrivacyMaskingSubjectKind::ModelProviderInstance
        );
        let audit = serde_json::to_string(&logs).unwrap();
        assert!(!audit.contains(email) && !audit.contains(stage_one_secret));
        store
            .update_flow_run(&UpdateFlowRunInput {
                flow_run_id: run.id,
                status: FlowRunStatus::Succeeded,
                output_payload: json!({}),
                error_payload: None,
                finished_at: Some(OffsetDateTime::now_utc()),
            })
            .await
            .unwrap();

        // The debug-snapshot handler uses this durable detail reader, which reconstructs lossless JSON.
        let detail = store
            .get_application_run_detail(app.id, run.id)
            .await
            .unwrap()
            .unwrap();
        assert_eq!(detail.flow_run.status, FlowRunStatus::Succeeded);
        let after = read_events().await.unwrap();
        assert_eq!(after.len(), events.len());
        assert_eq!(detail.events.len(), events.len() + 1);
        let billing = detail
            .events
            .iter()
            .find(|event| event.event_type == "gateway_billing_session_reserved")
            .unwrap();
        assert_eq!(billing.payload, started.events[1].payload);
        for (index, (kind, node_run_id, original, field, content_key)) in events.iter().enumerate()
        {
            let (id, sequence, event_type, payload, sidecar) = &after[index];
            assert_eq!((*id, *sequence), (before[index].0, before[index].1));
            assert_eq!(event_type, kind);
            assert_eq!(payload["run_mode"], original["run_mode"]);
            assert_eq!(payload["node_id"], original["node_id"]);
            assert_eq!(
                payload.to_string().contains(email),
                restore_output,
                "{kind} JSONB"
            );
            assert_eq!(
                sidecar["payload"].as_str().unwrap().contains(email),
                restore_output,
                "{kind} sidecar"
            );
            assert_eq!(
                payload.to_string().contains(stage_one_secret),
                restore_output
            );
            assert_eq!(
                sidecar["payload"]
                    .as_str()
                    .unwrap()
                    .contains(stage_one_secret),
                restore_output
            );
            let event = detail.events.iter().find(|event| event.id == *id).unwrap();
            assert_eq!((event.id, event.node_run_id), (*id, *node_run_id));
            assert_eq!(
                event.payload.to_string().contains(email),
                restore_output,
                "{kind} snapshot"
            );
            assert_eq!(
                event.payload.to_string().contains(stage_one_secret),
                restore_output
            );
            assert!(event.payload[*field][*content_key]
                .as_str()
                .unwrap()
                .ends_with("\0tail"));
            if restore_output {
                assert_eq!(&event.payload, original);
                assert_eq!((payload, sidecar), (&before[index].3, &before[index].4));
            }
        }
    }
}
