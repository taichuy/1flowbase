use super::*;
use serde_json::json;
use uuid::Uuid;
use Step::{Each, Key};

#[test]
fn only_unambiguous_response_strings_produce_structural_paths() {
    let schema = json!({"type":"object", "properties":{
        "a.b": {"type":"array", "items":{"type":"object", "properties":{
            "*":{"type":["string","null"]}
        }}},
        "mixed":{"anyOf":[{"type":"string"},{"type":"number"}]},
        "opaque":true, "count":{"type":"integer"}, "open":{"type":"array"},
        "relation":{"type":"string","format":"uuid"}
    }, "additionalProperties":{"type":"string"}});
    assert_eq!(
        string_paths(&schema),
        vec![vec![Key("a.b".into()), Each, Key("*".into())]]
    );
    assert!(string_paths(&json!({"type":"string"})).is_empty());
}

#[test]
fn builtin_targets_use_logical_columns_and_unwrapped_response_paths() {
    let mut model = model_fixture();
    model.scope_kind = domain::DataModelScopeKind::System;
    model.scope_id = domain::SYSTEM_SCOPE_ID;
    model.protection.is_protected = true;
    model.code = "users".into();
    model.title = "Users".into();
    let mut email = writable_field(model.id, "email", domain::ModelFieldKind::String, false);
    email.physical_column_name = "private_column".into();
    email.is_system = true;
    email.is_writable = false;
    model.fields = vec![
        email,
        writable_field(model.id, "meta", domain::ModelFieldKind::Json, false),
    ];
    assert!(domain::builtin_contract_for_model(&model).is_some());
    let targets = model_targets(&model, Uuid::now_v7(), &DataModelTemplateCatalog::core());
    let table = targets
        .iter()
        .find(|t| t.target_kind == Kind::Table)
        .unwrap();
    assert_eq!(table.target_id, "users");
    assert_eq!(table.paths, vec![vec![Key("email".into())]]);
    let interface = |code: &str| {
        targets.iter().find(|t| {
            t.target_kind == Kind::Interface
                && t.target_id == crate::runtime_data_model_docs::operation_id(model.id, code)
        })
    };
    assert_eq!(interface("get_record").unwrap().paths, table.paths);
    assert_eq!(
        interface("list_records").unwrap().paths,
        vec![vec![Key("items".into()), Each, Key("email".into())]]
    );
    assert!(interface("delete_record").is_none());
}

#[test]
fn workspace_targets_do_not_inherit_repository_wildcard_scope() {
    let templates = DataModelTemplateCatalog::core();
    let mut model = model_fixture();
    model.scope_id = Uuid::now_v7();
    model.fields = vec![writable_field(
        model.id,
        "note",
        domain::ModelFieldKind::Text,
        true,
    )];
    assert!(model_targets(&model, Uuid::nil(), &templates).is_empty());
    assert!(model_targets(&model, model.scope_id, &templates)
        .iter()
        .any(|target| target.target_kind == Kind::Table
            && target.target_id == "orders"
            && target.paths == vec![vec![Key("note".into())]]));
    model.fields[0].availability_status = domain::MetadataAvailabilityStatus::Broken;
    assert!(model_targets(&model, model.scope_id, &templates).is_empty());
}

fn model_fixture() -> domain::ModelDefinitionRecord {
    domain::ModelDefinitionRecord {
        id: Uuid::nil(),
        scope_kind: domain::DataModelScopeKind::Workspace,
        scope_id: Uuid::nil(),
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_table_id: None,
        external_capability_snapshot: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        code: "orders".to_owned(),
        title: "Orders".to_owned(),
        description: None,
        physical_table_name: "rtm_workspace_orders".to_owned(),
        acl_namespace: "state_model.orders".to_owned(),
        audit_namespace: "audit.state_model.orders".to_owned(),
        fields: vec![],
        availability_status: domain::MetadataAvailabilityStatus::Available,
        status: domain::DataModelStatus::Published,
        protection: domain::DataModelProtection::default(),
    }
}

fn writable_field(
    model_id: Uuid,
    code: &str,
    field_kind: domain::ModelFieldKind,
    api_required: bool,
) -> domain::ModelFieldRecord {
    domain::ModelFieldRecord {
        id: Uuid::now_v7(),
        data_model_id: model_id,
        code: code.to_owned(),
        title: code.to_owned(),
        description: None,
        physical_column_name: code.to_owned(),
        external_field_key: None,
        field_kind,
        is_system: false,
        is_writable: true,
        is_required: api_required,
        api_required,
        is_unique: false,
        default_value: None,
        display_interface: None,
        display_options: json!({}),
        relation_target_model_id: None,
        relation_options: json!({}),
        sort_order: 0,
        availability_status: domain::MetadataAvailabilityStatus::Available,
    }
}

#[test]
fn workflow_targets_only_expose_synchronous_end_fields() {
    use control_plane::application_public_api::{
        mapping::{
            ApplicationApiMappingConfig, ApplicationApiMappingInput, ApplicationApiMappingOutput,
            WorkflowExtensionApiConfig, WorkflowExtensionHttpMethod,
        },
        publications::ApplicationPublicationVersionRecord,
    };
    use time::OffsetDateTime;
    let document = json!({"graph":{"nodes":[
        {"type":"workflow_start","id":"node-workflow-start","config":{"input_fields":[]}},
        {"type":"workflow_end","id":"end","outputs":[{"key":"answer","valueType":"string"},{"key":"unknown","valueType":"json"}]}
    ]}});
    let publication = ApplicationPublicationVersionRecord {
        id: Uuid::now_v7(),
        application_id: Uuid::now_v7(),
        workspace_id: Uuid::now_v7(),
        flow_id: Uuid::now_v7(),
        flow_version_id: Uuid::now_v7(),
        mapping_snapshot: ApplicationApiMappingConfig {
            input: ApplicationApiMappingInput {
                query_target: "node-workflow-start".into(),
                model_target: None,
                inputs_target: None,
                history_target: None,
                attachments_target: None,
            },
            output: ApplicationApiMappingOutput::default(),
            extension: Some(WorkflowExtensionApiConfig {
                invoke_role_codes: vec![],
                slug: "task-statistics".into(),
                method: WorkflowExtensionHttpMethod::Post,
                response_mode: WorkflowExtensionResponseMode::Sync,
            }),
        },
        extension_slug: Some("task-statistics".into()),
        compiled_plan_id: Uuid::now_v7(),
        version_sequence: 1,
        active: true,
        api_enabled: true,
        flow_schema_version: "1flowbase.flow/v2".into(),
        document_hash: "hash".into(),
        document_snapshot: document,
        runtime_profile_snapshot: json!({}),
        output_selector: json!({}),
        dependency_snapshot: Vec::new(),
        created_by: Uuid::now_v7(),
        created_at: OffsetDateTime::UNIX_EPOCH,
    };
    let mut op = PublishedWorkflowOperation::from_publication(publication).unwrap();
    op.parameter_schema = json!({"type":"object","properties":{"secret_input":{"type":"string"}}});
    let target = workflow_target(&op).unwrap();
    assert_eq!(target.target_id, op.interface_id);
    assert_eq!(target.paths, vec![vec![Key("answer".into())]]);
    op.response_mode = WorkflowExtensionResponseMode::Async;
    assert!(workflow_target(&op).is_none());
}
