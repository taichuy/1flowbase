use crate::_tests::support::{
    create_member, create_role, login_and_capture_cookie, replace_member_roles, test_app,
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use tower::ServiceExt;

const THEMES: &str = "/api/console/settings/themes";
const METADATA: &str = "/api/public/system-metadata";

fn preset() -> Value {
    json!({
        "name": " Ocean ", "description": " Cool hues ", "primary_color": "#12ABCD",
        "accent_color": "#FE4321", "surface_tint_mode": "custom", "bg_page": "#F2F5F9",
        "button_style": "solid"
    })
}

async fn request(
    app: &Router,
    session: (&str, &str),
    method: &str,
    path: &str,
    body: Value,
    expected: StatusCode,
) -> Value {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("cookie", session.0)
                .header("x-csrf-token", session.1)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status,
        expected,
        "{method} {path}: {}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice(&bytes).unwrap_or(Value::Null)
}

#[tokio::test]
async fn system_theme_preset_lifecycle_is_reflected_in_public_metadata() {
    use StatusCode as S;
    let app = test_app().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let root = (cookie.as_str(), csrf.as_str());
    let public = ("", "");
    let empty = Value::Null;
    let default = json!({
        "id":"default", "name":"Emerald Light", "is_builtin":true, "primary_color":"#00ab73",
        "accent_color":"#1677ff", "surface_tint_mode":"custom", "bg_page":"#f4f8f5",
        "button_style":"soft"
    });
    let metadata = request(&app, public, "GET", METADATA, empty.clone(), S::OK).await;
    assert_eq!(metadata["data"]["active_theme"], default);
    let list = request(&app, root, "GET", THEMES, empty.clone(), S::OK).await;
    let mut builtin = default.clone();
    builtin["description"] = json!("");
    builtin["is_active"] = json!(true);
    builtin["created_at"] = Value::Null;
    builtin["updated_at"] = Value::Null;
    assert_eq!(list["data"], json!([builtin]));

    let created = request(&app, root, "POST", THEMES, preset(), S::CREATED).await;
    let id = created["data"]["id"].as_str().unwrap();
    assert_eq!(created["data"]["name"], "Ocean");
    assert_eq!(created["data"]["description"], "Cool hues");
    assert_eq!(created["data"]["is_active"], false);
    assert!(created["data"]["created_at"].is_string());
    let path = format!("{THEMES}/{id}");
    let active = request(
        &app,
        root,
        "POST",
        &format!("{path}/activate"),
        empty.clone(),
        S::OK,
    )
    .await;
    assert_eq!(
        active["data"],
        json!({
            "id": id, "name":"Ocean", "is_builtin":false, "primary_color":"#12abcd",
            "accent_color":"#fe4321", "surface_tint_mode":"custom", "bg_page":"#f2f5f9",
            "button_style":"solid"
        })
    );
    let missing = format!("{THEMES}/00000000-0000-0000-0000-000000000000/activate");
    request(&app, root, "POST", &missing, empty.clone(), S::NOT_FOUND).await;
    let metadata = request(&app, public, "GET", METADATA, empty.clone(), S::OK).await;
    assert_eq!(metadata["data"]["active_theme"], active["data"]);
    let list = request(&app, root, "GET", THEMES, empty.clone(), S::OK).await;
    assert_eq!(list["data"][0]["is_active"], false);
    assert_eq!(list["data"][1]["id"], id);
    assert_eq!(list["data"][1]["is_active"], true);

    let mut edited = preset();
    edited["name"] = json!("River");
    edited["surface_tint_mode"] = json!("auto");
    let updated = request(&app, root, "PUT", &path, edited, S::OK).await;
    assert_eq!(updated["data"]["name"], "River");
    assert_eq!(updated["data"]["bg_page"], Value::Null);
    assert_eq!(updated["data"]["is_active"], true);
    request(&app, root, "DELETE", &path, empty.clone(), S::BAD_REQUEST).await;
    let default_path = format!("{THEMES}/default");
    request(&app, root, "PUT", &default_path, preset(), S::BAD_REQUEST).await;
    request(
        &app,
        root,
        "DELETE",
        &default_path,
        empty.clone(),
        S::BAD_REQUEST,
    )
    .await;
    request(
        &app,
        root,
        "POST",
        &format!("{default_path}/activate"),
        empty.clone(),
        S::OK,
    )
    .await;
    let metadata = request(&app, public, "GET", METADATA, empty.clone(), S::OK).await;
    assert_eq!(metadata["data"]["active_theme"], default);
    request(&app, root, "DELETE", &path, empty.clone(), S::NO_CONTENT).await;
    request(&app, root, "DELETE", &path, empty.clone(), S::NOT_FOUND).await;
    let list = request(&app, root, "GET", THEMES, empty, S::OK).await;
    assert_eq!(list["data"], json!([builtin]));
}

#[tokio::test]
async fn system_theme_routes_require_individual_console_operation_grants() {
    let app = test_app().await;
    let (root, root_csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let member = create_member(&app, &root, &root_csrf, "theme_viewer", "temp-pass").await;
    create_role(&app, &root, &root_csrf, "theme_viewer").await;
    replace_member_roles(&app, &root, &root_csrf, &member, &["theme_viewer"]).await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "theme_viewer", "temp-pass").await;
    let mutations = [
        ("POST", THEMES.to_owned(), preset()),
        ("PUT", format!("{THEMES}/default"), preset()),
        ("DELETE", format!("{THEMES}/default"), Value::Null),
        ("POST", format!("{THEMES}/default/activate"), Value::Null),
    ];
    for (method, path, body) in
        std::iter::once(("GET", THEMES.to_owned(), Value::Null)).chain(mutations.clone())
    {
        request(
            &app,
            (&cookie, &csrf),
            method,
            &path,
            body,
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    let policy = json!({"groups":[{"kind":"settings_feature","group_id":"system.theme","enabled":true,"strategy":"custom","operations":[{"kind":"simple","operation_id":"system.theme.list","enabled":true}]}]});
    request(
        &app,
        (&root, &root_csrf),
        "PUT",
        "/api/console/settings/roles/theme_viewer/console-policy",
        policy,
        StatusCode::NO_CONTENT,
    )
    .await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "theme_viewer", "temp-pass").await;
    request(
        &app,
        (&cookie, &csrf),
        "GET",
        THEMES,
        Value::Null,
        StatusCode::OK,
    )
    .await;
    for (method, path, body) in mutations {
        request(
            &app,
            (&cookie, &csrf),
            method,
            &path,
            body,
            StatusCode::FORBIDDEN,
        )
        .await;
    }
}

#[tokio::test]
async fn system_theme_mcp_interface_capabilities_expose_typed_form_fields() {
    let app = test_app().await;
    let (root, root_csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let capabilities = request(
        &app,
        (&root, &root_csrf),
        "GET",
        "/api/console/mcp/interface-capabilities?bindable_only=true",
        Value::Null,
        StatusCode::OK,
    )
    .await;
    let items = capabilities["data"]
        .as_array()
        .expect("capabilities data array");
    for interface_id in ["create_system_theme_preset", "update_system_theme_preset"] {
        let cap = items
            .iter()
            .find(|item| item["interface_id"] == interface_id)
            .unwrap_or_else(|| panic!("missing capability {interface_id}"));
        let descriptors = cap["parameter_descriptors"]
            .as_array()
            .expect("parameter_descriptors array");
        let body_fields: Vec<(&str, bool)> = descriptors
            .iter()
            .filter(|d| d["parameter_type"] == "json_body")
            .map(|d| {
                (
                    d["name"].as_str().expect("field name"),
                    d["required"].as_bool().expect("required bool"),
                )
            })
            .collect();
        for (name, expected_required) in [
            ("name", true),
            ("description", false),
            ("primary_color", true),
            ("accent_color", true),
            ("surface_tint_mode", true),
            ("bg_page", false),
            ("button_style", true),
        ] {
            assert!(
                body_fields.contains(&(name, expected_required)),
                "{interface_id} expected json_body field ({name}, required={expected_required}), got {body_fields:?}"
            );
        }
        assert!(
            !body_fields.iter().any(|(name, _)| *name == "body"),
            "{interface_id} must not collapse request body into opaque body field"
        );
    }
}
