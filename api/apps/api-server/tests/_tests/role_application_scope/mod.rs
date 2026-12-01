mod fixture;
mod key_only;
mod logs;

use std::collections::BTreeSet;

use api_server::test_support::support::seed_workspace;
use axum::http::{Method, StatusCode};
use control_plane::ports::{CreateWorkspaceRoleInput, RoleRepository};
use domain::{ApplicationType, RoleApplicationScopeMode};
use fixture::{request, scope_body, scope_path, Fixture, Session};
use serde_json::{json, Value};
use uuid::Uuid;

const TARGET: &str = "scope_subject";

fn empty_view(role: &str, mode: &str) -> Value {
    json!({"data":{"role_code":role, "mode":mode, "application_ids":[], "applications":[]}, "meta":null})
}

#[tokio::test]
async fn settings_scope_round_trip_deduplicates_and_rejects_invalid_replacements_atomically() {
    let f = Fixture::new().await;
    f.role(TARGET).await;
    let workspace = f.state.bootstrap_workspace_id;
    let other = seed_workspace(&f.database_url, "Other scope workspace").await;
    let a = f
        .application(workspace, ApplicationType::AgentFlow, "Alpha")
        .await;
    let b = f
        .application(workspace, ApplicationType::AgentLogs, "Beta")
        .await;
    let foreign = f
        .application(other, ApplicationType::AgentFlow, "Other workspace app")
        .await;
    let path = scope_path(TARGET);
    let root = Some(&f.root);
    let get = || request(&f.app, Method::GET, &path, root, None, StatusCode::OK);
    let put = |body, status| request(&f.app, Method::PUT, &path, root, Some(body), status);

    let initial = get().await;
    assert_eq!(initial["data"]["role_code"], TARGET);
    assert_eq!(initial["data"]["mode"], "unrestricted");
    assert_eq!(initial["data"]["application_ids"], json!([]));
    assert_eq!(initial["data"]["applications"].as_array().unwrap().len(), 2);
    let saved_envelope = put(scope_body("allowlist", &[b, a, b]), StatusCode::OK).await;
    assert_eq!(saved_envelope["meta"], Value::Null);
    let saved = &saved_envelope["data"];
    let fields: BTreeSet<_> = saved
        .as_object()
        .expect("scope DTO is a JSON object")
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(
        fields,
        BTreeSet::from(["role_code", "mode", "application_ids", "applications"]),
        "scope GET/PUT return exact RoleApplicationScopeResponse inside ApiSuccess data envelope"
    );
    assert_eq!(saved["role_code"], TARGET);
    assert_eq!(saved["mode"], "allowlist");
    let mut saved_ids: Vec<Uuid> =
        serde_json::from_value(saved["application_ids"].clone()).unwrap();
    saved_ids.sort_unstable();
    let mut expected = [a, b];
    expected.sort_unstable();
    assert_eq!(saved_ids, expected);
    let summaries = saved["applications"].as_array().unwrap();
    assert_eq!(summaries.len(), 2);
    for (id, name, kind) in [(a, "Alpha", "agent_flow"), (b, "Beta", "agent_logs")] {
        let item = json!({
            "id": id, "name": name, "description": format!("{name} description"),
            "application_type": kind, "workflow_trigger_type": null
        });
        assert!(summaries.contains(&item), "missing summary {item}: {saved}");
    }
    assert_eq!(get().await, saved_envelope);

    // A partly valid request must not replace the old set, even for unrestricted mode.
    for (mode, invalid) in [
        ("allowlist", Uuid::now_v7()),
        ("allowlist", foreign),
        ("unrestricted", foreign),
    ] {
        let error = put(scope_body(mode, &[a, invalid]), StatusCode::BAD_REQUEST).await;
        assert_eq!(error["code"], "application_ids");
        assert_eq!(get().await, saved_envelope);
    }
    for malformed in [
        scope_body("not_a_mode", &[]),
        json!({"mode":"allowlist", "application_ids":["not-a-uuid"]}),
    ] {
        put(malformed, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    assert_eq!(get().await, saved_envelope);

    // A workspace role can be non-editable without having the special system code "root".
    let locked =
        sqlx::query("update roles set is_editable = false where workspace_id = $1 and code = $2")
            .bind(workspace)
            .bind(TARGET)
            .execute(f.state.store.pool())
            .await
            .unwrap();
    assert_eq!(locked.rows_affected(), 1);
    put(scope_body("unrestricted", &[]), StatusCode::FORBIDDEN).await;
    assert_eq!(get().await, saved_envelope);
    let durable = f
        .state
        .store
        .get_role_application_scope(workspace, TARGET)
        .await
        .unwrap();
    assert_eq!(durable.mode, RoleApplicationScopeMode::Allowlist);
    assert_eq!(durable.application_ids.len(), 2);
    assert!(durable.application_ids.contains(&a) && durable.application_ids.contains(&b));
    request(
        &f.app,
        Method::PUT,
        &scope_path("root"),
        root,
        Some(scope_body("allowlist", &[a])),
        StatusCode::FORBIDDEN,
    )
    .await;
    // A real role code in the other workspace is indistinguishable from a missing code here.
    let foreign_role = "other_workspace_only";
    f.state
        .store
        .create_team_role(&CreateWorkspaceRoleInput {
            actor_user_id: f.root_id,
            workspace_id: other,
            code: foreign_role.into(),
            name: foreign_role.into(),
            introduction: String::new(),
            auto_grant_new_permissions: false,
            is_default_member_role: false,
        })
        .await
        .unwrap();
    for role in [foreign_role, "no_such_role"] {
        let path = scope_path(role);
        request(
            &f.app,
            Method::GET,
            &path,
            root,
            None,
            StatusCode::NOT_FOUND,
        )
        .await;
        request(
            &f.app,
            Method::PUT,
            &path,
            root,
            Some(scope_body("allowlist", &[])),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    assert_eq!(
        f.state
            .store
            .get_role_application_scope(other, foreign_role)
            .await
            .unwrap()
            .mode,
        RoleApplicationScopeMode::Unrestricted
    );
}

#[tokio::test]
async fn settings_scope_get_and_put_require_their_own_operations_and_a_valid_session() {
    let f = Fixture::new().await;
    f.role(TARGET).await;
    f.role("scope_manager").await;
    let manager = f.member("scope-manager", "scope_manager").await;
    let path = scope_path(TARGET);
    let body = || scope_body("allowlist", &[]);
    for (method, input) in [(Method::GET, None), (Method::PUT, Some(body()))] {
        request(
            &f.app,
            method.clone(),
            &path,
            None,
            input.clone(),
            StatusCode::UNAUTHORIZED,
        )
        .await;
        request(
            &f.app,
            method,
            &path,
            Some(&manager),
            input,
            StatusCode::FORBIDDEN,
        )
        .await;
    }
    let bad_csrf = Session {
        cookie: f.root.cookie.clone(),
        csrf: "not-the-session-token".into(),
    };
    let error = request(
        &f.app,
        Method::PUT,
        &path,
        Some(&bad_csrf),
        Some(body()),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(error["code"], "csrf_mismatch");

    let operation = |id: &str| json!([{"kind":"simple","operation_id":id,"enabled":true}]);
    f.policy(
        "scope_manager",
        "system.roles",
        operation("roles.application_scope.view"),
    )
    .await;
    let view = request(
        &f.app,
        Method::GET,
        &path,
        Some(&manager),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(view, empty_view(TARGET, "unrestricted"));
    request(
        &f.app,
        Method::PUT,
        &path,
        Some(&manager),
        Some(body()),
        StatusCode::FORBIDDEN,
    )
    .await;

    f.policy(
        "scope_manager",
        "system.roles",
        operation("roles.application_scope.replace"),
    )
    .await;
    request(
        &f.app,
        Method::GET,
        &path,
        Some(&manager),
        None,
        StatusCode::FORBIDDEN,
    )
    .await;
    let saved = request(
        &f.app,
        Method::PUT,
        &path,
        Some(&manager),
        Some(body()),
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        saved,
        empty_view(TARGET, "allowlist"),
        "PUT must not also require the view grant"
    );
    let persisted = request(
        &f.app,
        Method::GET,
        &path,
        Some(&f.root),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(persisted, saved);
}
