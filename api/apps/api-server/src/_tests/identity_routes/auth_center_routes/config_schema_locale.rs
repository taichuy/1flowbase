use super::*;
use std::sync::Arc;

#[tokio::test]
async fn provider_config_copy_uses_request_locale_without_replacing_the_instance_schema() {
    let (mut state, _) = test_api_state_with_database_url().await;
    let provider = serde_json::from_value(json!({
        "auth_type":"example/external", "display_name":"External", "contribution_id":"example.auth",
        "default_public_ui_block":"form", "public_variable_keys":[], "config_schema":[
            {"key":"redirect", "label":"Callback URL", "type":"string", "description":"Copy this URL to the provider."},
            {"key":"legacy", "label":"旧版标签", "type":"string"},
            {"key":"new_field", "label":"New field", "type":"string"}
        ]
    })).unwrap();
    let registry = state
        .authenticator_registry
        .with_managed_definitions(&[provider])
        .unwrap();
    Arc::get_mut(&mut state).unwrap().authenticator_registry = Arc::new(registry);
    for (source, translation) in [
        ("Callback URL", "回调地址"),
        ("Copy this URL to the provider.", "请复制到提供方。"),
        ("Authenticator title", "认证器标题"),
    ] {
        seed_authentication_translation(&state, source, translation).await;
    }
    let id = Uuid::now_v7();
    let record = LoginEntryRecord {
        id,
        connection_id: id,
        auth_type: "example/external".into(),
        title: "Staff SSO".into(),
        enabled: false,
        is_builtin: false,
        sort_order: 10,
        public_ui_block: "form".into(),
        options: json!({"description":"Staff only", "config_form_schema":[
            {"key":"redirect", "type":"string", "label":"原回调", "description":"原说明", "read_only":true, "value_template":"{{origin}}/{{id}}"},
            {"key":"legacy", "type":"string", "label":"旧版标签"},
            {"key":"retired", "type":"string", "label":"历史配置"}
        ]}),
    };
    state.store.upsert_login_entry(&record).await.unwrap();
    let app = crate::app_with_state(state);
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    for (overview, locale, label, help, title_label) in [
        (
            true,
            "zh-Hans",
            "回调地址",
            "请复制到提供方。",
            "认证器标题",
        ),
        (
            false,
            "zh-Hans",
            "回调地址",
            "请复制到提供方。",
            "认证器标题",
        ),
        (
            true,
            "en-US",
            "Callback URL",
            "Copy this URL to the provider.",
            "Authenticator title",
        ),
    ] {
        let request = if overview {
            Request::builder().uri("/api/console/settings/auth-center/overview")
        } else {
            Request::builder()
                .method("PUT")
                .uri(format!(
                    "/api/console/settings/auth-center/login-entries/{id}/enabled"
                ))
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
        };
        let response = app
            .clone()
            .oneshot(
                request
                    .header("cookie", &cookie)
                    .header("x-1flowbase-locale", locale)
                    .body(if overview {
                        Body::empty()
                    } else {
                        Body::from(json!({"enabled":false}).to_string())
                    })
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let payload: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        let row = if overview {
            payload["data"]["login_entries"]
                .as_array()
                .unwrap()
                .iter()
                .find(|r| r["id"] == id.to_string())
                .unwrap()
        } else {
            &payload["data"]
        };
        let fields = row["config_schema"].as_array().unwrap();
        assert_eq!(
            fields
                .iter()
                .map(|f| f["key"].as_str().unwrap())
                .collect::<Vec<_>>(),
            [
                "title",
                "description",
                "enabled",
                "redirect",
                "legacy",
                "retired"
            ]
        );
        assert_eq!(
            fields[3],
            json!({"key":"redirect", "type":"string", "label":label, "description":help, "read_only":true, "value_template":"{{origin}}/{{id}}"})
        );
        assert_eq!(fields[0]["label"], title_label);
        assert_eq!(fields[4]["label"], "旧版标签");
        assert_eq!(fields[5]["label"], "历史配置");
        assert_eq!(row["title"], "Staff SSO");
        assert_eq!(row["config_values"]["description"], "Staff only");
    }
}
