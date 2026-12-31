use super::*;

fn fixture() -> (
    CompiledPlan,
    CompiledNode,
    ExecutionRuntimeContext,
    Map<String, Value>,
) {
    let plan = serde_json::from_value(json!({"flow_id":uuid::Uuid::nil(),"source_draft_id":"test","schema_version":"1","topological_order":[],"nodes":{}})).unwrap();
    let node = serde_json::from_value(json!({"node_id":"llm","node_type":"llm","alias":"LLM","container_id":null,"dependency_node_ids":[],"downstream_node_ids":[],"bindings":{},"outputs":[],"config":{}})).unwrap();
    let mut runtime = ExecutionRuntimeContext::default();
    runtime.native_model_prompt_context.system = blocks(&["root-1", "root-2", "root-3"]);
    runtime.native_model_prompt_context.messages = history(&["inline-1", "inline-2", "inline-3"]);
    let templates = json!({"prompt_messages":[
        {"role":"system","content":"application"},
        {"role":"user","content":"old rendered query"}
    ]})
    .as_object()
    .unwrap()
    .clone();
    (plan, node, runtime, templates)
}

fn blocks(texts: &[&str]) -> Vec<NativePromptBlock> {
    texts
        .iter()
        .map(|text| NativePromptBlock::text(*text))
        .collect()
}

fn history(instructions: &[&str]) -> Vec<Value> {
    let mut history = vec![json!({"role":"user","content":"admitted user"})];
    history.extend(
        instructions
            .iter()
            .map(|text| json!({"role":"system","content":text})),
    );
    history.push(json!({"role":"assistant","content":"","tool_calls":[{"id":"call-read","name":"Read","arguments":{}}]}));
    history.push(json!({"role":"tool","tool_call_id":"call-read","content":"result"}));
    history
}

fn assembled(
    plan: &CompiledPlan,
    node: &CompiledNode,
    runtime: &ExecutionRuntimeContext,
    templates: &Map<String, Value>,
    admitted: Option<Vec<Value>>,
    policy: Value,
) -> Vec<Value> {
    let pool = admitted
        .map(|history| {
            json!({"llm":{"__llm_tool_callback":{
                "verified_anthropic_context":true,"history":history,
                "system":[{"type":"text","text":"stale callback system"}]
            }}})
            .as_object()
            .unwrap()
            .clone()
        })
        .unwrap_or_default();
    binding_prompt_messages_with_context_sources(
        plan,
        node,
        templates,
        &Map::new(),
        &pool,
        &policy,
        runtime,
    )
    .unwrap()
}

#[test]
fn callback_system_order_matches_initial_root_inline_application_sequence() {
    let (plan, node, runtime, templates) = fixture();
    let initial = provider_context_from_prompt_messages(assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        None,
        json!({}),
    ))
    .unwrap();
    let callback = provider_context_from_prompt_messages(assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        Some(runtime.native_model_prompt_context.messages.clone()),
        json!({}),
    ))
    .unwrap();
    let expected = blocks(&[
        "root-1",
        "root-2",
        "root-3",
        "inline-1",
        "inline-2",
        "inline-3",
        "application",
    ]);
    assert_eq!(initial.system, expected);
    assert_eq!(callback.system, expected);
    assert_eq!(callback.messages.len(), 3);
    assert!(callback
        .messages
        .iter()
        .all(|message| message.content != "old rendered query"));
    assert_eq!(
        callback.messages[2].tool_call_id.as_deref(),
        Some("call-read")
    );
}

#[test]
fn callback_system_order_replaces_updates_deletions_and_empty_admitted_history() {
    let (plan, node, mut runtime, templates) = fixture();
    // The selector and runtime both carry old history. Neither can supplement a
    // complete replacement, including an intentionally empty replacement.
    let mut pool =
        json!({"selected":{"history":[{"role":"system","content":"old selected inline"}]}})
            .as_object()
            .unwrap()
            .clone();
    for inline in [vec!["updated-inline"], vec![]] {
        let admitted = history(&inline);
        pool.insert(
            "llm".into(),
            json!({"__llm_tool_callback":{"verified_anthropic_context":true,"history":admitted}}),
        );
        let messages = binding_prompt_messages_with_context_sources(
            &plan,
            &node,
            &templates,
            &Map::new(),
            &pool,
            &json!({"context_selector":["selected","history"]}),
            &runtime,
        )
        .unwrap();
        let context = provider_context_from_prompt_messages(messages).unwrap();
        let mut expected = blocks(&["root-1", "root-2", "root-3"]);
        expected.extend(blocks(&inline));
        expected.extend(blocks(&["application"]));
        assert_eq!(context.system, expected);
        assert_eq!(context.messages.len(), 3);
        runtime.native_model_prompt_context.messages = history(&inline);
    }
    let empty = assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        Some(Vec::new()),
        json!({}),
    );
    assert!(empty.iter().all(|message| message["role"] == "system"));
    assert_eq!(
        empty.len(),
        2,
        "only run-level and application instruction owners remain"
    );
}

#[test]
fn callback_system_order_preserves_identical_blocks_from_distinct_sources() {
    let (plan, node, mut runtime, mut templates) = fixture();
    runtime.native_model_prompt_context.system = blocks(&["same", "same"]);
    runtime.native_model_prompt_context.messages = history(&["same"]);
    templates.insert(
        "prompt_messages".into(),
        json!([
            {"role":"system","content":"same"},{"role":"user","content":"old query"}
        ]),
    );
    for admitted in [
        None,
        Some(runtime.native_model_prompt_context.messages.clone()),
    ] {
        let messages = assembled(&plan, &node, &runtime, &templates, admitted, json!({}));
        let context = provider_context_from_prompt_messages(messages).unwrap();
        assert_eq!(context.system, blocks(&["same", "same", "same", "same"]));
        assert_eq!(context.system_sources.len(), 3);
        assert_eq!(context.system_sources[0]["source_kind"], "run_level_system");
        assert_eq!(context.system_sources[2]["source_kind"], "node_prompt");
    }
}

#[test]
fn callback_system_order_disabled_policy_keeps_existing_admitted_context_semantics() {
    let (plan, node, runtime, templates) = fixture();
    let messages = assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        Some(history(&["admitted-inline"])),
        json!({"integration_context":"disabled"}),
    );
    let context = provider_context_from_prompt_messages(messages).unwrap();
    assert_eq!(context.system, blocks(&["admitted-inline", "application"]));
    assert_eq!(context.messages.len(), 3);
}

#[test]
fn callback_system_order_communication_retains_app_channel_owners_and_replaces_session() {
    let (plan, node, mut runtime, templates) = fixture();
    runtime.native_model_prompt_context.system = blocks(&["channel", "plugin"]);
    runtime.native_model_prompt_context.messages = vec![json!({
        "role":"user","content":"stale session","__communication_session":true
    })];
    let initial = provider_context_from_prompt_messages(assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        None,
        json!({}),
    ))
    .unwrap();
    assert_eq!(
        initial.system,
        blocks(&["application", "channel", "plugin"])
    );
    let callback = provider_context_from_prompt_messages(assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        Some(history(&["fresh inline"])),
        json!({}),
    ))
    .unwrap();
    assert_eq!(
        callback.system,
        blocks(&["application", "channel", "plugin", "fresh inline"])
    );
    assert_eq!(callback.messages.len(), 3);
    assert!(callback.messages.iter().all(|message| !matches!(
        message.content.as_str(),
        "stale session" | "old rendered query"
    )));
}

#[test]
fn callback_system_order_real_system_selector_template_matches_initial_canonical_mapping() {
    use crate::binding_runtime::{render_templated_bindings, resolve_node_inputs};

    let (plan, mut node, mut runtime, _) = fixture();
    node.bindings.insert("prompt_messages".into(), serde_json::from_value(json!({
        "kind":"prompt_messages",
        "selector_paths":[["node-start","system"],["node-start","query"]],
        "raw_value":[
            {"id":"system","role":"system","content":{"kind":"templated_text","value":"{{node-start.system}}\n\nAPP"}},
            {"id":"user","role":"user","content":{"kind":"templated_text","value":"{{node-start.query}}"}}
        ]
    })).unwrap());
    // Initial Native mapping and verified callback admission both promote only
    // the current request's inline system into the mapped source system slot.
    for (root, inline) in [
        (
            vec!["root-1", "root-2", "root-3"],
            vec!["inline-1", "inline-2", "inline-3"],
        ),
        (vec!["root-1", "root-2", "root-3"], vec!["updated-inline"]),
        (vec!["root-1", "root-2", "root-3"], vec![]),
        (vec![], vec![]),
        (vec!["same", "same"], vec!["same"]),
    ] {
        let canonical_system = root
            .iter()
            .chain(inline.iter())
            .map(|text| NativePromptBlock::text(*text))
            .collect::<Vec<_>>();
        let canonical_history = history(&[]);
        runtime.native_model_prompt_context.system = canonical_system.clone();
        runtime.native_model_prompt_context.messages = canonical_history.clone();
        let mut pool = json!({"node-start":{"system":canonical_system,"query":"current query"}})
            .as_object()
            .unwrap()
            .clone();
        let resolved = resolve_node_inputs(&node, &pool).unwrap();
        let templates = render_templated_bindings(&node, &resolved);
        let initial = provider_context_from_prompt_messages(
            binding_prompt_messages_with_context_sources(
                &plan,
                &node,
                &templates,
                &resolved,
                &pool,
                &json!({}),
                &runtime,
            )
            .unwrap(),
        )
        .unwrap();
        let mut admitted = canonical_history;
        admitted.push(json!({"role":"user","content":"current query"}));
        pool.insert(
            "llm".into(),
            json!({"__llm_tool_callback":{"verified_anthropic_context":true,"history":admitted}}),
        );
        let callback_resolved = resolve_node_inputs(&node, &pool).unwrap();
        let callback_templates = render_templated_bindings(&node, &callback_resolved);
        let callback = provider_context_from_prompt_messages(
            binding_prompt_messages_with_context_sources(
                &plan,
                &node,
                &callback_templates,
                &callback_resolved,
                &pool,
                &json!({}),
                &runtime,
            )
            .unwrap(),
        )
        .unwrap();
        let mut expected = canonical_system;
        expected.push(NativePromptBlock::text("\n\nAPP"));
        assert_eq!(initial.system, expected);
        assert_eq!(callback.system, expected);
        assert_eq!(callback.messages, initial.messages);
    }
}

#[test]
fn callback_system_order_real_selector_preserves_duplicate_app_and_source_text() {
    use crate::binding_runtime::{render_templated_bindings, resolve_node_inputs};

    let (plan, mut node, mut runtime, _) = fixture();
    node.bindings.insert("prompt_messages".into(), serde_json::from_value(json!({
        "kind":"prompt_messages",
        "selector_paths":[["node-start","system"],["node-start","query"]],
        "raw_value":[
            {"id":"system","role":"system","content":{"kind":"templated_text","value":"{{node-start.system}}same"}},
            {"id":"user","role":"user","content":{"kind":"templated_text","value":"{{node-start.query}}"}}
        ]
    })).unwrap());
    runtime.native_model_prompt_context.system = blocks(&["same", "same", "same"]);
    runtime.native_model_prompt_context.messages = history(&[]);
    let mut pool = json!({"node-start":{"system":runtime.native_model_prompt_context.system,"query":"current"}}).as_object().unwrap().clone();
    for is_callback in [false, true] {
        if is_callback {
            let mut admitted = history(&[]);
            admitted.push(json!({"role":"user","content":"current"}));
            pool.insert("llm".into(), json!({"__llm_tool_callback":{"verified_anthropic_context":true,"history":admitted}}));
        }
        let resolved = resolve_node_inputs(&node, &pool).unwrap();
        let templates = render_templated_bindings(&node, &resolved);
        let context = provider_context_from_prompt_messages(
            binding_prompt_messages_with_context_sources(
                &plan,
                &node,
                &templates,
                &resolved,
                &pool,
                &json!({}),
                &runtime,
            )
            .unwrap(),
        )
        .unwrap();
        assert_eq!(context.system, blocks(&["same", "same", "same", "same"]));
    }
}

#[test]
fn ac008_responses_consumes_only_one_direct_query_when_media_is_admitted() {
    use crate::binding_runtime::{render_templated_bindings, resolve_node_inputs};

    let (plan, mut node, mut runtime, _) = fixture();
    runtime.native_model_prompt_context.system.clear();
    let blocks = json!([{"type":"text","text":"M"},{"type":"image_url","image_url":{"url":"https://example.invalid/a.png"}},{"type":"text","text":"M"}]);
    runtime.native_model_prompt_context.messages = vec![json!({
        "role":"user","content":"M\nM","content_blocks":blocks,"__derived_query_target":"start.task"
    })];
    node.bindings.insert(
        "prompt_messages".into(),
        serde_json::from_value(json!({
            "kind":"prompt_messages", "selector_paths":[["start","task"],["start","other"]],
            "raw_value":[
                {"role":"user","content":{"value":"{{start.task}}"}},
                {"role":"user","content":{"value":"M\nM"}},
                {"role":"user","content":{"value":"{{start.other}}"}},
                {"role":"user","content":{"value":"explain {{start.task}}"}},
                {"role":"user","content":{"value":"{{start.task}}"}}
            ]
        }))
        .unwrap(),
    );
    let pool = serde_json::from_value(json!({"start":{
        "task":"M\nM","other":"M\nM","history":[{"role":"user","content":"M\nM"}]
    }}))
    .unwrap();
    let resolved = resolve_node_inputs(&node, &pool).unwrap();
    let templates = render_templated_bindings(&node, &resolved);
    let initial = assembled(&plan, &node, &runtime, &templates, None, json!({}));
    assert_eq!(initial[0]["content_blocks"], blocks);
    assert!(initial[0].get("__derived_query_target").is_none());
    assert_eq!(initial.len(), 5);
    assert_eq!(initial[3]["content"], "explain M\nM");
    let disabled = assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        None,
        json!({"integration_context":"disabled"}),
    );
    assert_eq!(disabled.len(), 5);
    assert_eq!(disabled[0]["content"], "M\nM");

    let selected = binding_prompt_messages_with_context_sources(
        &plan,
        &node,
        &templates,
        &resolved,
        &pool,
        &json!({"context_selector":["start","history"]}),
        &runtime,
    )
    .unwrap();
    assert_eq!(selected.len(), 6);
    assert!(selected[0].get("content_blocks").is_none());
}

#[test]
fn ac008_responses_plain_blocks_restore_only_the_admitted_direct_query() {
    use crate::binding_runtime::{render_templated_bindings, resolve_node_inputs};
    use extension_contracts::provider_contract::NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY;
    let (plan, mut node, _, _) = fixture();
    let text = "中\n🌍\n中\n🌍\n";
    let parts = json!([{"type":"text","text":""},{"type":"text","text":"中\n🌍"},
        {"type":"text","text":"中\n🌍"},{"type":"text","text":""}]);
    node.bindings.insert(
        "prompt_messages".into(),
        serde_json::from_value(json!({
            "kind":"prompt_messages","selector_paths":[["start","task"]],"raw_value":[
                {"role":"user","content":{"value":text}},
                {"role":"user","content":{"value":"explain {{start.task}}"}},
                {"role":"user","content":{"value":"{{start.task}}"}}
            ]
        }))
        .unwrap(),
    );
    let pool = serde_json::from_value(json!({"start":{"task":text},
        (NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY):{"messages":[
            {"role":"assistant","content":text,"__text_bytes":[8,9]},
            {"role":"system","content":"inline","__ordered_instruction":true}
        ]},
        "__native_direct_query_text":["start.task",[0,8,8,0]]
    }))
    .unwrap();
    let runtime = ExecutionRuntimeContext::from_plan_input(&plan, &pool).unwrap();
    let resolved = resolve_node_inputs(&node, &pool).unwrap();
    let templates = render_templated_bindings(&node, &resolved);
    let context = provider_context_from_prompt_messages(assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        None,
        json!({}),
    ))
    .unwrap();
    assert_eq!(context.messages.len(), 5);
    assert_eq!(
        context.messages[0].content_blocks,
        Some(json!([{ "type":"text","text":"中\n🌍"},{"type":"text","text":"中\n🌍\n"}]))
    );
    assert_eq!(context.messages[1].content, "inline");
    assert!(context.messages[2..4]
        .iter()
        .all(|m| m.content_blocks.is_none()));
    assert_eq!(context.messages[4].content_blocks.as_ref(), Some(&parts));
    let disabled = assembled(
        &plan,
        &node,
        &runtime,
        &templates,
        None,
        json!({"integration_context":"disabled"}),
    );
    assert_eq!(disabled.len(), 3);
    assert!(disabled.iter().all(|m| m.get("content_blocks").is_none()));
}

#[test]
fn ac008_responses_plain_blocks_keep_empty_parts_and_reject_stale_boundaries() {
    let mut empty = json!({"role":"user","content":""});
    restore_text_blocks(&mut empty, &[0, 0]);
    let context = provider_context_from_prompt_messages(vec![empty]).unwrap();
    assert_eq!(
        context.messages[0].content_blocks,
        Some(json!([{"type":"text","text":""},{"type":"text","text":""}]))
    );
    for lengths in [[1, 4], [3, 1], [3, usize::MAX], [0, 3]] {
        let mut message = json!({"role":"user","content":"中\n🌍"});
        restore_text_blocks(&mut message, &lengths);
        assert!(message.get("content_blocks").is_none());
    }
}
