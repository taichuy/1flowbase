use std::{panic::AssertUnwindSafe, sync::Arc};

use api_server::{
    app_state::ApiState,
    app_with_state_and_config,
    config::ApiConfig,
    host_infrastructure::build_local_host_infrastructure,
    official_mcp_bundles::{
        DownloadedOfficialMcpBundle, OfficialMcpBundleCatalogSnapshot,
        OfficialMcpBundleCatalogSource, OfficialMcpBundleSourcePort,
    },
    provider_runtime::{ApiDataSourceRuntimeRecordBackend, ApiProviderRuntime, ApiRuntimeServices},
    runtime_profile_client::{HostApiRuntimeProfileCollector, RuntimeHostSystemPort},
};
use argon2::{password_hash::PasswordHasher, Argon2};
use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use control_plane::{
    bootstrap::{BootstrapConfig, BootstrapService},
    ports::{
        DownloadedOfficialPluginPackage, OfficialPluginCatalogSnapshot, OfficialPluginSourceEntry,
        OfficialPluginSourcePort,
    },
};
use serde_json::{json, Value};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

const PAGE_TAB_GET_PATH: &str = "/api/console/frontstage/pages/{page_id}/tabs/{tab_reference}";
const PAGE_TAB_SAVE_PATH: &str = "/api/console/frontstage/pages/{page_id}/tabs/{tab_id}/document";
const PAGE_TAB_DELETE_PATH: &str = "/api/console/frontstage/pages/{page_id}/tabs/{tab_id}";

#[derive(Clone)]
struct UnreachableRuntimeHost;

#[async_trait]
impl RuntimeHostSystemPort for UnreachableRuntimeHost {
    async fn fetch_runtime_profile(&self) -> anyhow::Result<runtime_profile::RuntimeProfile> {
        anyhow::bail!("plugin runner unavailable in frontstage callable tests")
    }
}

#[derive(Clone, Default)]
struct NoopPluginSource;

#[async_trait]
impl OfficialPluginSourcePort for NoopPluginSource {
    async fn list_official_catalog(&self) -> anyhow::Result<OfficialPluginCatalogSnapshot> {
        Ok(OfficialPluginCatalogSnapshot {
            source: control_plane::ports::OfficialPluginCatalogSource {
                source_kind: "official_registry".into(),
                source_label: "official".into(),
                registry_url: "https://official.example.com/plugins.json".into(),
            },
            freshness: control_plane::ports::OfficialPluginCatalogFreshness::Fresh,
            entries: Vec::new(),
        })
    }

    async fn download_plugin(
        &self,
        _entry: &OfficialPluginSourceEntry,
    ) -> anyhow::Result<DownloadedOfficialPluginPackage> {
        anyhow::bail!("official plugin source unavailable in frontstage callable tests")
    }

    fn trusted_public_keys(&self) -> Vec<plugin_framework::TrustedPublicKey> {
        Vec::new()
    }
}

#[derive(Clone, Default)]
struct NoopMcpSource;

#[async_trait]
impl OfficialMcpBundleSourcePort for NoopMcpSource {
    async fn list_catalog(&self) -> anyhow::Result<OfficialMcpBundleCatalogSnapshot> {
        Ok(OfficialMcpBundleCatalogSnapshot {
            source: OfficialMcpBundleCatalogSource {
                source_kind: "official_registry".into(),
                source_label: "official".into(),
                catalog_url: "https://official.example.com/mcp.json".into(),
            },
            entries: Vec::new(),
        })
    }

    async fn download_bundle(
        &self,
        _organization: &str,
        _bundle_id: &str,
    ) -> anyhow::Result<DownloadedOfficialMcpBundle> {
        anyhow::bail!("MCP source unavailable in frontstage callable tests")
    }
}

struct Fixture {
    app: Router,
    _database: postgres_test_support::PostgresTestSchema,
}

fn test_config() -> ApiConfig {
    let database_url = std::env::var("API_DATABASE_URL")
        .or_else(|_| std::env::var("DATABASE_URL"))
        .unwrap_or_else(|_| "postgres://postgres:1flowbase@127.0.0.1:35432/1flowbase".into());
    ApiConfig::from_env_map(&[
        ("API_DATABASE_URL", &database_url),
        ("API_DATABASE_POOL_MAX_CONNECTIONS", "1"),
        ("BOOTSTRAP_ROOT_ACCOUNT", "root"),
        ("BOOTSTRAP_ROOT_EMAIL", "root@example.com"),
        ("BOOTSTRAP_ROOT_PASSWORD", "change-me"),
        ("BOOTSTRAP_WORKSPACE_NAME", "1flowbase"),
    ])
    .unwrap()
}

async fn isolated_database(base_url: &str) -> postgres_test_support::PostgresTestSchema {
    postgres_test_support::PostgresTestSchema::create_migrated(base_url)
        .await
        .unwrap()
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

async fn fixture_state() -> (
    Arc<ApiState>,
    ApiConfig,
    postgres_test_support::PostgresTestSchema,
) {
    let mut config = test_config();
    let database = isolated_database(&config.database_url).await;
    config.database_url = database.database_url().to_owned();
    let durable = storage_durable_postgres::build_main_durable_postgres_with_max_connections(
        &config.database_url,
        config.database_pool_max_connections,
    )
    .await
    .unwrap();
    let store = durable.store.clone();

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

    let runtime_host = Arc::new(
        runtime_extension_host::RuntimeExtensionHost::new(OffsetDateTime::now_utc()).unwrap(),
    );
    runtime_host.mark_ready().unwrap();
    let mut runtime_backend_slot = runtime_core::runtime_backend::RuntimeBackendSlot::default();
    runtime_backend_slot.bind(runtime_host).unwrap();
    let api_workspace_root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..");
    let extension_assembly = api_server::extension_bus::assemble_extension_graph_input(
        &api_workspace_root,
        api_server::extension_bus::DEFAULT_PLUGIN_SET_PATH,
        Vec::new(),
    )
    .unwrap();
    let extension_graph = Arc::new(extension_assembly.compile_graph().unwrap());
    let extension_boot_snapshot = Arc::new(
        api_server::extension_bus::compile_extension_boot_snapshot(
            Arc::clone(&extension_graph),
            &extension_assembly,
        )
        .unwrap(),
    );
    let runtime_backend = runtime_backend_slot.backend().unwrap();
    let provider_runtime = Arc::new(api_server::test_support::support::with_fixture_privacy(
        ApiRuntimeServices::new_with_runtime_backend(runtime_backend, extension_graph).unwrap(),
        &store,
        &config.provider_secret_master_key,
    ));
    let api_provider_runtime = ApiProviderRuntime::new(provider_runtime.clone());
    let registry = runtime_core::runtime_model_registry::RuntimeModelRegistry::default();
    registry.rebuild(store.list_runtime_model_metadata().await.unwrap());
    let runtime_engine = Arc::new(
        runtime_core::runtime_engine::RuntimeEngine::new_with_data_source_backend_templates_and_ordered_tree(
            registry,
            Arc::new(store.clone()),
            Arc::new(store.clone()),
            Arc::new(ApiDataSourceRuntimeRecordBackend::new(
                store.clone(),
                api_provider_runtime,
                config.provider_secret_master_key.clone(),
                config.api_node_id.clone(),
            )),
            runtime_core::data_model_template_registry::DataModelTemplateCatalog::core(),
        ),
    );
    let infrastructure = Arc::new(build_local_host_infrastructure());
    let session_store = infrastructure.session_store().unwrap();
    let runtime_event_stream = infrastructure.runtime_event_stream().unwrap();
    let settings_feature_registry =
        api_server::app_state::compile_core_settings_feature_registry().unwrap();
    let console_operation_registry =
        api_server::app_state::compile_core_console_operation_registry(&settings_feature_registry)
            .unwrap();
    let process_started_at = OffsetDateTime::now_utc();
    let system_maintenance = Arc::new(control_plane::system_recovery::SystemMaintenance::default());
    let file_storage_registry = Arc::new(storage_object::builtin_driver_registry());
    // This suite exercises frontstage data capabilities, not host backup tooling.
    // Keeping the optional runtime absent avoids requiring pg_dump/pg_restore here.
    let system_backup = None;
    let notification_events =
        Arc::new(api_server::routes::notifications::events::NotificationEventHub::default());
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
    .expect("test event center runtime");
    let state = Arc::new(ApiState {
        test_resources: None,
        store: store.clone(),
        console_policy_projector:
            api_host_kernel::middleware::console_policy_projection::ConsolePolicyProjector::new(
                bootstrap.workspace_id,
                console_operation_registry.clone(),
                settings_feature_registry.clone(),
                std::sync::Arc::new(store.clone()),
                control_plane::navigation_cache::NavigationCache(infrastructure.cache_store()),
            ),
        console_policy_reader: Arc::new(store.clone()),
        system_backup,
        system_maintenance,
        authenticator_registry: Arc::new(control_plane::auth::AuthenticatorRegistry::new()),
        settings_feature_registry,
        console_operation_registry,
        infrastructure,
        event_center,
        event_sources: api_server::test_support::default_event_source_catalog(),
        event_workflow_changes: Arc::default(),
        event_workflow_statuses: Default::default(),
        console_surface_registry: Arc::new(
            api_server::console_surface_registry::ConsoleSurfaceRegistry::default(),
        ),
        file_storage_registry,
        runtime_engine,
        provider_runtime: provider_runtime.clone(),
        native_resource_import: std::sync::Arc::new(
            api_mcp::resource_import::NativeResourceImportAdapter,
        ),
        runtime_event_stream_projection: api_server::test_support::runtime_event_stream_projection(
        ),
        local_terminal_disabled: config.local_terminal_disabled,
        terminal_jobs: Default::default(),
        process_started_at,
        communication_activity: Default::default(),
        runtime_activity: Arc::new(
            api_server::runtime_activity::ApplicationRuntimeActivityTracker::default(),
        ),
        notification_service,
        notification_events,
        assistant_conversation_events: Default::default(),
        assistant_executions: Default::default(),
        assistant_client_sessions: Default::default(),
        api_runtime_profile: Arc::new(
            HostApiRuntimeProfileCollector::new(process_started_at).unwrap(),
        ),
        extension_boot_snapshot: Some(extension_boot_snapshot),
        runtime_host_system: Arc::new(UnreachableRuntimeHost),
        runtime_process_sampler: Arc::new(runtime_profile::RuntimeProcessSampler::new()),
        official_plugin_source: Arc::new(NoopPluginSource),
        official_mcp_bundle_source: Arc::new(NoopMcpSource),
        official_extension_catalog_source: Arc::new(
            api_server::official_extension_catalog::ApiOfficialExtensionCatalogSource::from_config(
                &config,
            ),
        ),
        official_i18n_catalog_update_service:
            api_server::app_state::build_official_i18n_catalog_update_service(
                store.clone(),
                &config,
                api_server::network_egress_client::NetworkEgressHttpClientResolver::new(
                    store.clone(),
                    ApiProviderRuntime::new(provider_runtime.clone()),
                    config.provider_secret_master_key.clone(),
                    config.api_node_id.clone(),
                ),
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
        api_docs: Arc::new(api_server::openapi_docs::build_default_api_docs_registry().unwrap()),
        cookie_name: config.cookie_name.clone(),
        cookie_secure: config.cookie_secure,
        session_ttl_days: config.session_ttl_days,
        bootstrap_workspace_id: bootstrap.workspace_id,
        bootstrap_workspace_name: config.bootstrap_workspace_name.clone(),
    });
    (state, config, database)
}

async fn fixture() -> Fixture {
    let (state, config, database) = fixture_state().await;
    Fixture {
        app: app_with_state_and_config(state, &config),
        _database: database,
    }
}

async fn json_request(
    app: &Router,
    method: &str,
    path: &str,
    cookie: &str,
    csrf: &str,
    body: Value,
) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method(method)
                .uri(path)
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload = serde_json::from_slice(&bytes).unwrap_or(Value::Null);
    (status, payload)
}

async fn get(app: &Router, path: &str, cookie: &str) -> (StatusCode, Value) {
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
    let status = response.status();
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    (
        status,
        serde_json::from_slice(&bytes).unwrap_or(Value::Null),
    )
}

async fn sign_in(
    app: &Router,
    identifier: &str,
    password: &str,
) -> (StatusCode, Option<String>, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/public/auth/sign-in")
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "identifier": identifier, "password": password }).to_string(),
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
    let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload = serde_json::from_slice::<Value>(&bytes).unwrap_or_else(
        |_| json!({ "non_json_body": String::from_utf8_lossy(&bytes).into_owned() }),
    );
    (status, cookie, payload)
}

async fn login(app: &Router, identifier: &str, password: &str) -> (String, String) {
    let (status, cookie, payload) = sign_in(app, identifier, password).await;
    assert_eq!(status, StatusCode::OK, "sign-in failed: {payload}");
    let cookie = cookie.unwrap_or_else(|| panic!("sign-in response omitted Set-Cookie: {payload}"));
    (
        cookie,
        payload["data"]["csrf_token"].as_str().unwrap().into(),
    )
}

#[tokio::test]
async fn sign_in_projects_cookie_only_after_complete_interface_boot() {
    let fixture = fixture().await;

    let (status, cookie, payload) = sign_in(&fixture.app, "root", "change-me").await;
    assert_eq!(status, StatusCode::OK, "{payload}");
    assert!(
        cookie.is_some(),
        "successful sign-in must project Set-Cookie"
    );
    assert!(payload["data"]["csrf_token"].as_str().is_some());

    let (status, cookie, payload) = sign_in(&fixture.app, "root", "invalid-password").await;
    assert_eq!(status, StatusCode::UNAUTHORIZED, "{payload}");
    assert!(
        cookie.is_none(),
        "rejected sign-in must not project Set-Cookie"
    );
}

#[tokio::test]
async fn router_publication_fails_closed_without_extension_boot_snapshot() {
    let (mut state, config, database) = fixture_state().await;
    Arc::get_mut(&mut state)
        .expect("fixture state must be uniquely owned before router assembly")
        .extension_boot_snapshot = None;
    let result = std::panic::catch_unwind(AssertUnwindSafe(|| {
        app_with_state_and_config(state, &config)
    }));
    let panic = match result {
        Ok(_) => panic!("missing ExtensionBootSnapshot must fail router publication"),
        Err(panic) => panic,
    };
    let message = panic
        .downcast_ref::<String>()
        .map(String::as_str)
        .or_else(|| panic.downcast_ref::<&str>().copied())
        .expect("router publication panic must contain a message");
    assert!(
        message.contains("extension boot snapshot is unavailable"),
        "unexpected publication failure: {message}"
    );
    drop(database);
}

async fn create_member(app: &Router, cookie: &str, csrf: &str, account: &str, password: &str) {
    let (status, payload) = json_request(
        app,
        "POST",
        "/api/console/settings/members",
        cookie,
        csrf,
        json!({
            "account": account,
            "email": format!("{account}@example.com"),
            "phone": null,
            "password": password,
            "name": account,
            "nickname": account,
            "introduction": "",
            "email_login_enabled": true,
            "phone_login_enabled": false
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
}

async fn session_identity(app: &Router, cookie: &str) -> (Uuid, Uuid) {
    let (status, payload) = get(app, "/api/console/session", cookie).await;
    assert_eq!(status, StatusCode::OK, "{payload}");
    (
        Uuid::parse_str(payload["data"]["actor"]["id"].as_str().unwrap()).unwrap(),
        Uuid::parse_str(
            payload["data"]["session"]["current_workspace_id"]
                .as_str()
                .unwrap(),
        )
        .unwrap(),
    )
}

async fn create_page(
    app: &Router,
    cookie: &str,
    csrf: &str,
    _workspace_id: Uuid,
) -> (Uuid, Uuid, String) {
    let (status, payload) = json_request(
        app,
        "POST",
        "/api/console/frontstage/pages",
        cookie,
        csrf,
        json!({ "title": "Callable fixture", "rank": "a" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
    let page_id = Uuid::parse_str(payload["data"]["page"]["id"].as_str().unwrap()).unwrap();
    let tab_id = Uuid::parse_str(payload["data"]["default_tab"]["id"].as_str().unwrap()).unwrap();
    let document_root_uid = payload["data"]["default_tab"]["document_root_uid"]
        .as_str()
        .unwrap()
        .to_owned();
    let (presentation_status, presentation_payload) = json_request(
        app,
        "PATCH",
        &format!("/api/console/frontstage/pages/{page_id}"),
        cookie,
        csrf,
        json!({ "content_presentation": "tabs" }),
    )
    .await;
    assert_eq!(
        presentation_status,
        StatusCode::OK,
        "{presentation_payload}"
    );
    (page_id, tab_id, document_root_uid)
}

async fn create_tab(
    app: &Router,
    cookie: &str,
    csrf: &str,
    _workspace_id: Uuid,
    page_id: Uuid,
) -> (Uuid, String) {
    let (status, payload) = json_request(
        app,
        "POST",
        &format!("/api/console/frontstage/pages/{page_id}/tabs"),
        cookie,
        csrf,
        json!({ "title": "Second", "route_segment": "second", "rank": "b" }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
    (
        Uuid::parse_str(payload["data"]["id"].as_str().unwrap()).unwrap(),
        payload["data"]["document_root_uid"]
            .as_str()
            .unwrap()
            .to_owned(),
    )
}

async fn catalog_entry(app: &Router, cookie: &str, _workspace_id: Uuid, operation: &str) -> Value {
    let (status, payload) = get(
        app,
        &format!("/api/console/frontstage/interface-capabilities/{operation}"),
        cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{payload}");
    payload["data"].clone()
}

fn document(root_uid: &str) -> Value {
    json!({ "version": 1, "root_uid": root_uid })
}

async fn create_block_node(
    app: &Router,
    cookie: &str,
    csrf: &str,
    _workspace_id: Uuid,
    page_id: Uuid,
    tab_id: Uuid,
    title: &str,
) -> String {
    let (status, payload) = json_request(
        app,
        "POST",
        &format!("/api/console/frontstage/pages/{page_id}/blocks"),
        cookie,
        csrf,
        json!({
            "tab_id": tab_id,
            "title": title,
            "presentation": "page",
            "parent_block_id": null,
            "before_block_id": null,
            "after_block_id": null,
            "source_code": "export default function Block() { return null; }",
            "runtime_descriptor": {}
        }),
    )
    .await;
    assert_eq!(status, StatusCode::CREATED, "{payload}");
    payload["data"]["block_id"].as_str().unwrap().to_owned()
}

#[allow(clippy::too_many_arguments)]
async fn dispatch(
    app: &Router,
    cookie: &str,
    csrf: &str,
    _workspace_id: Uuid,
    page_id: Uuid,
    tab_id: Uuid,
    block_id: &str,
    method: &str,
    path: &str,
    request: Value,
) -> (StatusCode, Value) {
    let body = json!({
        "block_id": block_id,
        "method": method,
        "path": path,
        "request": request
    });
    json_request(
        app,
        "POST",
        &format!(
            "/api/console/frontstage/pages/{page_id}/tabs/{tab_id}/callable-interfaces/dispatch"
        ),
        cookie,
        csrf,
        body,
    )
    .await
}

#[tokio::test]
async fn capability_catalog_pages_lightweight_path_matches_and_loads_one_detail() {
    let fixture = fixture().await;
    let (cookie, _) = login(&fixture.app, "root", "change-me").await;
    let (_, workspace_id) = session_identity(&fixture.app, &cookie).await;
    let (status, payload) = get(
        &fixture.app,
        "/api/console/frontstage/interface-capabilities?path_query=application_conversations&adapter_id=runtime_data_model&method=GET&offset=0&limit=1",
        &cookie,
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{payload}");
    let page = &payload["data"];
    assert_eq!(page["items"].as_array().unwrap().len(), 1, "{payload}");
    assert_eq!(page["total"], 2);
    assert_eq!(page["offset"], 0);
    assert_eq!(page["limit"], 1);
    assert_eq!(page["has_more"], true);
    assert_eq!(page["next_offset"], 1);
    assert!(page["adapter_ids"]
        .as_array()
        .unwrap()
        .contains(&json!("runtime_data_model")));
    assert!(page["methods"].as_array().unwrap().contains(&json!("GET")));

    let summary = &page["items"][0];
    assert_eq!(summary["method"], "GET");
    assert_eq!(summary["adapter_id"], "runtime_data_model");
    assert!(summary["path"]
        .as_str()
        .unwrap()
        .contains("/application_conversations/"));
    assert!(summary.get("parameter_schema").is_none());
    assert!(summary.get("result_schema").is_none());
    assert!(summary.get("name").is_none());

    let interface_id = summary["interface_id"].as_str().unwrap();
    let detail = catalog_entry(&fixture.app, &cookie, workspace_id, interface_id).await;
    assert_eq!(detail["interface_id"], interface_id);
    assert!(detail["parameter_schema"].is_object());
    assert!(detail["result_schema"].is_object());
    assert!(detail["schema_digest"].is_string());

    let (id_search_status, id_search_payload) = get(
        &fixture.app,
        &format!("/api/console/frontstage/interface-capabilities?path_query={interface_id}"),
        &cookie,
    )
    .await;
    assert_eq!(id_search_status, StatusCode::OK, "{id_search_payload}");
    assert_eq!(id_search_payload["data"]["total"], 0);
}

#[tokio::test]
async fn callable_dispatch_uses_method_path_and_current_tab_block_node() {
    let fixture = fixture().await;
    let (cookie, csrf) = login(&fixture.app, "root", "change-me").await;
    let (_, workspace_id) = session_identity(&fixture.app, &cookie).await;
    let (page_id, tab_id, _root_uid) =
        create_page(&fixture.app, &cookie, &csrf, workspace_id).await;
    let (second_tab, _second_root_uid) =
        create_tab(&fixture.app, &cookie, &csrf, workspace_id, page_id).await;
    let first_block = create_block_node(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        tab_id,
        "Block A",
    )
    .await;
    let _first_sibling = create_block_node(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        tab_id,
        "Block B",
    )
    .await;
    let second_block = create_block_node(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        second_tab,
        "Second tab block",
    )
    .await;

    for (target_tab, block, method, path, expected) in [
        (
            tab_id,
            first_block.as_str(),
            "GET",
            "/api/console/missing",
            StatusCode::NOT_FOUND,
        ),
        (
            tab_id,
            "missing-block",
            "GET",
            PAGE_TAB_GET_PATH,
            StatusCode::NOT_FOUND,
        ),
        (
            tab_id,
            first_block.as_str(),
            "POST",
            PAGE_TAB_GET_PATH,
            StatusCode::NOT_FOUND,
        ),
        (
            second_tab,
            second_block.as_str(),
            "GET",
            PAGE_TAB_GET_PATH,
            StatusCode::OK,
        ),
    ] {
        let (status, _) = dispatch(
            &fixture.app,
            &cookie,
            &csrf,
            workspace_id,
            page_id,
            target_tab,
            block,
            method,
            path,
            json!({}),
        )
        .await;
        assert_eq!(status, expected, "{block}/{method}/{path}/{target_tab}");
    }

    let (status, payload) = dispatch(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        tab_id,
        &first_block,
        "GET",
        PAGE_TAB_GET_PATH,
        json!({}),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{payload}");
    assert_eq!(payload["data"]["page"]["id"], page_id.to_string());
}

#[tokio::test]
async fn ac_001_authorized_writable_dispatch_succeeds_without_write_grant() {
    let fixture = fixture().await;
    let (cookie, csrf) = login(&fixture.app, "root", "change-me").await;
    let (_, workspace_id) = session_identity(&fixture.app, &cookie).await;
    let (page_id, tab_id, root_uid) = create_page(&fixture.app, &cookie, &csrf, workspace_id).await;
    let primary_document = document(&root_uid);
    let block_id = create_block_node(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        tab_id,
        "Writable block",
    )
    .await;

    let written = dispatch(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        tab_id,
        &block_id,
        "PUT",
        PAGE_TAB_SAVE_PATH,
        json!({ "body": { "payload": primary_document.clone() } }),
    )
    .await;
    assert_eq!(written.0, StatusCode::OK, "{}", written.1);
}

#[tokio::test]
async fn callable_dispatch_preserves_no_content_and_target_conflict_status() {
    let fixture = fixture().await;
    let (cookie, csrf) = login(&fixture.app, "root", "change-me").await;
    let (_, workspace_id) = session_identity(&fixture.app, &cookie).await;
    let (page_id, first_tab, _first_root_uid) =
        create_page(&fixture.app, &cookie, &csrf, workspace_id).await;
    let (second_tab, _second_root_uid) =
        create_tab(&fixture.app, &cookie, &csrf, workspace_id, page_id).await;

    let first_block = create_block_node(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        first_tab,
        "First delete block",
    )
    .await;
    let second_block = create_block_node(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        second_tab,
        "Second delete block",
    )
    .await;

    let deleted = dispatch(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        first_tab,
        &first_block,
        "DELETE",
        PAGE_TAB_DELETE_PATH,
        json!({}),
    )
    .await;
    assert_eq!(deleted, (StatusCode::NO_CONTENT, Value::Null));

    let conflict = dispatch(
        &fixture.app,
        &cookie,
        &csrf,
        workspace_id,
        page_id,
        second_tab,
        &second_block,
        "DELETE",
        PAGE_TAB_DELETE_PATH,
        json!({}),
    )
    .await;
    assert_eq!(conflict.0, StatusCode::CONFLICT, "{}", conflict.1);
}

#[tokio::test]
async fn callable_dispatch_preserves_target_permission_denial_for_the_page_visitor() {
    let fixture = fixture().await;
    let (root_cookie, root_csrf) = login(&fixture.app, "root", "change-me").await;
    let (_, workspace_id) = session_identity(&fixture.app, &root_cookie).await;
    let (page_id, tab_id, _root_uid) =
        create_page(&fixture.app, &root_cookie, &root_csrf, workspace_id).await;
    let block_id = create_block_node(
        &fixture.app,
        &root_cookie,
        &root_csrf,
        workspace_id,
        page_id,
        tab_id,
        "Members block",
    )
    .await;
    create_member(
        &fixture.app,
        &root_cookie,
        &root_csrf,
        "page-visitor",
        "temp-pass",
    )
    .await;
    let (visibility_status, visibility_payload) = json_request(
        &fixture.app,
        "PUT",
        "/api/console/settings/roles/member/frontstage-routes",
        &root_cookie,
        &root_csrf,
        json!({ "page_ids": [page_id], "tab_ids": [tab_id] }),
    )
    .await;
    assert_eq!(
        visibility_status,
        StatusCode::NO_CONTENT,
        "{visibility_payload}"
    );
    let (visitor_cookie, visitor_csrf) = login(&fixture.app, "page-visitor", "temp-pass").await;

    let denied = dispatch(
        &fixture.app,
        &visitor_cookie,
        &visitor_csrf,
        workspace_id,
        page_id,
        tab_id,
        &block_id,
        "GET",
        "/api/console/settings/members",
        json!({}),
    )
    .await;
    assert_eq!(denied.0, StatusCode::FORBIDDEN, "{}", denied.1);
}

#[path = "_tests/ui_management_routes.rs"]
mod ui_management_routes;

#[path = "_tests/runtime_ordered_tree_cache.rs"]
mod runtime_ordered_tree_cache;

#[path = "_tests/runtime_model_metadata.rs"]
mod runtime_model_metadata;
