use super::*;
use control_plane::ports::{RoleApplicationScopeItem, RoleApplicationScopeView};
use domain::{ApplicationType, RoleApplicationScopeMode, WorkflowTriggerType};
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
    };
    assert!(!affects_event_subscriptions(&read));
    assert_eq!(
        read.project_document_input(&operation("GET", "roles.application_scope.view"))
            .unwrap(),
        json!({"path":{"id":"viewer"}})
    );

    let ids = (1..=40).map(Uuid::from_u128).collect::<Vec<_>>();
    let body = json!({"mode":"allowlist", "application_ids":ids});
    let write = RoleAccessInput::ReplaceRoleApplicationScope {
        role_code: "viewer".into(),
        body: serde_json::from_value(body.clone()).unwrap(),
    };
    assert!(affects_event_subscriptions(&write));
    assert_eq!(
        write
            .project_document_input(&operation("PUT", "roles.application_scope.replace"))
            .unwrap(),
        json!({"path":{"id":"viewer"},"body":body})
    );
    assert_eq!(
        write.project_for_managed_hook().unwrap()["body"]["application_ids"],
        json!({"item_count":40})
    );
    for malformed in [
        json!({"mode":"Allowlist","application_ids":[]}),
        json!({"mode":"allowlist"}),
        json!({"mode":"allowlist","application_ids":["not-a-uuid"]}),
        json!({"mode":"allowlist","application_ids":[],"workspace_id":Uuid::nil()}),
    ] {
        assert!(serde_json::from_value::<ReplaceRoleApplicationScopeBody>(malformed).is_err());
    }
}

#[test]
fn application_scope_output_preserves_ids_and_application_details_without_enum_or_hook_wrappers() {
    let (flow, workflow) = (Uuid::from_u128(9), Uuid::from_u128(3));
    let view = RoleApplicationScopeView {
        role_code: "viewer".into(),
        mode: RoleApplicationScopeMode::Allowlist,
        application_ids: vec![flow, workflow],
        applications: vec![
            RoleApplicationScopeItem {
                id: flow,
                name: "Agent".into(),
                description: "Agent flow".into(),
                application_type: ApplicationType::AgentFlow,
                workflow_trigger_type: None,
            },
            RoleApplicationScopeItem {
                id: workflow,
                name: "Events".into(),
                description: "Event workflow".into(),
                application_type: ApplicationType::Workflow,
                workflow_trigger_type: Some(WorkflowTriggerType::Event),
            },
        ],
    };
    let expected = json!({"role_code":"viewer","mode":"allowlist","application_ids":[flow,workflow],"applications":[
        {"id":flow,"name":"Agent","description":"Agent flow","application_type":"agent_flow","workflow_trigger_type":null},
        {"id":workflow,"name":"Events","description":"Event workflow","application_type":"workflow","workflow_trigger_type":"event"}
    ]});
    let output = RoleAccessOutput::RoleApplicationScope(view.into());
    for (method, id) in [
        ("GET", "roles.application_scope.view"),
        ("PUT", "roles.application_scope.replace"),
    ] {
        assert_eq!(
            output
                .project_document_output(&operation(method, id))
                .unwrap(),
            expected
        );
    }
    let hook = output.project_for_managed_hook().unwrap();
    assert_eq!(hook["0"]["applications"], json!({"item_count":2}));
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
        let [role] = op["parameters"].as_array().unwrap().as_slice() else {
            panic!("{id} must take exactly one path parameter");
        };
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
        assert_eq!(
            op["responses"]["200"]["content"]["application/json"]["schema"]["$ref"],
            "#/components/schemas/RoleApplicationScopeResponse"
        );
    }
    let schema = |s| serde_json::to_value(s).unwrap();
    for (s, fields) in [
        (
            ReplaceRoleApplicationScopeBody::schema(),
            &["mode", "application_ids"][..],
        ),
        (
            RoleApplicationScopeResponse::schema(),
            &["role_code", "mode", "application_ids", "applications"][..],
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
        assert_eq!(
            wire["properties"]["mode"]["enum"],
            json!(["unrestricted", "allowlist"])
        );
    }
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
