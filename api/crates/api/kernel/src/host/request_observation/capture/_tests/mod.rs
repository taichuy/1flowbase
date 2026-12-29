use super::*;
use axum::body::to_bytes;

#[test]
fn guards_nested_and_encoded_self_routes() {
    for path in [
        "/api/console/managed-services/request-logger",
        "/nested/api/console/managed-services/request-logger/logs/id",
        "/managed-services/request%2Dlogger/settings",
    ] {
        assert!(is_self(path));
    }
    assert!(!is_self("/api/console/managed-services/other/logs"));
    assert!(is_mcp("/api/mcp/instance"));
    assert!(!is_mcp("/api/mcp/instance/extra"));
    assert!(!is_mcp("/api/public/mcp-oauth/token"));
}

#[test]
fn redaction_covers_nested_credentials_and_opaque_text() {
    let mut value = json!({"items":[{"api-Key":12345,"clientSecret":"secret", "headers":{"Authorization":"Bearer secret"},"content":"{\"token\":\"secret\"}","count":2,"success":true}]});
    redact(&mut value);
    let row = &value["items"][0];
    assert_eq!(row["count"], 2);
    assert_eq!(row["success"], true);
    assert!(!value.to_string().contains("secret"));
    assert!(!value.to_string().contains("12345"));
}

#[tokio::test]
async fn tee_passes_bytes_and_never_parses_over_limit_prefix() {
    for n in [LIMIT - 1, LIMIT, LIMIT + 1] {
        let data = format!("{{\"n\":1}}{}", " ".repeat(n - 7));
        let capture = Arc::new(OnceLock::new());
        let out = capture.clone();
        let body = tee(Format::Json, Body::from(data.clone()), move |sample| {
            out.set(sample).ok();
        });
        assert!(capture.get().is_none());
        assert_eq!(
            to_bytes(body, usize::MAX).await.unwrap().as_ref(),
            data.as_bytes()
        );
        let sample = capture.get().unwrap();
        assert_eq!(sample.payload.is_some(), n <= LIMIT);
        assert_eq!(sample.reason == "too_large", n > LIMIT);
    }
}

#[tokio::test]
async fn tee_reports_drop_once_and_does_not_swallow_errors() {
    let body = tee(Format::Json, Body::from("{}"), |s| {
        assert_eq!(s.reason, "interrupted")
    });
    drop(body);
    let stream = futures_util::stream::iter([Err::<Bytes, _>(std::io::Error::other("failure"))]);
    let body = tee(Format::Json, Body::from_stream(stream), |s| {
        assert_eq!(s.reason, "interrupted")
    });
    assert!(to_bytes(body, usize::MAX).await.is_err());
}

#[tokio::test]
async fn tee_forwards_trailers_after_split_json() {
    let mut trailers = HeaderMap::new();
    trailers.insert("x-end", "yes".parse().unwrap());
    // Replay concrete frames rather than converting to a byte-only stream.
    struct Frames(std::collections::VecDeque<Frame<Bytes>>);
    impl HttpBody for Frames {
        type Data = Bytes;
        type Error = std::io::Error;
        fn poll_frame(
            mut self: Pin<&mut Self>,
            _: &mut Context<'_>,
        ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
            Poll::Ready(self.0.pop_front().map(Ok))
        }
    }
    let frames = Frames(
        [
            Frame::data(Bytes::from_static(b"{")),
            Frame::data(Bytes::from_static(b"}")),
            Frame::trailers(trailers.clone()),
        ]
        .into(),
    );
    let mut body = tee(Format::Json, Body::new(frames), |sample| {
        assert_eq!(sample.payload, Some(json!({})))
    });
    for expected in ["{", "}"] {
        let frame = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx))
            .await
            .unwrap()
            .unwrap();
        assert_eq!(frame.into_data().unwrap().as_ref(), expected.as_bytes());
    }
    let frame = std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(frame.into_trailers().unwrap(), trailers);
    assert!(
        std::future::poll_fn(|cx| Pin::new(&mut body).poll_frame(cx))
            .await
            .is_none()
    );
}

#[test]
fn paths_expose_safe_ids_but_not_queries_or_sensitive_segments() {
    for (uri, template, expected) in [
        ("/users/42?page=2", "/users/{id}", "/users/42"),
        (
            "/api/mcp/abc-123?origin=example",
            "/api/mcp/:instance_id",
            "/api/mcp/abc-123",
        ),
        (
            "/users/42?X-Amz-Signature=secret",
            "/users/{id}",
            "/users/{id}",
        ),
        ("/users/42?%74oken=secret", "/users/{id}", "/users/{id}"),
        ("/reset/secret", "/reset/{token}", "/reset/{token}"),
        ("/secrets/42", "/secrets/{id}", "/secrets/{id}"),
        ("/files/private/key", "/files/{*path}", "/files/{*path}"),
        ("/users/a%2Fb", "/users/{id}", "/users/{id}"),
        ("/users/42", "<unmatched>", "<unmatched>"),
    ] {
        assert_eq!(display_path(&uri.parse().unwrap(), template), expected);
    }
}

#[test]
fn mcp_tool_names_keep_namespace_and_reject_query_strings() {
    assert!(identifier("plugin:example:tool.read"));
    assert!(!identifier("tool?token=secret"));
}

#[test]
fn ordinary_fields_survive_and_embedded_credentials_do_not() {
    let mut data = json!({"message":"你好 world", "url":"https://example.org/?page=2", "items":["Bearer leak", "https://example.org/?X-Amz-Signature=leak", "{\"password\":\"leak\"}", "prefix {\"apiKey\":\"leak\"}", "https://alice:leak@host", "token%3Dleak", {"name":"Authorization","value":"leak"}],"admin_token":"leak"});
    redact(&mut data);
    assert_eq!(data["message"], "你好 world");
    assert_eq!(data["url"], "https://example.org/?page=2");
    assert!(!data.to_string().contains("leak"));
}

#[test]
fn query_and_form_decode_and_mask_before_logging() {
    let fields = Format::Form
        .decode(b"tag=hello+world&tag=two&%61pi_key=leak&next=Bearer%20leak")
        .unwrap();
    assert_eq!(fields["tag"], json!(["hello world", "two"]));
    assert!(!fields.to_string().contains("leak"));
    assert_eq!(Format::Text.decode(b"hello world").unwrap(), "hello world");
    assert!(Format::Text.decode(&[0xff]).is_err());
    assert!(Format::Json.decode(b"{bad").is_err());
}

#[test]
fn sensitive_routes_and_streams_skip_debug() {
    for path in [
        "/api/public/auth/sign-in",
        "/api/admin-tokens/42",
        "/api/keys/rotate",
        "/users/{id}/secret",
        "/api/signed-url/42",
    ] {
        assert!(sensitive_route(path));
    }
    assert!(!sensitive_route("/api/mcp/{instance_id}"));
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, "text/event-stream".parse().unwrap());
    assert!(Format::select(&headers, &Body::from("stream")).is_err());
    headers.insert(
        header::CONTENT_TYPE,
        "text/plain; charset=utf-8".parse().unwrap(),
    );
    assert_eq!(
        Format::select(&headers, &Body::from(vec![0; LIMIT + 1])).unwrap_err(),
        "too_large"
    );
}

#[tokio::test]
async fn router_observes_safe_debug_fields_once_and_classifies_unauthenticated_mcp() {
    use super::super::{Observer, Policy, Shared};
    use axum::{http::StatusCode, middleware::from_fn_with_state, routing::post, Router};
    use tower::ServiceExt;
    let (send, mut rx) =
        super::super::queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let shared = Arc::new(Shared::default());
    shared.replace(Policy::compile(
        json!({"enabled":true,"debug":true,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let app = Router::new()
        .route("/users/{id}", post(|_: String| async { "saved" }))
        .route("/auth/sign-in", post(|_: String| async { "leak" }))
        .route(
            "/api/mcp/{instance_id}",
            post(|| async { StatusCode::UNAUTHORIZED }),
        )
        .layer(from_fn_with_state(Observer { shared, send }, observe));
    for uri in ["/users/42?q=hello", "/auth/sign-in", "/api/mcp/m1"] {
        let request = axum::http::Request::post(uri)
            .header(header::CONTENT_TYPE, "application/x-www-form-urlencoded")
            .body(Body::from("title=ok&password=leak"))
            .unwrap();
        let response = app.clone().oneshot(request).await.unwrap();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        let (_, record) = rx.try_recv().unwrap();
        assert!(rx.try_recv().is_err());
        assert!(!record.to_string().contains("leak"));
        match uri {
            "/auth/sign-in" => {
                assert_eq!(bytes.as_ref(), b"leak");
                assert!(record["request_payload"].is_null());
                assert!(record["response_payload"].is_null());
            }
            "/api/mcp/m1" => {
                assert_eq!(record["request_type"], "mcp");
                assert_eq!(record["status_code"], 401);
                assert_eq!(record["outcome"], "error");
            }
            _ => {
                assert_eq!(record["path"], "/users/42");
                assert_eq!(record["route_template"], "/users/{id}");
                assert_eq!(record["capture_metadata"]["query"]["q"], "hello");
                assert_eq!(record["request_payload"]["title"], "ok");
                assert_eq!(record["response_payload"], "saved");
            }
        }
    }
}

#[tokio::test]
async fn type_and_list_filters_intersect_without_changing_responses() {
    use super::super::{Observer, Policy, Shared};
    use axum::{middleware::from_fn_with_state, routing::post, Router};
    use tower::ServiceExt;
    let (send, mut rx) =
        super::super::queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let shared = Arc::new(Shared::default());
    let app = Router::new()
        .route("/users", post(|| async { "ok" }))
        .route("/api/mcp/{instance_id}", post(|| async { "ok" }))
        .layer(from_fn_with_state(
            Observer {
                shared: shared.clone(),
                send,
            },
            observe,
        ));
    for mode in ["all", "allowlist", "denylist"] {
        for kind in ["all", "http", "mcp", "invalid"] {
            let keys = ["MCP /api/mcp/test"];
            shared.replace(Policy::compile(json!({"enabled":true,"debug":true,"request_type":kind,"filter_mode":mode,"allowlist":keys,"denylist":keys})));
            for (uri, actual) in [("/users", "http"), ("/api/mcp/test", "mcp")] {
                let req = axum::http::Request::post(uri).body(Body::empty()).unwrap();
                let response = app.clone().oneshot(req).await.unwrap();
                assert_eq!(
                    to_bytes(response.into_body(), usize::MAX).await.unwrap(),
                    "ok"
                );
                let expected = (kind == "all" || kind == actual)
                    && (mode == "all" || (mode == "allowlist") == (actual == "mcp"));
                assert_eq!(
                    rx.try_recv()
                        .ok()
                        .map(|(_, row)| row["request_type"].clone()),
                    expected.then(|| json!(actual)),
                    "{kind} {mode} {uri}"
                );
                assert!(rx.try_recv().is_err());
            }
        }
    }
}

#[tokio::test]
async fn cleanup_is_one_basic_event_and_other_self_routes_stay_silent() {
    use super::super::{Observer, Policy, Shared};
    use axum::{middleware::from_fn_with_state, routing::post, Router};
    use tower::ServiceExt;
    let (send, mut rx) =
        super::super::queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
    let shared = Arc::new(Shared::default());
    shared.replace(Policy::compile(
        json!({"enabled":true,"debug":true,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let app = Router::new()
        .route(
            "/api/console/managed-services/request-logger/logs/purge",
            post(|| async { "ok" }),
        )
        .route(
            "/api/console/managed-services/request-logger/logs/purge/preview",
            post(|| async { "ok" }),
        )
        .layer(from_fn_with_state(Observer { shared, send }, observe));
    for tail in ["purge/preview", "purge"] {
        let req = axum::http::Request::post(format!(
            "/api/console/managed-services/request-logger/logs/{tail}"
        ))
        .header("x-source-type", "workflow")
        .header("x-source-id", "forged")
        .body(Body::empty())
        .unwrap();
        assert_eq!(app.clone().oneshot(req).await.unwrap().status(), 200);
    }
    let (_, record) = rx.try_recv().unwrap();
    assert_eq!(record["source_type"], "unknown");
    assert!(record["source_id"].is_null());
    assert_eq!(record["capture_mode"], "basic");
    assert!(record["response_payload"].is_null());
    assert!(rx.try_recv().is_err());
}
