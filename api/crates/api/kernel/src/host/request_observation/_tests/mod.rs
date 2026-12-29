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
    let (send, mut rx) = mpsc::channel(2);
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
    assert_eq!(shared.lost.load(Ordering::Relaxed), 1);
    for _ in 0..2 {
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
    let (send, mut rx) = mpsc::channel(1);
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    for kind in ["mcp", "http", "all"] {
        observer.shared.replace(Policy::compile(json!({
            "enabled":true,"debug":true,"request_type":kind,"filter_mode":"allowlist",
            "allowlist":["MCP /api/mcp/example"],"denylist":[]
        })));
        let call = ModelCall::begin_observed(&observer, "example", "search", &json!({}));
        assert_eq!(call.is_some(), kind != "http");
        if let Some(call) = call {
            call.finish(None, false);
            assert_eq!(rx.try_recv().unwrap().1["request_type"], "mcp");
        }
        assert!(rx.try_recv().is_err());
    }
}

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
