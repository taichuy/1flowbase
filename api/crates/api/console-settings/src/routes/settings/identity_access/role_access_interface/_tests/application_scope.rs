use super::*;
use control_plane::ports::RoleApplicationScopeView;
use domain::{ApplicationKind, RoleApplicationScopeMode};
use roles::application_scope::{
    ReplaceRoleApplicationScopeBody, RoleApplicationScopeItemResponse, RoleApplicationScopeResponse,
};
use utoipa::PartialSchema;
use uuid::Uuid;

fn operation(method: &str, operation_id: &str) -> ApiOperationContext {
    ApiOperationContext {
        interface_id: operation_id.into(),
        method: method.into(),
        path: "/api/console/settings/roles/:id/application-scope".into(),
    }
}

#[test]
fn application_scope_inputs_preserve_the_wire_contract_and_only_writes_refresh_subscriptions() {
    let read = RoleAccessInput::GetRoleApplicationScope {
        role_code: "viewer".into(),
        query: Default::default(),
    };
    assert!(!affects_event_subscriptions(&read));
    assert_eq!(
        read.project_document_input(&operation("GET", "roles.application_scope.view"))
            .unwrap(),
        json!({"path":{"id":"viewer"}, "query":{}})
    );

    let page = RoleAccessInput::ListRoleApplicationScopeApplications {
        role_code: "viewer".into(),
        query: serde_json::from_value(
            json!({"kind":"agent_logs","selected_only":true,"include_shared":true}),
        )
        .unwrap(),
    };
    let mut op = operation(
        "GET",
        control_plane::role::ROLE_APPLICATION_SCOPE_APPLICATIONS_LIST,
    );
    op.path.push_str("/applications");
    assert!(!affects_event_subscriptions(&page));
    assert_eq!(
        page.project_document_input(&op).unwrap(),
        json!({"path":{"id":"viewer"},"query":{"kind":"agent_logs","selected_only":true,"include_shared":true}})
    );
    let ids = (1..=40).map(Uuid::from_u128).collect::<Vec<_>>();
    let body = json!({"rules":[{"kind":"agent_flow","mode":"own_plus_allowlist", "include_shared":true, "application_ids":ids}]});
    let write = RoleAccessInput::ReplaceRoleApplicationScope {
        role_code: "viewer".into(),
        query: serde_json::from_value(json!({"locale":"zh_Hans"})).unwrap(),
        body: serde_json::from_value(body.clone()).unwrap(),
    };
    assert!(affects_event_subscriptions(&write));
    assert_eq!(
        write
            .project_document_input(&operation("PUT", "roles.application_scope.replace"))
            .unwrap(),
        json!({"path":{"id":"viewer"},"query":{"locale":"zh_Hans"},"body":body})
    );
    assert_eq!(
        write.project_for_managed_hook().unwrap()["body"]["rules"],
        json!({"item_count":1})
    );
    for malformed in [
        json!({"rules":[{"kind":"workflow","mode":"allowlist","application_ids":[]}]}),
        json!({"mode":"allowlist"}),
        json!({"rules":[{"kind":"agent_flow","mode":"allowlist","application_ids":["not-a-uuid"]}]}),
        json!({"mode":"allowlist","application_ids":[],"workspace_id":Uuid::nil()}),
    ] {
        assert!(serde_json::from_value::<ReplaceRoleApplicationScopeBody>(malformed).is_err());
    }
}

#[test]
fn application_scope_output_projects_localized_tree_and_rules_without_application_rows() {
    let flow = Uuid::from_u128(9);
    let view = RoleApplicationScopeView {
        role_code: "viewer".into(),
        kind_tree: control_plane::ports::RoleApplicationScopeKind::for_locale("zh_Hans"),
        rules: vec![control_plane::ports::ReplaceRoleApplicationKindScopeRule {
            kind: ApplicationKind::AgentFlow,
            mode: RoleApplicationScopeMode::OwnPlusAllowlist,
            include_shared: true,
            application_ids: vec![flow],
        }],
    };
    let output = RoleAccessOutput::RoleApplicationScope(view.into());
    for (method, id) in [
        ("GET", "roles.application_scope.view"),
        ("PUT", "roles.application_scope.replace"),
    ] {
        let result = output
            .project_document_output(&operation(method, id))
            .unwrap();
        assert_eq!(result["role_code"], "viewer");
        assert_eq!(
            result["kind_tree"][0],
            json!({"key":"agent_flow","children":[],"kind":"agent_flow","label":"LLM 网关","application_type":"agent_flow","workflow_trigger_type":null})
        );
        assert_eq!(
            result["rules"],
            json!([{"kind":"agent_flow","mode":"own_plus_allowlist","include_shared":true,"application_ids":[flow]}])
        );
        assert_eq!(
            result["kind_tree"]
                .as_array()
                .unwrap()
                .iter()
                .map(|n| n["label"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["LLM 网关", "定时任务", "事件触发", "API 扩展", "日志采集"]
        );
        assert!(result.get("applications").is_none());
    }
    let hook = output.project_for_managed_hook().unwrap();
    assert_eq!(hook["0"]["kind_tree"], json!({"item_count":5}));
}

#[test]
fn application_scope_openapi_matches_the_role_catalog_and_wire_schemas() {
    let path = "/api/console/settings/roles/{id}/application-scope";
    let document = crate::openapi::console::paths_fragments()
        .into_iter()
        .map(|(_, doc)| serde_json::to_value(doc).unwrap())
        .find(|doc| doc["paths"].get(path).is_some())
        .expect("role settings OpenAPI path");
    for (method, id) in [
        ("get", "roles.application_scope.view"),
        ("put", "roles.application_scope.replace"),
    ] {
        let op = &document["paths"][path][method];
        assert_eq!(op["operationId"], id);
        let [role, locale] = op["parameters"].as_array().unwrap().as_slice() else {
            panic!("{id} must take a role path parameter and optional locale query");
        };
        assert_eq!(locale["in"], "query");
        assert_eq!(locale["name"], "locale");
        assert_ne!(locale["required"], true);
        assert_eq!(role["in"], "path");
        assert_eq!(role["name"], "id");
        assert_eq!(role["description"], "Role code");
        assert_eq!(role["required"], true);
        assert_eq!(role["schema"]["type"], "string");
        assert!(role["schema"].get("format").is_none(), "not a UUID");
        let (summary, description) = roles::application_scope::metadata(id).unwrap();
        assert_eq!(op["summary"], summary);
        assert_eq!(op["description"], description);
        for key in [summary, description] {
            domain::CatalogMessageIdentity::new(key).unwrap();
        }
        let reference = op["responses"]["200"]["content"]["application/json"]["schema"]["$ref"]
            .as_str()
            .unwrap();
        let envelope = document
            .pointer(reference.strip_prefix('#').unwrap())
            .unwrap();
        assert_eq!(
            envelope["properties"]["data"],
            document["components"]["schemas"]["RoleApplicationScopeResponse"],
            "{reference}: {envelope}"
        );
        assert!(envelope["required"]
            .as_array()
            .unwrap()
            .contains(&json!("meta")));
    }
    let schema = |s| serde_json::to_value(s).unwrap();
    for (s, fields) in [
        (ReplaceRoleApplicationScopeBody::schema(), &["rules"][..]),
        (
            RoleApplicationScopeResponse::schema(),
            &["role_code", "kind_tree", "rules"][..],
        ),
    ] {
        let wire = schema(s);
        let properties = wire["properties"].as_object().unwrap();
        let required = wire["required"].as_array().unwrap();
        assert_eq!(properties.len(), fields.len());
        assert_eq!(required.len(), fields.len());
        for &field in fields {
            assert!(properties.contains_key(field) && required.contains(&json!(field)));
        }
    }
    assert_eq!(
        schema(RoleApplicationScopeMode::schema())["enum"],
        json!(["unrestricted", "own_plus_allowlist", "allowlist"])
    );
    assert_eq!(
        schema(ApplicationKind::schema())["enum"],
        json!([
            "agent_flow",
            "workflow_extension",
            "workflow_schedule",
            "workflow_event",
            "agent_logs"
        ])
    );
    let item = schema(RoleApplicationScopeItemResponse::schema());
    assert_eq!(
        item["properties"]["application_type"]["enum"],
        json!(["agent_flow", "workflow", "agent_logs"])
    );
    assert_eq!(
        item["properties"]["workflow_trigger_type"]["enum"],
        json!(["extension", "schedule", "event", null])
    );
    assert!(item["required"]
        .as_array()
        .unwrap()
        .contains(&json!("workflow_trigger_type")));
}
