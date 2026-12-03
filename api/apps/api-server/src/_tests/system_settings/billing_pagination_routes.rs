use crate::_tests::support::{login_and_capture_cookie, test_app};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use serde_json::{json, Value};
use tower::ServiceExt;

#[tokio::test]
async fn billing_lists_reject_overflow_without_narrowing_valid_signed_pages() {
    let app = test_app().await;
    let (cookie, _) = login_and_capture_cookie(&app, "root", "change-me").await;
    for (route, filter, list_field) in [
        ("pricing-rules", "", "items"),
        ("pricing-targets", "", "providers"),
        ("pricing-targets", "&provider_code=provider-a", "items"),
    ] {
        for (page, expected) in [
            (i64::from(u32::MAX) + 1, StatusCode::OK),
            (i64::MAX, StatusCode::BAD_REQUEST),
        ] {
            let response = app
                .clone()
                .oneshot(
                    Request::builder()
                        .uri(format!(
                            "/api/console/settings/billing/{route}?page={page}&page_size=2{filter}"
                        ))
                        .header("cookie", &cookie)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            assert_eq!(response.status(), expected, "{route}{filter}, page={page}");
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                    .unwrap();
            if expected == StatusCode::OK {
                assert_eq!(body["data"]["page"], page);
                assert_eq!(body["data"][list_field], json!([]));
            } else {
                assert_eq!(body["code"], "pagination");
            }
        }
    }
}
