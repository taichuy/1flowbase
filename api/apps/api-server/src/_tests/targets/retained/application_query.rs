use serde_json::json;
use uuid::Uuid;

#[test]
fn agent_logs_main_conversation_query_rejects_removed_children_scope() {
    assert!(serde_json::from_value::<
        crate::routes::application_runtime::provider_trajectory::RecordConversationQuery,
    >(json!({"scope":"children"}))
    .is_err());
    assert!(serde_json::from_value::<
        crate::routes::application_runtime::provider_trajectory::RecordConversationQuery,
    >(json!({"before":Uuid::nil(),"limit":5}))
    .is_ok());
}

#[tokio::test]
async fn agent_logs_reprice_requires_csrf_and_instructions_are_record_scoped() {
    use crate::_tests::support::{login_and_capture_cookie, test_app_with_database_url};
    use axum::{
        body::{to_bytes, Body},
        http::{Request, StatusCode},
    };
    use tower::ServiceExt;
    let (app, _) = test_app_with_database_url().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let post = |path: &str, body: serde_json::Value, with_csrf: bool| {
        let mut req = Request::post(path)
            .header("cookie", &cookie)
            .header("content-type", "application/json");
        if with_csrf {
            req = req.header("x-csrf-token", &csrf);
        }
        app.clone()
            .oneshot(req.body(Body::from(body.to_string())).unwrap())
    };
    let created = post(
        "/api/console/applications",
        json!({"application_type":"agent_logs","name":"estimate fixture","description":""}),
        true,
    )
    .await
    .unwrap();
    assert_eq!(created.status(), StatusCode::CREATED);
    let body: serde_json::Value =
        serde_json::from_slice(&to_bytes(created.into_body(), usize::MAX).await.unwrap()).unwrap();
    let id = body["data"]["id"].as_str().unwrap();
    let path = format!("/api/console/applications/{id}/logs/reprice");
    assert_eq!(
        post(&path, json!({}), false).await.unwrap().status(),
        StatusCode::UNAUTHORIZED
    );
    let priced = post(&path, json!({}), true).await.unwrap();
    assert_eq!(priced.status(), StatusCode::OK);
    let receipt: serde_json::Value =
        serde_json::from_slice(&to_bytes(priced.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(receipt["data"]["records"], 0);
    let req = Request::get(format!(
        "/api/console/applications/{id}/logs/records/{}/instructions",
        Uuid::now_v7()
    ))
    .header("cookie", &cookie)
    .body(Body::empty())
    .unwrap();
    assert_eq!(
        app.oneshot(req).await.unwrap().status(),
        StatusCode::NOT_FOUND
    );
}
