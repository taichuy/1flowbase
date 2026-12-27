use axum::http::{Method, StatusCode};
use control_plane::ports::ApiKeyRepository;
use domain::ApplicationType;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    fixture::{request, scope_body, scope_path, Fixture},
    TARGET,
};

fn listed_ids(response: &Value) -> Vec<Uuid> {
    response["data"]
        .as_array()
        .expect("wrapped list")
        .iter()
        .map(|item| serde_json::from_value(item["id"].clone()).unwrap())
        .collect()
}

#[tokio::test]
async fn key_only_role_can_manage_keys_only_on_a_and_cannot_read_or_edit_its_flow() {
    const APPS: &str = "/api/console/applications";
    let f = Fixture::new().await;
    f.role(TARGET).await;
    let grant = |ids: &[&str]| {
        let rows = ids
            .iter()
            .map(|id| json!({"kind":"row", "operation_id":id, "scope":"scope_all"}))
            .collect();
        f.policy(TARGET, "system.applications", Value::Array(rows))
    };
    grant(&["create_application_api_key"]).await;
    let member = f.member("scope-key-issuer", TARGET).await;
    let workspace = f.state.bootstrap_workspace_id;
    let a = f
        .application(workspace, ApplicationType::AgentFlow, "Key A")
        .await;
    let b = f
        .application(workspace, ApplicationType::AgentFlow, "Key B")
        .await;
    let app_a = format!("{APPS}/{a}");
    let keys_a = format!("{app_a}/api-keys");
    let keys_b = format!("{APPS}/{b}/api-keys");
    let as_member = async |method, path: &str, body, status| {
        request(&f.app, method, path, Some(&member), body, status).await
    };
    let forbidden = async |method, path: &str, body| {
        let error = as_member(method, path, body, StatusCode::FORBIDDEN).await;
        assert!(
            matches!(
                error["code"].as_str(),
                Some("permission_denied" | "console_operation_permission_denied")
            ),
            "expected a policy denial for {path}, got {error}"
        );
    };
    let new_key = || Some(json!({"name":"Scope key"}));

    // A real, caller-owned B key would be revocable if the application check were missing.
    let seeded = as_member(Method::POST, &keys_b, new_key(), StatusCode::CREATED).await;
    let b_key: Uuid = serde_json::from_value(seeded["data"]["id"].clone()).unwrap();
    let creator: Uuid = serde_json::from_value(seeded["data"]["creator_user_id"].clone()).unwrap();
    let scope = request(
        &f.app,
        Method::PUT,
        &scope_path(TARGET),
        Some(&f.root),
        Some(scope_body("agent_flow", "allowlist", &[a])),
        StatusCode::OK,
    )
    .await;
    assert_eq!(scope["data"]["role_code"], TARGET);
    assert_eq!(scope["data"]["rules"][0]["mode"], "allowlist");
    assert_eq!(scope["data"]["rules"][0]["application_ids"], json!([a]));
    let page = super::fixture::page(&f, TARGET, "agent_flow").await;
    let scope_apps = page["data"]["items"].as_array().unwrap();
    assert_eq!(scope_apps.len(), 2);
    let item = scope_apps
        .iter()
        .find(|item| item["id"] == json!(a))
        .unwrap();
    assert_eq!(
        item,
        &json!({"updated_at":item["updated_at"],"selected":true,"shared":false,
            "id":a, "name":"Key A", "description":"Key A description", "kind":"agent_flow","api_enabled":false,"extension_method":null,"extension_slug":null,
            "application_type":"agent_flow", "workflow_trigger_type":null
        })
    );

    // Create alone does not grant listing or revocation, even for the member's own key on A.
    let issued = as_member(Method::POST, &keys_a, new_key(), StatusCode::CREATED).await;
    let a_key: Uuid = serde_json::from_value(issued["data"]["id"].clone()).unwrap();
    let revoke_a = format!("{keys_a}/{a_key}");
    forbidden(Method::GET, APPS, None).await;
    forbidden(Method::GET, &keys_a, None).await;
    forbidden(Method::DELETE, &revoke_a, None).await;

    grant(&[
        "list_application_api_keys",
        "create_application_api_key",
        "revoke_application_api_key",
        "list_applications",
    ])
    .await;
    let list =
        async |path: &str| listed_ids(&as_member(Method::GET, path, None, StatusCode::OK).await);
    assert_eq!(list(APPS).await, [a]);
    assert_eq!(list(&keys_a).await, [a_key]);
    as_member(Method::DELETE, &revoke_a, None, StatusCode::NO_CONTENT).await;
    assert!(list(&keys_a).await.is_empty());
    let replacement = as_member(Method::POST, &keys_a, new_key(), StatusCode::CREATED).await;
    let id: Uuid = serde_json::from_value(replacement["data"]["id"].clone()).unwrap();
    assert_eq!(list(&keys_a).await, [id]);

    forbidden(Method::GET, &keys_b, None).await;
    forbidden(Method::POST, &keys_b, new_key()).await;
    forbidden(Method::DELETE, &format!("{keys_b}/{b_key}"), None).await;
    let persisted = f
        .state
        .store
        .list_application_api_keys(b, creator)
        .await
        .unwrap();
    assert_eq!(persisted.iter().map(|k| k.id).collect::<Vec<_>>(), [b_key]);

    let orchestration = format!("{app_a}/orchestration");
    let editor = request(
        &f.app,
        Method::GET,
        &orchestration,
        Some(&f.root),
        None,
        StatusCode::OK,
    )
    .await;
    let mut document = editor["data"]["draft"]["document"].clone();
    document["meta"]["name"] = "Disallowed edit".into();
    forbidden(Method::GET, &orchestration, None).await;
    forbidden(
        Method::PATCH,
        &app_a,
        Some(json!({"name":"Disallowed rename", "description":""})),
    )
    .await;
    forbidden(
        Method::PUT,
        &format!("{orchestration}/draft"),
        Some(json!({"document":document, "change_kind":"logical", "summary":"Disallowed edit"})),
    )
    .await;
}
