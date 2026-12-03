use std::{path::PathBuf, sync::Arc};

use anyhow::Result;
use async_trait::async_trait;
use control_plane::_tests::support::MemoryFileManagementRepository;
use control_plane::file_management::{FileUploadService, FileUploadTarget, UploadFileCommand};
use control_plane::ports::{FileManagementRepository, UpdateFileStorageBindingInput};
use domain::{
    ActorContext, DataModelScopeKind, FileStorageHealthStatus, FileTableScopeKind,
    MetadataAvailabilityStatus, ModelDefinitionRecord, ScopeDataModelGrantRecord,
    ScopeDataModelPermissionProfile, SYSTEM_SCOPE_ID,
};
use runtime_core::{
    model_metadata::ModelMetadata,
    resource_descriptor::ResourceDescriptor,
    runtime_engine::RuntimeEngine,
    runtime_model_registry::RuntimeModelRegistry,
    runtime_record_repository::{RuntimeListQuery, RuntimeListResult, RuntimeRecordRepository},
};
use serde_json::Value;
use std::{collections::HashMap, sync::Mutex};
use storage_object::OpenReadInput;
use time::OffsetDateTime;
use uuid::Uuid;

#[derive(Default)]
pub(super) struct TestRuntimeRecordRepository {
    records: Mutex<HashMap<String, Vec<Value>>>,
}

impl TestRuntimeRecordRepository {
    pub(super) fn record_count(&self, model_code: &str) -> usize {
        self.records
            .lock()
            .unwrap()
            .get(model_code)
            .map_or(0, Vec::len)
    }
}

#[async_trait]
impl RuntimeRecordRepository for TestRuntimeRecordRepository {
    async fn list_records(
        &self,
        metadata: &ModelMetadata,
        _query: RuntimeListQuery,
    ) -> Result<RuntimeListResult> {
        let items = self
            .records
            .lock()
            .unwrap()
            .get(&metadata.model_code)
            .cloned()
            .unwrap_or_default();
        Ok(RuntimeListResult {
            total: Some(items.len() as i64),
            has_more: false,
            next_cursor: None,
            items,
        })
    }

    async fn get_record(
        &self,
        metadata: &ModelMetadata,
        _scope_id: Option<Uuid>,
        _owner_user_id: Option<Uuid>,
        record_id: &str,
    ) -> Result<Option<Value>> {
        Ok(self
            .records
            .lock()
            .expect("runtime record lock poisoned")
            .get(&metadata.model_code)
            .and_then(|records| {
                records
                    .iter()
                    .find(|record| record["id"].as_str() == Some(record_id))
                    .cloned()
            }))
    }

    async fn create_record(
        &self,
        metadata: &ModelMetadata,
        actor_user_id: Uuid,
        scope_id: Uuid,
        payload: Value,
    ) -> Result<Value> {
        let mut record = payload.as_object().cloned().unwrap_or_default();
        record.insert("scope_id".into(), serde_json::json!(scope_id));
        record
            .entry("id")
            .or_insert_with(|| serde_json::json!(Uuid::now_v7().to_string()));
        record.insert(
            "created_by".into(),
            serde_json::json!(actor_user_id.to_string()),
        );
        let value = Value::Object(record);
        self.records
            .lock()
            .expect("runtime record lock poisoned")
            .entry(metadata.model_code.clone())
            .or_default()
            .push(value.clone());
        Ok(value)
    }

    async fn update_record(
        &self,
        _metadata: &ModelMetadata,
        _actor_user_id: Uuid,
        _scope_id: Option<Uuid>,
        _owner_user_id: Option<Uuid>,
        _record_id: &str,
        _payload: Value,
    ) -> Result<Value> {
        anyhow::bail!("not implemented for upload tests")
    }

    async fn delete_record(
        &self,
        _metadata: &ModelMetadata,
        _scope_id: Option<Uuid>,
        _owner_user_id: Option<Uuid>,
        _record_id: &str,
    ) -> Result<bool> {
        Ok(false)
    }
}

pub(super) fn temp_root(name: &str) -> PathBuf {
    std::env::temp_dir().join(format!("{name}-{}", Uuid::now_v7()))
}

pub(super) fn model_definition(
    model_id: Uuid,
    scope_kind: DataModelScopeKind,
    scope_id: Uuid,
    code: &str,
) -> ModelDefinitionRecord {
    ModelDefinitionRecord {
        id: model_id,
        scope_kind,
        scope_id,
        code: code.to_string(),
        title: code.to_string(),
        description: None,
        physical_table_name: format!("rtm_{}_{}", scope_kind.as_str(), code),
        acl_namespace: format!("state_model.{code}"),
        audit_namespace: format!("audit.state_model.{code}"),
        fields: vec![],
        availability_status: MetadataAvailabilityStatus::Available,
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        external_table_id: None,
        template_provider: domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER.to_owned(),
        template_code: domain::GENERAL_DATA_MODEL_TEMPLATE_CODE.to_owned(),
        template_version: domain::GENERAL_DATA_MODEL_TEMPLATE_VERSION.to_owned(),
        status: domain::DataModelStatus::Published,
        protection: domain::DataModelProtection::default(),
    }
}

pub(super) fn runtime_engine_for_model(model: &ModelDefinitionRecord) -> Arc<RuntimeEngine> {
    runtime_engine_and_records_for_model(model).0
}

pub(super) fn runtime_engine_and_records_for_model(
    model: &ModelDefinitionRecord,
) -> (Arc<RuntimeEngine>, Arc<TestRuntimeRecordRepository>) {
    let registry = RuntimeModelRegistry::default();
    registry.rebuild(vec![ModelMetadata {
        model_id: model.id,
        model_code: model.code.clone(),
        status: model.status,
        scope_kind: model.scope_kind,
        scope_id: model.scope_id,
        data_source_instance_id: None,
        source_kind: domain::DataModelSourceKind::MainSource,
        external_resource_key: None,
        external_capability_snapshot: None,
        template_provider: model.template_provider.clone(),
        template_code: model.template_code.clone(),
        template_version: model.template_version.clone(),
        physical_table_name: model.physical_table_name.clone(),
        scope_column_name: "scope_id".into(),
        fields: model.fields.clone(),
        record_capabilities: domain::data_model_capabilities(model).record,
        resource: ResourceDescriptor::runtime_model(&model.code, model.scope_kind),
    }]);

    let records = Arc::new(TestRuntimeRecordRepository::default());
    (
        Arc::new(RuntimeEngine::new(registry, records.clone())),
        records,
    )
}

pub(super) fn actor_in_workspace(workspace_id: Uuid) -> ActorContext {
    ActorContext::scoped(
        Uuid::now_v7(),
        workspace_id,
        "admin",
        [
            "state_data.create.all".to_string(),
            "state_data.view.all".to_string(),
        ],
    )
}

pub(super) fn scope_grant(model_id: Uuid, scope_id: Uuid) -> ScopeDataModelGrantRecord {
    ScopeDataModelGrantRecord {
        id: Uuid::now_v7(),
        scope_kind: DataModelScopeKind::Workspace,
        scope_id,
        data_model_id: model_id,
        enabled: true,
        permission_profile: ScopeDataModelPermissionProfile::ScopeAll,
        created_by: None,
        created_at: OffsetDateTime::now_utc(),
        updated_at: OffsetDateTime::now_utc(),
    }
}

#[tokio::test]
async fn upload_service_writes_object_and_runtime_record_with_storage_snapshot() {
    let workspace_id = Uuid::now_v7();
    let actor = actor_in_workspace(workspace_id);
    let repository = MemoryFileManagementRepository::new(actor.clone());
    let storage_id = Uuid::now_v7();
    let file_table_id = Uuid::now_v7();
    let model_id = Uuid::now_v7();
    let model = model_definition(
        model_id,
        DataModelScopeKind::System,
        SYSTEM_SCOPE_ID,
        "assets",
    );
    let root = temp_root("file-upload-service");

    repository
        .insert_file_storage(domain::FileStorageRecord {
            id: storage_id,
            code: "local_default".into(),
            title: "Local".into(),
            driver_type: "local".into(),
            enabled: true,
            is_default: true,
            config_json: serde_json::json!({
                "root_path": root.display().to_string(),
                "public_base_url": null,
            }),
            rule_json: serde_json::json!({}),
            health_status: FileStorageHealthStatus::Ready,
            last_health_error: None,
            created_by: actor.user_id,
            updated_by: actor.user_id,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        })
        .await;
    repository.insert_model_definition(model.clone());
    repository.insert_scope_grant(scope_grant(model.id, workspace_id));
    repository
        .insert_file_table(domain::FileTableRecord {
            id: file_table_id,
            code: "assets".into(),
            title: "Assets".into(),
            scope_kind: FileTableScopeKind::Workspace,
            scope_id: workspace_id,
            model_definition_id: model.id,
            bound_storage_id: Some(storage_id),
            is_builtin: false,
            is_default: false,
            status: "active".into(),
            created_by: actor.user_id,
            updated_by: actor.user_id,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        })
        .await;

    let registry = Arc::new(storage_object::builtin_driver_registry());
    let service = FileUploadService::new(
        repository.clone(),
        registry.clone(),
        runtime_engine_for_model(&model),
    );

    let uploaded = service
        .upload(UploadFileCommand {
            actor: actor.clone(),
            target: FileUploadTarget::Table(file_table_id),
            original_filename: "demo.txt".into(),
            content_type: Some("text/plain".into()),
            bytes: b"hello storage".to_vec(),
        })
        .await
        .unwrap();

    assert_eq!(uploaded.storage_id, storage_id);
    let expected_storage_id = storage_id.to_string();
    assert_eq!(
        uploaded.record["storage_id"].as_str(),
        Some(expected_storage_id.as_str())
    );
    assert_eq!(uploaded.record["filename"].as_str(), Some("demo.txt"));
    assert_eq!(uploaded.record["mimetype"].as_str(), Some("text/plain"));

    let stored_path = uploaded.record["path"].as_str().unwrap().to_string();
    let stored = registry
        .get("local")
        .unwrap()
        .open_read(OpenReadInput {
            config_json: &serde_json::json!({
                "root_path": root.display().to_string(),
                "public_base_url": null,
            }),
            object_path: &stored_path,
        })
        .await
        .unwrap();
    assert_eq!(stored.bytes, b"hello storage");

    let _ = std::fs::remove_dir_all(root);
}

#[tokio::test]
async fn upload_service_uses_current_table_binding_for_each_new_upload() {
    let workspace_id = Uuid::now_v7();
    let actor = actor_in_workspace(workspace_id);
    let repository = MemoryFileManagementRepository::new(actor.clone());
    let first_storage_id = Uuid::now_v7();
    let second_storage_id = Uuid::now_v7();
    let file_table_id = Uuid::now_v7();
    let model_id = Uuid::now_v7();
    let model = model_definition(
        model_id,
        DataModelScopeKind::System,
        SYSTEM_SCOPE_ID,
        "assets",
    );
    let first_root = temp_root("file-upload-first");
    let second_root = temp_root("file-upload-second");

    for (storage_id, code, root) in [
        (first_storage_id, "local_first", first_root.clone()),
        (second_storage_id, "local_second", second_root.clone()),
    ] {
        repository
            .insert_file_storage(domain::FileStorageRecord {
                id: storage_id,
                code: code.into(),
                title: code.into(),
                driver_type: "local".into(),
                enabled: true,
                is_default: storage_id == first_storage_id,
                config_json: serde_json::json!({
                    "root_path": root.display().to_string(),
                    "public_base_url": null,
                }),
                rule_json: serde_json::json!({}),
                health_status: FileStorageHealthStatus::Ready,
                last_health_error: None,
                created_by: actor.user_id,
                updated_by: actor.user_id,
                created_at: OffsetDateTime::now_utc(),
                updated_at: OffsetDateTime::now_utc(),
            })
            .await;
    }
    repository.insert_model_definition(model.clone());
    repository.insert_scope_grant(scope_grant(model.id, workspace_id));
    repository
        .insert_file_table(domain::FileTableRecord {
            id: file_table_id,
            code: "assets".into(),
            title: "Assets".into(),
            scope_kind: FileTableScopeKind::Workspace,
            scope_id: workspace_id,
            model_definition_id: model.id,
            bound_storage_id: Some(first_storage_id),
            is_builtin: false,
            is_default: false,
            status: "active".into(),
            created_by: actor.user_id,
            updated_by: actor.user_id,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        })
        .await;

    let service = FileUploadService::new(
        repository.clone(),
        Arc::new(storage_object::builtin_driver_registry()),
        runtime_engine_for_model(&model),
    );

    let first = service
        .upload(UploadFileCommand {
            actor: actor.clone(),
            target: FileUploadTarget::Table(file_table_id),
            original_filename: "first.txt".into(),
            content_type: Some("text/plain".into()),
            bytes: b"first".to_vec(),
        })
        .await
        .unwrap();
    assert_eq!(first.storage_id, first_storage_id);

    FileManagementRepository::update_file_table_binding(
        &repository,
        &UpdateFileStorageBindingInput {
            actor_user_id: actor.user_id,
            file_table_id,
            bound_storage_id: Some(second_storage_id),
        },
    )
    .await
    .unwrap();

    let second = service
        .upload(UploadFileCommand {
            actor,
            target: FileUploadTarget::Table(file_table_id),
            original_filename: "second.txt".into(),
            content_type: Some("text/plain".into()),
            bytes: b"second".to_vec(),
        })
        .await
        .unwrap();
    assert_eq!(second.storage_id, second_storage_id);

    let _ = std::fs::remove_dir_all(first_root);
    let _ = std::fs::remove_dir_all(second_root);
}

#[tokio::test]
async fn upload_service_requires_persisted_scope_grant_before_writing_runtime_record() {
    let workspace_id = Uuid::now_v7();
    let actor = actor_in_workspace(workspace_id);
    let repository = MemoryFileManagementRepository::new(actor.clone());
    let storage_id = Uuid::now_v7();
    let file_table_id = Uuid::now_v7();
    let model_id = Uuid::now_v7();
    let model = model_definition(
        model_id,
        DataModelScopeKind::System,
        SYSTEM_SCOPE_ID,
        "assets",
    );
    let root = temp_root("file-upload-no-grant");

    repository
        .insert_file_storage(domain::FileStorageRecord {
            id: storage_id,
            code: "local_default".into(),
            title: "Local".into(),
            driver_type: "local".into(),
            enabled: true,
            is_default: true,
            config_json: serde_json::json!({
                "root_path": root.display().to_string(),
                "public_base_url": null,
            }),
            rule_json: serde_json::json!({}),
            health_status: FileStorageHealthStatus::Ready,
            last_health_error: None,
            created_by: actor.user_id,
            updated_by: actor.user_id,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        })
        .await;
    repository.insert_model_definition(model.clone());
    repository
        .insert_file_table(domain::FileTableRecord {
            id: file_table_id,
            code: "assets".into(),
            title: "Assets".into(),
            scope_kind: FileTableScopeKind::Workspace,
            scope_id: workspace_id,
            model_definition_id: model.id,
            bound_storage_id: Some(storage_id),
            is_builtin: false,
            is_default: false,
            status: "active".into(),
            created_by: actor.user_id,
            updated_by: actor.user_id,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        })
        .await;

    let service = FileUploadService::new(
        repository,
        Arc::new(storage_object::builtin_driver_registry()),
        runtime_engine_for_model(&model),
    );

    let result = service
        .upload(UploadFileCommand {
            actor,
            target: FileUploadTarget::Table(file_table_id),
            original_filename: "blocked.txt".into(),
            content_type: Some("text/plain".into()),
            bytes: b"blocked".to_vec(),
        })
        .await;
    let error = match result {
        Ok(_) => panic!("upload without persisted grant should fail"),
        Err(error) => error,
    };

    assert!(error.to_string().contains("data_model_scope_not_granted"));
    assert!(!root.exists());
}

#[tokio::test]
async fn upload_service_inherits_current_default_for_unbound_file_template() {
    let workspace_id = Uuid::now_v7();
    let actor = actor_in_workspace(workspace_id);
    let repository = MemoryFileManagementRepository::new(actor.clone());
    let first_storage_id = Uuid::now_v7();
    let second_storage_id = Uuid::now_v7();
    let file_table_id = Uuid::now_v7();
    let model_id = Uuid::now_v7();
    let mut model = model_definition(
        model_id,
        DataModelScopeKind::System,
        SYSTEM_SCOPE_ID,
        "assets",
    );
    model.template_code = domain::file_management::FILE_DATA_MODEL_TEMPLATE_CODE.into();
    model.fields = domain::file_management::FILE_METADATA_FIELDS
        .iter()
        .enumerate()
        .map(
            |(offset, (code, title, field_kind, required))| domain::ModelFieldRecord {
                id: Uuid::now_v7(),
                data_model_id: model.id,
                code: (*code).into(),
                title: (*title).into(),
                description: None,
                physical_column_name: (*code).into(),
                external_field_key: None,
                field_kind: *field_kind,
                is_system: true,
                is_writable: false,
                is_required: *required,
                api_required: false,
                is_unique: false,
                default_value: None,
                display_interface: None,
                display_options: serde_json::json!({}),
                relation_target_model_id: None,
                relation_options: serde_json::json!({}),
                sort_order: offset as i32,
                availability_status: MetadataAvailabilityStatus::Available,
            },
        )
        .collect();
    let first_root = temp_root("file-default-first");
    let second_root = temp_root("file-default-second");

    for (storage_id, code, root) in [
        (first_storage_id, "local_first", first_root.clone()),
        (second_storage_id, "local_second", second_root.clone()),
    ] {
        repository
            .insert_file_storage(domain::FileStorageRecord {
                id: storage_id,
                code: code.into(),
                title: code.into(),
                driver_type: "local".into(),
                enabled: true,
                is_default: storage_id == first_storage_id,
                config_json: serde_json::json!({
                    "root_path": root.display().to_string(),
                    "public_base_url": null,
                }),
                rule_json: serde_json::json!({}),
                health_status: FileStorageHealthStatus::Ready,
                last_health_error: None,
                created_by: actor.user_id,
                updated_by: actor.user_id,
                created_at: OffsetDateTime::now_utc(),
                updated_at: OffsetDateTime::now_utc(),
            })
            .await;
    }
    repository.insert_model_definition(model.clone());
    repository.insert_scope_grant(scope_grant(model.id, workspace_id));
    repository
        .insert_file_table(domain::FileTableRecord {
            id: file_table_id,
            code: "assets".into(),
            title: "Assets".into(),
            scope_kind: FileTableScopeKind::Workspace,
            scope_id: workspace_id,
            model_definition_id: model.id,
            bound_storage_id: None,
            is_builtin: false,
            is_default: false,
            status: "active".into(),
            created_by: actor.user_id,
            updated_by: actor.user_id,
            created_at: OffsetDateTime::now_utc(),
            updated_at: OffsetDateTime::now_utc(),
        })
        .await;

    let engine = Arc::new(
        (*runtime_engine_for_model(&model))
            .clone()
            .with_computed_field_resolver(Arc::new(
                control_plane::file_management::FilePreviewProjector::new(repository.clone()),
            )),
    );
    let forged = engine
        .create_record(runtime_core::runtime_engine::RuntimeCreateInput {
            actor: actor.clone(),
            model_code: model.code.clone(),
            payload: serde_json::json!({"filename":"forged.txt", "storage_id": second_storage_id}),
            scope_grant: Some(runtime_core::runtime_acl::RuntimeScopeGrant {
                bootstrap_workspace_id: domain::DEFAULT_SCOPE_ID,
                data_model_id: model.id,
                scope_kind: DataModelScopeKind::Workspace,
                scope_id: workspace_id,
                enabled: true,
                permission_profile: ScopeDataModelPermissionProfile::ScopeAll,
            }),
        })
        .await
        .unwrap_err();
    assert!(forged.to_string().contains("file_record_requires_upload"));
    let service = FileUploadService::new(
        repository.clone(),
        Arc::new(storage_object::builtin_driver_registry()),
        engine,
    );

    let first = service
        .upload(UploadFileCommand {
            actor: actor.clone(),
            target: FileUploadTarget::Table(file_table_id),
            original_filename: "first.txt".into(),
            content_type: Some("text/plain".into()),
            bytes: b"first".to_vec(),
        })
        .await
        .unwrap();
    assert_eq!(first.storage_id, first_storage_id);

    for mut storage in FileManagementRepository::list_file_storages(&repository)
        .await
        .unwrap()
    {
        storage.is_default = storage.id == second_storage_id;
        repository.insert_file_storage(storage).await;
    }
    assert!(
        FileManagementRepository::get_file_table(&repository, file_table_id)
            .await
            .unwrap()
            .unwrap()
            .bound_storage_id
            .is_none()
    );

    let second = service
        .upload(UploadFileCommand {
            actor: actor.clone(),
            target: FileUploadTarget::Table(file_table_id),
            original_filename: "second.txt".into(),
            content_type: Some("text/plain".into()),
            bytes: b"second".to_vec(),
        })
        .await
        .unwrap();
    assert_eq!(second.storage_id, second_storage_id);
    assert_eq!(
        first.record["storage_id"],
        serde_json::json!(first_storage_id)
    );
    assert_eq!(
        second.record["storage_id"],
        serde_json::json!(second_storage_id)
    );
    assert_eq!(
        std::fs::read(first_root.join(first.record["path"].as_str().unwrap())).unwrap(),
        b"first"
    );
    assert_eq!(
        std::fs::read(second_root.join(second.record["path"].as_str().unwrap())).unwrap(),
        b"second"
    );

    let mut disabled = FileManagementRepository::get_file_storage(&repository, second_storage_id)
        .await
        .unwrap()
        .unwrap();
    disabled.enabled = false;
    repository.insert_file_storage(disabled).await;
    let denied = service
        .upload(UploadFileCommand {
            actor,
            target: FileUploadTarget::Table(file_table_id),
            original_filename: "disabled.txt".into(),
            content_type: Some("text/plain".into()),
            bytes: b"must not upload".to_vec(),
        })
        .await
        .unwrap_err();
    assert!(denied.to_string().contains("file_storage_disabled"));

    let _ = std::fs::remove_dir_all(first_root);
    let _ = std::fs::remove_dir_all(second_root);
}
