use super::*;
use serde_json::json;

#[test]
fn partition_and_empty_set_laws() {
    for mode in ["all", "allowlist", "denylist"] {
        for empty in [true, false] {
            let keys = if empty {
                vec![]
            } else {
                vec![
                    "ANY /api/ex/*slug",
                    "GET /api/users/{}",
                    "MCP tools/call abc",
                    "MCP tools/list",
                ]
            };
            let policy=Policy::compile(json!({"enabled":true,"debug":false,"filter_mode":mode,"allowlist":keys,"denylist":keys})).unwrap();
            for (key, found) in [
                ("GET /api/ex/{*slug}", true),
                ("POST /api/ex/*slug", true),
                ("GET /api/else/{*slug}", false),
                ("GET /api/users/:id", true),
                ("GET /api/users/{id}", true),
                ("POST /api/users/:id", false),
                ("MCP tools/call abc", true),
                ("MCP tools/call abcd", false),
                ("MCP tools/list", true),
            ] {
                assert_eq!(
                    policy.matches(key),
                    mode == "all" || ((mode == "allowlist") == (!empty && found)),
                    "{mode} {key}"
                );
            }
        }
    }
    assert!(Policy::compile(json!({"enabled":true,"filter_mode":"bad"})).is_none());
    assert!(Policy::compile(
        json!({"enabled":false,"debug":true,"filter_mode":"all","allowlist":[],"denylist":[]})
    )
    .is_none());
}

#[tokio::test]
async fn mcp_invocations_are_counted_independently_and_do_not_change_response() {
    use axum::{body::Body, http::Request, middleware::from_fn_with_state, routing::post, Router};
    use tower::ServiceExt;
    let shared = Arc::new(Shared::default());
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: shared.clone(),
        send,
    };
    let app = Router::new()
        .route(
            "/api/mcp/{instance_id}",
            post(|| async {
                identify_mcp(
                    "tools/call",
                    &json!({"name":"mcp_call","arguments":{"tool_id":"user.list"}}),
                );
                fail_mcp();
                "intact"
            }),
        )
        .layer(from_fn_with_state(observer, capture::observe));
    let run = |id: &str| {
        app.clone().oneshot(
            Request::post(format!("/api/mcp/{id}"))
                .body(Body::empty())
                .unwrap(),
        )
    };
    run("a").await.unwrap();
    assert!(rx.try_recv().is_err());
    shared.replace(Policy::compile(json!({"enabled":true,"debug":false,"filter_mode":"allowlist","allowlist":["MCP /api/mcp/a"],"denylist":[]})));
    run("b").await.unwrap();
    assert!(rx.try_recv().is_err());
    for _ in 0..3 {
        let output = run("a").await.unwrap();
        assert_eq!(
            axum::body::to_bytes(output.into_body(), 100).await.unwrap(),
            "intact"
        );
    }
    assert_eq!(shared.lost.load(Ordering::Relaxed), 0);
    for _ in 0..3 {
        let (_, event) = rx.try_recv().unwrap();
        assert_eq!(event["mcp_tool"], "user.list");
        assert_eq!(event["outcome"], "error");
        assert!(event.get("response_payload").is_none());
    }
    assert!(rx.try_recv().is_err());
}

#[test]
fn model_calls_respect_type_even_for_allowlisted_parent() {
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    for kind in ["mcp", "http", "all"] {
        observer.shared.replace(Policy::compile(json!({
            "enabled":true,"debug":true,"request_type":kind,"filter_mode":"allowlist",
            "allowlist":["MCP /api/mcp/example"],"denylist":[]
        })));
        let call = ModelCall::begin_observed(&observer, "example", "search", &json!({}), None);
        assert_eq!(call.is_some(), kind != "http");
        if let Some(call) = call {
            call.finish(None, false);
            let event = rx.try_recv().unwrap().1;
            assert_eq!(event["request_type"], "mcp");
            assert_eq!(event["source_type"], "model");
        }
        assert!(rx.try_recv().is_err());
    }
}

#[tokio::test]
async fn delegated_workflow_is_consumed_once() {
    use axum::{body::Body, http::Request, routing::post, Router};
    use tower::ServiceExt;
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    let path = "/api/console/fixture";
    let router = workflow_router(Router::new().route(path, post(|| async { "done" })));
    for (protocol, accepted) in [("http", true), ("mcp", false)] {
        observer.shared.replace(Policy::compile(json!({"enabled":true,"debug":false,"filter_mode":"all","allowlist":[],"denylist":[],"request_type":protocol})));
        WORKFLOW
            .scope(
                std::cell::RefCell::new(Some((
                    observer.clone(),
                    Source("workflow", Some(uuid::Uuid::nil()), Some(uuid::Uuid::nil())),
                ))),
                async {
                    for _ in 0..3 {
                        let req = Request::post(path).body(Body::empty()).unwrap();
                        assert_eq!(router.clone().oneshot(req).await.unwrap().status(), 200);
                    }
                },
            )
            .await;
        if accepted {
            let record = rx.try_recv().unwrap().1;
            assert_eq!(record["source_type"], "workflow");
            assert_eq!(record["flow_run_id"], uuid::Uuid::nil().to_string());
            assert_eq!(record["capture_mode"], "basic");
        }
        assert!(rx.try_recv().is_err());
    }
}

#[test]
fn closed_gate_ignores_snapshot_contention_and_revocation_fences_existing_calls() {
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    let lock = observer.shared.current.write().unwrap();
    assert!(observer.policy().is_none());
    drop(lock);
    observer.shared.replace(Policy::compile(
        json!({"enabled":true,"debug":true,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let call = ModelCall::begin_observed(&observer, "example", "search", &json!({}), None).unwrap();
    std::thread::scope(|scope| {
        scope.spawn(|| observer.shared.replace(None));
    });
    call.finish(None, false);
    assert!(observer.policy().is_none());
    assert!(rx.try_recv().is_err());
}

#[test]
fn dropped_model_call_emits_exactly_one_interrupted_span() {
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    observer.shared.replace(Policy::compile(
        json!({"enabled":true,"debug":false,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    drop(ModelCall::begin_observed(&observer, "example", "search", &json!({}), None).unwrap());
    assert_eq!(rx.try_recv().unwrap().1["outcome"], "interrupted");
    assert!(rx.try_recv().is_err());
}

#[tokio::test]
async fn nested_console_dispatch_refines_network_mcp_without_second_http_record() {
    use axum::{body::Body, http::Request, middleware::from_fn_with_state, routing::post, Router};
    use tower::ServiceExt;
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    observer.shared.replace(Policy::compile(
        json!({"enabled":true,"debug":false,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let nested = Router::new()
        .route("/console", post(|| async { "ok" }))
        .layer(from_fn_with_state(observer.clone(), capture::observe));
    let root = Router::new()
        .route(
            "/api/mcp/{instance_id}",
            post(move || async move {
                identify_mcp("tools/call", &json!({"name":"lookup"}));
                nested
                    .oneshot(Request::post("/console").body(Body::empty()).unwrap())
                    .await
                    .unwrap()
            }),
        )
        .layer(from_fn_with_state(observer, capture::observe));
    let response = root
        .oneshot(
            Request::post("/api/mcp/example")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert!(response.status().is_success());
    assert_eq!(rx.try_recv().unwrap().1["mcp_tool"], "lookup");
    assert!(rx.try_recv().is_err());
}

#[test]
fn byte_budget_is_inclusive_and_recovered_after_dequeue() {
    let row = json!({"field":"样本"});
    let size = serde_json::to_vec(&row).unwrap().len() + queue::OVERHEAD;
    let (send, mut rx) = queue::channel(size);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    observer.shared.replace(Policy::compile(
        json!({"enabled":true,"debug":false,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let policy = observer.policy().unwrap();
    observer.submit(&policy, json!({"field":"样本!"}));
    observer.submit(&policy, row.clone());
    observer.submit(&policy, row.clone());
    assert_eq!(observer.shared.lost.load(Ordering::Relaxed), 2);
    assert_eq!(rx.try_recv().unwrap().1, row);
    observer.submit(&policy, row.clone());
    assert_eq!(rx.try_recv().unwrap().1, row);
    assert_eq!(observer.shared.lost.load(Ordering::Relaxed), 2);
}

#[test]
fn subscription_union_preserves_installation_and_debug_boundaries() {
    let a = uuid::Uuid::from_u128(1);
    let b = uuid::Uuid::from_u128(2);
    let mut predicate = CompiledTapPredicate::default();
    for (owner, debug) in [(a, true), (b, false)] {
        predicate.subscribers.insert(
            owner,
            Policy::from(ProtocolTapSubscription {
                source_types: Default::default(),
                source_ids: Default::default(),
                protocols: [TapProtocol::Http].into(),
                mode: Mode::All,
                route_keys: Default::default(),
                capture_payload: debug,
                exclude_self: true,
            }),
        );
    }
    assert_eq!(predicate.capture(false, "GET /", None), Some(true));
    assert_eq!(predicate.capture(false, "GET /", Some(a)), Some(false));
    assert_eq!(predicate.capture(true, "", None), None);
    assert!(predicate
        .recipients(
            &json!({"request_type":"http","method":"GET","route_template":"/"}),
            Some(a)
        )
        .eq([(b, false)]));
}

impl Shared {
    pub(super) fn replace(&self, policy: Option<Policy>) {
        let mut p = CompiledTapPredicate::default();
        if let Some(policy) = policy {
            p.subscribers.insert(uuid::Uuid::nil(), policy);
        }
        self.publish(p)
    }
}
impl Policy {
    pub(super) fn compile(v: Value) -> Option<Self> {
        if !v["enabled"].as_bool()? {
            return None;
        }
        let mode: Mode = serde_json::from_value(v["filter_mode"].clone()).ok()?;
        let protocols = match v["request_type"].as_str() {
            Some("http") => [TapProtocol::Http].into(),
            Some("mcp") => [TapProtocol::Mcp].into(),
            Some("all") | None => [TapProtocol::Mcp, TapProtocol::Http].into(),
            _ => return None,
        };
        Some(
            ProtocolTapSubscription {
                source_types: Default::default(),
                source_ids: Default::default(),
                protocols,
                mode,
                capture_payload: v["debug"].as_bool()?,
                exclude_self: true,
                route_keys: serde_json::from_value(
                    v[if mode == Mode::Allowlist {
                        "allowlist"
                    } else {
                        "denylist"
                    }]
                    .clone(),
                )
                .ok()?,
            }
            .into(),
        )
    }
}
mod conformance_echo;
mod load;

#[test]
fn mcp_policy_is_union_of_instance_method_and_exact_tool() {
    let keys = ["MCP /api/mcp/a", "MCP tools/call", "MCP tools/call abc"];
    for mask in 0..8 {
        let selected: Vec<_> = (0..3)
            .filter(|i| mask & (1 << i) != 0)
            .map(|i| keys[i])
            .collect();
        for mode in ["all", "allowlist", "denylist"] {
            let policy = Policy::compile(json!({"enabled":true,"debug":false,"filter_mode":mode,
                "allowlist":selected,"denylist":selected}))
            .unwrap();
            for (path, key, eligible) in [
                ("/api/mcp/a", "MCP tools/call abc", 7),
                ("/api/mcp/b", "MCP tools/call abcd", 2),
                ("/api/mcp/a", "MCP tools/list", 1),
                ("/api/mcp/b", "MCP unknown", 0),
            ] {
                let hit = mask & eligible != 0;
                assert_eq!(
                    policy.matches_mcp(path, key),
                    mode == "all" || (mode == "allowlist") == hit,
                    "{mode} {mask} {path} {key}"
                );
            }
        }
    }
}

#[test]
fn source_constraints_intersect_and_only_match_trusted_facts() {
    let s=serde_json::from_value::<ProtocolTapSubscription>(json!({"protocols":["http"],"mode":"all","route_keys":[],"capture_payload":false,"exclude_self":false,"source_types":["workflow"],"source_ids":["a"]})).unwrap();
    let mut p = CompiledTapPredicate::default();
    p.subscribers.insert(uuid::Uuid::nil(), s.into());
    for (kind, id, count) in [
        ("workflow", "a", 1),
        ("model", "a", 0),
        ("workflow", "b", 0),
        ("unknown", "", 0),
    ] {
        let row = json!({"source_type":kind,"source_id":id});
        assert_eq!(p.recipients(&row, None).count(), count);
    }
}

#[tokio::test]
async fn managed_sensitive_policy_blocks_both_directions_and_ignores_spoofed_source() {
    use axum::{
        body::{to_bytes, Body},
        http::Request,
        middleware::from_fn_with_state,
        routing::post,
        Router,
    };
    use tower::ServiceExt;
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let shared = Arc::new(Shared {
        sensitive: [canonical("POST /custom/{id}")].into(),
        ..Default::default()
    });
    shared.replace(Policy::compile(
        json!({"enabled":true,"debug":true,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let app = Router::new()
        .route(
            "/custom/{id}",
            post(|axum::Json(v): axum::Json<Value>| async move {
                identify_application(uuid::Uuid::nil(), None);
                axum::Json(v)
            }),
        )
        .layer(from_fn_with_state(
            Observer { shared, send },
            capture::observe,
        ));
    let request = Request::post("/custom/123?hint=private")
        .header("content-type", "application/json")
        .body(Body::from(
            r#"{"source_type":"model","source_id":"forged","hint":"private"}"#,
        ))
        .unwrap();
    let response = app.oneshot(request).await.unwrap();
    assert_eq!(response.status(), 200);
    to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let record = rx.try_recv().unwrap().1;
    assert_eq!(record["capture_mode"], "basic");
    assert_eq!(record["source_type"], "application");
    assert_eq!(record["source_id"], uuid::Uuid::nil().to_string());
    assert!(!record.to_string().contains("private"));
    assert!(record["request_payload"].is_null() && record["response_payload"].is_null());
}
