use crate::_tests::support::{
    create_member, create_role, login_and_capture_cookie, replace_member_roles,
    test_api_state_with_database_url, test_config,
};
use axum::{
    body::{to_bytes, Body},
    http::{header, Request, StatusCode},
};
use serde_json::{json, Value};
use tower::ServiceExt;
async fn replace_extension_center_policy(
    app: &axum::Router,
    root_cookie: &str,
    root_csrf: &str,
    role_code: &str,
    operations: &[(&str, bool)],
) {
    let operations = operations
        .iter()
        .map(|(operation_id, enabled)| {
            json!({
                "kind": "simple",
                "operation_id": operation_id,
                "enabled": enabled
            })
        })
        .collect::<Vec<_>>();
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri(format!(
                    "/api/console/settings/roles/{role_code}/console-policy"
                ))
                .header("cookie", root_cookie)
                .header("x-csrf-token", root_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "groups": [{
                            "kind": "settings_feature",
                            "group_id": "system.extension-center",
                            "enabled": true,
                            "strategy": "custom",
                            "operations": operations
                        }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn portable_template_routes_enforce_independent_grants_and_reject_invalid_package() {
    let (state, _) = test_api_state_with_database_url().await;
    let app = crate::app_with_state_and_config(state, &test_config());
    let (root, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    create_role(&app, &root, &csrf, "template_reader").await;
    let member = create_member(&app, &root, &csrf, "template-reader", "temp-pass").await;
    replace_member_roles(&app, &root, &csrf, &member, &["template_reader"]).await;
    let (cookie, member_csrf) =
        login_and_capture_cookie(&app, "template-reader", "temp-pass").await;
    for granted in [false, true, false] {
        replace_extension_center_policy(
            &app,
            &root,
            &csrf,
            "template_reader",
            &[("system_templates.catalog", granted)],
        )
        .await;
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/console/settings/system-templates/catalog")
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(
            response.status(),
            if granted {
                StatusCode::OK
            } else {
                StatusCode::FORBIDDEN
            }
        );
        if granted {
            let payload: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                    .unwrap();
            assert!(payload["data"]["pages"].is_array());
            assert!(payload["data"]["applications"].is_array());
            assert!(payload["data"]["data_models"].is_array());
            assert!(payload["data"]["mcp_instances"].is_array());
            assert_eq!(payload["data"]["i18n_entries"], json!([]));
        }
    }
    let package = json!({"schema_version":format!("invalid{}", "x".repeat(2 * 1024 * 1024)),"pages":[],"applications":[],"data_models":[],"plugins":[]});
    let denied = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/system-templates/install")
                .header("cookie", &cookie)
                .header("x-csrf-token", &member_csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(package.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(denied.status(), StatusCode::FORBIDDEN);
    let preview = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/system-templates/preview")
                .header("cookie", &root)
                .header("x-csrf-token", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(package.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preview.status(), StatusCode::OK);
    let payload: Value =
        serde_json::from_slice(&to_bytes(preview.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(payload["data"]["valid"], false);
    assert!(payload["data"]["failures"]
        .as_array()
        .unwrap()
        .iter()
        .any(|v| v == "portable_template_schema_version"));
    let rejected = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/system-templates/install")
                .header("cookie", &root)
                .header("x-csrf-token", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(package.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn portable_template_install_registers_models_without_restart() {
    let (state, _) = test_api_state_with_database_url().await;
    let app = crate::app_with_state_and_config(state, &test_config());
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let models = ["published", "draft"].map(|status| {
        json!({
            "id": uuid::Uuid::new_v4(), "code": format!("template_{status}"),
            "title": status, "description": null, "scope_kind": "workspace",
            "template_provider": "core", "template_code": "general", "template_version": "v1",
            "status": status, "builtin": false, "fields": []
        })
    });
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/system-templates/install")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({
                        "schema_version": "1flowbase.portable-template/v1", "pages": [],
                        "applications": [], "data_models": models, "plugins": []
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(body["data"]["complete"], true, "{body}");
    for (code, expected) in [
        ("template_published", StatusCode::OK),
        ("template_draft", StatusCode::CONFLICT),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .uri(format!("/api/runtime/models/{code}/list"))
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body: Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(status, expected, "{body}");
        if code == "template_draft" {
            assert_eq!(body["code"], "model_not_published");
        }
    }
}

#[tokio::test]
async fn mcp_only_application_template_creates_then_updates_the_selected_instance() {
    let (state, _) = test_api_state_with_database_url().await;
    let app = crate::app_with_state_and_config(state, &test_config());
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let send = |method: &str, path: &str, body: Value| {
        let app = app.clone();
        let cookie = cookie.clone();
        let csrf = csrf.clone();
        let method = method.to_owned();
        let path = path.to_owned();
        async move {
            app.oneshot(
                Request::builder()
                    .method(method.as_str())
                    .uri(path)
                    .header("cookie", cookie)
                    .header("x-csrf-token", csrf)
                    .header(header::CONTENT_TYPE, "application/json")
                    .body(Body::from(body.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap()
        }
    };
    let created = send(
        "POST",
        "/api/console/mcp/instances",
        json!({
            "instance_id": "template_instance", "name": "Initial instance",
            "description_short": null, "status": "draft", "default_entry_path": "/"
        }),
    )
    .await;
    assert_eq!(created.status(), StatusCode::CREATED);

    let exported = send(
        "POST",
        "/api/console/settings/system-templates/export",
        json!({
            "page_ids": [], "application_ids": [], "data_model_ids": [],
            "mcp_instance_ids": ["template_instance"]
        }),
    )
    .await;
    assert_eq!(exported.status(), StatusCode::OK);
    let exported: Value =
        serde_json::from_slice(&to_bytes(exported.into_body(), usize::MAX).await.unwrap()).unwrap();
    let mut package = exported["data"].clone();
    assert_eq!(
        package["mcp_bundle"]["instances"].as_array().unwrap().len(),
        1
    );
    assert_eq!(
        package["mcp_bundle"]["instances"][0]["instance_id"],
        "template_instance"
    );

    let deleted = send(
        "DELETE",
        "/api/console/mcp/instances/template_instance",
        json!({}),
    )
    .await;
    assert_eq!(deleted.status(), StatusCode::NO_CONTENT);
    let preview = send(
        "POST",
        "/api/console/settings/system-templates/preview",
        package.clone(),
    )
    .await;
    assert_eq!(preview.status(), StatusCode::OK);
    let preview: Value =
        serde_json::from_slice(&to_bytes(preview.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(preview["data"]["valid"], true);
    assert!(preview["data"]["effects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["kind"] == "mcp_instance" && item["action"] == "create"));
    let installed = send(
        "POST",
        "/api/console/settings/system-templates/install",
        package.clone(),
    )
    .await;
    assert_eq!(installed.status(), StatusCode::OK);
    let installed: Value =
        serde_json::from_slice(&to_bytes(installed.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(installed["data"]["complete"], true);

    package["mcp_bundle"]["instances"][0]["name"] = json!("Updated instance");
    let repeated = send(
        "POST",
        "/api/console/settings/system-templates/install",
        package,
    )
    .await;
    assert_eq!(repeated.status(), StatusCode::OK);
    let repeated: Value =
        serde_json::from_slice(&to_bytes(repeated.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(repeated["data"]["complete"], true);
    assert!(repeated["data"]["updated"]
        .as_array()
        .unwrap()
        .iter()
        .any(|item| item["kind"] == "mcp_instance" && item["target_id"] == "template_instance"));
}

#[tokio::test]
async fn application_template_catalog_is_metadata_only_and_offline_pages_are_independent() {
    use crate::routes::system_templates::archive;
    let (mut state, _) = test_api_state_with_database_url().await;
    // The lightweight state fixture omits production's official catalog bootstrap.
    control_plane::ports::I18nCatalogRepository::bootstrap_workspace_catalog_state(
        &state.store,
        state.bootstrap_workspace_id,
    )
    .await
    .unwrap();
    let root = std::env::temp_dir().join(format!("template-catalog-{}", uuid::Uuid::new_v4()));
    struct Cleanup(std::path::PathBuf);
    impl Drop for Cleanup {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
    let _cleanup = Cleanup(root.clone());
    for index in 0..101 {
        let directory = root.join(format!("@fixture/demo-{index:03}"));
        std::fs::create_dir_all(&directory).unwrap();
        let package=serde_json::from_value(json!({"schema_version":"1flowbase.portable-template/v1","pages":[],"applications":[],"data_models":[],"plugins":[],"release":{"template_id":format!("@fixture/demo-{index:03}"),"release_version":1,"name":format!("Demo {index:03}"),"description":"Offline fixture","exported_at":"2026-10-03T00:00:00Z","exported_from_system_version":"0.4.1"}})).unwrap();
        std::fs::write(
            directory.join("template.zip"),
            archive::encode(&package).unwrap(),
        )
        .unwrap();
    }
    std::sync::Arc::get_mut(&mut state)
        .unwrap()
        .application_template_root = root.to_str().unwrap().into();
    let app = crate::app_with_state_and_config(state, &test_config());
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let get = |query: &str| {
        let app = app.clone();
        let cookie = cookie.clone();
        let uri = format!("/api/console/settings/system-templates/catalog{query}");
        let query = query.to_owned();
        async move {
            let response = app
                .oneshot(
                    Request::builder()
                        .uri(uri)
                        .header("cookie", cookie)
                        .body(Body::empty())
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let payload: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                    .unwrap();
            assert_eq!(status, StatusCode::OK, "catalog{query}: {payload}");
            payload["data"].clone()
        }
    };
    let first = get("?category=applications-demo").await;
    assert_eq!(first["total"], 101);
    assert_eq!(
        first["application_templates"].as_array().unwrap().len(),
        100
    );
    assert_eq!(first["next_cursor"], "builtin:100");
    assert!(first["application_templates"]
        .as_array()
        .unwrap()
        .iter()
        .all(|entry| entry.get("package").is_none() && entry["source"] == "builtin"));
    let second = get("?category=applications-demo&cursor=builtin%3A100").await;
    assert_eq!(second["application_templates"].as_array().unwrap().len(), 1);
    assert_eq!(
        second["application_templates"][0]["template_id"],
        "@fixture/demo-100"
    );
    assert!(second["next_cursor"].is_null());
    let filtered = get("?category=applications-demo&q=Demo%20100").await;
    assert_eq!(filtered["total"], 1);
    let resources = get("").await;
    assert!(resources["pages"].is_array());
    assert!(resources.get("application_templates").is_none());
    let bad_archive = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/system-templates/preview")
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header(header::CONTENT_TYPE, "application/json")
                .body(Body::from(
                    json!({"archive_base64":"not a ZIP"}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(bad_archive.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn translation_only_templates_export_update_and_preserve_user_edits_and_deletions() {
    let (state, _) = test_api_state_with_database_url().await;
    // The lightweight state fixture omits production's official catalog bootstrap.
    control_plane::ports::I18nCatalogRepository::bootstrap_workspace_catalog_state(
        &state.store,
        state.bootstrap_workspace_id,
    )
    .await
    .unwrap();
    let app = crate::app_with_state_and_config(state, &test_config());
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let send = |method: &str, path: &str, body: Value| {
        let app = app.clone();
        let cookie = cookie.clone();
        let csrf = csrf.clone();
        let method = method.to_owned();
        let path = path.to_owned();
        async move {
            let response = app
                .oneshot(
                    Request::builder()
                        .method(method.as_str())
                        .uri(path)
                        .header("cookie", cookie)
                        .header("x-csrf-token", csrf)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let payload: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                    .unwrap();
            assert_eq!(status, StatusCode::OK, "{payload}");
            payload["data"].clone()
        }
    };
    let key = "Template route fixture title";
    let mut package = json!({
        "schema_version":"1flowbase.portable-template/v2",
        "pages":[],"applications":[],"data_models":[],"plugins":[],
        "i18n_entries":[{"key":key,"locale":"zh_Hans","translation":"初始"}]
    });
    let preview = send(
        "POST",
        "/api/console/settings/system-templates/preview",
        package.clone(),
    )
    .await;
    assert_eq!(preview["valid"], true, "{preview}");
    assert!(preview["effects"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "i18n_entry" && e["action"] == "create"));
    let installed = send(
        "POST",
        "/api/console/settings/system-templates/install",
        package.clone(),
    )
    .await;
    assert_eq!(installed["complete"], true, "{installed}");
    let catalog = send(
        "GET",
        "/api/console/settings/system-templates/catalog",
        json!({}),
    )
    .await;
    assert!(catalog["i18n_entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["key"] == key));
    let exported = send(
        "POST",
        "/api/console/settings/system-templates/export",
        json!({"i18n_keys":[key]}),
    )
    .await;
    assert_eq!(exported["schema_version"], "1flowbase.portable-template/v2");
    assert_eq!(exported["i18n_entries"], package["i18n_entries"]);
    assert_eq!(exported["pages"], json!([]));
    package["i18n_entries"][0]["translation"] = json!("更新");
    let updated = send(
        "POST",
        "/api/console/settings/system-templates/install",
        package.clone(),
    )
    .await;
    assert_eq!(updated["complete"], true, "{updated}");
    assert!(updated["updated"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "i18n_entry"));
    let encoded_key: String = url::form_urlencoded::byte_serialize(key.as_bytes()).collect();
    let detail_path =
        format!("/api/console/settings/i18n/entries/detail?key={encoded_key}&locale=zh_Hans");
    let detail = send("GET", &detail_path, json!({})).await;
    assert_eq!(detail["custom_translation"], "更新");
    let edit = send("PUT", "/api/console/settings/i18n/custom-translations", json!({
        "key":key,"locale":"zh_Hans","translation":"用户改动","expected_revision":detail["revision"]
    })).await;
    package["i18n_entries"][0]["translation"] = json!("新版默认");
    let skipped = send(
        "POST",
        "/api/console/settings/system-templates/install",
        package.clone(),
    )
    .await;
    assert_eq!(skipped["complete"], true, "{skipped}");
    assert!(skipped["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "i18n_entry"));
    let detail = send("GET", &detail_path, json!({})).await;
    assert_eq!(detail["custom_translation"], "用户改动");
    send(
        "DELETE",
        "/api/console/settings/i18n/custom-keys",
        json!({"key":key,"expected_revision":edit["revision"]}),
    )
    .await;
    let deleted = send(
        "POST",
        "/api/console/settings/system-templates/install",
        package,
    )
    .await;
    assert_eq!(deleted["complete"], true, "{deleted}");
    assert!(deleted["skipped"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["kind"] == "i18n_entry"));
    let catalog = send(
        "GET",
        "/api/console/settings/system-templates/catalog",
        json!({}),
    )
    .await;
    assert!(!catalog["i18n_entries"]
        .as_array()
        .unwrap()
        .iter()
        .any(|e| e["key"] == key));
}

#[tokio::test]
async fn portable_template_preview_and_install_bind_mcp_to_the_compatible_local_model() {
    let (state, _) = test_api_state_with_database_url().await;
    let app = crate::app_with_state_and_config(state, &test_config());
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let send = |method: &'static str, path: &'static str, body: Value| {
        let app = app.clone();
        let cookie = cookie.clone();
        let csrf = csrf.clone();
        async move {
            let response = app
                .oneshot(
                    Request::builder()
                        .method(method)
                        .uri(path)
                        .header("cookie", cookie)
                        .header("x-csrf-token", csrf)
                        .header(header::CONTENT_TYPE, "application/json")
                        .body(Body::from(body.to_string()))
                        .unwrap(),
                )
                .await
                .unwrap();
            let status = response.status();
            let body: Value =
                serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                    .unwrap();
            assert!(status.is_success(), "{status}: {body}");
            body["data"].clone()
        }
    };
    let definition = json!({"scope_kind":"workspace", "template_provider":"core",
        "template_code":"general", "template_version":"v1", "code":"local_orders",
        "title":"Local orders", "status":"published"});
    let local = send(
        "POST",
        "/api/console/settings/data-models/model-definitions",
        definition.clone(),
    )
    .await;
    let target_id = local["id"].as_str().unwrap();
    let source_id = uuid::Uuid::new_v4().to_string();
    let mut source = definition;
    source["id"] = json!(source_id);
    source["builtin"] = json!(false);
    source["fields"] = json!([]);
    let package = json!({"schema_version":"1flowbase.portable-template/v1",
        "pages":[], "applications":[], "plugins":[], "data_models":[source],
        "mcp_bundle": {
            "manifest":{"schema_version":"1flowbase.mcp.bundle/v2", "organization":"test",
                "bundle_id":"local-model", "bundle_version":"1.0.0", "locale":"en_US", "minimum_host_version":"0.0.0",
                "exported_from_system_version":"0.0.0", "exported_at":"2026-10-10T00:00:00Z", "files":[]},
            "connections":[], "instances":[], "tools":[{
                "tool_id":"list_local_orders", "name":"List orders", "short_description":"List orders", "full_description":"List local orders",
                "execution_target":{"kind":"interface_wrapper","interface_id":format!("data_model__{source_id}__list_records")},
                "parameter_schema_snapshot":{}, "result_schema_snapshot":{}, "input_mapping":{}, "output_mapping":{},
                "risk_level_snapshot":"low", "status":"enabled"
            }]
        }
    });
    let preview = send(
        "POST",
        "/api/console/settings/system-templates/preview",
        package.clone(),
    )
    .await;
    assert_eq!(preview["valid"], true, "{preview}");
    let installed = send(
        "POST",
        "/api/console/settings/system-templates/install",
        package,
    )
    .await;
    assert_eq!(installed["complete"], true, "{installed}");
    assert_eq!(installed["id_map"][&source_id], target_id);
    let tool = send(
        "GET",
        "/api/console/mcp/tools/list_local_orders",
        Value::Null,
    )
    .await;
    assert_eq!(
        tool["execution_target"]["interface_id"],
        format!("data_model__{target_id}__list_records")
    );
}
