use super::*;
use axum::{body::Body, http::Request, middleware::from_fn_with_state, routing::post, Router};
use tower::ServiceExt;

#[tokio::test]
async fn stalled_consumer_cannot_hold_the_http_response() {
    let manifest: Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../test-fixtures/conformance-echo/manifest.json"
    )))
    .unwrap();
    let path = manifest["managed_service"]["operations"][0]["path"]
        .as_str()
        .unwrap();
    // Reserve exactly one record. The receiver is deliberately never polled until
    // the HTTP response has completed, so waiting for capacity would deadlock.
    let first = json!({"route_template":path, "method":"POST", "request_payload":manifest});
    let (send, mut rx) =
        queue::channel(queue::OVERHEAD + serde_json::to_vec(&first).unwrap().len());
    let observer = Observer {
        shared: Arc::default(),
        send,
    };
    observer.shared.replace(Policy::compile(
        json!({"enabled":true,"debug":false,"filter_mode":"all","allowlist":[],"denylist":[]}),
    ));
    let policy = observer.policy().unwrap();
    observer.submit(&policy, first.clone());
    let app = Router::new()
        .route(path, post(|body: String| async move { body }))
        .layer(from_fn_with_state(observer.clone(), capture::observe));
    let message = r#"{"message":"round-trip"}"#;
    let request = || Request::post(path).body(Body::from(message)).unwrap();
    let dropped_total = || observer.shared.lost.load(Ordering::Relaxed);
    assert_eq!(dropped_total(), 0);
    tokio::time::timeout(std::time::Duration::from_secs(5), async {
        let response = app.clone().oneshot(request()).await.unwrap();
        assert!(response.status().is_success());
        assert_eq!(
            axum::body::to_bytes(response.into_body(), message.len())
                .await
                .unwrap(),
            message
        );
    })
    .await
    .expect("HTTP waited for a stalled tap consumer");
    assert_eq!(dropped_total(), 1);
    assert_eq!(rx.try_recv().unwrap().1, first);
    // Same request fits when capacity is released: this was contention, not oversize.
    let response = app.oneshot(request()).await.unwrap();
    assert!(response.status().is_success());
    assert_eq!(rx.try_recv().unwrap().1["route_template"], path);
    assert_eq!(dropped_total(), 1);
    observer.shared.replace(None);
    observer.submit(&policy, first);
    assert_eq!(dropped_total(), 2);
    assert!(rx.try_recv().is_err());
}
