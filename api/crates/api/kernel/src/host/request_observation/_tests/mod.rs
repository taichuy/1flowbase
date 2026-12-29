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
fn missing_settings_row_defaults_to_basic_capture_while_explicit_disable_stays_off() {
    use extension_contracts::{
        PluginDataOperationResult as ResultRow, PluginDataRow, PluginDataValue as Data,
    };
    use std::collections::BTreeMap;

    let default_policy = sink::resolve_loaded_policy(Some(ResultRow::OptionalRow { row: None }))
        .expect("missing settings row should enable basic capture by default");
    assert!(!default_policy.debug);
    assert!(default_policy.matches("GET /api/console/me"));

    let disabled = sink::resolve_loaded_policy(Some(ResultRow::OptionalRow {
        row: Some(PluginDataRow {
            values: BTreeMap::from([(
                "definition".into(),
                Data::Json(
                    json!({"enabled":false,"debug":false,"filter_mode":"all","allowlist":[],"denylist":[]}),
                ),
            )]),
        }),
    }));
    assert!(disabled.is_none());
    assert!(sink::resolve_loaded_policy(None).is_none());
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
async fn delegated_workflow_is_consumed_once_and_filtered_by_trusted_app() {
    use axum::{body::Body, http::Request, routing::post, Router};
    use tower::ServiceExt;
    let (send, mut rx) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    let app = uuid::Uuid::from_u128(5);
    let run = uuid::Uuid::from_u128(6);
    let path = "/api/console/managed-services/request-logger/logs/purge";
    let router = workflow_router(Router::new().route(path, post(|| async { "done" })));
    for (kind, id, protocol, accepted) in [
        ("workflow", app, "http", true),
        ("model", app, "http", false),
        ("workflow", run, "http", false),
        ("workflow", app, "mcp", false),
    ] {
        observer.shared.replace(Policy::compile(json!({"enabled":true,"debug":true,"filter_mode":"allowlist","allowlist":[format!("POST {path}")],"denylist":[],"source_types":[kind],"source_ids":[id],"request_type":protocol})));
        let source = Source {
            kind: "workflow",
            app: Some(app),
            run: Some(run),
        };
        WORKFLOW
            .scope(
                std::cell::RefCell::new(Some((observer.clone(), source))),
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
            assert_eq!(record["source_id"], app.to_string());
            assert_eq!(record["source_run_id"], run.to_string());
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
