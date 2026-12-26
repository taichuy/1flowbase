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
    let leaf = |kind: &str, ty: &str, trigger: Option<&str>, label: &str| json!({"key":kind,"kind":kind,"application_type":ty,"workflow_trigger_type":trigger,"label":label,"children":[]});
    let tree = json!([
        leaf("agent_flow", "agent_flow", None, "LLM Gateway"),
        leaf(
            "workflow_schedule",
            "workflow",
            Some("schedule"),
            "Scheduled Task"
        ),
        leaf("workflow_event", "workflow", Some("event"), "Event Trigger"),
        leaf(
            "workflow_extension",
            "workflow",
            Some("extension"),
            "API Extension"
        ),
        leaf("agent_logs", "agent_logs", None, "Log Collection")
    ]);
    let rules: Vec<_> = domain::ApplicationKind::ALL.into_iter().map(|k| json!({"kind":k,"mode":if k==domain::ApplicationKind::AgentFlow {mode} else {"unrestricted"},"include_shared":false,"application_ids":[]})).collect();
    json!({"data":{"role_code":role,"kind_tree":tree,"rules":rules},"meta":null})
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
    assert_eq!(initial["data"]["rules"][0]["mode"], "unrestricted");
    assert_eq!(initial["data"]["rules"][0]["application_ids"], json!([]));
    assert_eq!(initial, empty_view(TARGET, "unrestricted"));
    let saved_envelope = put(json!({"rules":[{"kind":"agent_logs","mode":"own_plus_allowlist","application_ids":[b,b]},{"kind":"agent_flow","mode":"allowlist","application_ids":[a]}]}), StatusCode::OK).await;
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
        BTreeSet::from(["role_code", "kind_tree", "rules"]),
        "scope GET/PUT return exact RoleApplicationScopeResponse inside ApiSuccess data envelope"
    );
    assert_eq!(saved["role_code"], TARGET);
    let mut expected = empty_view(TARGET, "allowlist")["data"]["rules"].clone();
    expected[0]["application_ids"] = json!([a]);
    expected[4] = json!({"kind":"agent_logs","include_shared":false,"mode":"own_plus_allowlist","application_ids":[b]});
    assert_eq!(saved["rules"], expected);
    for (id, name, kind) in [(a, "Alpha", "agent_flow"), (b, "Beta", "agent_logs")] {
        let page = fixture::page(&f, TARGET, kind).await;
        let mut items = page["data"]["items"].as_array().unwrap().clone();
        assert_eq!(items.len(), 1);
        let item = items[0].as_object_mut().unwrap();
        let updated_at = item.remove("updated_at").unwrap();
        time::OffsetDateTime::parse(
            updated_at.as_str().unwrap(),
            &time::format_description::well_known::Rfc3339,
        )
        .unwrap();
        assert_eq!(
            items[0],
            json!({"id":id,"name":name,"description":format!("{name} description"),"kind":kind,"application_type":kind,"workflow_trigger_type":null,"api_enabled":kind=="agent_logs","extension_method":null,"extension_slug":null,"selected":true,"shared":false})
        );
    }
    assert_eq!(get().await, saved_envelope);

    // A partly valid request must not replace the old set, even for unrestricted mode.
    for (mode, invalid) in [
        ("allowlist", Uuid::now_v7()),
        ("allowlist", foreign),
        ("allowlist", b),
        ("unrestricted", b),
        ("unrestricted", foreign),
    ] {
        let error = put(
            scope_body("agent_flow", mode, &[a, invalid]),
            StatusCode::BAD_REQUEST,
        )
        .await;
        assert_eq!(error["code"], "application_ids");
        assert_eq!(get().await, saved_envelope);
    }
    for malformed in [
        scope_body("agent_flow", "not_a_mode", &[]),
        scope_body("not_a_kind", "allowlist", &[]),
        json!({"mode":"allowlist", "application_ids":["not-a-uuid"]}),
    ] {
        put(malformed, StatusCode::UNPROCESSABLE_ENTITY).await;
    }
    assert_eq!(get().await, saved_envelope);

    let duplicate=put(json!({"rules":[{"kind":"agent_flow","mode":"allowlist","application_ids":[]},{"kind":"agent_flow","mode":"unrestricted","application_ids":[]}]}), StatusCode::BAD_REQUEST).await;
    assert_eq!(duplicate["code"], "kind");
    assert_eq!(get().await, saved_envelope);
    let localized_path = format!("{path}?locale=zh_Hans");
    for method in [Method::PUT, Method::GET] {
        let body = (method == Method::PUT).then(|| json!({"rules":saved["rules"]}));
        let localized = request(&f.app, method, &localized_path, root, body, StatusCode::OK).await;
        assert_eq!(localized["data"]["kind_tree"][0]["label"], "LLM 网关");
        assert_eq!(localized["data"]["rules"], saved["rules"]);
    }
    // A workspace role can be non-editable without having the special system code "root".
    let locked =
        sqlx::query("update roles set is_editable = false where workspace_id = $1 and code = $2")
            .bind(workspace)
            .bind(TARGET)
            .execute(f.state.store.pool())
            .await
            .unwrap();
    assert_eq!(locked.rows_affected(), 1);
    put(
        scope_body("agent_flow", "unrestricted", &[]),
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_eq!(get().await, saved_envelope);
    let durable = f
        .state
        .store
        .get_role_application_scope(workspace, TARGET, "en_US")
        .await
        .unwrap();
    assert_eq!(durable.rules[0].mode, RoleApplicationScopeMode::Allowlist);
    assert_eq!(durable.rules[0].application_ids, [a]);
    assert_eq!(durable.rules[4].application_ids, [b]);
    request(
        &f.app,
        Method::PUT,
        &scope_path("root"),
        root,
        Some(scope_body("agent_flow", "allowlist", &[a])),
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
            &format!("{path}/applications?kind=agent_flow"),
            root,
            None,
            StatusCode::NOT_FOUND,
        )
        .await;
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
            Some(scope_body("agent_flow", "allowlist", &[])),
            StatusCode::NOT_FOUND,
        )
        .await;
    }
    assert_eq!(
        f.state
            .store
            .get_role_application_scope(other, foreign_role, "en_US")
            .await
            .unwrap()
            .rules[0]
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
    let page_path = format!("{path}/applications?kind=agent_flow");
    for (session, status) in [
        (None, StatusCode::UNAUTHORIZED),
        (Some(&manager), StatusCode::FORBIDDEN),
    ] {
        request(&f.app, Method::GET, &page_path, session, None, status).await;
    }
    let body = || scope_body("agent_flow", "allowlist", &[]);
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
    let page = request(
        &f.app,
        Method::GET,
        &page_path,
        Some(&manager),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(
        page["data"],
        json!({"role_code": TARGET,"kind":"agent_flow","page":1,"page_size":10,"has_more":false,"items":[]})
    );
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
