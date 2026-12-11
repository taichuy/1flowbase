use crate::_tests::support::{login_and_capture_cookie, test_app_with_database_url};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use serde_json::{json, Value};
use tower::ServiceExt;

#[tokio::test]
async fn application_routes_delete_application_and_remove_it_from_list() {
    let (app, database_url) = test_app_with_database_url().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;

    let create = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/applications")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "application_type": "agent_flow",
                        "name": "Disposable App",
                        "description": "delete me",
                        "icon": null,
                        "icon_type": null,
                        "icon_background": null
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::CREATED);
    let create_body = to_bytes(create.into_body(), usize::MAX).await.unwrap();
    let create_payload: Value = serde_json::from_slice(&create_body).unwrap();
    let application_id = create_payload["data"]["id"].as_str().unwrap().to_string();

    // Keep one history unit so the HTTP contract is tested while the tombstone exists.
    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    sqlx::query("insert into application_conversations(id,scope_id,application_id,external_conversation_id) select gen_random_uuid(),scope_id,id,'delete-route' from applications where id=$1")
        .bind(application_id.parse::<uuid::Uuid>().unwrap()).execute(&pool).await.unwrap();

    let delete = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/console/applications/{application_id}"))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete.status(), StatusCode::NO_CONTENT);

    let list = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/applications")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list.status(), StatusCode::OK);
    let list_body = to_bytes(list.into_body(), usize::MAX).await.unwrap();
    let list_payload: Value = serde_json::from_slice(&list_body).unwrap();
    assert!(list_payload["data"]
        .as_array()
        .unwrap()
        .iter()
        .all(|application| application["id"].as_str() != Some(&application_id)));
    for (action, state) in [
        ("stop", "delete_paused"),
        ("stop", "delete_paused"),
        ("resume", "deleting"),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri(format!(
                        "/api/console/applications/{application_id}/deletion/{action}"
                    ))
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let payload: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(status, StatusCode::OK, "{payload}");
        assert_eq!(
            payload["data"],
            json!({"lifecycle_state":state,"deletion_total_units":1,"deletion_completed_units":0})
        );
        let detail = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/console/applications/{application_id}"))
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(detail.status(), StatusCode::NOT_FOUND);
    }
}
