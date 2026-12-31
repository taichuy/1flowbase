use std::{
    collections::{BTreeMap, HashMap},
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use base64::{engine::general_purpose::STANDARD, Engine};
use control_plane::{
    plugin_management::{
        group_installed_extension_families, ExtensionArtifactInstallOutcome,
        ExtensionInstallationService, InstallExtensionArtifactCommand,
    },
    ports::{
        AuthRepository, ExtensionInstallationRepository, PluginRepository,
        UpsertPluginArtifactInstanceInput, UpsertPluginInstallationInput,
    },
};
use ed25519_dalek::{pkcs8::EncodePublicKey, Signer, SigningKey};
use serde_json::json;
use sha2::{Digest, Sha256};
use time::OffsetDateTime;
use tower::ServiceExt;
use uuid::Uuid;

use crate::official_extension_catalog::{
    DownloadedOfficialExtensionArtifact, LocatedOfficialExtensionCatalogEntry,
    OfficialExtensionArtifactDescriptor, OfficialExtensionCatalogEntry,
    OfficialExtensionCatalogEntrySource, OfficialExtensionCatalogPage,
    OfficialExtensionCatalogSearchQuery, OfficialExtensionCatalogSearchResult,
    OfficialExtensionCatalogSourcePort,
};

use super::upload::upload_challenge;
use super::{
    artifact_preflight_challenge, catalog_application_action, default_application_status,
    extension_update_status, is_runtime_uninstall_category, paginate_installed_families,
    project_catalog_entry, project_installed_catalog_joins, requested_installation_identity,
    validate_preflight_overrides, verify_trusted_artifact_signature, ExtensionCenterDependencies,
    InstalledCatalogJoin, InstalledCatalogJoinStatus, PreflightDecision, UploadedExtensionArtifact,
    UploadedExtensionArtifactTestIdentity, UploadedExtensionArtifactTestSignature,
};

#[test]
fn delivery_1545_d6_ac_001_catalog_categories_expose_typed_application_actions() {
    assert_eq!(
        catalog_application_action(super::ExtensionCatalogCategory::Mcp),
        domain::ExtensionApplicationAction::ImportMcp
    );
    assert_eq!(
        catalog_application_action(super::ExtensionCatalogCategory::AgentFlow),
        domain::ExtensionApplicationAction::ImportAgentFlow
    );
    assert_eq!(
        default_application_status(domain::ExtensionApplicationAction::ImportAgentFlow),
        "not_applied"
    );
}

#[test]
fn root_1545_ac_4_catalog_projection_joins_real_local_version_by_stable_plugin_identity() {
    let entry = runtime_entry();
    let installed = HashMap::from([(
        "runtime-extensions:taichuy/openai".to_string(),
        InstalledCatalogJoin::test_new(
            Uuid::now_v7(),
            "0.1.32-dev".to_string(),
            "upload".to_string(),
            "unknown".to_string(),
            InstalledCatalogJoinStatus::Installed,
        ),
    )]);

    let response = project_catalog_entry(
        entry,
        "official",
        &installed,
        &["official-key-2026-04".to_string()],
    );

    assert_eq!(response.version, "0.2.0");
    assert_eq!(response.current_version.as_deref(), Some("0.1.32-dev"));
    assert_eq!(response.installation_status, "installed");
    assert_eq!(response.installation_source.as_deref(), Some("upload"));
    assert_eq!(response.trust, "unknown");
    assert!(response.artifact_kind.is_none());
}

#[test]
fn ac_1785_catalog_projects_missing_runtime_artifact_as_uninstalled() {
    let entry = runtime_entry();
    let installed = HashMap::from([(
        entry.id.clone(),
        InstalledCatalogJoin::test_new(
            Uuid::now_v7(),
            "0.2.0".to_string(),
            "official".to_string(),
            "official".to_string(),
            InstalledCatalogJoinStatus::Uninstalled,
        ),
    )]);

    let response = project_catalog_entry(entry, "official", &installed, &[]);

    assert_eq!(response.installation_status, "uninstalled");
    assert_eq!(response.current_version.as_deref(), Some("0.2.0"));
}

#[test]
fn ac_1785_only_runtime_and_capability_categories_support_hot_uninstall() {
    assert!(is_runtime_uninstall_category(
        domain::ExtensionCategory::RuntimeExtensions
    ));
    assert!(is_runtime_uninstall_category(
        domain::ExtensionCategory::CapabilityPlugins
    ));
    assert!(!is_runtime_uninstall_category(
        domain::ExtensionCategory::HostExtensions
    ));
}

#[test]
fn root_1545_bf1_canonical_catalog_identity_rejects_category_mismatch_and_traversal() {
    let identity = requested_installation_identity(
        super::ExtensionCatalogCategory::RuntimeExtensions,
        "runtime-extensions:taichuy/openai",
        "1.2.0",
        "node-a",
    )
    .unwrap();
    assert_eq!(identity.catalog_id(), "runtime-extensions:taichuy/openai");
    assert_eq!(identity.artifact_id, "openai");
    assert!(requested_installation_identity(
        super::ExtensionCatalogCategory::I18n,
        "runtime-extensions:taichuy/openai",
        "1.2.0",
        "node-a",
    )
    .is_err());
    assert!(requested_installation_identity(
        super::ExtensionCatalogCategory::RuntimeExtensions,
        "runtime-extensions:../openai",
        "1.2.0",
        "node-a",
    )
    .is_err());
    assert!(requested_installation_identity(
        super::ExtensionCatalogCategory::RuntimeExtensions,
        "runtime-extensions:taichuy/openai",
        "../1.2.0",
        "node-a",
    )
    .is_err());
}

#[test]
fn ac_002_catalog_projection_uses_database_current_version_for_stable_identity() {
    let mut newer = installation_record("1.2.0", OffsetDateTime::now_utc());
    newer.is_current = true;
    let older = installation_record("1.1.0", OffsetDateTime::now_utc() - time::Duration::DAY);
    let installed = project_installed_catalog_joins(
        [newer, older],
        super::ExtensionCatalogCategory::RuntimeExtensions,
    );
    let response = project_catalog_entry(runtime_entry(), "official", &installed, &[]);
    assert_eq!(response.current_version.as_deref(), Some("1.2.0"));
}

#[test]
fn ac_001_catalog_join_excludes_missing_versions_and_all_missing_families() {
    let now = OffsetDateTime::now_utc();
    let installed = installation_record("1.0.0", now);
    let mut missing_newer = installation_record("2.0.0", now);
    missing_newer.status = domain::ExtensionInstallationStatus::Missing;
    missing_newer.is_current = true;
    let mut all_missing = installation_record("3.0.0", now);
    all_missing.identity.artifact_id = "missing-only".to_string();
    all_missing.status = domain::ExtensionInstallationStatus::Missing;

    let joins = project_installed_catalog_joins(
        [installed, missing_newer, all_missing],
        super::ExtensionCatalogCategory::RuntimeExtensions,
    );

    assert_eq!(
        joins["runtime-extensions:taichuy/openai"].test_current_version(),
        "1.0.0"
    );
    assert!(!joins.contains_key("runtime-extensions:taichuy/missing-only"));
}

#[test]
fn root_1545_d4_ac_13_paginates_installed_families_instead_of_version_records() {
    let now = OffsetDateTime::now_utc();
    let mut anthropic_old = installation_record("0.1.18", now);
    anthropic_old.identity.artifact_id = "anthropic".to_string();
    let mut anthropic_current = installation_record("0.1.23", now);
    anthropic_current.identity.artifact_id = "anthropic".to_string();
    anthropic_current.is_current = true;
    let mut deepseek = installation_record("0.1.15", now);
    deepseek.identity.artifact_id = "deepseek".to_string();
    let families = group_installed_extension_families([anthropic_old, deepseek, anthropic_current]);

    let (total, next_cursor, first_page) = paginate_installed_families(families, None, 1);
    assert_eq!(total, 2);
    assert_eq!(first_page.len(), 1);
    assert_eq!(first_page[0].installed_versions.len(), 2);
    assert_eq!(
        next_cursor.as_deref(),
        Some("runtime-extensions:taichuy/anthropic")
    );
}

#[test]
fn root_1545_d4_ac_16_treats_catalog_latest_as_current_when_any_local_version_matches() {
    let installed_versions = vec!["0.1.23".to_string(), "0.1.22".to_string()];
    assert_eq!(
        extension_update_status(Some("0.1.22"), &installed_versions),
        "current"
    );
    assert_eq!(
        extension_update_status(Some("0.1.24"), &installed_versions),
        "update_available"
    );
    assert_eq!(
        extension_update_status(None, &installed_versions),
        "unknown_error"
    );
}

fn installation_record(
    version: &str,
    updated_at: OffsetDateTime,
) -> domain::ExtensionInstallationRecord {
    domain::ExtensionInstallationRecord {
        contract_version: None,
        id: Uuid::now_v7(),
        identity: domain::ExtensionInstallationIdentity {
            category: domain::ExtensionCategory::RuntimeExtensions,
            organization: "taichuy".to_string(),
            artifact_id: "openai".to_string(),
            version: version.to_string(),
        },
        source_kind: "official_repository".to_string(),
        trust_level: "verified_official".to_string(),
        expected_checksum: Some("sha256:fixture".to_string()),
        signature_status: domain::ExtensionSignatureStatus::Verified,
        signature_algorithm: Some("ed25519".to_string()),
        signing_key_id: Some("official-key-2026-04".to_string()),
        warnings: Vec::new(),
        receipt: json!({}),
        application_action: domain::ExtensionApplicationAction::ConfigureModelProvider,
        is_system_reserved: false,
        node_id: "node-a".to_string(),
        local_path: Some("/tmp/openai".to_string()),
        local_checksum: Some("sha256:fixture".to_string()),
        status: domain::ExtensionInstallationStatus::Installed,
        is_current: false,
        created_by: Uuid::now_v7(),
        created_at: updated_at,
        updated_at,
    }
}

#[derive(Clone)]
struct CountingCatalogSource {
    calls: Arc<AtomicUsize>,
}

#[derive(Clone)]
struct MixedPageCatalogSource {
    find_calls: Arc<AtomicUsize>,
}

#[derive(Clone)]
struct WorkspaceOnlyCatalogSource {
    workspace_id: Arc<std::sync::Mutex<Option<Uuid>>>,
}

#[async_trait]
impl OfficialExtensionCatalogSourcePort for WorkspaceOnlyCatalogSource {
    async fn search(
        &self,
        _category: &str,
        _query: OfficialExtensionCatalogSearchQuery,
    ) -> anyhow::Result<OfficialExtensionCatalogSearchResult> {
        anyhow::bail!("network egress routes must resolve a workspace before catalog search")
    }

    async fn search_for_workspace(
        &self,
        workspace_id: Uuid,
        category: &str,
        _query: OfficialExtensionCatalogSearchQuery,
    ) -> anyhow::Result<OfficialExtensionCatalogSearchResult> {
        *self.workspace_id.lock().unwrap() = Some(workspace_id);
        Ok(OfficialExtensionCatalogSearchResult {
            source_kind: "official_repository".to_string(),
            freshness: crate::official_extension_catalog::OfficialExtensionCatalogFreshness::Fresh,
            snapshot_locator: "fixture://network-egress".to_string(),
            snapshot_checksum: "sha256:fixture".to_string(),
            category: category.to_string(),
            entries: vec![runtime_entry()],
            next_cursor: None,
            total_entries: 1,
        })
    }

    async fn list_page(
        &self,
        _category: &str,
        _cursor: Option<&str>,
    ) -> anyhow::Result<OfficialExtensionCatalogPage> {
        anyhow::bail!("catalog test only permits the workspace-aware search entry point")
    }

    async fn find_entry(
        &self,
        _category: &str,
        _catalog_id: &str,
    ) -> anyhow::Result<Option<LocatedOfficialExtensionCatalogEntry>> {
        anyhow::bail!("catalog test only permits the workspace-aware search entry point")
    }

    fn resolve_artifact(
        &self,
        _entry: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<OfficialExtensionArtifactDescriptor> {
        anyhow::bail!("catalog test does not resolve artifacts")
    }

    async fn download_artifact(
        &self,
        _entry: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<DownloadedOfficialExtensionArtifact> {
        anyhow::bail!("catalog test does not download artifacts")
    }
}

#[tokio::test]
async fn root_1805_ac_009_catalog_search_resolves_the_current_workspace_route() {
    let (mut state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let workspace_id = Uuid::now_v7();
    let observed_workspace_id = Arc::new(std::sync::Mutex::new(None));
    Arc::get_mut(&mut state)
        .unwrap()
        .official_extension_catalog_source = Arc::new(WorkspaceOnlyCatalogSource {
        workspace_id: Arc::clone(&observed_workspace_id),
    });

    let dependencies = ExtensionCenterDependencies {
        store: state.store.clone(),
        provider_runtime: state.provider_runtime.clone(),
        official_plugin_source: state.official_plugin_source.clone(),
        official_mcp_bundle_source: state.official_mcp_bundle_source.clone(),
        official_extension_catalog_source: state.official_extension_catalog_source.clone(),
        cache_store: state.infrastructure.cache_store(),
        provider_install_root: state.provider_install_root.clone(),
        api_node_id: state.api_node_id.clone(),
        allow_uploaded_host_extensions: state.allow_uploaded_host_extensions,
    };
    let page = super::catalog_page::load_catalog_page(
        &dependencies,
        workspace_id,
        super::ExtensionCatalogCategory::RuntimeExtensions,
        super::ExtensionCatalogGatewayQuery {
            slot_code: None,
            q: None,
            limit: None,
            cursor: None,
            refresh: None,
        },
    )
    .await
    .unwrap();

    assert_eq!(*observed_workspace_id.lock().unwrap(), Some(workspace_id));
    assert_eq!(page.entries.len(), 1);
}

#[async_trait]
impl OfficialExtensionCatalogSourcePort for MixedPageCatalogSource {
    async fn search(
        &self,
        _category: &str,
        _query: crate::official_extension_catalog::OfficialExtensionCatalogSearchQuery,
    ) -> anyhow::Result<crate::official_extension_catalog::OfficialExtensionCatalogSearchResult>
    {
        anyhow::bail!("update check must resolve exact cached catalog identities")
    }

    async fn list_page(
        &self,
        _category: &str,
        _cursor: Option<&str>,
    ) -> anyhow::Result<OfficialExtensionCatalogPage> {
        anyhow::bail!("update check must not treat a search snapshot as a source page")
    }

    async fn find_entry(
        &self,
        category: &str,
        catalog_id: &str,
    ) -> anyhow::Result<Option<LocatedOfficialExtensionCatalogEntry>> {
        self.find_calls.fetch_add(1, Ordering::SeqCst);
        let mut entry = runtime_entry();
        match catalog_id {
            "runtime-extensions:taichuy/openai" => {}
            "runtime-extensions:other/openai" => {
                entry.id = catalog_id.to_string();
                entry.organization = "other".to_string();
                entry.version = "0.3.0".to_string();
                entry.catalog_page = 2;
            }
            _ => return Ok(None),
        }
        Ok(
            (category == entry.category).then_some(LocatedOfficialExtensionCatalogEntry {
                source_kind: "official_repository".to_string(),
                entry,
            }),
        )
    }

    fn resolve_artifact(
        &self,
        _entry: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<OfficialExtensionArtifactDescriptor> {
        anyhow::bail!("update check must not resolve artifacts")
    }

    async fn download_artifact(
        &self,
        _entry: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<DownloadedOfficialExtensionArtifact> {
        anyhow::bail!("update check must not download artifacts")
    }
}

#[async_trait]
impl OfficialExtensionCatalogSourcePort for CountingCatalogSource {
    async fn search(
        &self,
        _category: &str,
        _query: crate::official_extension_catalog::OfficialExtensionCatalogSearchQuery,
    ) -> anyhow::Result<crate::official_extension_catalog::OfficialExtensionCatalogSearchResult>
    {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("catalog network must not be called for an exact local version")
    }

    async fn list_page(
        &self,
        _category: &str,
        _cursor: Option<&str>,
    ) -> anyhow::Result<OfficialExtensionCatalogPage> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("catalog network must not be called for an exact local version")
    }

    async fn find_entry(
        &self,
        _category: &str,
        _catalog_id: &str,
    ) -> anyhow::Result<Option<LocatedOfficialExtensionCatalogEntry>> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("catalog network must not be called for an exact local version")
    }

    fn resolve_artifact(
        &self,
        _entry: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<OfficialExtensionArtifactDescriptor> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("catalog network must not be called for an exact local version")
    }

    async fn download_artifact(
        &self,
        _entry: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<DownloadedOfficialExtensionArtifact> {
        self.calls.fetch_add(1, Ordering::SeqCst);
        anyhow::bail!("catalog network must not be called for an exact local version")
    }
}

#[tokio::test]
async fn root_1545_bf1_exact_local_version_returns_without_catalog_network() {
    let (mut state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let actor = AuthRepository::find_user_for_password_login(
        &state.store,
        domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
        "root",
    )
    .await
    .unwrap()
    .unwrap();
    let bytes = b"local-i18n".to_vec();
    let outcome =
        ExtensionInstallationService::new(state.store.clone(), &state.provider_install_root)
            .install_from_bytes(InstallExtensionArtifactCommand {
                actor_user_id: actor.id,
                category: super::ExtensionCatalogCategory::I18n,
                organization: "taichuy".to_string(),
                artifact_id: "platform".to_string(),
                version: "2.0.1".to_string(),
                node_id: state.api_node_id.clone(),
                artifact_bytes: bytes.clone(),
                source: "official".to_string(),
                trust: "official".to_string(),
                expected_checksum: Some(format!(
                    "sha256:{:x}",
                    base16ct::HexDisplay(&Sha256::digest(&bytes))
                )),
                signature_status: domain::ExtensionSignatureStatus::Verified,
                signature_algorithm: Some("ed25519".to_string()),
                signing_key_id: Some("official-key-2026-04".to_string()),
                declared_warnings: Vec::new(),
                risk_override: None,
                confirmation_receipt: None,
                application_action: domain::ExtensionApplicationAction::ActivateI18n,
            })
            .await
            .unwrap();
    assert!(matches!(
        outcome,
        ExtensionArtifactInstallOutcome::Installed { .. }
    ));

    let calls = Arc::new(AtomicUsize::new(0));
    Arc::get_mut(&mut state)
        .unwrap()
        .official_extension_catalog_source = Arc::new(CountingCatalogSource {
        calls: Arc::clone(&calls),
    });
    let app = crate::app_with_state_and_config(state, &crate::_tests::support::test_config());
    let (cookie, csrf) =
        crate::_tests::support::login_and_capture_cookie(&app, "root", "change-me").await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/extension-center/install")
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "category": "i18n",
                        "catalog_id": "i18n:taichuy/platform",
                        "version": "2.0.1"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let payload: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(
        payload["data"]["installation"]["catalog_id"],
        "i18n:taichuy/platform"
    );
    assert_eq!(calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn api_f2_update_check_resolves_mixed_source_pages_without_catalog_page_contract() {
    let (mut state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let find_calls = Arc::new(AtomicUsize::new(0));
    Arc::get_mut(&mut state)
        .unwrap()
        .official_extension_catalog_source = Arc::new(MixedPageCatalogSource {
        find_calls: Arc::clone(&find_calls),
    });
    let app = crate::app_with_state_and_config(state, &crate::_tests::support::test_config());
    let (cookie, csrf) =
        crate::_tests::support::login_and_capture_cookie(&app, "root", "change-me").await;
    let response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/extension-center/update-check")
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "category": "runtime-extensions",
                        "items": [
                            {
                                "catalog_id": "runtime-extensions:taichuy/openai",
                                "current_version": "0.2.0",
                                "installed_versions": ["0.2.0"]
                            },
                            {
                                "catalog_id": "runtime-extensions:other/openai",
                                "current_version": "0.2.0",
                                "installed_versions": ["0.2.0"]
                            }
                        ]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let payload: serde_json::Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert!(payload["data"].get("catalog_page").is_none());
    assert_eq!(payload["data"]["items"][0]["status"], "current");
    assert_eq!(payload["data"]["items"][1]["status"], "update_available");
    assert_eq!(find_calls.load(Ordering::SeqCst), 2);
}

#[tokio::test]
async fn ac_002_ac_005_agent_flow_versions_select_and_delete_through_generic_routes() {
    let (state, _database_url) = crate::_tests::support::test_api_state_with_database_url().await;
    let _schema_guard = Arc::clone(&state);
    let actor = AuthRepository::find_user_for_password_login(
        &state.store,
        domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
        "root",
    )
    .await
    .unwrap()
    .unwrap();
    let install = |version: &str, bytes: &[u8]| InstallExtensionArtifactCommand {
        actor_user_id: actor.id,
        category: super::ExtensionCatalogCategory::AgentFlow,
        organization: "taichuy".to_string(),
        artifact_id: "fixture-flow".to_string(),
        version: version.to_string(),
        node_id: state.api_node_id.clone(),
        artifact_bytes: bytes.to_vec(),
        source: "official".to_string(),
        trust: "official".to_string(),
        expected_checksum: Some(format!(
            "sha256:{:x}",
            base16ct::HexDisplay(&Sha256::digest(bytes))
        )),
        signature_status: domain::ExtensionSignatureStatus::Verified,
        signature_algorithm: Some("ed25519".to_string()),
        signing_key_id: Some("official-key-2026-04".to_string()),
        declared_warnings: Vec::new(),
        risk_override: None,
        confirmation_receipt: None,
        application_action: domain::ExtensionApplicationAction::ImportAgentFlow,
    };
    let service =
        ExtensionInstallationService::new(state.store.clone(), &state.provider_install_root);
    let ExtensionArtifactInstallOutcome::Installed {
        installation: older,
        ..
    } = service
        .install_from_bytes(install("1.0.0", b"agent-flow-v1"))
        .await
        .unwrap()
    else {
        panic!("signed Agent Flow fixture should install");
    };
    let ExtensionArtifactInstallOutcome::Installed {
        installation: newer,
        ..
    } = service
        .install_from_bytes(install("2.0.0", b"agent-flow-v2"))
        .await
        .unwrap()
    else {
        panic!("signed Agent Flow update should install");
    };
    let store = state.store.clone();
    let state_api_node_id = state.api_node_id.clone();
    let app = crate::app_with_state_and_config(state, &crate::_tests::support::test_config());
    let (cookie, csrf) =
        crate::_tests::support::login_and_capture_cookie(&app, "root", "change-me").await;

    let selected = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{}/select",
                    older.id
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(selected.status(), StatusCode::OK);

    let blocked_delete = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{}",
                    older.id
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked_delete.status(), StatusCode::CONFLICT);

    let selected_newer = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{}/select",
                    newer.id
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(selected_newer.status(), StatusCode::OK);

    let deleted = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{}",
                    older.id
                ))
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deleted.status(), StatusCode::OK);
    let removed = ExtensionInstallationRepository::find_extension_installation(
        &store,
        &state_api_node_id,
        &older.identity,
    )
    .await
    .unwrap();
    assert!(removed.is_none());
    let remaining = ExtensionInstallationRepository::find_extension_installation(
        &store,
        &state_api_node_id,
        &newer.identity,
    )
    .await
    .unwrap()
    .unwrap();
    assert!(remaining.is_current);
}

#[tokio::test]
async fn ac_001_deletes_runtime_extension_as_a_preserving_family_uninstall() {
    let (state, _database_url) = crate::_tests::support::test_api_state_with_database_url().await;
    let _schema_guard = Arc::clone(&state);
    let actor = AuthRepository::find_user_for_password_login(
        &state.store,
        domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
        "root",
    )
    .await
    .unwrap()
    .unwrap();
    let installation_id = Uuid::now_v7();
    let artifact_path = std::path::PathBuf::from(&state.provider_install_root)
        .join("installed")
        .join("runtime-uninstall-fixture")
        .join("0.1.0");
    std::fs::create_dir_all(&artifact_path).unwrap();
    PluginRepository::upsert_installation(
        &state.store,
        &UpsertPluginInstallationInput {
            installation_id,
            category: domain::ExtensionCategory::RuntimeExtensions,
            organization: "taichuy".to_string(),
            provider_code: "runtime_uninstall_fixture".to_string(),
            plugin_id: "runtime_uninstall_fixture@0.1.0".to_string(),
            plugin_version: "0.1.0".to_string(),
            contract_version: plugin_framework::provider_contract::CURRENT_PROVIDER_CONTRACT
                .to_string(),
            protocol: "stdio_json".to_string(),
            display_name: "Runtime Uninstall Fixture".to_string(),
            source_kind: "uploaded".to_string(),
            trust_level: "checksum_only".to_string(),
            verification_status: domain::PluginVerificationStatus::Valid,
            desired_state: domain::PluginDesiredState::ActiveRequested,
            expected_checksum: None,
            signature_status: domain::ExtensionSignatureStatus::Missing,
            signature_algorithm: None,
            signing_key_id: None,
            metadata_json: json!({}),
            is_system_reserved: false,
            actor_user_id: actor.id,
        },
    )
    .await
    .unwrap();
    PluginRepository::upsert_artifact_instance(
        &state.store,
        &UpsertPluginArtifactInstanceInput {
            node_id: state.api_node_id.clone(),
            installation_id,
            local_version: Some("0.1.0".to_string()),
            local_checksum: None,
            local_path: Some(artifact_path.display().to_string()),
            package_path: None,
            manifest_fingerprint: None,
            artifact_status: domain::PluginArtifactInstanceStatus::Ready,
            runtime_status: domain::PluginRuntimeStatus::Active,
            availability_status: domain::PluginAvailabilityStatus::Available,
            checked_at: OffsetDateTime::now_utc(),
            last_error: None,
            is_current: true,
        },
    )
    .await
    .unwrap();

    let store = state.store.clone();
    let api_node_id = state.api_node_id.clone();
    let app = crate::app_with_state_and_config(state, &crate::_tests::support::test_config());
    let (cookie, csrf) =
        crate::_tests::support::login_and_capture_cookie(&app, "root", "change-me").await;
    let uninstall = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{installation_id}"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(uninstall.status(), StatusCode::OK);
    let payload: serde_json::Value =
        serde_json::from_slice(&to_bytes(uninstall.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(payload["data"]["status"], "missing");
    assert!(payload["data"]["local_path"].is_null());
    assert!(!artifact_path.exists());
    assert!(PluginRepository::get_installation(&store, installation_id)
        .await
        .unwrap()
        .is_some());
    let artifact = PluginRepository::get_artifact_instance(&store, &api_node_id, installation_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        artifact.availability_status,
        domain::PluginAvailabilityStatus::ArtifactMissing
    );

    let repeated = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{installation_id}"
                ))
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(repeated.status(), StatusCode::OK);
}

#[tokio::test]
async fn ac_008_deletes_capability_plugin_as_a_preserving_family_uninstall() {
    let (state, _database_url) = crate::_tests::support::test_api_state_with_database_url().await;
    let _schema_guard = Arc::clone(&state);
    let actor = AuthRepository::find_user_for_password_login(
        &state.store,
        domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
        "root",
    )
    .await
    .unwrap()
    .unwrap();
    let installation_id = Uuid::now_v7();
    let artifact_path = std::path::PathBuf::from(&state.provider_install_root)
        .join("installed")
        .join("capability-uninstall-fixture")
        .join("0.1.0");
    std::fs::create_dir_all(&artifact_path).unwrap();
    PluginRepository::upsert_installation(
        &state.store,
        &UpsertPluginInstallationInput {
            installation_id,
            category: domain::ExtensionCategory::CapabilityPlugins,
            organization: "taichuy".to_string(),
            provider_code: "capability_uninstall_fixture".to_string(),
            plugin_id: "capability_uninstall_fixture@0.1.0".to_string(),
            plugin_version: "0.1.0".to_string(),
            contract_version: plugin_framework::provider_contract::CURRENT_PROVIDER_CONTRACT
                .to_string(),
            protocol: "stdio_json".to_string(),
            display_name: "Capability Uninstall Fixture".to_string(),
            source_kind: "uploaded".to_string(),
            trust_level: "checksum_only".to_string(),
            verification_status: domain::PluginVerificationStatus::Valid,
            desired_state: domain::PluginDesiredState::ActiveRequested,
            expected_checksum: None,
            signature_status: domain::ExtensionSignatureStatus::Missing,
            signature_algorithm: None,
            signing_key_id: None,
            metadata_json: json!({}),
            is_system_reserved: false,
            actor_user_id: actor.id,
        },
    )
    .await
    .unwrap();
    PluginRepository::upsert_artifact_instance(
        &state.store,
        &UpsertPluginArtifactInstanceInput {
            node_id: state.api_node_id.clone(),
            installation_id,
            local_version: Some("0.1.0".to_string()),
            local_checksum: None,
            local_path: Some(artifact_path.display().to_string()),
            package_path: None,
            manifest_fingerprint: None,
            artifact_status: domain::PluginArtifactInstanceStatus::Ready,
            runtime_status: domain::PluginRuntimeStatus::Active,
            availability_status: domain::PluginAvailabilityStatus::Available,
            checked_at: OffsetDateTime::now_utc(),
            last_error: None,
            is_current: true,
        },
    )
    .await
    .unwrap();

    let store = state.store.clone();
    let api_node_id = state.api_node_id.clone();
    let app = crate::app_with_state_and_config(state, &crate::_tests::support::test_config());
    let (cookie, csrf) =
        crate::_tests::support::login_and_capture_cookie(&app, "root", "change-me").await;
    let uninstall = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{installation_id}"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(uninstall.status(), StatusCode::OK);
    assert!(!artifact_path.exists());
    assert!(PluginRepository::get_installation(&store, installation_id)
        .await
        .unwrap()
        .is_some());
    let artifact = PluginRepository::get_artifact_instance(&store, &api_node_id, installation_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        artifact.availability_status,
        domain::PluginAvailabilityStatus::ArtifactMissing
    );
}

#[tokio::test]
async fn deletes_single_inactive_runtime_version_with_scope_version_and_blocks_current() {
    let (state, _database_url) = crate::_tests::support::test_api_state_with_database_url().await;
    let _schema_guard = Arc::clone(&state);
    let actor = AuthRepository::find_user_for_password_login(
        &state.store,
        domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
        "root",
    )
    .await
    .unwrap()
    .unwrap();
    let active_id = Uuid::now_v7();
    let old_id = Uuid::now_v7();
    let active_dir = std::path::PathBuf::from(&state.provider_install_root)
        .join("installed")
        .join("runtime-version-delete-fixture")
        .join("0.2.0");
    let old_dir = std::path::PathBuf::from(&state.provider_install_root)
        .join("installed")
        .join("runtime-version-delete-fixture")
        .join("0.1.0");
    let old_package = std::path::PathBuf::from(&state.provider_install_root)
        .join("packages")
        .join("runtime-version-delete-fixture-0.1.0.1flowbasepkg");
    std::fs::create_dir_all(&active_dir).unwrap();
    std::fs::create_dir_all(&old_dir).unwrap();
    std::fs::create_dir_all(old_package.parent().unwrap()).unwrap();
    std::fs::write(&old_package, b"fixture-pkg").unwrap();

    for (id, version, is_current, dir, pkg) in [
        (active_id, "0.2.0", true, &active_dir, None),
        (
            old_id,
            "0.1.0",
            false,
            &old_dir,
            Some(old_package.display().to_string()),
        ),
    ] {
        PluginRepository::upsert_installation(
            &state.store,
            &UpsertPluginInstallationInput {
                installation_id: id,
                category: domain::ExtensionCategory::RuntimeExtensions,
                organization: "taichuy".to_string(),
                provider_code: "runtime_version_delete_fixture".to_string(),
                plugin_id: format!("runtime_version_delete_fixture@{version}"),
                plugin_version: version.to_string(),
                contract_version: plugin_framework::provider_contract::CURRENT_PROVIDER_CONTRACT
                    .to_string(),
                protocol: "stdio_json".to_string(),
                display_name: "Runtime Version Delete Fixture".to_string(),
                source_kind: "uploaded".to_string(),
                trust_level: "checksum_only".to_string(),
                verification_status: domain::PluginVerificationStatus::Valid,
                desired_state: domain::PluginDesiredState::ActiveRequested,
                expected_checksum: None,
                signature_status: domain::ExtensionSignatureStatus::Missing,
                signature_algorithm: None,
                signing_key_id: None,
                metadata_json: json!({}),
                is_system_reserved: false,
                actor_user_id: actor.id,
            },
        )
        .await
        .unwrap();
        PluginRepository::upsert_artifact_instance(
            &state.store,
            &UpsertPluginArtifactInstanceInput {
                node_id: state.api_node_id.clone(),
                installation_id: id,
                local_version: Some(version.to_string()),
                local_checksum: None,
                local_path: Some(dir.display().to_string()),
                package_path: pkg,
                manifest_fingerprint: None,
                artifact_status: domain::PluginArtifactInstanceStatus::Ready,
                runtime_status: if is_current {
                    domain::PluginRuntimeStatus::Active
                } else {
                    domain::PluginRuntimeStatus::Inactive
                },
                availability_status: domain::PluginAvailabilityStatus::Available,
                checked_at: OffsetDateTime::now_utc(),
                last_error: None,
                is_current,
            },
        )
        .await
        .unwrap();
    }

    let store = state.store.clone();
    let api_node_id = state.api_node_id.clone();
    let app = crate::app_with_state_and_config(state, &crate::_tests::support::test_config());
    let (cookie, csrf) =
        crate::_tests::support::login_and_capture_cookie(&app, "root", "change-me").await;

    let invalid_scope = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{old_id}?scope=unknown"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(invalid_scope.status(), StatusCode::BAD_REQUEST);

    let blocked_current = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{active_id}?scope=version"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(blocked_current.status(), StatusCode::CONFLICT);
    let blocked_body: serde_json::Value = serde_json::from_slice(
        &to_bytes(blocked_current.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(blocked_body["code"], "extension_current_version");
    assert!(active_dir.exists());

    let deleted_old = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!(
                    "/api/console/settings/extension-center/installed/{old_id}?scope=version"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(deleted_old.status(), StatusCode::OK);
    assert!(!old_dir.exists());
    assert!(!old_package.exists());
    assert!(active_dir.exists());
    assert!(
        PluginRepository::get_artifact_instance(&store, &api_node_id, old_id)
            .await
            .unwrap()
            .is_none()
    );
    let active_artifact = PluginRepository::get_artifact_instance(&store, &api_node_id, active_id)
        .await
        .unwrap()
        .unwrap();
    assert!(active_artifact.is_current);
    assert_eq!(
        active_artifact.artifact_status,
        domain::PluginArtifactInstanceStatus::Ready
    );
}

#[test]
fn root_1545_ac_4_catalog_projection_does_not_fabricate_uninstalled_artifact_kind() {
    let mut entry = runtime_entry();
    entry.signature = None;
    entry.checksum = None;
    entry.host_version_requirement = ">=99.0.0".to_string();

    let response = project_catalog_entry(entry, "official", &HashMap::new(), &[]);

    assert!(response.current_version.is_none());
    assert_eq!(response.installation_status, "not_installed");
    assert!(response.artifact_kind.is_none());
    assert_eq!(response.trust, "unknown");
    assert_eq!(
        response
            .warnings
            .iter()
            .map(|warning| warning.code.as_str())
            .collect::<Vec<_>>(),
        vec![
            "signature_missing",
            "checksum_missing",
            "below_minimum_host_version"
        ]
    );
    for warning in &response.warnings {
        assert!(!warning.message.is_empty());
        assert_eq!(
            warning.overridable,
            warning.code != "below_minimum_host_version"
        );
    }
    let compatibility = response.compatibility.unwrap();
    assert_eq!(compatibility.reason, "below_minimum_host_version");
    assert_eq!(compatibility.minimum_host_version, "99.0.0");
    assert!(!compatibility.current_host_version.is_empty());
}

#[test]
fn root_1545_ac_5_preflight_requires_exact_integrity_and_compatibility_acknowledgement() {
    let mut entry = runtime_entry();
    entry.host_version_requirement = ">=99.0.0".to_string();
    let descriptor = OfficialExtensionArtifactDescriptor {
        locator_kind: "release_asset".to_string(),
        locator: "https://example.test/plugin.1flowbasepkg".to_string(),
        expected_checksum: None,
        signature: None,
        platform: None,
    };
    let mut challenge = artifact_preflight_challenge(&entry, &descriptor, &[]);
    // The legacy challenge must still require both exact acknowledgements.
    let legacy = challenge.compatibility.as_mut().unwrap();
    legacy.current_host_version = "0.6.12".into();
    legacy.minimum_host_version = "0.6.13".into();
    assert_eq!(
        challenge
            .warnings
            .iter()
            .map(|warning| warning.code.as_str())
            .collect::<Vec<_>>(),
        vec!["checksum_missing", "signature_missing"]
    );
    assert!(matches!(
        validate_preflight_overrides(&challenge, None, None).unwrap(),
        PreflightDecision::Challenge
    ));
    let risk = super::PluginRiskOverrideBody {
        reason: "Operator accepts development artifact".to_string(),
        acknowledged_warnings: vec![
            "checksum_missing".to_string(),
            "signature_missing".to_string(),
        ],
    };
    assert!(matches!(
        validate_preflight_overrides(&challenge, Some(&risk), None).unwrap(),
        PreflightDecision::Challenge
    ));
    let compatibility = challenge.compatibility.as_ref().unwrap();
    let compatibility_override = super::PluginCompatibilityOverrideBody {
        reason: compatibility.reason.clone(),
        acknowledged_current_host_version: compatibility.current_host_version.clone(),
        acknowledged_minimum_host_version: compatibility.minimum_host_version.clone(),
    };
    let stale = super::PluginCompatibilityOverrideBody {
        reason: compatibility.reason.clone(),
        acknowledged_current_host_version: "0.6.11".into(),
        acknowledged_minimum_host_version: compatibility.minimum_host_version.clone(),
    };
    let Err(error) = validate_preflight_overrides(&challenge, Some(&risk), Some(&stale)) else {
        panic!("a legacy receipt must identify the current host");
    };
    assert!(matches!(
        error
            .0
            .downcast_ref::<control_plane::errors::ControlPlaneError>(),
        Some(control_plane::errors::ControlPlaneError::InvalidInput(
            "extension_compatibility_override"
        ))
    ));
    let PreflightDecision::Accepted(Some(receipt)) =
        validate_preflight_overrides(&challenge, Some(&risk), Some(&compatibility_override))
            .unwrap()
    else {
        panic!("an exact legacy acknowledgement must return a receipt");
    };
    assert_eq!(
        receipt["compatibility_override"],
        json!(compatibility_override)
    );
    assert_eq!(receipt["risk_override"], json!(risk));
}

#[test]
fn upload_and_catalog_hard_minimum_preempts_risk_and_compatibility_overrides() {
    let mut entry = runtime_entry();
    entry.host_version_requirement = ">=99.0.0".into();
    let catalog = artifact_preflight_challenge(
        &entry,
        &OfficialExtensionArtifactDescriptor {
            locator_kind: "release_asset".into(),
            locator: "https://example.test/plugin.1flowbasepkg".into(),
            expected_checksum: None,
            signature: None,
            platform: None,
        },
        &[],
    );
    let upload = upload_challenge(&UploadedExtensionArtifact::test_new(
        UploadedExtensionArtifactTestIdentity {
            category: super::ExtensionCatalogCategory::RuntimeExtensions,
            organization: "acme".into(),
            artifact_id: "runtime".into(),
            version: "1.0.0".into(),
        },
        Some("99.0.0".into()),
        true,
        UploadedExtensionArtifactTestSignature {
            signature_status: domain::ExtensionSignatureStatus::Missing,
            signature_algorithm: None,
            signing_key_id: None,
        },
        domain::ExtensionApplicationAction::None,
    ));
    for challenge in [catalog, upload] {
        let compatibility = challenge.compatibility.as_ref().unwrap();
        assert_eq!(compatibility.minimum_host_version, "99.0.0");
        let risk = super::PluginRiskOverrideBody {
            reason: "accept risk".into(),
            acknowledged_warnings: challenge
                .warnings
                .iter()
                .map(|item| item.code.clone())
                .collect(),
        };
        let ack = super::PluginCompatibilityOverrideBody {
            reason: compatibility.reason.clone(),
            acknowledged_current_host_version: compatibility.current_host_version.clone(),
            acknowledged_minimum_host_version: compatibility.minimum_host_version.clone(),
        };
        for (risk, ack) in [(None, None), (Some(&risk), Some(&ack))] {
            let error = validate_preflight_overrides(&challenge, risk, ack)
                .err()
                .expect("must not offer confirmation");
            assert!(matches!(
                error
                    .0
                    .downcast_ref::<control_plane::errors::ControlPlaneError>(),
                Some(control_plane::errors::ControlPlaneError::Conflict(
                    "plugin_host_version_below_minimum"
                ))
            ));
            assert!(error.0.to_string().contains("99.0.0"));
        }
    }
}

#[test]
fn root_1545_ac_5_uploaded_invalid_signature_remains_overridable() {
    let challenge = upload_challenge(&UploadedExtensionArtifact::test_new(
        UploadedExtensionArtifactTestIdentity {
            category: super::ExtensionCatalogCategory::I18n,
            organization: "taichuy".to_string(),
            artifact_id: "platform".to_string(),
            version: "2.0.1".to_string(),
        },
        None,
        false,
        UploadedExtensionArtifactTestSignature {
            signature_status: domain::ExtensionSignatureStatus::Invalid,
            signature_algorithm: Some("ed25519".to_string()),
            signing_key_id: Some("unknown".to_string()),
        },
        domain::ExtensionApplicationAction::ActivateI18n,
    ));
    assert_eq!(
        challenge
            .warnings
            .iter()
            .map(|warning| warning.code.as_str())
            .collect::<Vec<_>>(),
        vec!["checksum_missing", "signature_invalid"]
    );
    assert!(challenge.warnings.iter().all(|warning| warning.overridable));
}

#[test]
fn signed_i18n_artifact_requires_cryptographic_verification_before_install() {
    let signing_key = SigningKey::from_bytes(&[7_u8; 32]);
    let bytes = b"signed-i18n-seed".to_vec();
    let checksum = format!("sha256:{:x}", base16ct::HexDisplay(&Sha256::digest(&bytes)));
    let signature = STANDARD.encode(signing_key.sign(&bytes).to_bytes());
    let trusted_keys = vec![plugin_framework::TrustedPublicKey {
        key_id: "official-key-2026-04".to_string(),
        algorithm: "ed25519".to_string(),
        public_key_pem: signing_key
            .verifying_key()
            .to_public_key_pem(Default::default())
            .unwrap(),
    }];
    let downloaded = DownloadedOfficialExtensionArtifact {
        descriptor: OfficialExtensionArtifactDescriptor {
            locator_kind: "release_asset".to_string(),
            locator: "https://example.test/i18n.json".to_string(),
            expected_checksum: Some(checksum),
            signature: Some(json!({
                "algorithm": "ed25519",
                "key_id": "official-key-2026-04",
                "signature": signature,
            })),
            platform: None,
        },
        file_name: "i18n.json".to_string(),
        artifact_bytes: bytes,
    };

    verify_trusted_artifact_signature(&downloaded, &trusted_keys).unwrap();
    let mut tampered = downloaded;
    tampered.artifact_bytes[0] ^= 1;
    assert!(verify_trusted_artifact_signature(&tampered, &trusted_keys).is_err());
}

fn runtime_entry() -> OfficialExtensionCatalogEntry {
    OfficialExtensionCatalogEntry {
        id: "runtime-extensions:taichuy/openai".to_string(),
        name: "OpenAI".to_string(),
        category: "runtime-extensions".to_string(),
        organization: "taichuy".to_string(),
        artifact: "openai".to_string(),
        version: "0.2.0".to_string(),
        description: "OpenAI runtime extension".to_string(),
        host_version_requirement: ">=0.3.0".to_string(),
        slot_codes: vec!["model_provider".to_string()],
        keywords: vec!["openai".to_string()],
        source: OfficialExtensionCatalogEntrySource {
            kind: "runtime_extension_manifest".to_string(),
            locator: "runtime-extensions/@taichuy/openai/manifest.yaml".to_string(),
            metadata: BTreeMap::from([("plugin_id".to_string(), json!("1flowbase.openai"))]),
        },
        signature: Some(json!({
            "algorithm": "ed25519",
            "key_id": "official-key-2026-04"
        })),
        checksum: Some(format!("sha256:{}", "a".repeat(64))),
        download_locator: json!({
            "kind": "platform_release_assets",
            "artifacts": []
        }),
        catalog_page: 1,
    }
}
