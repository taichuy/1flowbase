use super::*;

fn node() -> CompiledNode {
    serde_json::from_value(json!({
        "node_id":"llm","node_type":"llm","alias":"LLM","container_id":null,
        "dependency_node_ids":[],"downstream_node_ids":[],"bindings":{},"outputs":[],
        "config":{
            "visible_internal_llm_tools_enabled":true,
            "visible_internal_llm_tools":[{"type":"visible_internal_llm_tool","name":"image_agent","target_node_id":"vision"}]
        }
    })).unwrap()
}

#[test]
fn client_progress_names_come_from_external_owner_and_exclude_visible_tool_collisions() {
    let node = node();
    let inputs = json!({"tools":[{"name":"Bash"},{"name":"image_agent"}]})
        .as_object()
        .unwrap()
        .clone();
    let names = client_tool_progress_names(
        &node,
        &inputs,
        &Map::new(),
        &Map::new(),
        &ExecutionRuntimeContext::default(),
    );
    assert_eq!(names, vec![(None, "Bash".into())]);
    // Even inherited external tools in a nested agent do not establish the
    // direct public callback ownership required for an early tool_use id.
    let nested = json!({"visible_internal_llm_tool":{"external_tool_policy":"inherited"}})
        .as_object()
        .unwrap()
        .clone();
    assert!(client_tool_progress_names(
        &node,
        &inputs,
        &Map::new(),
        &nested,
        &ExecutionRuntimeContext::default()
    )
    .is_empty());
    let control = json!({"tools":[{"name":"Bash"}],"compatibility":{"claude_code_control":"compact_summary"}})
        .as_object().unwrap().clone();
    assert!(client_tool_progress_names(
        &node,
        &control,
        &Map::new(),
        &Map::new(),
        &ExecutionRuntimeContext::default()
    )
    .is_empty());
}

#[test]
fn live_output_item_names_use_the_same_canonical_tool_spelling_as_committed_calls() {
    let tools = vec![json!({"type":"function","function":{"name":"Bash"}})];
    for phase in [
        extension_contracts::provider_contract::ProviderOutputItemPhase::Added,
        extension_contracts::provider_contract::ProviderOutputItemPhase::Done,
    ] {
        let mut event = ProviderStreamEvent::OutputItem {
            phase,
            output_index: 0,
            item: json!({"type":"function_call","id":"item","call_id":"call","name":"bash","arguments":""}),
        };
        canonicalize_provider_stream_event_tool_call_name(&mut event, &tools);
        let ProviderStreamEvent::OutputItem { item, .. } = event else {
            unreachable!()
        };
        assert_eq!(item["name"], "Bash");
    }
}

#[test]
fn namespace_pair_is_preserved_when_merging_and_replaying_client_tools() {
    let left = provider_tool_payload(&json!({"name":"send_input","namespace":"multi_agent_v1"}));
    let right = provider_tool_payload(&json!({"name":"send_input","namespace":"other"}));
    let merged = merge_external_provider_tools(vec![left], &[right, json!({"name":"send_input"})]);
    assert_eq!(merged[0]["namespace"], "multi_agent_v1");
    assert_eq!(merged[1]["namespace"], "other");
    for tool in &merged {
        assert_eq!(provider_tool_name(tool).as_deref(), Some("send_input"));
    }
    let calls = json!([{"id":"a","name":"wait_agent","namespace":"multi_agent_v1","arguments":{}},{"id":"b","name":"wait_agent","arguments":{}}]);
    let context =
        provider_context_from_prompt_messages(vec![json!({"role":"assistant","tool_calls":calls})])
            .unwrap();
    assert_eq!(context.messages[0].tool_calls.as_ref(), Some(&calls));
}

#[test]
fn grouped_tools_keep_declaration_order_and_callback_scope_across_mounts() {
    let group = json!({"type":"namespace","name":"ops","tools":[
        {"type":"function","name":"lookup","parameters":{"type":"object"}},
        {"type":"function","name":"image_agent"}
    ]});
    let inputs = json!({"tools":[group]});
    let inputs = inputs.as_object().unwrap();
    let node = node();
    let mut runtime = ExecutionRuntimeContext::default();
    runtime.tools = provider_tool_payloads(&[
        json!({"name":"lookup","namespace":"audit"}),
        json!({"name":"Lookup"}),
    ]);
    let tools = external_provider_tools(&node, inputs, &Map::new(), &Map::new(), &runtime);
    assert_eq!(tools, [vec![group], runtime.tools.clone()].concat());
    // The visible unscoped image_agent must not shadow the grouped child.
    assert_eq!(
        client_tool_progress_names(&node, inputs, &Map::new(), &Map::new(), &runtime),
        vec![
            (Some("ops".into()), "lookup".into()),
            (Some("ops".into()), "image_agent".into()),
            (Some("audit".into()), "lookup".into()),
            (None, "Lookup".into()),
        ]
    );

    for (namespace, requested, expected) in [
        (Some("ops"), "lookup", "lookup"),
        (Some("audit"), "LOOKUP", "lookup"),
        (None, "lookup", "Lookup"),
    ] {
        let mut event = ProviderStreamEvent::ToolCallCommit {
            call: ProviderToolCall {
                namespace: namespace.map(str::to_owned),
                id: "call_lookup".into(),
                name: requested.into(),
                arguments: json!({}),
                provider_metadata: json!({}),
            },
        };
        canonicalize_provider_stream_event_tool_call_name(&mut event, &tools);
        let ProviderStreamEvent::ToolCallCommit { call } = event else {
            panic!("expected tool call commit");
        };
        assert_eq!(call.namespace.as_deref(), namespace);
        assert_eq!(call.name, expected);
    }
}

#[test]
fn chat_callback_explicit_policy_is_not_merged_with_stale_client_aliases() {
    let mut node = node();
    node.dependency_node_ids.push("start".into());
    let before = json!({"tools":[{"name":"old"}]});
    let before = before.as_object().unwrap();
    for current in [
        json!([]),
        json!([{"name":"replacement","input_schema":{"enum":["narrowed"]}}]),
    ] {
        let mut runtime = ExecutionRuntimeContext::default();
        runtime.tools = provider_tool_payloads(current.as_array().unwrap());
        let pool = json!({"start":before, (NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY):{"chat_tool_policy":true,"replace_client_tools":true,"tools":current}});
        assert_eq!(
            external_provider_tools(&node, before, before, pool.as_object().unwrap(), &runtime),
            runtime.tools
        );
        let mut configured = node.clone();
        configured.config["tools"] = json!([{"name":"configured"}]);
        let active = external_provider_tools(
            &configured,
            before,
            before,
            pool.as_object().unwrap(),
            &runtime,
        );
        assert_eq!(active.len(), runtime.tools.len() + 1);
        assert_eq!(active[0]["function"]["name"], "configured");
    }
}

fn parameter_node(value: Value) -> CompiledNode {
    let mut node = node();
    node.config = json!({"llm_parameters":{"items":{
        "tools":{"enabled":true,"value":value},
        "temperature":{"enabled":true,"value":0.3}
    }}});
    node
}

#[test]
fn chat_node_parameter_tools_have_one_effective_source_across_client_policies() {
    let plan: CompiledPlan = serde_json::from_value(json!({
        "flow_id":"00000000-0000-0000-0000-000000000000", "source_draft_id":"draft",
        "schema_version":"1", "topological_order":[], "nodes":{}
    }))
    .unwrap();
    let tool = json!({"type":"function","function":{"name":"local","strict":true,
        "parameters":{"type":"object","properties":{},"additionalProperties":false}}});
    let stale = json!({"tools":[{"name":"old"}],"compatibility":{"tools":[{"name":"older"}]}});
    let empty = Map::new();
    for value in [json!([tool]), json!(json!([tool]).to_string())] {
        let mut node = parameter_node(value);
        node.dependency_node_ids.push("start".into());
        for policy in [
            Value::Null,
            json!({"chat_tool_policy":true,"tool_choice":"none"}),
            json!({"chat_tool_policy":true,"tools":[]}),
            json!({"chat_tool_policy":true,"tools":[{"name":"initial"}]}),
            json!({"chat_tool_policy":true,"replace_client_tools":true,"tools":[]}),
            json!({"chat_tool_policy":true,"replace_client_tools":true,"tools":[{"name":"new"}]}),
        ] {
            let mut pool = Map::new();
            if !policy.is_null() {
                pool.insert(NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY.into(), policy.clone());
            }
            let inputs = if policy["replace_client_tools"] == true {
                pool.insert("start".into(), stale.clone());
                stale.as_object().unwrap()
            } else if policy.get("tools").is_some() {
                pool.insert("start".into(), policy.clone());
                policy.as_object().unwrap()
            } else {
                &empty
            };
            let mut runtime = ExecutionRuntimeContext::default();
            runtime.tools = run_level_provider_tools(&plan, &pool);
            let mut expected = vec![tool.clone()];
            expected.extend(runtime.tools.clone());
            assert_eq!(
                provider_tools(&plan, &node, inputs, inputs, &pool, &runtime),
                expected
            );
            let params = resolve_model_parameters(&plan, &node, inputs, &pool)
                .unwrap()
                .values;
            assert!(!params.contains_key("tools"));
            assert_eq!(params.get("tool_choice"), policy.get("tool_choice"));
            assert_eq!(params["temperature"], json!(0.3));
        }
    }
}

#[test]
fn configured_node_tools_preserve_legacy_precedence_and_reject_invalid_parameters() {
    let tool = json!({"type":"function","function":{"name":"parameter"}});
    let mut node = parameter_node(json!([tool]));
    node.config["tools"] = json!([{"name":"primary"}]);
    node.config["compatibility"] = json!({"tools":[{"name":"compat"}]});
    for (field, expected) in [("tools", "primary"), ("compatibility", "compat")] {
        assert_eq!(
            configured_node_provider_tools(&node.config),
            vec![provider_tool_payload(&json!({"name":expected}))]
        );
        node.config[field] = Value::Null;
    }
    assert_eq!(configured_node_provider_tools(&node.config), vec![tool]);
    node.config["llm_parameters"]["items"]["tools"]["enabled"] = json!(false);
    assert!(configured_node_provider_tools(&node.config).is_empty());
    for invalid in [
        Value::Null,
        json!([]),
        json!("["),
        json!("{}"),
        json!([null]),
        json!([{"type":"function","function":{"name":" "}}]),
    ] {
        assert!(configured_node_provider_tools(&parameter_node(invalid).config).is_empty());
    }
}

#[test]
fn omitted_policy_keeps_nonempty_primary_and_other_protocol_parameters() {
    let node = parameter_node(json!([{"type":"function","function":{"name":"fallback"}}]));
    let empty = Map::new();
    let mut runtime = ExecutionRuntimeContext::default();
    runtime.tools = provider_tool_payloads(&[json!({"name":"primary"})]);
    assert_eq!(
        external_provider_tools(&node, &empty, &empty, &empty, &runtime),
        runtime.tools
    );
    let native = json!([{"type":"web_search_preview"}]);
    let other = parameter_node(native.clone());
    assert!(configured_node_provider_tools(&other.config).is_empty());
    assert_eq!(
        build_configured_model_parameters(&other.config)["tools"],
        native
    );
}

#[test]
fn choice_only_requires_one_inherited_unscoped_external_identity() {
    let plan: CompiledPlan = serde_json::from_value(json!({
        "flow_id":"00000000-0000-0000-0000-000000000000", "source_draft_id":"draft",
        "schema_version":"1", "topological_order":[], "nodes":{}
    }))
    .unwrap();
    let node = parameter_node(json!([{"type":"function","function":{"name":"T"}}]));
    let pool = json!({(NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY):{"tools":[
        {"name":"A"},{"name":"B"},{"name":"C","namespace":"other"}, {"name":"D"},{"name":"D"}
    ]}});
    for (name, expected) in [
        ("A", true),
        ("B", true),
        ("C", false),
        ("D", false),
        ("T", true),
        ("missing", false),
    ] {
        assert_eq!(
            inherited_chat_choice_allowed(&plan, &node, pool.as_object().unwrap(), Some(name)),
            expected
        );
    }
    assert!(!inherited_chat_choice_allowed(
        &plan,
        &parameter_node(json!([])),
        &Map::new(),
        None
    ));
    assert!(inherited_chat_choice_allowed(
        &plan,
        &node,
        &Map::new(),
        None
    ));
}

#[test]
fn chat_forced_choice_checks_original_identity_before_qualification() {
    let plan: CompiledPlan = serde_json::from_value(json!({
        "flow_id":"00000000-0000-0000-0000-000000000000", "source_draft_id":"draft",
        "schema_version":"1", "topological_order":[], "nodes":{}
    }))
    .unwrap();
    let local = json!({"type":"function","function":{"name":"T","parameters":{"enum":["node"]}}});
    let node = parameter_node(json!([local]));
    let client = json!({"name":"T","input_schema":{"enum":["client"]}});
    let force = json!({"type":"tool","name":"T"});
    let waiting = json!({(NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY):{"tools":[{"name":"old"}]}});
    let pool = waiting.as_object().unwrap();
    let conflict = json!({"tools":[client],"tool_choice":force});
    assert_eq!(
        validate_chat_callback_choice(&plan, &node, pool, &conflict),
        Err("ambiguous_tool_choice")
    );
    // Same checkpoint, corrected replacement. The old client tool must not count.
    for policy in [
        json!({"tools":[{"name":"other"}],"tool_choice":{"type":"tool","name":"other"}}),
        json!({"tools":[client],"tool_choice":{"type":"none"}}),
        json!({"tools":[]}),
        json!({"tool_choice":force}),
    ] {
        assert_eq!(
            validate_chat_callback_choice(&plan, &node, pool, &policy),
            Ok(())
        );
    }
    let mut scoped = local.clone();
    scoped["namespace"] = json!("other");
    let distinct = parameter_node(json!([scoped]));
    assert_eq!(
        validate_chat_callback_choice(&plan, &distinct, pool, &conflict),
        Ok(())
    );
    for replace in [false, true] {
        let mut policy = conflict.clone();
        policy["chat_tool_policy"] = json!(true);
        policy["replace_client_tools"] = json!(replace);
        let pool = Map::from_iter([(NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY.to_owned(), policy)]);
        let runtime = ExecutionRuntimeContext::from_plan_input(&plan, &pool).unwrap();
        let mirror = json!({"tools":[client]});
        let check = |node: &CompiledNode| {
            validate_chat_dispatch_choice(
                &plan,
                node,
                mirror.as_object().unwrap(),
                &Map::new(),
                &pool,
                &runtime,
            )
        };
        assert_eq!(check(&node), Err("ambiguous_tool_choice"));
        assert_eq!(check(&distinct), Ok(()));
        assert_eq!(check(&parameter_node(json!([]))), Ok(()));
    }
}

#[test]
fn chat_clear_keeps_only_active_frozen_internal_registration() {
    struct Internal;
    #[async_trait::async_trait]
    impl RuntimeInternalToolInvoker for Internal {
        fn registrations_for_node(&self, _: &CompiledNode) -> Vec<RuntimeInternalToolRegistration> {
            vec![RuntimeInternalToolRegistration {
                registration_id: "host".into(),
                provider_name: "host".into(),
                provider_tool: provider_tool_payload(&json!({"name":"host"})),
                owner: Value::Null,
            }]
        }
        async fn invoke_runtime_internal_tool(
            &self,
            _: &CompiledNode,
            _: &RuntimeInternalToolRegistration,
            _: Value,
        ) -> Result<RuntimeInternalToolOutput> {
            unreachable!()
        }
    }
    let mut start = node();
    start.node_id = "start".into();
    start.node_type = "start".into();
    let mut plan: CompiledPlan = serde_json::from_value(json!({
        "flow_id":"00000000-0000-0000-0000-000000000000", "source_draft_id":"draft",
        "schema_version":"1", "topological_order":["start"], "nodes":{}
    }))
    .unwrap();
    plan.nodes.insert("start".into(), start);
    let pool = json!({"start":{"tools":[],"tool_registrations":[{"registration_id":"host","provider_name":"frozen"}]},
        (NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY):{"tools":[],"chat_tool_policy":true,"replace_client_tools":true}});
    let pool = pool.as_object().unwrap();
    let node = parameter_node(json!([]));
    let runtime = ExecutionRuntimeContext::from_plan_input(&plan, pool).unwrap();
    let tools = |runtime: &ExecutionRuntimeContext| {
        provider_tools(&plan, &node, &Map::new(), &Map::new(), pool, runtime)
    };
    assert!(tools(&runtime).is_empty());
    let active = runtime.with_runtime_internal_tool_invoker(std::sync::Arc::new(Internal));
    assert_eq!(
        tools(&active),
        vec![provider_tool_payload(&json!({"name":"frozen"}))]
    );

    // A start alias containing just the frozen host entry is not the primary
    // external catalog and cannot hide a node/client T collision.
    let mut first = pool.clone();
    first.get_mut("start").unwrap()["tools"] = json!([{"name":"frozen"}]);
    first.insert(
        NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY.into(),
        json!({
            "chat_tool_policy":true,"tools":[{"name":"T"}],"tool_choice":{"type":"tool","name":"T"}
        }),
    );
    let mut local =
        parameter_node(json!([{"type":"function","function":{"name":"T","strict":true}}]));
    local.dependency_node_ids.push("start".into());
    let runtime = ExecutionRuntimeContext::from_plan_input(&plan, &first).unwrap();
    assert_eq!(
        validate_chat_dispatch_choice(&plan, &local, &Map::new(), &Map::new(), &first, &runtime),
        Err("ambiguous_tool_choice")
    );

    // A newly mounted host tool must qualify its own name instead of disappearing
    // behind an independent parameter tool. No rename of a frozen registration.
    let local = parameter_node(json!([{"type":"function","function":{"name":"host"}}]));
    let mut fresh = pool.clone();
    fresh.remove("start");
    let runtime = ExecutionRuntimeContext::from_plan_input(&plan, &fresh)
        .unwrap()
        .with_runtime_internal_tool_invoker(std::sync::Arc::new(Internal));
    let mounted = provider_tools(&plan, &local, &Map::new(), &Map::new(), &fresh, &runtime);
    assert_eq!(mounted.len(), 2);
    assert_eq!(mounted[0]["function"]["name"], "host");
    assert_ne!(mounted[1]["function"]["name"], "host");
}

#[test]
fn generated_aliases_never_take_a_declared_identity() {
    let local = json!({"name":"T"});
    let blue =
        json!({"type":"function","function":{"name":"T_run_0","parameters":{"enum":["blue"]}}});
    let mounted = [
        json!({"name":"T","parameters":{"enum":["green"]}}),
        blue.clone(),
        json!({"name":"T_run_0_1"}),
        json!({"name":"T_configured_1"}),
    ];
    let result = merge_external_provider_tools(vec![local.clone(), local], &mounted);
    assert_eq!(result[3], blue);
    assert_eq!(&result[3..], &mounted[1..]);
    let names = result
        .iter()
        .filter_map(provider_tool_name)
        .collect::<HashSet<_>>();
    assert_eq!(names.len(), result.len());
}
