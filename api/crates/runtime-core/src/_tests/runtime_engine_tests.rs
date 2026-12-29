use domain::ActorContext;
use extension_contracts::data_source_contract::{
    DataSourceCreateRecordInput, DataSourceCreateRecordOutput, DataSourceDeleteRecordInput,
    DataSourceDeleteRecordOutput, DataSourceExecuteModelOperationInput, DataSourceGetRecordInput,
    DataSourceGetRecordOutput, DataSourceListRecordsInput, DataSourceListRecordsOutput,
    DataSourceUpdateRecordInput, DataSourceUpdateRecordOutput,
};
use runtime_core::runtime_acl::RuntimeScopeGrant;
use runtime_core::runtime_engine::{
    DataSourceRuntimeRecordBackend, RuntimeCreateInput, RuntimeDeleteInput, RuntimeEngine,
    RuntimeGetInput, RuntimeListInput, RuntimeModelError, RuntimeModelOperationInput,
    RuntimeSortInput, RuntimeUpdateInput,
};
use runtime_core::{model_metadata::ModelMetadata, resource_descriptor::ResourceDescriptor};
use serde_json::json;
use std::sync::{Arc, Mutex};
use uuid::Uuid;

fn scope_grant(model_id: Uuid, scope_id: Uuid) -> RuntimeScopeGrant {
    RuntimeScopeGrant {
        bootstrap_workspace_id: domain::DEFAULT_SCOPE_ID,
        data_model_id: model_id,
        scope_kind: domain::DataModelScopeKind::Workspace,
        scope_id,
        enabled: true,
        permission_profile: domain::ScopeDataModelPermissionProfile::ScopeAll,
    }
}

#[tokio::test]
async fn runtime_engine_runs_full_crud_against_repository_and_scope_context() {
    let engine = RuntimeEngine::for_tests();
    let root = ActorContext::root(Uuid::nil(), Uuid::nil(), "root");
    let grant = scope_grant(Uuid::nil(), Uuid::nil());
    let first = engine
        .create_record(RuntimeCreateInput {
            actor: root.clone(),
            model_code: "orders".into(),
            payload: json!({ "title": "A-001", "status": "draft" }),
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap();

    let created = engine
        .create_record(RuntimeCreateInput {
            actor: root.clone(),
            model_code: "orders".into(),
            payload: json!({ "title": "A-002", "status": "paid" }),
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap();

    let first_record_id = first["id"].as_str().unwrap().to_string();
    let record_id = created["id"].as_str().unwrap().to_string();

    let listed = engine
        .list_records(RuntimeListInput {
            cursor: None,
            actor: root.clone(),
            model_code: "orders".into(),
            filter: domain::ResourceFilterExpr::Field {
                field: "status".into(),
                operator: domain::ResourceFilterOperator::Eq,
                value: json!("paid"),
            },
            sorts: vec![RuntimeSortInput {
                field_code: "title".into(),
                direction: "desc".into(),
            }],
            expand_relations: vec![],
            page: 1,
            page_size: 20,
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap();
    assert_eq!(listed.items.len(), 1);
    assert_eq!(listed.items[0]["title"], json!("A-002"));

    let fetched = engine
        .get_record(RuntimeGetInput {
            actor: root.clone(),
            model_code: "orders".into(),
            record_id: first_record_id,
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap()
        .unwrap();
    assert_eq!(fetched["title"], json!("A-001"));

    let updated = engine
        .update_record(RuntimeUpdateInput {
            actor: root.clone(),
            model_code: "orders".into(),
            record_id: record_id.clone(),
            payload: json!({ "title": "A-002" }),
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap();
    assert_eq!(updated["title"], json!("A-002"));

    let deleted = engine
        .delete_record(RuntimeDeleteInput {
            actor: root,
            model_code: "orders".into(),
            record_id,
            scope_grant: Some(grant),
        })
        .await
        .unwrap();
    assert_eq!(deleted["deleted"], json!(true));
}

#[tokio::test]
async fn runtime_engine_rejects_record_writes_when_model_capability_is_read_only() {
    let mut metadata = status_model_metadata("application_run_log_summaries");
    metadata.record_capabilities = domain::DataModelRecordCapabilities::read_only();
    let model_id = metadata.model_id;
    let engine = RuntimeEngine::for_tests_with_models(vec![metadata]);
    let actor = ActorContext::root(Uuid::nil(), Uuid::nil(), "root");
    let grant = scope_grant(model_id, Uuid::nil());

    for error in [
        engine
            .create_record(RuntimeCreateInput {
                actor: actor.clone(),
                model_code: "application_run_log_summaries".into(),
                payload: json!({ "title": "blocked" }),
                scope_grant: Some(grant.clone()),
            })
            .await
            .unwrap_err(),
        engine
            .update_record(RuntimeUpdateInput {
                actor: actor.clone(),
                model_code: "application_run_log_summaries".into(),
                record_id: "record-1".into(),
                payload: json!({ "title": "blocked" }),
                scope_grant: Some(grant.clone()),
            })
            .await
            .unwrap_err(),
        engine
            .delete_record(RuntimeDeleteInput {
                actor,
                model_code: "application_run_log_summaries".into(),
                record_id: "record-1".into(),
                scope_grant: Some(grant),
            })
            .await
            .unwrap_err(),
    ] {
        assert!(matches!(
            error.downcast_ref::<RuntimeModelError>(),
            Some(RuntimeModelError::RecordActionNotAllowed { .. })
        ));
    }
}

#[tokio::test]
async fn runtime_engine_uses_fixed_system_scope_id_for_system_models() {
    let engine = RuntimeEngine::for_tests();
    let actor = ActorContext::root(Uuid::now_v7(), domain::DEFAULT_SCOPE_ID, "root");
    let model_code = "system_orders";
    let model_id = Uuid::now_v7();
    engine.registry().rebuild(vec![ModelMetadata {
        model_id,
        model_code: model_code.into(),
        status: domain::DataModelStatus::Published,
        scope_kind: domain::DataModelScopeKind::System,
        scope_id: domain::SYSTEM_SCOPE_ID,
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        physical_table_name: "rtm_system_demo_orders".into(),
        scope_column_name: "scope_id".into(),
        fields: vec![],
        record_capabilities: domain::DataModelRecordCapabilities::read_write(),
        resource: ResourceDescriptor::runtime_model(model_code, domain::DataModelScopeKind::System),
    }]);

    let grant = RuntimeScopeGrant {
        scope_kind: domain::DataModelScopeKind::System,
        ..scope_grant(model_id, domain::SYSTEM_SCOPE_ID)
    };
    let created = engine
        .create_record(RuntimeCreateInput {
            actor: actor.clone(),
            model_code: model_code.into(),
            payload: json!({ "title": "system-order" }),
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap();
    let record_id = created["id"].as_str().unwrap().to_string();

    // Read from the system scope, not the workspace that issued the write.
    let fetched = engine
        .get_record(RuntimeGetInput {
            actor: ActorContext::root(actor.user_id, domain::SYSTEM_SCOPE_ID, "root"),
            model_code: model_code.into(),
            record_id,
            scope_grant: Some(grant),
        })
        .await
        .unwrap()
        .unwrap();

    assert_eq!(fetched["title"], json!("system-order"));
}

#[tokio::test]
async fn runtime_engine_prefers_workspace_metadata_before_system_fallback() {
    let engine = RuntimeEngine::for_tests();
    let workspace_id = Uuid::now_v7();
    let actor = ActorContext::root(Uuid::now_v7(), workspace_id, "root");
    let model_code = "shared_orders";
    let workspace_metadata = ModelMetadata {
        model_id: Uuid::now_v7(),
        model_code: model_code.into(),
        status: domain::DataModelStatus::Published,
        scope_kind: domain::DataModelScopeKind::Workspace,
        scope_id: workspace_id,
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        physical_table_name: "rtm_workspace_demo_orders".into(),
        scope_column_name: "scope_id".into(),
        fields: vec![],
        record_capabilities: domain::DataModelRecordCapabilities::read_write(),
        resource: ResourceDescriptor::runtime_model(
            model_code,
            domain::DataModelScopeKind::Workspace,
        ),
    };
    let system_metadata = ModelMetadata {
        model_id: Uuid::now_v7(),
        model_code: model_code.into(),
        status: domain::DataModelStatus::Published,
        scope_kind: domain::DataModelScopeKind::System,
        scope_id: domain::SYSTEM_SCOPE_ID,
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        physical_table_name: "rtm_system_demo_orders".into(),
        scope_column_name: "scope_id".into(),
        fields: vec![],
        record_capabilities: domain::DataModelRecordCapabilities::read_write(),
        resource: ResourceDescriptor::runtime_model(model_code, domain::DataModelScopeKind::System),
    };
    engine
        .registry()
        .rebuild(vec![workspace_metadata.clone(), system_metadata]);
    let grant = scope_grant(workspace_metadata.model_id, workspace_id);

    engine
        .create_record(RuntimeCreateInput {
            actor: actor.clone(),
            model_code: model_code.into(),
            payload: json!({ "title": "workspace-order" }),
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap();

    engine.registry().rebuild(vec![workspace_metadata]);

    let listed = engine
        .list_records(RuntimeListInput {
            cursor: None,
            actor,
            model_code: model_code.into(),
            filter: domain::ResourceFilterExpr::All(vec![]),
            sorts: vec![],
            expand_relations: vec![],
            page: 1,
            page_size: 20,
            scope_grant: Some(grant),
        })
        .await
        .unwrap();

    assert_eq!(listed.total, Some(1));
    assert_eq!(listed.items[0]["title"], json!("workspace-order"));
}

#[tokio::test]
async fn draft_model_is_visible_in_metadata_but_blocked_from_crud() {
    let engine = runtime_engine_for_status(domain::DataModelStatus::Draft);
    let actor = ActorContext::root(Uuid::now_v7(), Uuid::nil(), "root");

    assert!(engine
        .registry()
        .get(
            domain::DataModelScopeKind::Workspace,
            Uuid::nil(),
            "status_orders"
        )
        .is_some());

    assert_crud_blocked_by_model_error(
        &engine,
        actor,
        RuntimeModelError::not_published("status_orders"),
    )
    .await;
}

#[tokio::test]
async fn disabled_model_returns_disabled_error() {
    let engine = runtime_engine_for_status(domain::DataModelStatus::Disabled);
    let actor = ActorContext::root(Uuid::now_v7(), Uuid::nil(), "root");

    assert_crud_blocked_by_model_error(
        &engine,
        actor,
        RuntimeModelError::disabled("status_orders"),
    )
    .await;
}

#[tokio::test]
async fn broken_model_returns_broken_error() {
    let engine = runtime_engine_for_status(domain::DataModelStatus::Broken);
    let actor = ActorContext::root(Uuid::now_v7(), Uuid::nil(), "root");

    assert_crud_blocked_by_model_error(&engine, actor, RuntimeModelError::broken("status_orders"))
        .await;
}

#[tokio::test]
async fn runtime_create_validates_api_required_fields_not_metadata_required() {
    let model_id = Uuid::now_v7();
    let engine = RuntimeEngine::for_tests_with_models(vec![ModelMetadata {
        model_id,
        model_code: "api_required_orders".into(),
        status: domain::DataModelStatus::Published,
        scope_kind: domain::DataModelScopeKind::Workspace,
        scope_id: Uuid::nil(),
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        physical_table_name: "rtm_workspace_api_required_orders".into(),
        scope_column_name: "scope_id".into(),
        fields: vec![
            domain::ModelFieldRecord {
                id: Uuid::now_v7(),
                data_model_id: model_id,
                code: "id".into(),
                title: "ID".into(),
                description: None,
                physical_column_name: "id".into(),
                external_field_key: Some("id".into()),
                field_kind: domain::ModelFieldKind::String,
                is_system: false,
                is_writable: true,
                is_required: true,
                api_required: true,
                is_unique: true,
                default_value: None,
                display_interface: None,
                display_options: json!({}),
                relation_target_model_id: None,
                relation_options: json!({}),
                sort_order: 0,
                availability_status: domain::MetadataAvailabilityStatus::Available,
            },
            domain::ModelFieldRecord {
                id: Uuid::now_v7(),
                data_model_id: model_id,
                code: "title".into(),
                title: "Title".into(),
                description: None,
                physical_column_name: "title".into(),
                external_field_key: None,
                field_kind: domain::ModelFieldKind::String,
                is_system: false,
                is_writable: true,
                is_required: true,
                api_required: false,
                is_unique: false,
                default_value: None,
                display_interface: None,
                display_options: json!({}),
                relation_target_model_id: None,
                relation_options: json!({}),
                sort_order: 1,
                availability_status: domain::MetadataAvailabilityStatus::Available,
            },
            domain::ModelFieldRecord {
                id: Uuid::now_v7(),
                data_model_id: model_id,
                code: "status".into(),
                title: "Status".into(),
                description: None,
                physical_column_name: "status".into(),
                external_field_key: None,
                field_kind: domain::ModelFieldKind::String,
                is_system: false,
                is_writable: true,
                is_required: false,
                api_required: true,
                is_unique: false,
                default_value: None,
                display_interface: None,
                display_options: json!({}),
                relation_target_model_id: None,
                relation_options: json!({}),
                sort_order: 2,
                availability_status: domain::MetadataAvailabilityStatus::Available,
            },
        ],
        record_capabilities: domain::DataModelRecordCapabilities::read_write(),
        resource: ResourceDescriptor::runtime_model(
            "api_required_orders",
            domain::DataModelScopeKind::Workspace,
        ),
    }]);
    let actor = ActorContext::root(Uuid::now_v7(), Uuid::nil(), "root");

    assert_model_error(
        engine
            .create_record(RuntimeCreateInput {
                actor: actor.clone(),
                model_code: "api_required_orders".into(),
                payload: json!({ "title": "A-001" }),
                scope_grant: Some(scope_grant(model_id, Uuid::nil())),
            })
            .await
            .unwrap_err(),
        RuntimeModelError::missing_create_required_fields("api_required_orders", vec!["status"]),
    );

    let system_field_error = engine
        .create_record(RuntimeCreateInput {
            actor: actor.clone(),
            model_code: "api_required_orders".into(),
            payload: json!({ "id": Uuid::now_v7(), "status": "draft" }),
            scope_grant: Some(scope_grant(model_id, Uuid::nil())),
        })
        .await
        .unwrap_err();
    assert!(
        system_field_error
            .to_string()
            .contains("runtime field is not writable: id"),
        "compiled system field must remain client non-writable: {system_field_error}"
    );

    let created = engine
        .create_record(RuntimeCreateInput {
            actor,
            model_code: "api_required_orders".into(),
            payload: json!({ "status": "draft" }),
            scope_grant: Some(scope_grant(model_id, Uuid::nil())),
        })
        .await
        .unwrap();

    assert_eq!(created["status"], json!("draft"));
}

#[tokio::test]
async fn runtime_create_and_update_reject_non_writable_system_payload_fields() {
    let model_id = Uuid::now_v7();
    let workspace_id = Uuid::nil();
    let metadata = ModelMetadata {
        model_id,
        model_code: "guarded_orders".into(),
        status: domain::DataModelStatus::Published,
        scope_kind: domain::DataModelScopeKind::Workspace,
        scope_id: workspace_id,
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        physical_table_name: "rtm_workspace_guarded_orders".into(),
        scope_column_name: "scope_id".into(),
        fields: vec![
            test_field(model_id, "id", domain::ModelFieldKind::String, true, false),
            test_field(
                model_id,
                "scope_id",
                domain::ModelFieldKind::ManyToOne,
                true,
                false,
            ),
            test_field(
                model_id,
                "created_by",
                domain::ModelFieldKind::String,
                true,
                false,
            ),
            test_field(
                model_id,
                "updated_by",
                domain::ModelFieldKind::String,
                true,
                false,
            ),
            test_field(
                model_id,
                "title",
                domain::ModelFieldKind::String,
                false,
                true,
            ),
        ],
        record_capabilities: domain::DataModelRecordCapabilities::read_write(),
        resource: ResourceDescriptor::runtime_model(
            "guarded_orders",
            domain::DataModelScopeKind::Workspace,
        ),
    };
    let engine = RuntimeEngine::for_tests_with_models(vec![metadata]);
    let actor = ActorContext::root(Uuid::now_v7(), workspace_id, "root");
    let grant = scope_grant(model_id, workspace_id);

    for field_code in [
        "id",
        "scope_id",
        "created_by",
        "updated_by",
        "created_at",
        "updated_at",
    ] {
        let create_error = engine
            .create_record(RuntimeCreateInput {
                actor: actor.clone(),
                model_code: "guarded_orders".into(),
                payload: json!({ "title": "A-001", field_code: Uuid::now_v7().to_string() }),
                scope_grant: Some(grant.clone()),
            })
            .await
            .unwrap_err();
        assert!(
            create_error
                .to_string()
                .contains("runtime field is not writable"),
            "unexpected create error for {field_code}: {create_error}"
        );
    }

    let created = engine
        .create_record(RuntimeCreateInput {
            actor: actor.clone(),
            model_code: "guarded_orders".into(),
            payload: json!({ "title": "A-001" }),
            scope_grant: Some(grant.clone()),
        })
        .await
        .unwrap();
    let record_id = created["id"].as_str().unwrap().to_string();

    for field_code in [
        "id",
        "scope_id",
        "created_by",
        "updated_by",
        "created_at",
        "updated_at",
    ] {
        let update_error = engine
            .update_record(RuntimeUpdateInput {
                actor: actor.clone(),
                model_code: "guarded_orders".into(),
                record_id: record_id.clone(),
                payload: json!({ field_code: Uuid::now_v7().to_string() }),
                scope_grant: Some(grant.clone()),
            })
            .await
            .unwrap_err();
        assert!(
            update_error
                .to_string()
                .contains("runtime field is not writable"),
            "unexpected update error for {field_code}: {update_error}"
        );
    }
}

fn runtime_engine_for_status(status: domain::DataModelStatus) -> RuntimeEngine {
    let engine = RuntimeEngine::for_tests();
    engine
        .registry()
        .rebuild_with_status(vec![(status_model_metadata("status_orders"), status)]);
    engine
}

fn status_model_metadata(model_code: &str) -> ModelMetadata {
    ModelMetadata {
        model_id: Uuid::now_v7(),
        model_code: model_code.into(),
        status: domain::DataModelStatus::Published,
        scope_kind: domain::DataModelScopeKind::Workspace,
        scope_id: Uuid::nil(),
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        physical_table_name: format!("rtm_workspace_demo_{model_code}"),
        scope_column_name: "scope_id".into(),
        fields: vec![],
        record_capabilities: domain::DataModelRecordCapabilities::read_write(),
        resource: ResourceDescriptor::runtime_model(
            model_code,
            domain::DataModelScopeKind::Workspace,
        ),
    }
}

fn test_field(
    model_id: Uuid,
    code: &str,
    field_kind: domain::ModelFieldKind,
    is_system: bool,
    is_writable: bool,
) -> domain::ModelFieldRecord {
    domain::ModelFieldRecord {
        id: Uuid::now_v7(),
        data_model_id: model_id,
        code: code.into(),
        title: code.into(),
        description: None,
        physical_column_name: code.into(),
        external_field_key: None,
        field_kind,
        is_system,
        is_writable,
        is_required: true,
        api_required: false,
        is_unique: code == "id",
        default_value: None,
        display_interface: None,
        display_options: json!({}),
        relation_target_model_id: None,
        relation_options: json!({}),
        sort_order: 0,
        availability_status: domain::MetadataAvailabilityStatus::Available,
    }
}

fn external_model_metadata(
    model_id: Uuid,
    workspace_id: Uuid,
    data_source_instance_id: Uuid,
) -> ModelMetadata {
    ModelMetadata {
        model_id,
        model_code: "external_contacts".into(),
        status: domain::DataModelStatus::Published,
        scope_kind: domain::DataModelScopeKind::Workspace,
        scope_id: workspace_id,
        data_source_instance_id: Some(data_source_instance_id),
        source_kind: domain::DataModelSourceKind::ExternalSource,
        external_resource_key: Some("crm.contacts".into()),
        external_capability_snapshot: Some(extension_contracts::DataSourceCrudCapabilities {
            supports_list: true,
            supports_get: true,
            supports_update: true,
            ..Default::default()
        }),
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        physical_table_name: "external_contacts".into(),
        scope_column_name: "scope_id".into(),
        fields: vec![
            domain::ModelFieldRecord {
                id: Uuid::now_v7(),
                data_model_id: model_id,
                code: "email".into(),
                title: "Email".into(),
                description: None,
                physical_column_name: "email".into(),
                external_field_key: Some("contact_email".into()),
                field_kind: domain::ModelFieldKind::String,
                is_required: false,
                api_required: false,
                is_system: false,
                is_unique: false,
                is_writable: true,
                default_value: None,
                display_interface: None,
                display_options: json!({}),
                relation_target_model_id: None,
                relation_options: json!({}),
                sort_order: 0,
                availability_status: domain::MetadataAvailabilityStatus::Available,
            },
            domain::ModelFieldRecord {
                id: Uuid::now_v7(),
                data_model_id: model_id,
                code: "created_at".into(),
                title: "Created At".into(),
                description: None,
                physical_column_name: "created_at".into(),
                external_field_key: Some("created_at_utc".into()),
                field_kind: domain::ModelFieldKind::String,
                is_required: false,
                api_required: false,
                is_system: false,
                is_unique: false,
                is_writable: true,
                default_value: None,
                display_interface: None,
                display_options: json!({}),
                relation_target_model_id: None,
                relation_options: json!({}),
                sort_order: 1,
                availability_status: domain::MetadataAvailabilityStatus::Available,
            },
            domain::ModelFieldRecord {
                id: Uuid::now_v7(),
                data_model_id: model_id,
                code: "name".into(),
                title: "Name".into(),
                description: None,
                physical_column_name: "name".into(),
                external_field_key: Some("display_name".into()),
                field_kind: domain::ModelFieldKind::String,
                is_required: false,
                api_required: false,
                is_system: false,
                is_unique: false,
                is_writable: true,
                default_value: None,
                display_interface: None,
                display_options: json!({}),
                relation_target_model_id: None,
                relation_options: json!({}),
                sort_order: 2,
                availability_status: domain::MetadataAvailabilityStatus::Available,
            },
        ],
        record_capabilities: domain::DataModelRecordCapabilities::read_write(),
        resource: ResourceDescriptor::runtime_model(
            "external_contacts",
            domain::DataModelScopeKind::Workspace,
        ),
    }
}

#[derive(Debug, Clone, PartialEq)]
struct CapturedDataSourceCall {
    method: &'static str,
    instance_id: Uuid,
    payload: serde_json::Value,
}

#[derive(Default)]
struct CapturingDataSourceBackend {
    calls: Mutex<Vec<CapturedDataSourceCall>>,
    pagination: Mutex<Option<(Option<u64>, Option<String>)>>,
}

impl CapturingDataSourceBackend {
    fn capture<T: serde::Serialize>(&self, method: &'static str, instance_id: Uuid, input: &T) {
        self.calls.lock().unwrap().push(CapturedDataSourceCall {
            method,
            instance_id,
            payload: serde_json::to_value(input).unwrap(),
        });
    }
}

#[async_trait::async_trait]
impl DataSourceRuntimeRecordBackend for CapturingDataSourceBackend {
    async fn list_records(
        &self,
        _workspace_id: Uuid,
        data_source_instance_id: Uuid,
        input: DataSourceListRecordsInput,
    ) -> anyhow::Result<DataSourceListRecordsOutput> {
        self.capture("list", data_source_instance_id, &input);
        let (total_count, next_cursor) = self
            .pagination
            .lock()
            .unwrap()
            .clone()
            .unwrap_or((Some(41), None));
        Ok(DataSourceListRecordsOutput {
            rows: vec![json!({
                "id": "external-1",
                "contact_email": "ada@example.test",
                "display_name": "Ada",
                "created_by": input.context.owner_id,
                "external_only": "hidden",
            })],
            next_cursor,
            total_count,
            metadata: json!({}),
        })
    }

    async fn get_record(
        &self,
        _workspace_id: Uuid,
        data_source_instance_id: Uuid,
        input: DataSourceGetRecordInput,
    ) -> anyhow::Result<DataSourceGetRecordOutput> {
        self.capture("get", data_source_instance_id, &input);
        Ok(DataSourceGetRecordOutput {
            record: Some(json!({
                "id": "external-1",
                "contact_email": "ada@example.test",
                "display_name": "Ada",
                "created_by": input.context.owner_id,
                "external_only": "hidden",
            })),
            metadata: json!({}),
        })
    }

    async fn create_record(
        &self,
        _workspace_id: Uuid,
        data_source_instance_id: Uuid,
        input: DataSourceCreateRecordInput,
    ) -> anyhow::Result<DataSourceCreateRecordOutput> {
        self.capture("create", data_source_instance_id, &input);
        Ok(DataSourceCreateRecordOutput {
            record: json!({
                "id": "created-external",
                "contact_email": input.record["contact_email"],
                "display_name": input.record["display_name"],
                "external_only": "hidden",
            }),
            metadata: json!({}),
        })
    }

    async fn update_record(
        &self,
        _workspace_id: Uuid,
        data_source_instance_id: Uuid,
        input: DataSourceUpdateRecordInput,
    ) -> anyhow::Result<DataSourceUpdateRecordOutput> {
        self.capture("update", data_source_instance_id, &input);
        Ok(DataSourceUpdateRecordOutput {
            record: json!({
                "id": "external-1",
                "display_name": input.patch["display_name"],
                "external_only": "hidden",
            }),
            metadata: json!({}),
        })
    }

    async fn delete_record(
        &self,
        _workspace_id: Uuid,
        data_source_instance_id: Uuid,
        input: DataSourceDeleteRecordInput,
    ) -> anyhow::Result<DataSourceDeleteRecordOutput> {
        self.capture("delete", data_source_instance_id, &input);
        Ok(DataSourceDeleteRecordOutput {
            deleted: true,
            metadata: json!({}),
        })
    }

    async fn execute_model_operation(
        &self,
        _workspace_id: Uuid,
        data_source_instance_id: Uuid,
        _expected_capabilities: extension_contracts::DataSourceCrudCapabilities,
        input: DataSourceExecuteModelOperationInput,
    ) -> anyhow::Result<serde_json::Value> {
        self.capture("model_operation", data_source_instance_id, &input);
        Ok(json!({ "archived": true, "contact_id": "external-1" }))
    }
}

async fn assert_crud_blocked_by_model_error(
    engine: &RuntimeEngine,
    actor: ActorContext,
    expected: RuntimeModelError,
) {
    assert_model_error(
        engine
            .list_records(RuntimeListInput {
                cursor: None,
                actor: actor.clone(),
                model_code: "status_orders".into(),
                filter: domain::ResourceFilterExpr::All(vec![]),
                sorts: vec![],
                expand_relations: vec![],
                page: 1,
                page_size: 20,
                scope_grant: Some(scope_grant(Uuid::nil(), Uuid::nil())),
            })
            .await
            .unwrap_err(),
        expected.clone(),
    );
    assert_model_error(
        engine
            .get_record(RuntimeGetInput {
                actor: actor.clone(),
                model_code: "status_orders".into(),
                record_id: "missing".into(),
                scope_grant: Some(scope_grant(Uuid::nil(), Uuid::nil())),
            })
            .await
            .unwrap_err(),
        expected.clone(),
    );
    assert_model_error(
        engine
            .create_record(RuntimeCreateInput {
                actor: actor.clone(),
                model_code: "status_orders".into(),
                payload: json!({ "title": "A-001" }),
                scope_grant: Some(scope_grant(Uuid::nil(), Uuid::nil())),
            })
            .await
            .unwrap_err(),
        expected.clone(),
    );
    assert_model_error(
        engine
            .update_record(RuntimeUpdateInput {
                actor: actor.clone(),
                model_code: "status_orders".into(),
                record_id: "missing".into(),
                payload: json!({ "title": "A-002" }),
                scope_grant: Some(scope_grant(Uuid::nil(), Uuid::nil())),
            })
            .await
            .unwrap_err(),
        expected.clone(),
    );
    assert_model_error(
        engine
            .delete_record(RuntimeDeleteInput {
                actor,
                model_code: "status_orders".into(),
                record_id: "missing".into(),
                scope_grant: Some(scope_grant(Uuid::nil(), Uuid::nil())),
            })
            .await
            .unwrap_err(),
        expected,
    );
}

fn assert_model_error(error: anyhow::Error, expected: RuntimeModelError) {
    let actual = error.downcast_ref::<RuntimeModelError>().unwrap();
    assert_eq!(actual, &expected);
}
#[path = "runtime_engine_tests/external_source.rs"]
mod external_source;

#[tokio::test]
async fn runtime_model_execution_snapshot_keeps_selected_target_when_live_registry_is_replaced() {
    let engine = RuntimeEngine::for_tests();
    let actor = ActorContext::root(Uuid::nil(), Uuid::nil(), "root");
    let frozen = engine
        .freeze_model("orders", actor.current_workspace_id)
        .unwrap();
    let original = frozen
        .load_available_metadata("orders", actor.current_workspace_id)
        .unwrap();
    let mut replacement = original.clone();
    replacement.model_id = Uuid::now_v7();
    replacement.physical_table_name = "different_target".into();
    engine.registry().upsert(replacement.clone());
    assert_eq!(
        engine
            .load_available_metadata("orders", actor.current_workspace_id)
            .unwrap()
            .model_id,
        replacement.model_id
    );
    assert_eq!(
        frozen
            .load_available_metadata("orders", actor.current_workspace_id)
            .unwrap(),
        original
    );
    let grant = scope_grant(original.model_id, original.scope_id);
    let value = frozen
        .create_record(RuntimeCreateInput {
            actor: actor.clone(),
            model_code: "orders".into(),
            payload: json!({"title":"frozen-target","status":"draft"}),
            scope_grant: Some(grant),
        })
        .await
        .unwrap();
    assert_eq!(value["title"], "frozen-target");
    engine
        .registry()
        .remove(original.scope_kind, original.scope_id, "orders");
    assert!(engine
        .freeze_model("orders", actor.current_workspace_id)
        .is_err());
    assert_eq!(
        frozen
            .load_available_metadata("orders", actor.current_workspace_id)
            .unwrap()
            .model_id,
        original.model_id
    );
}

#[test]
fn runtime_model_snapshot_cannot_authorize_a_different_models_grant() {
    let engine = RuntimeEngine::for_tests();
    let mut actor = ActorContext::root(Uuid::nil(), Uuid::nil(), "root");
    actor.is_root = false;
    let frozen = engine
        .freeze_model("orders", actor.current_workspace_id)
        .unwrap();
    let grant = scope_grant(Uuid::now_v7(), actor.current_workspace_id);
    assert!(frozen
        .authorize_model_action(
            &actor,
            "orders",
            runtime_core::runtime_acl::RuntimeDataAction::View,
            Some(&grant)
        )
        .is_err());
}

struct MainSqlOnlyRepository {
    captured_sql: Mutex<Vec<String>>,
}

#[async_trait::async_trait]
impl runtime_core::runtime_record_repository::RuntimeRecordRepository for MainSqlOnlyRepository {
    async fn list_records(
        &self,
        _metadata: &ModelMetadata,
        _query: runtime_core::runtime_engine::RuntimeListQuery,
    ) -> anyhow::Result<runtime_core::runtime_engine::RuntimeListResult> {
        unimplemented!()
    }

    async fn get_record(
        &self,
        _metadata: &ModelMetadata,
        _scope_id: Option<Uuid>,
        _owner_user_id: Option<Uuid>,
        _record_id: &str,
    ) -> anyhow::Result<Option<serde_json::Value>> {
        unimplemented!()
    }

    async fn create_record(
        &self,
        _metadata: &ModelMetadata,
        _actor_user_id: Uuid,
        _scope_id: Uuid,
        _payload: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value> {
        unimplemented!()
    }

    async fn update_record(
        &self,
        _metadata: &ModelMetadata,
        _actor_user_id: Uuid,
        _scope_id: Option<Uuid>,
        _owner_user_id: Option<Uuid>,
        _record_id: &str,
        _payload: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value> {
        unimplemented!()
    }

    async fn delete_record(
        &self,
        _metadata: &ModelMetadata,
        _scope_id: Option<Uuid>,
        _owner_user_id: Option<Uuid>,
        _record_id: &str,
    ) -> anyhow::Result<bool> {
        unimplemented!()
    }

    async fn execute_native_sql(
        &self,
        sql: &str,
    ) -> anyhow::Result<extension_contracts::NativeSqlExecutionOutput> {
        self.captured_sql.lock().unwrap().push(sql.to_string());
        Ok(extension_contracts::NativeSqlExecutionOutput {
            results: vec![extension_contracts::NativeSqlExecutionItem::Completion {
                affected_rows: 1,
                native_status: None,
            }],
        })
    }
}

#[tokio::test]
async fn execute_native_sql_routes_main_source_through_record_repository_when_external_backend_is_retired(
) {
    let repository = Arc::new(MainSqlOnlyRepository {
        captured_sql: Mutex::new(Vec::new()),
    });
    let engine = RuntimeEngine::new(
        runtime_core::runtime_model_registry::RuntimeModelRegistry::default(),
        repository.clone(),
    );

    let output = engine
        .execute_native_sql(Uuid::nil(), "main", "select 1")
        .await
        .expect("built-in main SQL must execute without an external data source plugin backend");
    assert_eq!(output.results.len(), 1);
    assert_eq!(
        repository.captured_sql.lock().unwrap().as_slice(),
        &["select 1".to_string()]
    );

    let external_error = engine
        .execute_native_sql(Uuid::nil(), &Uuid::now_v7().to_string(), "select 1")
        .await
        .expect_err("external data source IDs must still fail when retired");
    assert!(external_error
        .to_string()
        .contains("data source runtime is not configured"));
}
