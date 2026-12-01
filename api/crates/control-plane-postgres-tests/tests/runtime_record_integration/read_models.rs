use super::*;

const RUNTIME_READ_MODEL_CONTRACT_METADATA_SQL: &str = include_str!(
    "../../../storage/durable/postgres/migrations/20260630103000_preserve_runtime_read_model_contract_metadata.sql"
);
const MODEL_PROVIDER_REQUEST_LOGS_METADATA_SQL: &str = include_str!(
    "../../../storage/durable/postgres/migrations/20260713130000_register_model_provider_request_logs_runtime_read.sql"
);

#[tokio::test]
async fn runtime_record_repository_registers_builtin_runtime_read_models() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);

    let metadata = store.list_runtime_model_metadata().await.unwrap();
    let model_codes = metadata
        .iter()
        .map(|model| model.model_code.as_str())
        .collect::<Vec<_>>();
    for expected in [
        "application_run_log_summaries",
        // #2035: the task projection is the list unit.
        "application_run_log_tasks",
        "application_conversations",
        "application_conversation_messages",
        "node_runs",
        "flow_run_events",
        "flow_run_checkpoints",
        "flow_run_callback_tasks",
        // AC-009/AC-010: the provider request log table is registered read-only.
        "model_provider_request_logs",
    ] {
        assert!(
            model_codes.contains(&expected),
            "missing builtin runtime read model {expected}"
        );
    }

    let run_logs = metadata
        .iter()
        .find(|model| model.model_code == "application_run_log_summaries")
        .unwrap();
    assert_eq!(
        run_logs.physical_table_name,
        "application_run_log_summaries"
    );
    assert_eq!(run_logs.scope_column_name, "scope_id");
    assert!(run_logs.fields.iter().any(|field| {
        field.code == "flow_run_id"
            && field.physical_column_name == "flow_run_id"
            && !field.is_writable
    }));
    assert!(run_logs.fields.iter().any(|field| {
        field.code == "scope_id" && field.physical_column_name == "scope_id" && !field.is_writable
    }));
    assert!(run_logs.fields.iter().any(|field| {
        field.code == "input_cache_hit_rate"
            && field.physical_column_name == "input_cache_hit_rate"
            && !field.is_writable
    }));
    assert!(run_logs.fields.iter().all(|field| !field.is_writable));

    let provider_request_logs = metadata
        .iter()
        .find(|model| model.model_code == "model_provider_request_logs")
        .unwrap();
    assert_eq!(
        provider_request_logs.physical_table_name,
        "model_provider_request_logs"
    );
    assert!(provider_request_logs
        .fields
        .iter()
        .any(|field| field.code == "attempt_id" && field.is_unique && !field.is_writable));
    assert!(provider_request_logs
        .fields
        .iter()
        .all(|field| !field.is_writable));

    let node_runs = metadata
        .iter()
        .find(|model| model.model_code == "node_runs")
        .unwrap();
    let node_field_codes = node_runs
        .fields
        .iter()
        .map(|field| field.code.as_str())
        .collect::<Vec<_>>();
    assert!(node_field_codes.contains(&"flow_run_id"));
    assert!(node_field_codes.contains(&"node_run_id"));
    assert!(!node_field_codes.contains(&"input_payload"));
    assert!(!node_field_codes.contains(&"output_payload"));
    assert!(!node_field_codes.contains(&"debug_payload"));
}

#[tokio::test]
async fn model_provider_request_log_migration_preserves_user_metadata_and_existing_grant() {
    // AC-009: rerunning the seed repairs system contract only.
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let model_id: Uuid = sqlx::query_scalar(
        "select id from model_definitions where code = 'model_provider_request_logs'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    let status_field_id: Uuid = sqlx::query_scalar(
        "select id from model_fields where data_model_id = $1 and code = 'status'",
    )
    .bind(model_id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    sqlx::query("update model_definitions set title = 'Custom provider logs' where id = $1")
        .bind(model_id)
        .execute(store.pool())
        .await
        .unwrap();
    sqlx::query(
        "update model_fields set title = 'Custom status', display_interface = 'badge', display_options = '{\"tone\":\"warning\"}'::jsonb where id = $1",
    )
    .bind(status_field_id)
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query(
        "update scope_data_model_grants set enabled = false, permission_profile = 'owner' where scope_kind = 'system' and scope_id = $1 and data_model_id = $2",
    )
    .bind(SYSTEM_SCOPE_ID)
    .bind(model_id)
    .execute(store.pool())
    .await
    .unwrap();

    // The historical seed is replayed only to exercise its conflict path. The
    // current schema added required template identity after that migration ran.
    sqlx::raw_sql(
        "alter table model_definitions alter column template_provider set default 'core';
         alter table model_definitions alter column template_code set default 'general';
         alter table model_definitions alter column template_version set default 'v1';",
    )
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::raw_sql(MODEL_PROVIDER_REQUEST_LOGS_METADATA_SQL)
        .execute(store.pool())
        .await
        .unwrap();

    let title: String = sqlx::query_scalar("select title from model_definitions where id = $1")
        .bind(model_id)
        .fetch_one(store.pool())
        .await
        .unwrap();
    let (field_title, display_interface, display_options): (
        String,
        Option<String>,
        serde_json::Value,
    ) = sqlx::query_as(
        "select title, display_interface, display_options from model_fields where id = $1",
    )
    .bind(status_field_id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    let (enabled, permission_profile): (bool, String) = sqlx::query_as(
        "select enabled, permission_profile from scope_data_model_grants where scope_kind = 'system' and scope_id = $1 and data_model_id = $2",
    )
    .bind(SYSTEM_SCOPE_ID)
    .bind(model_id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(title, "Custom provider logs");
    assert_eq!(field_title, "Custom status");
    assert_eq!(display_interface.as_deref(), Some("badge"));
    assert_eq!(display_options, json!({ "tone": "warning" }));
    assert!(!enabled);
    assert_eq!(permission_profile, "owner");
}

#[tokio::test]
async fn new_workspace_receives_model_provider_request_log_read_grant() {
    // AC-009: bootstrap grants newly created workspaces access to the runtime read model.
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = Uuid::now_v7();
    let actor_user_id = Uuid::now_v7();
    insert_workspace(&store, workspace_id).await;
    insert_user(&store, actor_user_id, "provider-request-log-grant").await;

    SystemMetadataBootstrapService::new(store.clone())
        .ensure_builtin_runtime_read_model_grants(actor_user_id, workspace_id)
        .await
        .unwrap();

    let model_id: Uuid = sqlx::query_scalar(
        "select id from model_definitions where code = 'model_provider_request_logs'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    let (enabled, permission_profile): (bool, String) = sqlx::query_as(
        "select enabled, permission_profile from scope_data_model_grants where scope_kind = 'workspace' and scope_id = $1 and data_model_id = $2",
    )
    .bind(workspace_id)
    .bind(model_id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert!(enabled);
    assert_eq!(permission_profile, "scope_all");
}

#[tokio::test]
async fn runtime_read_model_contract_migration_preserves_existing_scope_grant_metadata() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);

    let model_id: Uuid = sqlx::query_scalar(
        "select id from model_definitions where code = 'application_run_log_summaries'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    sqlx::query(
        r#"
        update scope_data_model_grants
        set enabled = false,
            permission_profile = 'owner'
        where scope_kind = 'system'
          and scope_id = $1
          and data_model_id = $2
        "#,
    )
    .bind(SYSTEM_SCOPE_ID)
    .bind(model_id)
    .execute(store.pool())
    .await
    .unwrap();

    sqlx::raw_sql(RUNTIME_READ_MODEL_CONTRACT_METADATA_SQL)
        .execute(store.pool())
        .await
        .unwrap();

    let (enabled, permission_profile): (bool, String) = sqlx::query_as(
        r#"
        select enabled, permission_profile
        from scope_data_model_grants
        where scope_kind = 'system'
          and scope_id = $1
          and data_model_id = $2
        "#,
    )
    .bind(SYSTEM_SCOPE_ID)
    .bind(model_id)
    .fetch_one(store.pool())
    .await
    .unwrap();

    assert!(!enabled);
    assert_eq!(permission_profile, "owner");
}

#[tokio::test]
async fn runtime_read_model_contract_migration_preserves_presentation_metadata() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);

    let model_id: Uuid = sqlx::query_scalar(
        "select id from model_definitions where code = 'application_run_log_summaries'",
    )
    .fetch_one(store.pool())
    .await
    .unwrap();
    let field_id: Uuid = sqlx::query_scalar(
        "select id from model_fields where data_model_id = $1 and code = 'status'",
    )
    .bind(model_id)
    .fetch_one(store.pool())
    .await
    .unwrap();

    sqlx::query(
        r#"
        update model_definitions
        set title = 'Custom run logs',
            physical_table_name = 'broken_runtime_table'
        where id = $1
        "#,
    )
    .bind(model_id)
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query(
        r#"
        update model_fields
        set title = 'Custom status',
            physical_column_name = 'broken_status',
            is_required = false,
            display_interface = 'badge',
            display_options = '{"tone":"info"}'::jsonb
        where id = $1
        "#,
    )
    .bind(field_id)
    .execute(store.pool())
    .await
    .unwrap();

    sqlx::raw_sql(RUNTIME_READ_MODEL_CONTRACT_METADATA_SQL)
        .execute(store.pool())
        .await
        .unwrap();

    let (title, physical_table_name): (String, String) = sqlx::query_as(
        r#"
        select title, physical_table_name
        from model_definitions
        where id = $1
        "#,
    )
    .bind(model_id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(title, "Custom run logs");
    assert_eq!(physical_table_name, "application_run_log_summaries");

    let (field_title, physical_column_name, is_required, display_interface, display_options): (
        String,
        String,
        bool,
        Option<String>,
        serde_json::Value,
    ) = sqlx::query_as(
        r#"
        select title, physical_column_name, is_required, display_interface, display_options
        from model_fields
        where id = $1
        "#,
    )
    .bind(field_id)
    .fetch_one(store.pool())
    .await
    .unwrap();
    assert_eq!(field_title, "Custom status");
    assert_eq!(physical_column_name, "status");
    assert!(is_required);
    assert_eq!(display_interface.as_deref(), Some("badge"));
    assert_eq!(display_options, json!({ "tone": "info" }));
}

#[tokio::test]
async fn runtime_record_repository_lists_registered_system_tables_from_physical_tables() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace_id = Uuid::now_v7();
    let actor_user_id = Uuid::now_v7();
    let attachment_id = Uuid::now_v7();
    let role_id = Uuid::now_v7();

    insert_workspace(&store, workspace_id).await;
    insert_user(&store, actor_user_id, "registered-system-table").await;
    let storage = FileManagementRepository::create_file_storage(
        &store,
        &CreateFileStorageInput {
            storage_id: Uuid::now_v7(),
            actor_user_id,
            code: format!("local_{}", Uuid::now_v7().simple()),
            title: "Local".into(),
            driver_type: "local".into(),
            enabled: true,
            is_default: true,
            config_json: json!({ "root_path": "/tmp/1flowbase-tests", "public_base_url": null }),
            rule_json: json!({}),
        },
    )
    .await
    .unwrap();

    FileManagementBootstrapService::new(store.clone())
        .ensure_builtin_attachments(actor_user_id, storage.id, "attachments")
        .await
        .unwrap();
    SystemMetadataBootstrapService::new(store.clone())
        .ensure_builtin_user_and_role_models(actor_user_id)
        .await
        .unwrap();

    sqlx::query(
        r#"
        insert into roles (
            id, scope_id, scope_kind, workspace_id, code, name, introduction,
            is_builtin, is_editable, auto_grant_new_permissions,
            is_default_member_role, system_kind, created_by, updated_by
        ) values (
            $1, $2, 'workspace', $2, 'qa_reviewer', 'QA Reviewer', '',
            true, false, false, false, null, $3, $3
        )
        "#,
    )
    .bind(role_id)
    .bind(workspace_id)
    .bind(actor_user_id)
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query(
        r#"
        insert into attachments (
            id, scope_id, title, filename, extname, size, mimetype, path,
            meta, storage_id, created_by, updated_by
        ) values (
            $1, $2, 'Contract Evidence', 'contract.txt', 'txt', 12,
            'text/plain', 'workspace/attachments/contract.txt', '{"source":"test"}',
            $3, $4, $4
        )
        "#,
    )
    .bind(attachment_id)
    .bind(workspace_id)
    .bind(storage.id)
    .bind(actor_user_id)
    .execute(store.pool())
    .await
    .unwrap();

    let metadata = store.list_runtime_model_metadata().await.unwrap();
    let users = metadata
        .iter()
        .find(|model| model.model_code == "users")
        .expect("users metadata should be registered");
    let roles = metadata
        .iter()
        .find(|model| model.model_code == "roles")
        .expect("roles metadata should be registered");
    let attachments = metadata
        .iter()
        .find(|model| model.model_code == "attachments")
        .expect("attachments metadata should be registered");

    assert_eq!(users.physical_table_name, "users");
    assert_eq!(roles.physical_table_name, "roles");
    assert_eq!(attachments.physical_table_name, "attachments");
    assert!(users
        .fields
        .iter()
        .all(|field| field.code != "password_hash"));
    assert!(users
        .fields
        .iter()
        .all(|field| field.code != "session_version"));

    let user_page = RuntimeRecordRepository::list_records(
        &store,
        users,
        RuntimeListQuery {
            cursor: None,
            scope_id: None,
            owner_user_id: None,
            filter: domain::ResourceFilterExpr::Field {
                field: "account".into(),
                operator: domain::ResourceFilterOperator::Includes,
                value: json!("registered-system-table"),
            },
            sorts: vec![],
            expand_relations: vec![],
            page: 1,
            page_size: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(user_page.total, Some(1));
    assert_eq!(user_page.items[0]["id"], json!(actor_user_id.to_string()));
    assert!(user_page.items[0].get("password_hash").is_none());
    assert!(user_page.items[0].get("session_version").is_none());

    let role_page = RuntimeRecordRepository::list_records(
        &store,
        roles,
        RuntimeListQuery {
            cursor: None,
            scope_id: Some(workspace_id),
            owner_user_id: None,
            filter: domain::ResourceFilterExpr::Field {
                field: "code".into(),
                operator: domain::ResourceFilterOperator::Eq,
                value: json!("qa_reviewer"),
            },
            sorts: vec![],
            expand_relations: vec![],
            page: 1,
            page_size: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(role_page.total, Some(1));
    assert_eq!(role_page.items[0]["id"], json!(role_id.to_string()));
    assert_eq!(
        role_page.items[0]["scope_id"],
        json!(workspace_id.to_string())
    );

    let attachment_page = RuntimeRecordRepository::list_records(
        &store,
        attachments,
        RuntimeListQuery {
            cursor: None,
            scope_id: Some(workspace_id),
            owner_user_id: None,
            filter: domain::ResourceFilterExpr::Field {
                field: "filename".into(),
                operator: domain::ResourceFilterOperator::Eq,
                value: json!("contract.txt"),
            },
            sorts: vec![],
            expand_relations: vec![],
            page: 1,
            page_size: 20,
        },
    )
    .await
    .unwrap();
    assert_eq!(attachment_page.total, Some(1));
    assert_eq!(
        attachment_page.items[0]["id"],
        json!(attachment_id.to_string())
    );
    assert_eq!(
        attachment_page.items[0]["path"],
        json!("workspace/attachments/contract.txt")
    );
}

#[tokio::test]
async fn runtime_record_repository_writes_api_exposed_system_table_fields() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let actor_user_id = Uuid::now_v7();

    insert_user(&store, actor_user_id, "system-table-writer").await;
    SystemMetadataBootstrapService::new(store.clone())
        .ensure_builtin_user_and_role_models(actor_user_id)
        .await
        .unwrap();

    let metadata = store.list_runtime_model_metadata().await.unwrap();
    let roles = metadata
        .iter()
        .find(|model| model.model_code == "roles")
        .expect("roles metadata should be registered");
    assert!(roles.fields.iter().all(|field| !field.is_writable));

    let role_id = Uuid::now_v7();
    let created = RuntimeRecordRepository::create_record(
        &store,
        roles,
        actor_user_id,
        domain::SYSTEM_SCOPE_ID,
        json!({
            "id": role_id.to_string(),
            "created_by": actor_user_id.to_string(),
            "updated_by": actor_user_id.to_string(),
            "created_at": "2026-06-29T00:00:00Z",
            "updated_at": "2026-06-29T00:00:00Z",
            "scope_id": domain::SYSTEM_SCOPE_ID.to_string(),
            "scope_kind": "system",
            "code": format!("runtime_api_role_{}", role_id.simple()),
            "name": "Runtime API Role",
            "introduction": "created through runtime API",
            "is_builtin": false,
            "is_editable": true,
            "auto_grant_new_permissions": false,
            "is_default_member_role": false,
            "system_kind": "runtime_api"
        }),
    )
    .await
    .unwrap();

    assert_eq!(created["id"], json!(role_id.to_string()));
    assert_eq!(
        created["scope_id"],
        json!(domain::SYSTEM_SCOPE_ID.to_string())
    );
    assert_eq!(created["scope_kind"], json!("system"));
    assert_eq!(created["name"], json!("Runtime API Role"));
}

#[tokio::test]
async fn runtime_record_repository_lists_application_run_logs_as_scoped_read_model() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seed = seed_runtime_read_model_rows(&store).await;
    let metadata = store
        .list_runtime_model_metadata()
        .await
        .unwrap()
        .into_iter()
        .find(|model| model.model_code == "application_run_log_summaries")
        .unwrap();

    let page = RuntimeRecordRepository::list_records(
        &store,
        &metadata,
        RuntimeListQuery {
            cursor: None,
            scope_id: Some(seed.workspace_id),
            owner_user_id: None,
            filter: domain::ResourceFilterExpr::All(vec![
                domain::ResourceFilterExpr::Field {
                    field: "title".into(),
                    operator: domain::ResourceFilterOperator::Includes,
                    value: json!("refund"),
                },
                domain::ResourceFilterExpr::Field {
                    field: "application_id".into(),
                    operator: domain::ResourceFilterOperator::Eq,
                    value: json!(seed.application_id.to_string()),
                },
                domain::ResourceFilterExpr::Field {
                    field: "scope_id".into(),
                    operator: domain::ResourceFilterOperator::Eq,
                    value: json!(seed.workspace_id.to_string()),
                },
                domain::ResourceFilterExpr::Field {
                    field: "started_at".into(),
                    operator: domain::ResourceFilterOperator::Gte,
                    value: json!("2026-05-29T07:59:00Z"),
                },
            ]),
            sorts: vec![RuntimeSortInput {
                field_code: "created_at".into(),
                direction: "desc".into(),
            }],
            expand_relations: vec![],
            page: 1,
            page_size: 1,
        },
    )
    .await
    .unwrap();

    assert_eq!(page.total, Some(1));
    assert_eq!(page.items.len(), 1);
    assert_eq!(page.items[0]["id"], json!(seed.flow_run_id.to_string()));
    assert_eq!(
        page.items[0]["flow_run_id"],
        json!(seed.flow_run_id.to_string())
    );
    assert_eq!(
        page.items[0]["scope_id"],
        json!(seed.workspace_id.to_string())
    );
    assert_eq!(
        page.items[0]["application_id"],
        json!(seed.application_id.to_string())
    );
}

#[tokio::test]
async fn runtime_record_repository_lists_application_conversation_messages_by_declared_filters() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seed = seed_runtime_read_model_rows(&store).await;
    let conversation_id = Uuid::now_v7();
    let message_id = Uuid::now_v7();
    let created_at = datetime!(2026-05-29 08:01:00 UTC);

    sqlx::query(
        r#"
        insert into application_conversations (
            id, scope_id, application_id, external_conversation_id, external_user,
            created_at, updated_at
        ) values ($1, $2, $3, 'conversation-1', 'customer-1', $4, $4)
        "#,
    )
    .bind(conversation_id)
    .bind(seed.workspace_id)
    .bind(seed.application_id)
    .bind(created_at)
    .execute(store.pool())
    .await
    .unwrap();
    sqlx::query(
        r#"
        insert into application_conversation_messages (
            id, scope_id, conversation_id, application_id, flow_run_id, node_run_id,
            role, content, sequence, created_at, updated_at
        ) values (
            $1, $2, $3, $4, $5, $6, 'assistant', 'Refund policy answer', 1, $7, $7
        )
        "#,
    )
    .bind(message_id)
    .bind(seed.workspace_id)
    .bind(conversation_id)
    .bind(seed.application_id)
    .bind(seed.flow_run_id)
    .bind(seed.node_run_id)
    .bind(created_at)
    .execute(store.pool())
    .await
    .unwrap();

    let metadata = store
        .list_runtime_model_metadata()
        .await
        .unwrap()
        .into_iter()
        .find(|model| model.model_code == "application_conversation_messages")
        .unwrap();
    let page = RuntimeRecordRepository::list_records(
        &store,
        &metadata,
        RuntimeListQuery {
            cursor: None,
            scope_id: Some(seed.workspace_id),
            owner_user_id: None,
            filter: domain::ResourceFilterExpr::All(vec![
                domain::ResourceFilterExpr::Field {
                    field: "conversation_id".into(),
                    operator: domain::ResourceFilterOperator::Eq,
                    value: json!(conversation_id.to_string()),
                },
                domain::ResourceFilterExpr::Field {
                    field: "flow_run_id".into(),
                    operator: domain::ResourceFilterOperator::Eq,
                    value: json!(seed.flow_run_id.to_string()),
                },
                domain::ResourceFilterExpr::Field {
                    field: "role".into(),
                    operator: domain::ResourceFilterOperator::Eq,
                    value: json!("assistant"),
                },
                domain::ResourceFilterExpr::Field {
                    field: "content".into(),
                    operator: domain::ResourceFilterOperator::Includes,
                    value: json!("policy"),
                },
            ]),
            sorts: vec![RuntimeSortInput {
                field_code: "created_at".into(),
                direction: "asc".into(),
            }],
            expand_relations: vec![],
            page: 1,
            page_size: 20,
        },
    )
    .await
    .unwrap();

    assert_eq!(page.total, Some(1));
    assert_eq!(page.items[0]["id"], json!(message_id.to_string()));
    assert_eq!(page.items[0]["role"], json!("assistant"));
    assert_eq!(page.items[0]["content"], json!("Refund policy answer"));
}

#[tokio::test]
async fn runtime_record_repository_lists_run_detail_shards_without_large_payload_columns() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let seed = seed_runtime_read_model_rows(&store).await;

    let metadata = store
        .list_runtime_model_metadata()
        .await
        .unwrap()
        .into_iter()
        .find(|model| model.model_code == "node_runs")
        .unwrap();
    let page = RuntimeRecordRepository::list_records(
        &store,
        &metadata,
        RuntimeListQuery {
            cursor: None,
            scope_id: Some(seed.workspace_id),
            owner_user_id: None,
            filter: domain::ResourceFilterExpr::All(vec![
                domain::ResourceFilterExpr::Field {
                    field: "flow_run_id".into(),
                    operator: domain::ResourceFilterOperator::Eq,
                    value: json!(seed.flow_run_id.to_string()),
                },
                domain::ResourceFilterExpr::Field {
                    field: "node_run_id".into(),
                    operator: domain::ResourceFilterOperator::Eq,
                    value: json!(seed.node_run_id.to_string()),
                },
            ]),
            sorts: vec![],
            expand_relations: vec![],
            page: 1,
            page_size: 20,
        },
    )
    .await
    .unwrap();

    assert_eq!(page.total, Some(1));
    assert_eq!(page.items[0]["id"], json!(seed.node_run_id.to_string()));
    assert_eq!(
        page.items[0]["node_run_id"],
        json!(seed.node_run_id.to_string())
    );
    assert!(page.items[0].get("input_payload").is_none());
    assert!(page.items[0].get("output_payload").is_none());
    assert!(page.items[0].get("debug_payload").is_none());
}
