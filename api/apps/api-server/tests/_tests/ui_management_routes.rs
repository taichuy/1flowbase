use super::*;

const ROLE: &str = "ui_menu_limited";
const GROUP: &str = "system.ui-management";
const DESIGN_PERMISSION: &str = "frontstage.page.design";

#[tokio::test]
async fn readonly_console_grants_keep_system_reads_separate_from_writes() {
    let (state, config, database) = fixture_state().await;
    control_plane::ports::I18nCatalogRepository::bootstrap_workspace_catalog_state(
        &state.store,
        state.bootstrap_workspace_id,
    )
    .await
    .unwrap();
    let fixture = Fixture {
        app: app_with_state_and_config(state, &config),
        _database: database,
    };
    let app = &fixture.app;
    let (root, csrf) = login(app, "root", "change-me").await;
    create_member(app, &root, &csrf, "readonly-console", "temp-pass").await;
    let (cookie, _) = login(app, "readonly-console", "temp-pass").await;
    let (user_id, _) = session_identity(app, &cookie).await;
    let (status, payload) = json_request(app, "POST", "/api/console/settings/roles", &root, &csrf,
        json!({"code":"readonly_console", "name":"Read only", "introduction":"Explicit reads only"})).await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
    let groups = [
        ("settings_feature", "system.files", vec!["file_storages.list", "file_tables.list"]),
        ("settings_feature", "system.i18n-catalog", vec!["i18n_catalog.state.get", "i18n_catalog.entries.list", "i18n_catalog.entries.detail"]),
        ("settings_feature", "system.backups", vec!["system_backups.recovery.status"]),
        ("other", "other.plugins", vec!["plugin_list_tasks", "plugin_get_task"]),
    ].into_iter().map(|(kind, group_id, operations)| json!({
        "kind":kind,"group_id":group_id,"enabled":true,"strategy":"custom",
        "operations":operations.into_iter().map(|id| json!({"kind":"simple","operation_id":id,"enabled":true})).collect::<Vec<_>>()
    })).collect::<Vec<_>>();
    assert_eq!(
        json_request(
            app,
            "PUT",
            "/api/console/settings/roles/readonly_console/console-policy",
            &root,
            &csrf,
            json!({"groups":groups})
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        json_request(
            app,
            "PUT",
            &format!("/api/console/settings/members/{user_id}/roles"),
            &root,
            &csrf,
            json!({"role_codes":["readonly_console"]})
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    let (cookie, user_csrf) = login(app, "readonly-console", "temp-pass").await;
    for path in [
        "/api/console/settings/files/storages",
        "/api/console/settings/files/tables",
        "/api/console/settings/i18n/catalog",
        "/api/console/settings/i18n/entries",
        "/api/console/plugins/tasks",
    ] {
        let (root_status, _) = get(app, path, &root).await;
        let (status, payload) = get(app, path, &cookie).await;
        assert_eq!(root_status, StatusCode::OK, "root {path}");
        assert_eq!(status, StatusCode::OK, "{path}: {payload}");
        if path.ends_with("/tables") {
            for table in payload["data"].as_array().unwrap() {
                assert_eq!(
                    table["record_permissions"],
                    json!({"can_create":false,"can_update":false,"can_delete":false,"can_share":false})
                );
            }
        }
    }
    // No backup runtime is configured in this fixture. Both identities pass ACL and
    // reach the same unavailable runtime; root-only recovery mutation stays blocked.
    let path = "/api/console/settings/system-backups/recovery/status";
    assert_eq!(
        get(app, path, &cookie).await.0,
        get(app, path, &root).await.0
    );
    for (method, path, body) in [
        (
            "POST",
            "/api/console/settings/files/storages".to_owned(),
            json!({"code":"denied","title":"Denied","driver_type":"local","enabled":true,"is_default":false,"config_json":{},"rule_json":{}}),
        ),
        (
            "PUT",
            "/api/console/settings/i18n/custom-translations".to_owned(),
            json!({"key":"readonly.probe","locale":"en-US","translation":"Denied","expected_revision":0}),
        ),
        (
            "POST",
            format!(
                "/api/console/files/{}/records/{}/access-links",
                Uuid::now_v7(),
                Uuid::now_v7()
            ),
            json!({"expires_in_seconds":60}),
        ),
    ] {
        let (status, payload) = json_request(app, method, &path, &cookie, &user_csrf, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{path}: {payload}");
    }
    assert_console_access(app, &cookie, &user_csrf, &[(DESIGN_PERMISSION, false)]).await;
}

async fn ui_policy(
    app: &Router,
    cookie: &str,
    csrf: &str,
    enabled: bool,
    strategy: &str,
    operations: Value,
) {
    let (status, payload) = json_request(app, "PUT", &format!("/api/console/settings/roles/{ROLE}/console-policy"), cookie, csrf, json!({
        "groups": [{ "kind": "settings_feature", "group_id": GROUP, "enabled": enabled, "strategy": strategy, "operations": operations }]
    })).await;
    assert_eq!(status, StatusCode::NO_CONTENT, "{payload}");
}

async fn assert_console_access(app: &Router, cookie: &str, csrf: &str, expected: &[(&str, bool)]) {
    let codes = expected.iter().map(|&(code, _)| code).collect::<Vec<_>>();
    let (status, payload) = json_request(
        app,
        "POST",
        "/api/console/access/evaluate",
        cookie,
        csrf,
        json!({ "codes": codes }),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{payload}");
    for &(code, allowed) in expected {
        assert_eq!(
            payload["data"]["allowed"][code].as_bool(),
            Some(allowed),
            "{code}: {payload}"
        );
    }
}

#[tokio::test]
async fn ui_management_controls_menu_operations_and_design_visibility() {
    let fixture = fixture().await;
    let app = &fixture.app;
    let (root, root_csrf) = login(app, "root", "change-me").await;
    create_member(app, &root, &root_csrf, "ui-menu-member", "temp-pass").await;
    let (cookie, _) = login(app, "ui-menu-member", "temp-pass").await;
    let (user_id, workspace_id) = session_identity(app, &cookie).await;
    let (status, payload) = json_request(
        app,
        "POST",
        "/api/console/settings/roles",
        &root,
        &root_csrf,
        json!({ "code": ROLE, "name": ROLE, "introduction": "UI configuration test" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
    assert_eq!(
        json_request(
            app,
            "PUT",
            &format!("/api/console/settings/members/{user_id}/roles"),
            &root,
            &root_csrf,
            json!({ "role_codes": [ROLE] })
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    // Existing credentials cannot retain the previously selected role after rebinding.
    let (cookie, csrf) = login(app, "ui-menu-member", "temp-pass").await;
    assert_eq!(
        json_request(
            app,
            "PUT",
            &format!("/api/console/settings/roles/{ROLE}/permissions"),
            &root,
            &root_csrf,
            json!({ "permission_codes": ["frontstage.page.design"] })
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_console_access(app, &cookie, &csrf, &[(DESIGN_PERMISSION, false)]).await;
    ui_policy(
        app, &root, &root_csrf, true, "custom",
        json!([{ "kind": "simple", "operation_id": "ui_management.components.list", "enabled": true }]),
    ).await;
    // Viewing components must not enable page design or component creation.
    assert_console_access(
        app,
        &cookie,
        &csrf,
        &[
            (DESIGN_PERMISSION, false),
            ("ui_management.components.list", true),
            ("ui_management.components.create", false),
        ],
    )
    .await;
    let groups_path = "/api/console/frontstage/pages/groups";
    let pages_path = "/api/console/frontstage/pages";
    assert_eq!(
        json_request(
            app,
            "POST",
            groups_path,
            &cookie,
            &csrf,
            json!({ "title": "Denied" })
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );

    // Root can configure UI without any role policy; it supplies a page for the denied-operation checks.
    let (page_id, tab_id, _) = create_page(app, &root, &root_csrf, workspace_id).await;
    let page_path = format!("{pages_path}/{page_id}");
    let tab_path = format!("{page_path}/tabs/{tab_id}");
    let operations =
        json!([{ "kind": "simple", "operation_id": "frontstage.groups.create", "enabled": true }]);
    ui_policy(app, &root, &root_csrf, true, "custom", operations.clone()).await;
    // No legacy permission is needed once the UI-management operation is granted.
    assert_eq!(
        json_request(
            app,
            "PUT",
            &format!("/api/console/settings/roles/{ROLE}/permissions"),
            &root,
            &root_csrf,
            json!({ "permission_codes": [] })
        )
        .await
        .0,
        StatusCode::NO_CONTENT
    );
    assert_console_access(app, &cookie, &csrf, &[(DESIGN_PERMISSION, true)]).await;
    assert_eq!(
        json_request(
            app,
            "POST",
            groups_path,
            &cookie,
            &csrf,
            json!({ "title": "Allowed" })
        )
        .await
        .0,
        StatusCode::CREATED
    );
    for (method, path, body) in [
        (
            "POST",
            pages_path.to_string(),
            json!({ "title": "Denied page" }),
        ),
        (
            "PATCH",
            page_path.clone(),
            json!({ "title": "Denied rename" }),
        ),
        (
            "POST",
            format!("{page_path}/move"),
            json!({ "parent_id": null, "rank": "a" }),
        ),
        ("DELETE", page_path.clone(), json!({})),
        (
            "POST",
            format!("{page_path}/tabs"),
            json!({ "title": "Denied tab" }),
        ),
        (
            "PATCH",
            tab_path.clone(),
            json!({ "title": "Denied tab rename" }),
        ),
        ("DELETE", tab_path.clone(), json!({})),
        (
            "PUT",
            format!("{tab_path}/document"),
            json!({ "payload": { "version": 1 } }),
        ),
        // The action dispatcher must not bypass the document-save operation grant.
        (
            "POST",
            format!("{tab_path}/actions/dispatch"),
            json!({ "action_id": "frontstage.page_tab.document.save", "params": { "payload": { "version": 1 } } }),
        ),
    ] {
        let (status, payload) = json_request(app, method, &path, &cookie, &csrf, body).await;
        assert_eq!(status, StatusCode::FORBIDDEN, "{method} {path}: {payload}");
    }

    ui_policy(app, &root, &root_csrf, false, "custom", operations).await;
    assert_console_access(app, &cookie, &csrf, &[(DESIGN_PERMISSION, false)]).await;
    assert_eq!(
        json_request(
            app,
            "POST",
            groups_path,
            &cookie,
            &csrf,
            json!({ "title": "Revoked" })
        )
        .await
        .0,
        StatusCode::FORBIDDEN
    );
    assert_eq!(get(app, pages_path, &cookie).await.0, StatusCode::OK);
    let (status, saved) = get(
        app,
        &format!("/api/console/settings/roles/{ROLE}/console-policy"),
        &root,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{saved}");
    let saved_group = saved["data"]["groups"]
        .as_array()
        .unwrap()
        .iter()
        .find(|group| group["group_id"] == GROUP)
        .expect("saved UI-management policy");
    assert_eq!(saved_group["enabled"], false);
    assert_eq!(
        saved_group["operations"][0]["operation_id"],
        "frontstage.groups.create"
    );

    ui_policy(app, &root, &root_csrf, true, "full", json!([])).await;
    assert_console_access(app, &cookie, &csrf, &[(DESIGN_PERMISSION, true)]).await;
    let (status, payload) = json_request(
        app,
        "POST",
        pages_path,
        &cookie,
        &csrf,
        json!({ "title": "Full access" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
    assert_eq!(payload["data"]["page"]["show_title"], false);
    let page_id = payload["data"]["page"]["id"].as_str().unwrap();
    let tab_id = payload["data"]["default_tab"]["id"].as_str().unwrap();
    let page_path = format!("{pages_path}/{page_id}");
    assert_eq!(
        json_request(
            app,
            "PATCH",
            &page_path,
            &cookie,
            &csrf,
            json!({ "title": "Updated", "content_presentation": "tabs", "show_title": true })
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        json_request(
            app,
            "POST",
            &format!("{page_path}/move"),
            &cookie,
            &csrf,
            json!({ "parent_id": null, "rank": "a" })
        )
        .await
        .0,
        StatusCode::OK
    );
    let (status, payload) = json_request(
        app,
        "POST",
        &format!("{page_path}/tabs"),
        &cookie,
        &csrf,
        json!({ "title": "Extra tab", "route_segment": "extra" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
    let extra_tab_id = payload["data"]["id"].as_str().unwrap();
    let extra_tab_path = format!("{page_path}/tabs/{extra_tab_id}");
    assert_eq!(
        json_request(
            app,
            "PATCH",
            &extra_tab_path,
            &cookie,
            &csrf,
            json!({ "title": "Updated tab" })
        )
        .await
        .0,
        StatusCode::OK
    );
    let document_path = format!("{page_path}/tabs/{tab_id}/document");
    assert_eq!(
        json_request(
            app,
            "PUT",
            &document_path,
            &cookie,
            &csrf,
            json!({ "payload": { "version": 1 } })
        )
        .await
        .0,
        StatusCode::OK
    );
    assert_eq!(
        json_request(app, "DELETE", &extra_tab_path, &cookie, &csrf, json!({}))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
    assert_eq!(
        json_request(app, "DELETE", &page_path, &cookie, &csrf, json!({}))
            .await
            .0,
        StatusCode::NO_CONTENT
    );
}

#[test]
fn ui_management_owns_individual_menu_configuration_operations() {
    let snapshot =
        api_server::app_state::compile_core_console_operation_inventory_snapshot().unwrap();
    for id in [
        "frontstage.groups.create",
        "frontstage.pages.create",
        "frontstage.pages.update",
        "frontstage.pages.move",
        "frontstage.pages.delete",
        "frontstage.tabs.create",
        "frontstage.tabs.update",
        "frontstage.tabs.delete",
        "frontstage.tabs.document.save",
    ] {
        let entry = snapshot
            .compiled_inventory
            .operations
            .iter()
            .find(|entry| entry.operation_id == id)
            .unwrap();
        assert_eq!(
            entry.policy_group,
            access_control::ConsolePolicyGroup::SettingsFeature(GROUP.into())
        );
        assert_eq!(
            entry.authorization,
            access_control::ConsoleAuthorization::Simple
        );
        assert_eq!(entry.routes.len(), 1);
    }
}
