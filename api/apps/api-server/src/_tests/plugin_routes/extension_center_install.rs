//! Real HTTP + PostgreSQL intake: public catalog identity is independent of installation routing.
use crate::_tests::extension_bus::managed_snapshot_tests::RuntimeFixture;
use crate::_tests::support::{login_and_capture_cookie, test_app_with_official_extension_source};
use crate::official_extension_catalog::{
    DownloadedOfficialExtensionArtifact, LocatedOfficialExtensionCatalogEntry,
    OfficialExtensionArtifactDescriptor, OfficialExtensionCatalogEntry,
    OfficialExtensionCatalogEntrySource, OfficialExtensionCatalogFreshness,
    OfficialExtensionCatalogPage, OfficialExtensionCatalogPageMetadata,
    OfficialExtensionCatalogSearchQuery, OfficialExtensionCatalogSearchResult,
    OfficialExtensionCatalogSourcePort,
};
use async_trait::async_trait;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    Router,
};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc};
use tower::ServiceExt;

#[derive(Clone)]
struct ManagedCatalog {
    entry: OfficialExtensionCatalogEntry,
    bytes: Vec<u8>,
}

impl ManagedCatalog {
    fn new() -> Self {
        Self::version("1.0.0")
    }

    fn version(version: &str) -> Self {
        let fixture = crate::api_workspace_root()
            .unwrap()
            .join("plugins/fixtures/acme.notification");
        let worker = PathBuf::from(
            std::env::var_os("NOTIFICATION_WORKER_FIXTURE")
                .expect("prebuild the real SDK notification_worker"),
        );
        assert!(worker.is_absolute() && worker.is_file());
        let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
            Vec::new(),
            flate2::Compression::default(),
        ));
        let mut manifest: Value =
            serde_json::from_slice(&std::fs::read(fixture.join("manifest.yaml")).unwrap()).unwrap();
        manifest["version"] = json!(version);
        manifest["managed"]["module"]["module_version"] = json!(version);
        let manifest = serde_json::to_vec(&manifest).unwrap();
        let mut header = tar::Header::new_gnu();
        header.set_mode(0o644);
        header.set_size(manifest.len() as u64);
        archive
            .append_data(&mut header, "manifest.yaml", manifest.as_slice())
            .unwrap();
        archive.append_path_with_name(worker, "bin/worker").unwrap();
        let bytes = archive.into_inner().unwrap().finish().unwrap();
        Self {
            entry: OfficialExtensionCatalogEntry {
                id: "runtime-extensions:acme/notification-fixture".into(),
                name: "Managed notification".into(),
                category: "runtime-extensions".into(),
                organization: "acme".into(),
                artifact: "notification-fixture".into(),
                version: version.into(),
                description: "SDK notification install fixture".into(),
                host_version_requirement: ">=0.1.0".into(),
                slot_codes: vec![],
                keywords: vec![],
                source: OfficialExtensionCatalogEntrySource {
                    kind: "runtime_extension_manifest".into(),
                    locator: "fixture://notification/manifest.yaml".into(),
                    metadata: BTreeMap::from([
                        ("plugin_id".into(), json!("acme.notification-fixture")),
                        ("plugin_type".into(), json!("runtime_extension")),
                    ]),
                },
                signature: None,
                checksum: Some(format!(
                    "sha256:{:x}",
                    base16ct::HexDisplay(&Sha256::digest(&bytes))
                )),
                download_locator: json!({"kind":"https","locator":"https://example.test/notification.1flowbasepkg"}),
                catalog_page: 1,
            },
            bytes,
        }
    }

    fn request_body(&self) -> Value {
        json!({
            "category":self.entry.category, "catalog_id":self.entry.id,
            "version":self.entry.version,
            "risk_override":{
                "reason":"isolated unsigned SDK fixture",
                "acknowledged_warnings":["signature_missing"]
            }
        })
    }
}

#[async_trait]
impl OfficialExtensionCatalogSourcePort for ManagedCatalog {
    async fn search(
        &self,
        category: &str,
        _: OfficialExtensionCatalogSearchQuery,
    ) -> anyhow::Result<OfficialExtensionCatalogSearchResult> {
        let entries = (category == self.entry.category)
            .then(|| self.entry.clone())
            .into_iter()
            .collect::<Vec<_>>();
        Ok(OfficialExtensionCatalogSearchResult {
            category: category.into(),
            source_kind: "official_repository".into(),
            freshness: OfficialExtensionCatalogFreshness::Fresh,
            snapshot_checksum: "sha256:fixture".into(),
            snapshot_locator: "fixture://catalog".into(),
            total_entries: entries.len(),
            next_cursor: None,
            entries,
        })
    }
    async fn list_page(
        &self,
        category: &str,
        _: Option<&str>,
    ) -> anyhow::Result<OfficialExtensionCatalogPage> {
        Ok(OfficialExtensionCatalogPage {
            source_kind: "official_registry".into(),
            category: category.into(),
            metadata: OfficialExtensionCatalogPageMetadata {
                page: 1,
                cursor: "start".into(),
                checksum: "sha256:fixture".into(),
                locator: "fixture://catalog".into(),
                next_cursor: None,
                page_size: 100,
                total_entries: 1,
                freshness: OfficialExtensionCatalogFreshness::Fresh,
            },
            entries: vec![self.entry.clone()],
        })
    }
    async fn find_entry(
        &self,
        category: &str,
        catalog_id: &str,
    ) -> anyhow::Result<Option<LocatedOfficialExtensionCatalogEntry>> {
        Ok(
            (category == self.entry.category && catalog_id == self.entry.id).then(|| {
                LocatedOfficialExtensionCatalogEntry {
                    source_kind: "official_repository".into(),
                    entry: self.entry.clone(),
                }
            }),
        )
    }
    fn resolve_artifact(
        &self,
        _: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<OfficialExtensionArtifactDescriptor> {
        Ok(OfficialExtensionArtifactDescriptor {
            locator_kind: "https".into(),
            locator: "https://example.test/notification.1flowbasepkg".into(),
            expected_checksum: self.entry.checksum.clone(),
            signature: None,
            platform: None,
        })
    }
    async fn download_artifact(
        &self,
        entry: &OfficialExtensionCatalogEntry,
    ) -> anyhow::Result<DownloadedOfficialExtensionArtifact> {
        Ok(DownloadedOfficialExtensionArtifact {
            file_name: "notification.1flowbasepkg".into(),
            artifact_bytes: self.bytes.clone(),
            descriptor: self.resolve_artifact(entry)?,
        })
    }
}

async fn install(app: &Router, cookie: &str, csrf: &str, body: &Value) -> (StatusCode, Value) {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/extension-center/install")
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(body.to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    (status, body)
}

async fn installed(app: &Router, cookie: &str) -> Vec<Value> {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/extension-center/installed?limit=100")
                .header("cookie", cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    body["data"]["entries"].as_array().unwrap().clone()
}

async fn managed_app(source: ManagedCatalog) -> (Router, RuntimeFixture) {
    // The common route fixture has no managed composition. Assemble the same real
    // runtime fixture used by notification lifecycle tests for the successful install.
    let (mut state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let runtime = RuntimeFixture::new(&state);
    let notifications = Arc::new(
        control_plane::notifications::NotificationService::new(
            runtime.store.clone(),
            state.provider_secret_master_key.clone(),
        )
        .with_provider(Arc::new(
            crate::notification_runtime::ManagedNotificationProvider::new(
                runtime.composition.clone(),
            ),
        )),
    );
    let state_mut = Arc::get_mut(&mut state).unwrap();
    state_mut.store = runtime.store.clone();
    state_mut.provider_runtime = runtime.services.clone();
    state_mut.notification_service = notifications;
    let mut config = crate::_tests::support::test_config();
    // Allow the real (possibly unstripped) SDK worker plus multipart framing.
    config.plugin_upload_max_bytes = config.plugin_upload_max_bytes.max(source.bytes.len() * 2);
    state_mut.official_extension_catalog_source = Arc::new(source);
    let app = crate::app_with_state_and_config(state, &config);
    (app, runtime)
}

#[tokio::test]
async fn managed_runtime_catalog_install_succeeds_and_is_idempotent() {
    let source = ManagedCatalog::new();
    let body = source.request_body();
    let (app, runtime) = managed_app(source).await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let (status, first) = install(&app, &cookie, &csrf, &body).await;
    assert_eq!(status, StatusCode::CREATED, "{first}");
    assert_eq!(
        first["data"]["installation"]["artifact_id"],
        "notification-fixture"
    );
    assert_eq!(first["data"]["installation"]["version"], "1.0.0");
    // The install receipt describes the artifact; the inventory endpoint enriches
    // it with the current desired state and local runtime status.
    let inventory = installed(&app, &cookie).await;
    let installation = inventory
        .iter()
        .find(|row| row["id"] == first["data"]["installation"]["id"])
        .unwrap();
    assert_eq!(installation["desired_state"], "active_requested");
    assert_eq!(installation["runtime_status"], "active");
    let snapshot = runtime.services.runtime_backend().snapshot().await.unwrap();
    let mode = serde_json::to_value(snapshot.os_isolation_mode).unwrap();
    assert_eq!(installation["os_isolation_mode"], mode);
    assert_eq!(first["data"]["installation"]["os_isolation_mode"], mode);
    assert!(installation.get("os_isolation_capabilities").is_none());
    assert_eq!(installation["availability_status"], "available");
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/communications/types")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let types: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    let notification = types["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|item| item["type_code"] == "acme/notification-fixture/receipt")
        .unwrap();
    assert_eq!(notification["available"], true, "{notification}");
    // The installed coordinates do not authorize another selection. Even on a
    // cache hit the unsigned official release requires explicit confirmation.
    let mut unconfirmed = body.clone();
    unconfirmed.as_object_mut().unwrap().remove("risk_override");
    let (status, challenge) = install(&app, &cookie, &csrf, &unconfirmed).await;
    assert_eq!(status, StatusCode::CONFLICT, "{challenge}");
    assert_eq!(challenge["code"], "extension_risk_confirmation_required");
    let (status, second) = install(&app, &cookie, &csrf, &body).await;
    assert_eq!(status, StatusCode::OK, "{second}");
    assert_eq!(
        first["data"]["installation"]["id"],
        second["data"]["installation"]["id"]
    );
    assert_eq!(second["data"]["local_artifact_was_present"], true);
    assert_eq!(
        installed(&app, &cookie)
            .await
            .iter()
            .filter(|row| row["artifact_id"] == "notification-fixture")
            .count(),
        1
    );
    runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn cached_node_upload_requires_confirmation_before_switching() {
    let first = ManagedCatalog::new();
    let second = ManagedCatalog::version("1.0.1");
    let (app, runtime) = managed_app(first.clone()).await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    for (archive, confirm, expected, selected) in [
        (&first, true, StatusCode::CREATED, "1.0.0"),
        (&second, true, StatusCode::CREATED, "1.0.1"),
        (&first, false, StatusCode::CONFLICT, "1.0.1"),
        (&first, true, StatusCode::OK, "1.0.0"),
    ] {
        let boundary = "cached-node-upload";
        let mut body = Vec::new();
        if confirm {
            let risk = json!({"reason":"isolated fixture", "acknowledged_warnings":["checksum_missing", "signature_missing"]});
            body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"risk_override\"\r\n\r\n{risk}\r\n").as_bytes());
        }
        body.extend_from_slice(format!("--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"fixture.1flowbasepkg\"\r\n\r\n").as_bytes());
        body.extend_from_slice(&archive.bytes);
        body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
        let response = app
            .clone()
            .oneshot(
                Request::post("/api/console/settings/extension-center/install-upload")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header(
                        "content-type",
                        format!("multipart/form-data; boundary={boundary}"),
                    )
                    .body(Body::from(body))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let bytes = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        assert_eq!(status, expected, "{}", String::from_utf8_lossy(&bytes));
        if !confirm {
            let body: Value = serde_json::from_slice(&bytes).unwrap();
            assert_eq!(body["code"], "extension_risk_confirmation_required");
        }
        let assigned: Vec<String> = sqlx::query_scalar(
            "select i.artifact_version from plugin_assignments a join extension_installations i on i.id = a.installation_id where i.artifact_id = 'notification-fixture'",
        )
        .fetch_all(runtime.store.pool())
        .await
        .unwrap();
        assert_eq!(assigned, [selected]);
    }
    runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn generic_official_managed_install_establishes_workspace_scope_before_enable() {
    let source = ManagedCatalog::new();
    let (app, runtime) = managed_app(source).await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/plugins/install-official")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "plugin_id":"acme.notification-fixture",
                        "risk_override":{"reason":"isolated unsigned SDK fixture",
                            "acknowledged_warnings":["signature_missing"]}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(status, StatusCode::CREATED, "{body}");
    assert_eq!(
        body["data"]["installation"]["desired_state"],
        "active_requested"
    );
    assert_eq!(
        body["data"]["installation"]["local_artifact"]["runtime_status"],
        "active"
    );
    assert_eq!(
        installed(&app, &cookie)
            .await
            .iter()
            .filter(|row| row["artifact_id"] == "notification-fixture")
            .count(),
        1
    );
    runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn managed_runtime_catalog_mismatches_reject_before_installation() {
    let baseline = ManagedCatalog::new();
    for mismatch in [
        "type",
        "plugin_id",
        "artifact",
        "organization",
        "version",
        "category",
    ] {
        let mut source = baseline.clone();
        match mismatch {
            "type" => {
                source
                    .entry
                    .source
                    .metadata
                    .insert("plugin_type".into(), json!("model_provider"));
            }
            "plugin_id" => {
                source
                    .entry
                    .source
                    .metadata
                    .insert("plugin_id".into(), json!("acme.other"));
            }
            "artifact" => {
                source.entry.artifact = "other".into();
                source.entry.id = "runtime-extensions:acme/other".into();
            }
            "organization" => {
                source.entry.organization = "other".into();
                source.entry.id = "runtime-extensions:other/notification-fixture".into();
            }
            "version" => source.entry.version = "9.9.9".into(),
            "category" => {
                source.entry.category = "capability-plugins".into();
                source.entry.id = "capability-plugins:acme/notification-fixture".into();
            }
            _ => unreachable!(),
        }
        let body = source.request_body();
        let app = test_app_with_official_extension_source(Arc::new(source)).await;
        let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
        let (status, response) = install(&app, &cookie, &csrf, &body).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "{mismatch}: {response}");
        assert_eq!(
            response["code"], "extension_artifact_identity",
            "{mismatch}: {response}"
        );
        assert!(
            installed(&app, &cookie)
                .await
                .iter()
                .all(|row| row["artifact_id"] != "notification-fixture"),
            "{mismatch}"
        );
    }
}
