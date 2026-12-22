use super::applications::{
    create_member, create_role, replace_member_roles, replace_role_permissions,
    set_user_preferred_locale,
};
use super::plugins::{
    InMemoryOfficialExtensionCatalogSource, InMemoryOfficialMcpBundleSource,
    InMemoryOfficialPluginSource,
};
use super::*;
use crate::event_center::catalog::EventSourceCatalogAssembly;
use crate::system_backup::SystemBackupRuntimeAssembly;
use axum::response::Response;
use control_plane::ports::{FileManagementRepository, SessionStore};
use postgres_test_support::PostgresTestSchema;
use std::{io::Write, time::Duration};

#[derive(Clone)]
struct StaticApiRuntimeProfileCollector {
    profile: RuntimeProfile,
}

#[async_trait]
impl ApiRuntimeProfilePort for StaticApiRuntimeProfileCollector {
    async fn collect_runtime_profile(&self) -> anyhow::Result<RuntimeProfile> {
        Ok(self.profile.clone())
    }
}

#[derive(Clone)]
struct StubRuntimeHostSystemClient {
    result: Result<RuntimeProfile, String>,
}

#[async_trait]
impl RuntimeHostSystemPort for StubRuntimeHostSystemClient {
    async fn fetch_runtime_profile(&self) -> anyhow::Result<RuntimeProfile> {
        self.result
            .clone()
            .map_err(|message| anyhow::anyhow!(message))
    }
}

pub fn default_test_config() -> ApiConfig {
    let database_url = std::env::var("API_DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:1flowbase@127.0.0.1:35432/1flowbase".into());
    let root_account = std::env::var("BOOTSTRAP_ROOT_ACCOUNT").unwrap_or_else(|_| "root".into());
    let root_email =
        std::env::var("BOOTSTRAP_ROOT_EMAIL").unwrap_or_else(|_| "root@example.com".into());
    let root_password =
        std::env::var("BOOTSTRAP_ROOT_PASSWORD").unwrap_or_else(|_| "change-me".into());
    let workspace_name =
        std::env::var("BOOTSTRAP_WORKSPACE_NAME").unwrap_or_else(|_| "1flowbase".into());
    let entries = [
        ("API_DATABASE_URL".to_string(), database_url),
        (
            "API_DATABASE_POOL_MAX_CONNECTIONS".to_string(),
            "1".to_string(),
        ),
        (
            "API_PLUGIN_ALLOW_UPLOADED_HOST_EXTENSIONS".to_string(),
            "true".to_string(),
        ),
        ("BOOTSTRAP_ROOT_ACCOUNT".to_string(), root_account),
        ("BOOTSTRAP_ROOT_EMAIL".to_string(), root_email),
        ("BOOTSTRAP_ROOT_PASSWORD".to_string(), root_password),
        ("BOOTSTRAP_WORKSPACE_NAME".to_string(), workspace_name),
    ];

    let refs = entries
        .iter()
        .map(|(key, value)| (key.as_str(), value.as_str()))
        .collect::<Vec<_>>();
    ApiConfig::from_env_map(&refs).unwrap()
}

pub fn test_config() -> ApiConfig {
    default_test_config()
}

async fn isolated_database(base_url: &str) -> PostgresTestSchema {
    PostgresTestSchema::create_migrated(base_url).await.unwrap()
}

fn bootstrap_root_password_hash(password: &str) -> String {
    static DEFAULT_ROOT_PASSWORD_HASH: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    if password == "change-me" {
        return DEFAULT_ROOT_PASSWORD_HASH
            .get_or_init(|| {
                Argon2::default()
                    .hash_password(b"change-me")
                    .expect("default test root password should hash")
                    .to_string()
            })
            .clone();
    }
    Argon2::default()
        .hash_password(password.as_bytes())
        .expect("test root password should hash")
        .to_string()
}

fn write_dummy_postgres_toolchain_dir(server_major: u32) -> std::path::PathBuf {
    let root = std::env::temp_dir().join(format!(
        "api-postgres-toolchain-shared-{}-{}",
        std::process::id(),
        Uuid::now_v7()
    ));
    std::fs::create_dir_all(&root).expect("test PostgreSQL toolchain root should be created");
    let script = format!(
        "#!/bin/sh\nif [ \"$1\" = \"--version\" ]; then\n  echo \"PostgreSQL tool {server_major}.0\"\n  exit 0\nfi\nif [ \"$1\" = \"--list\" ]; then\n  cat >/dev/null\n  exit 0\nfi\ndd if=/dev/zero bs=65536 count=20 2>/dev/null\n"
    );
    let pg_dump = root.join("pg_dump");
    let pg_restore = root.join("pg_restore");
    for path in [&pg_dump, &pg_restore] {
        let mut writer =
            std::fs::File::create(path).expect("test PostgreSQL tool should be created");
        writer
            .write_all(script.as_bytes())
            .expect("test PostgreSQL tool should be written");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = writer
                .metadata()
                .expect("test PostgreSQL tool metadata should be readable")
                .permissions();
            permissions.set_mode(0o500);
            writer
                .set_permissions(permissions)
                .expect("test PostgreSQL tool should be executable");
        }
        // A concurrent fork can inherit the writable descriptor until exec even
        // after this thread closes it (rust-lang/rust#114554). Shared locking
        // through a new read-only descriptor waits for those writers to close.
        writer.lock().expect("test tool writer should be locked");
        drop(writer);
        let reader =
            std::fs::File::open(path).expect("published test PostgreSQL tool should be readable");
        reader
            .lock_shared()
            .expect("inherited test tool writers should close");
        drop(reader);
    }
    root
}

async fn isolated_postgres_toolchain(
    store: &storage_durable_postgres::MainDurableStore,
) -> storage_durable_postgres::PostgreSqlToolchain {
    static SHARED_TOOLCHAIN_ROOT: std::sync::OnceLock<std::path::PathBuf> =
        std::sync::OnceLock::new();
    static SHARED_TOOLCHAIN: tokio::sync::OnceCell<storage_durable_postgres::PostgreSqlToolchain> =
        tokio::sync::OnceCell::const_new();

    SHARED_TOOLCHAIN
        .get_or_init(|| async {
            let server_version: String = sqlx::query_scalar("show server_version_num")
                .fetch_one(store.pool())
                .await
                .expect("test PostgreSQL server version should be readable");
            let server_major = server_version
                .parse::<u32>()
                .expect("test PostgreSQL server version should be numeric")
                / 10_000;
            let root = SHARED_TOOLCHAIN_ROOT
                .get_or_init(|| write_dummy_postgres_toolchain_dir(server_major));
            let pg_dump = root.join("pg_dump");
            let pg_restore = root.join("pg_restore");
            storage_durable_postgres::PostgreSqlToolchain::discover(&pg_dump, &pg_restore)
                .await
                .expect("isolated PostgreSQL toolchain should be discoverable")
        })
        .await
        .clone()
}

async fn test_state_with_runtime_profile_state(
    process_started_at: OffsetDateTime,
    api_runtime_profile: Arc<dyn ApiRuntimeProfilePort>,
    runtime_host_system: Arc<dyn RuntimeHostSystemPort>,
    pool_capacity: Option<std::num::NonZeroU32>,
) -> (Arc<ApiState>, String) {
    let mut config = default_test_config();
    if let Some(capacity) = pool_capacity {
        config.database_pool_max_connections = capacity.get();
    }
    let database = isolated_database(&config.database_url).await;
    config.database_url = database.database_url().to_owned();
    config.business_file_local_root = std::env::temp_dir()
        .join(format!("api-business-files-{}", Uuid::now_v7()))
        .display()
        .to_string();
    config.provider_install_root = std::env::temp_dir()
        .join(format!("api-provider-plugins-{}", Uuid::now_v7()))
        .display()
        .to_string();
    config.host_extension_dropin_root = std::path::PathBuf::from(&config.provider_install_root)
        .join("host-extension")
        .join("dropins")
        .display()
        .to_string();
    config.mcp_template_library_root = std::env::temp_dir()
        .join(format!("api-mcp-templates-{}", Uuid::now_v7()))
        .display()
        .to_string();
    config.system_backup_repository_root = std::env::temp_dir()
        .join(format!("api-system-backups-{}", Uuid::now_v7()))
        .display()
        .to_string();
    let mut pool_settings = storage_durable_postgres::PgPoolSettings::with_max_connections(
        config.database_pool_max_connections,
    );
    pool_settings.acquire_timeout = Duration::from_secs(30);
    pool_settings.idle_timeout = Some(Duration::from_millis(250));
    pool_settings.max_lifetime = Some(Duration::from_secs(1));
    let durable = storage_durable_postgres::build_main_durable_postgres_with_pool_settings(
        &config.database_url,
        pool_settings,
    )
    .await
    .unwrap();
    let store = durable.store.clone();
    let postgres_toolchain = isolated_postgres_toolchain(&store).await;
    let file_storage_registry = Arc::new(storage_object::builtin_driver_registry());

    let root_password_hash = bootstrap_root_password_hash(&config.bootstrap_root_password);

    let bootstrap = BootstrapService::new(store.clone())
        .run(&BootstrapConfig {
            workspace_name: config.bootstrap_workspace_name.clone(),
            root_account: config.bootstrap_root_account.clone(),
            root_email: config.bootstrap_root_email.clone(),
            root_password_hash,
            root_name: config.bootstrap_root_name.clone(),
            root_nickname: config.bootstrap_root_nickname.clone(),
        })
        .await
        .unwrap();
    let default_storage = if let Some(existing) =
        <storage_durable_postgres::MainDurableStore as FileManagementRepository>::get_default_file_storage(
            &store,
        )
        .await
        .unwrap()
    {
        existing
    } else {
        control_plane::file_management::FileStorageService::new(store.clone())
            .create_storage(control_plane::file_management::CreateFileStorageCommand {
                actor_user_id: bootstrap.root_user_id,
                code: "local_default".into(),
                title: "Local".into(),
                driver_type: "local".into(),
                enabled: true,
                is_default: true,
                config_json: serde_json::json!({
                    "root_path": config.business_file_local_root.clone(),
                    "public_base_url": null
                }),
                rule_json: serde_json::json!({}),
            })
            .await
            .unwrap()
    };
    control_plane::file_management::FileManagementBootstrapService::new(store.clone())
        .ensure_builtin_attachments(bootstrap.root_user_id, default_storage.id, "attachments")
        .await
        .unwrap();
    control_plane::system_metadata::SystemMetadataBootstrapService::new(store.clone())
        .ensure_builtin_user_and_role_models(bootstrap.root_user_id)
        .await
        .unwrap();
    let test_resources = Arc::new(crate::test_support::TestResources::new(
        database,
        vec![
            std::path::PathBuf::from(&config.business_file_local_root),
            std::path::PathBuf::from(&config.provider_install_root),
            std::path::PathBuf::from(&config.mcp_template_library_root),
            std::path::PathBuf::from(&config.system_backup_repository_root),
        ],
    ));
    #[cfg(test)]
    let services = ApiRuntimeServices::new_without_model_provider_extension_graph_for_tests();
    #[cfg(not(test))]
    let services = ApiRuntimeServices::for_test_support(
        store.clone(),
        &config.api_node_id,
        &config.provider_install_root,
    );
    let services = with_fixture_privacy(services, &store, &config.provider_secret_master_key);
    let provider_runtime = Arc::new(services.with_fixture_resources(Arc::clone(&test_resources)));
    let api_provider_runtime = ApiProviderRuntime::new(provider_runtime.clone());
    let data_model_template_catalog = provider_runtime.data_model_template_catalog();
    let runtime_registry = runtime_core::runtime_model_registry::RuntimeModelRegistry::default();
    runtime_registry.rebuild(store.list_runtime_model_metadata().await.unwrap());
    let runtime_engine = std::sync::Arc::new(
        runtime_core::runtime_engine::RuntimeEngine::new_with_data_source_backend_templates_and_ordered_tree(
            runtime_registry,
            std::sync::Arc::new(store.clone()),
            std::sync::Arc::new(store.clone()),
            std::sync::Arc::new(
                crate::provider_runtime::ApiDataSourceRuntimeRecordBackend::new(
                    store.clone(),
                    api_provider_runtime.clone(),
                    config.provider_secret_master_key.clone(),
                    config.api_node_id.clone(),
                ),
            ),
            data_model_template_catalog,
        ).with_computed_field_resolver(Arc::new(
            control_plane::file_management::FilePreviewProjector::new(store.clone()),
        )),
    );
    let api_docs = std::sync::Arc::new(
        crate::openapi_docs::build_default_api_docs_registry_with_cookie_name(&config.cookie_name)
            .unwrap(),
    );
    let infrastructure = Arc::new(build_local_host_infrastructure());
    let session_store = infrastructure
        .session_store()
        .expect("local test infrastructure must provide session store");
    let runtime_event_stream = infrastructure
        .runtime_event_stream()
        .expect("local test infrastructure must provide runtime event stream");
    let extension_assembly = crate::extension_bus::assemble_extension_graph_input(
        crate::api_workspace_root().expect("test API workspace root should resolve"),
        crate::extension_bus::DEFAULT_PLUGIN_SET_PATH,
        Vec::new(),
    )
    .expect("test extension graph input should assemble");
    let extension_boot_snapshot = Arc::new(
        crate::extension_bus::compile_extension_boot_snapshot(
            Arc::new(
                extension_assembly
                    .compile_graph()
                    .expect("test extension graph should compile"),
            ),
            &extension_assembly,
        )
        .expect("test extension boot snapshot should compile"),
    );
    let interface_snapshot = extension_boot_snapshot
        .interface_registry()
        .unwrap()
        .snapshot();
    let console_boot_plan = crate::app_state::compile_console_boot_plan_with_interface_operations(
        Vec::new(),
        Some(interface_snapshot.as_ref()),
    )
    .expect("test console boot plan should compile with interface operations");
    // Match production startup: publish once after compilation, before any test
    // requests or explicit policy edits, including the pristine Admin baseline.
    control_plane::role::sync_console_permission_catalog(
        &store,
        console_boot_plan.console_operation_registry.inventory(),
    )
    .await
    .expect("test console permission catalog should publish before serving");
    let settings_feature_registry = console_boot_plan.settings_feature_registry;
    let console_operation_registry = console_boot_plan.console_operation_registry;
    let console_surface_registry = console_boot_plan.console_surface_registry;
    let system_maintenance = Arc::new(control_plane::system_recovery::SystemMaintenance::default());
    let system_backup = Some(Arc::new(
        crate::system_backup::SystemBackupRuntime::open_with_postgres_toolchain(
            store.clone(),
            file_storage_registry.clone(),
            system_maintenance.clone(),
            &config,
            postgres_toolchain,
        )
        .await
        .expect("test system backup runtime should assemble"),
    ));

    let notification_events =
        Arc::new(crate::routes::notifications::events::NotificationEventHub::default());
    let notification_service = Arc::new(
        control_plane::notifications::NotificationService::new(
            store.clone(),
            config.provider_secret_master_key.clone(),
        )
        .with_events(notification_events.clone()),
    );
    notification_service.bootstrap().await.unwrap();
    let event_center = control_plane::event_center::EventCenterRuntime::new(
        infrastructure.event_bus(),
        config.event_center_policy,
    )
    .unwrap();
    let policy_cache =
        control_plane::navigation_cache::NavigationCache(infrastructure.cache_store());
    let console_policy_reader: Arc<dyn control_plane::ports::RoleConsolePolicyReader> = Arc::new(
        control_plane::navigation_cache::CachedRoleConsolePolicyReader::new(
            Arc::new(store.clone()),
            policy_cache.clone(),
        ),
    );
    let console_policy_projector =
        api_host_kernel::middleware::console_policy_projection::ConsolePolicyProjector::new(
            bootstrap.workspace_id,
            console_operation_registry.clone(),
            settings_feature_registry.clone(),
            console_policy_reader.clone(),
            policy_cache,
        );
    let state = Arc::new(ApiState {
        #[cfg(any(test, feature = "test-support"))]
        test_resources: Some(test_resources),
        store: store.clone(),
        console_policy_reader,
        console_policy_projector,
        system_backup,
        system_maintenance,
        authenticator_registry: Arc::new(control_plane::auth::AuthenticatorRegistry::new()),
        settings_feature_registry,
        console_operation_registry,
        infrastructure,
        event_center,
        event_sources: Arc::new(crate::event_center::catalog::EventSourceCatalog::default()),
        event_workflow_changes: Arc::default(),
        event_workflow_statuses: Default::default(),
        extension_boot_snapshot: Some(Arc::clone(&extension_boot_snapshot)),
        console_surface_registry,
        file_storage_registry,
        runtime_engine,
        provider_runtime,
        runtime_event_stream_projection: Arc::new(
            crate::interaction_assembly::RuntimeEventSseAdapter,
        ),
        native_resource_import: Arc::new(api_mcp::resource_import::NativeResourceImportAdapter),
        local_terminal_disabled: config.local_terminal_disabled,
        terminal_jobs: Default::default(),
        process_started_at,
        communication_activity: Default::default(),
        runtime_activity: Arc::new(
            crate::runtime_activity::ApplicationRuntimeActivityTracker::default(),
        ),
        assistant_conversation_events: Default::default(),
        notification_service,
        notification_events,
        assistant_executions: Default::default(),
        assistant_client_sessions: Default::default(),
        api_runtime_profile,
        runtime_host_system,
        runtime_process_sampler: Arc::new(runtime_profile::RuntimeProcessSampler::new()),
        official_plugin_source: Arc::new(InMemoryOfficialPluginSource),
        official_mcp_bundle_source: Arc::new(InMemoryOfficialMcpBundleSource),
        official_extension_catalog_source: Arc::new(InMemoryOfficialExtensionCatalogSource),
        official_i18n_catalog_update_service:
            crate::app_state::build_official_i18n_catalog_update_service(
                store.clone(),
                &config,
                crate::network_egress_client::NetworkEgressHttpClientResolver::direct_for_tests(),
                bootstrap.workspace_id,
            ),
        official_model_pricing_catalog_index_url: config
            .official_model_pricing_catalog_index_url
            .clone(),
        model_billing_require_provider_usage: config.model_billing_require_provider_usage,
        api_node_id: config.api_node_id.clone(),
        provider_install_root: config.provider_install_root.clone(),
        application_template_root: String::new(),
        provider_secret_master_key: config.provider_secret_master_key.clone(),
        host_extension_dropin_root: config.host_extension_dropin_root.clone(),
        allow_unverified_filesystem_dropins: config.allow_unverified_filesystem_dropins,
        allow_uploaded_host_extensions: config.allow_uploaded_host_extensions,
        session_store,
        runtime_event_stream,
        api_docs,
        cookie_name: config.cookie_name.clone(),
        cookie_secure: config.cookie_secure,
        session_ttl_days: config.session_ttl_days,
        bootstrap_workspace_id: bootstrap.workspace_id,
        bootstrap_workspace_name: config.bootstrap_workspace_name.clone(),
    });
    (state, config.database_url)
}

async fn test_app_with_runtime_profile_state(
    process_started_at: OffsetDateTime,
    api_runtime_profile: Arc<dyn ApiRuntimeProfilePort>,
    runtime_host_system: Arc<dyn RuntimeHostSystemPort>,
) -> (Router, String) {
    let (state, database_url) = test_state_with_runtime_profile_state(
        process_started_at,
        api_runtime_profile,
        runtime_host_system,
        None,
    )
    .await;
    let config = default_test_config();
    let app = crate::app_with_state_and_config(state, &config);

    (app, database_url)
}

/// Mirror the host's output masking path so tests reach the real ACL and model checks.
pub fn with_fixture_privacy(
    services: ApiRuntimeServices,
    store: &storage_durable_postgres::MainDurableStore,
    master_key: &str,
) -> ApiRuntimeServices {
    let kernel = Arc::new(
        control_plane::privacy_masking::PrivacyMaskingKernel::new(
            Arc::new(store.clone()),
            master_key,
        )
        .expect("fixture privacy kernel"),
    );
    kernel
        .set_output_catalog(Arc::new(
            crate::openapi_interface::PrivacyOutputCatalogAdapter::new(
                store.clone(),
                services.data_model_template_catalog(),
            ),
        ))
        .expect("fixture output catalog");
    services.with_privacy_masking_kernel(kernel)
}

pub async fn test_app_with_database_url() -> (Router, String) {
    test_app_with_runtime_profile_state(
        OffsetDateTime::now_utc(),
        Arc::new(HostApiRuntimeProfileCollector::new(OffsetDateTime::now_utc()).unwrap()),
        Arc::new(StubRuntimeHostSystemClient {
            result: Ok(sample_runner_profile("host_api_server")),
        }),
    )
    .await
}

pub async fn test_app() -> Router {
    test_app_with_database_url().await.0
}

pub async fn test_app_with_model_pricing_catalog_url(catalog_index_url: String) -> Router {
    let (mut state, _) = test_api_state_with_database_url().await;
    Arc::get_mut(&mut state)
        .expect("test API state should be uniquely owned before router construction")
        .official_model_pricing_catalog_index_url = catalog_index_url;
    crate::app_with_state_and_config(state, &default_test_config())
}

pub async fn test_app_with_official_extension_source(
    source: Arc<dyn crate::official_extension_catalog::OfficialExtensionCatalogSourcePort>,
) -> Router {
    let (mut state, _) = test_api_state_with_database_url().await;
    Arc::get_mut(&mut state)
        .expect("test API state should be uniquely owned before router construction")
        .official_extension_catalog_source = source;
    crate::app_with_state_and_config(state, &default_test_config())
}

pub async fn test_app_with_commercial_branding_fixture(
    provider_install_root: String,
    active_version: Option<&str>,
) -> Router {
    let (mut state, _) = test_api_state_with_database_url().await;
    let raw = Arc::get_mut(&mut state)
        .expect("test API state should be uniquely owned before router construction");
    raw.provider_install_root = provider_install_root;
    if let Some(version) = active_version {
        let active_service = crate::managed_services::ManagedServiceRegistration::new(api_host_kernel::managed_services::registration::ManagedServiceDefinition {
            root_workspace_only: true,
            resource_imports: Vec::new(),
            installation_id: Uuid::now_v7(),
            publisher_namespace: "taichuy".into(),
            data_models: Vec::new(),
            plugin_code: "commercial-license".into(),
            plugin_version: version.into(),
            display_name: "商业授权".into(),
            description: "Commercial white-label configuration".into(),
            pages: Vec::new(),
            declaration: serde_json::from_value(serde_json::json!({
                "root_workspace_only": true,
                "scope": "system",
                "feature": {
                    "feature_id": "commercial-license.management",
                    "label": "商业授权",
                    "description": "Manage commercial white-label settings",
                    "route_id": "commercial-license",
                    "path": "/settings/commercial-license"
                },
                "operations": [{
                    "interface_id": "commercial-license.config.get",
                    "contribution_id": "commercial-license.config.get",
                    "method": "GET",
                    "path": "/api/console/managed-services/commercial-license/config",
                    "summary": "Get commercial branding config",
                    "description": "Read static commercial branding config.",
                    "input_schema": {"type":"object","properties":{"path":{"type":"object"},"query":{"type":"object"},"body":{"type":["object","null"]}}},
                    "output_schema": {"type":"object"}
                }]
            }))
            .expect("valid commercial-license fixture declaration"),
        });
        let interface_snapshot = raw
            .extension_boot_snapshot
            .as_ref()
            .and_then(|snapshot| snapshot.interface_registry())
            .map(|registry| registry.snapshot());
        let boot_plan = crate::app_state::compile_console_boot_plan_with_managed_services(
            Vec::new(),
            interface_snapshot.as_deref(),
            crate::config::DEFAULT_PLUGIN_UPLOAD_MAX_BYTES,
            vec![active_service],
        )
        .expect("commercial-license boot plan must compile");
        raw.settings_feature_registry = boot_plan.settings_feature_registry;
        raw.console_operation_registry = boot_plan.console_operation_registry;
        raw.console_surface_registry = boot_plan.console_surface_registry;
        return crate::app_with_state_config_and_managed_assembly(
            state,
            &default_test_config(),
            boot_plan.route_assembly,
        );
    }
    crate::app_with_state_and_config(state, &default_test_config())
}

pub async fn test_api_state_with_database_url() -> (Arc<ApiState>, String) {
    test_api_state_with_database_pool_capacity(
        std::num::NonZeroU32::new(default_test_config().database_pool_max_connections)
            .expect("default test pool capacity is positive"),
    )
    .await
}

/// Explicit resource capacity for tests whose real services retain concurrent transactions.
/// The default helpers keep their existing one-connection budget and isolated database owner.
pub async fn test_api_state_with_database_pool_capacity(
    pool_capacity: std::num::NonZeroU32,
) -> (Arc<ApiState>, String) {
    test_state_with_runtime_profile_state(
        OffsetDateTime::now_utc(),
        Arc::new(HostApiRuntimeProfileCollector::new(OffsetDateTime::now_utc()).unwrap()),
        Arc::new(StubRuntimeHostSystemClient {
            result: Ok(sample_runner_profile("host_api_server")),
        }),
        Some(pool_capacity),
    )
    .await
}

pub async fn seed_session(state: &ApiState, session: domain::SessionRecord) {
    state.session_store.put(session).await.unwrap();
}

pub async fn read_first_sse_frame(response: Response) -> String {
    let mut stream = response.into_body().into_data_stream();
    let mut buffer = Vec::new();

    while let Some(chunk) = tokio_stream::StreamExt::next(&mut stream).await {
        buffer.extend_from_slice(&chunk.unwrap());
        if buffer.windows(2).any(|window| window == b"\n\n") {
            break;
        }
    }

    String::from_utf8(buffer).unwrap()
}

pub async fn login_and_capture_cookie(
    app: &Router,
    identifier: &str,
    password: &str,
) -> (String, String) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/public/auth/sign-in")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "identifier": identifier,
                        "password": password
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    let status = response.status();
    let cookie = response
        .headers()
        .get("set-cookie")
        .and_then(|value| value.to_str().ok())
        .map(ToOwned::to_owned);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: serde_json::Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(status, StatusCode::OK, "sign-in failed: {payload}");
    (
        cookie.unwrap_or_else(|| panic!("sign-in response omitted Set-Cookie: {payload}")),
        payload["data"]["csrf_token"].as_str().unwrap().to_string(),
    )
}

pub async fn get_json(app: &Router, path: &str, cookie: &str) -> serde_json::Value {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(path)
                .header("cookie", cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

pub async fn post_json(app: &Router, path: &str, cookie: &str) -> serde_json::Value {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(path)
                .header("cookie", cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    serde_json::from_slice(&body).unwrap()
}

pub async fn test_app_with_runtime_profiles(
    api_profile: RuntimeProfile,
    runner_profile: Option<RuntimeProfile>,
    permissions: &[&str],
    preferred_locale: Option<&str>,
) -> (Router, String) {
    let process_started_at = api_profile.started_at;
    let (app, database_url) = test_app_with_runtime_profile_state(
        process_started_at,
        Arc::new(StaticApiRuntimeProfileCollector {
            profile: api_profile,
        }),
        Arc::new(StubRuntimeHostSystemClient {
            result: runner_profile.ok_or_else(|| "runtime extension host unavailable".to_string()),
        }),
    )
    .await;

    let (root_cookie, root_csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    if permissions.is_empty() {
        if let Some(locale) = preferred_locale {
            set_user_preferred_locale(&database_url, "root", Some(locale)).await;
        }
        return (app, root_cookie);
    }

    let suffix = Uuid::now_v7().to_string().replace('-', "");
    let account = format!("runtime_viewer_{}", &suffix[..8]);
    let role_code = format!("runtime_viewer_{}", &suffix[8..16]);
    let member_id = create_member(&app, &root_cookie, &root_csrf, &account, "temp-pass").await;
    create_role(&app, &root_cookie, &root_csrf, &role_code).await;
    replace_role_permissions(&app, &root_cookie, &root_csrf, &role_code, permissions).await;
    replace_member_roles(&app, &root_cookie, &root_csrf, &member_id, &[&role_code]).await;

    if let Some(locale) = preferred_locale {
        set_user_preferred_locale(&database_url, &account, Some(locale)).await;
    }

    let (cookie, _) = login_and_capture_cookie(&app, &account, "temp-pass").await;
    (app, cookie)
}

pub async fn test_app_with_runtime_profile_error(permissions: &[&str]) -> (Router, String) {
    test_app_with_runtime_profiles(
        sample_api_profile("host_api_server"),
        None,
        permissions,
        None,
    )
    .await
}

pub use api_host_kernel::test_support::profiles::{sample_api_profile, sample_runner_profile};

/// Real stateless stream adapter used by explicit native fixture State literals.
pub fn runtime_event_stream_projection(
) -> std::sync::Arc<dyn api_host_kernel::debug_stream_contract::RuntimeEventSsePort> {
    std::sync::Arc::new(crate::interaction_assembly::RuntimeEventSseAdapter)
}

pub async fn evaluate_console_access(
    app: &axum::Router,
    cookie: &str,
    csrf: &str,
    codes: &[&str],
) -> serde_json::Value {
    let response = app
        .clone()
        .oneshot(
            axum::http::Request::builder()
                .method("POST")
                .uri("/api/console/access/evaluate")
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(axum::body::Body::from(
                    serde_json::json!({"codes":codes}).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = axum::body::to_bytes(response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        status,
        axum::http::StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&bytes)
    );
    serde_json::from_slice::<serde_json::Value>(&bytes).unwrap()["data"].take()
}
