use super::*;
use serde_json::{json, Value};
use std::{fs, process::Command};

const TYPE: &str = "acme/notification-fixture/receipt";
const MANIFEST: &str = include_str!("../../../../plugins/fixtures/acme.notification/manifest.yaml");

// Exercise archive intake and the production root approval service. Only worker execution
// is replaced: the runtime port never launches this deliberately inert entry point.
fn package(f: &Fixture, version: &str, incompatible: bool) -> Vec<u8> {
    let mut manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["version"] = json!(version);
    manifest["managed"]["module"]["module_version"] = json!(version);
    if incompatible {
        manifest["notification_types"][0]["config_schema"]["properties"]["token"]["minLength"] =
            json!(2);
    }
    archive_manifest(f, &manifest)
}

fn archive_manifest(f: &Fixture, manifest: &Value) -> Vec<u8> {
    let dir = f
        .root
        .join("notification-packages")
        .join(manifest["version"].as_str().unwrap());
    fs::create_dir_all(dir.join("bin")).unwrap();
    fs::write(
        dir.join("manifest.yaml"),
        serde_json::to_vec(&manifest).unwrap(),
    )
    .unwrap();
    fs::write(dir.join("bin/worker"), b"#!/bin/sh\nexit 1\n").unwrap();
    let archive = Command::new("tar")
        .current_dir(dir)
        .args(["-czf", "-", "manifest.yaml", "bin/worker"])
        .output()
        .unwrap();
    assert!(
        archive.status.success(),
        "{}",
        String::from_utf8_lossy(&archive.stderr)
    );
    archive.stdout
}

async fn upload(f: &Fixture, version: &str, incompatible: bool) -> Uuid {
    f.service
        .install_uploaded_plugin(InstallUploadedPluginCommand {
            actor_user_id: f.actor,
            file_name: "notification.1flowbasepkg".into(),
            package_bytes: package(f, version, incompatible),
        })
        .await
        .unwrap()
        .installation
        .id
}

async fn channel(f: &Fixture, source: Uuid) -> Uuid {
    let id = Uuid::now_v7();
    sqlx::query("insert into notification_instances(id,workspace_id,type_code,installation_id,display_name,config_json,encrypted_secret_json,authorization_revision) values ($1,$2,$3,$4,'Receipts','{\"channel\":\"ops\"}','{\"ciphertext\":\"keep\"}',7)")
        .bind(id).bind(f.workspace.id).bind(TYPE).bind(source).execute(f.store.pool()).await.unwrap();
    id
}

async fn row(f: &Fixture, id: Uuid) -> Value {
    sqlx::query_scalar("select to_jsonb(n) from notification_instances n where id=$1")
        .bind(id)
        .fetch_one(f.store.pool())
        .await
        .unwrap()
}

async fn assert_selected(f: &Fixture, target: Uuid) {
    let assignments = f.store.list_assignments(f.workspace.id).await.unwrap();
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].installation_id, target);
    let approved: bool = sqlx::query_scalar("select exists(select 1 from plugin_contribution_authorizations where workspace_id=$1 and installation_id=$2 and permission='notification.send' and contribution_id='acme.notification-fixture.send' and status='active')")
        .bind(f.workspace.id).bind(target).fetch_one(f.store.pool()).await.unwrap();
    assert!(
        approved,
        "selected notification contribution has no durable approval"
    );
}

async fn assert_migrated(f: &Fixture, id: Uuid, before: &Value, target: Uuid, revision: u64) {
    let mut expected = before.clone();
    let after = row(f, id).await;
    expected["installation_id"] = json!(target);
    expected["authorization_revision"] = json!(revision);
    expected["updated_at"] = after["updated_at"].clone();
    assert_eq!(after, expected);
    assert_selected(f, target).await;
}

#[tokio::test]
async fn managed_enable_and_source_updates_migrate_channels_then_same_current_repairs_third_sibling(
) {
    let f = Fixture::managed().await;
    let old = upload(&f, "1.0.0", false).await;
    let id = channel(&f, old).await;
    let before = row(&f, id).await;
    let bytes = package(&f, "2.0.0", false);
    let middle = f
        .service
        .install_resolved_official_plugin(InstallResolvedOfficialPluginCommand {
            actor_user_id: f.actor,
            plugin_id: "notification-fixture".into(),
            plugin_type: "runtime_extension".into(),
            minimum_host_version: "0.1.0".into(),
            source_kind: "official_registry".into(),
            file_name: "notification.1flowbasepkg".into(),
            expected_checksum: plugin_framework::canonical_manifest_fingerprint(&bytes),
            package_bytes: bytes,
            compatibility_override: None,
            risk_override: Some(PluginRiskOverride {
                reason: "unsigned test fixture".into(),
                acknowledged_warnings: vec!["signature_missing".into()],
            }),
        })
        .await
        .unwrap()
        .installation
        .id;
    assert_migrated(&f, id, &before, middle, 8).await;
    let newest = upload(&f, "3.0.0", false).await;
    assert_migrated(&f, id, &before, newest, 9).await;

    f.assert_state(newest, ACTIVE).await;
    f.enable(old).await;
    assert_migrated(&f, id, &before, old, 10).await;
    f.service
        .disable_plugin(DisablePluginCommand {
            actor_user_id: f.actor,
            installation_id: old,
        })
        .await
        .unwrap();
    f.assert_state(old, DISABLED).await;
    assert_selected(&f, old).await;
    f.enable(newest).await;
    assert_migrated(&f, id, &before, newest, 11).await;

    let historical = channel(&f, middle).await;
    let stale = row(&f, historical).await;
    let settled = row(&f, id).await;
    f.enable(newest).await;
    assert_migrated(&f, historical, &stale, newest, 8).await;
    assert_eq!(row(&f, id).await, settled);
}

#[tokio::test]
async fn managed_enable_incompatible_target_preserves_assignment_and_channel() {
    let f = Fixture::managed().await;
    let incompatible = upload(&f, "1.0.0", true).await;
    let current = upload(&f, "2.0.0", false).await;
    let id = channel(&f, current).await;
    let before = row(&f, id).await;
    let error = f
        .service
        .enable_plugin(EnablePluginCommand {
            actor_user_id: f.actor,
            installation_id: incompatible,
        })
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("notification_type_migration_incompatible"),
        "{error:#}"
    );
    assert_selected(&f, current).await;
    f.assert_state(current, ACTIVE).await;
    assert_eq!(row(&f, id).await, before);
    // Both ingress paths must surface a failed candidate and conserve the prior channel.
    for (version, source_kind) in [("3.0.0", "uploaded"), ("4.0.0", "official_registry")] {
        let error = f
            .service
            .install_extension_node_plugin(InstallExtensionNodePluginCommand {
                actor_user_id: f.actor,
                category: ExtensionCatalogCategory::RuntimeExtensions,
                file_name: "notification.1flowbasepkg".into(),
                package_bytes: package(&f, version, true),
                source_kind: source_kind.into(),
            })
            .await
            .unwrap_err();
        assert!(
            error
                .to_string()
                .contains("notification_type_migration_incompatible"),
            "{error:#}"
        );
        let candidate = f
            .store
            .list_installations()
            .await
            .unwrap()
            .into_iter()
            .find(|i| i.plugin_version == version)
            .unwrap();
        assert_eq!(candidate.desired_state, PluginDesiredState::Disabled);
        assert_selected(&f, current).await;
        f.assert_state(current, ACTIVE).await;
        assert_eq!(row(&f, id).await, before);
    }
}

#[tokio::test]
async fn failing_install_schema_preserves_the_selected_version_and_channel() {
    let f = Fixture::managed().await;
    let old = upload(&f, "1.0.0", false).await;
    let id = channel(&f, old).await;
    let before = row(&f, id).await;
    let mut manifest: Value = serde_json::from_str(MANIFEST).unwrap();
    manifest["version"] = json!("2.0.0");
    manifest["managed"]["module"]["module_version"] = json!("2.0.0");
    manifest["permissions"]["storage"] = json!("host_managed");
    manifest["data_models"] = json!([{"contribution_version":"1flowbase.plugin-data-model/v1","storage_binding":"main","owned_collections":[{"collection_code":"inbox","fields":[{"field_code":"label","field_type":"string","nullable":true}]}]}]);
    manifest["managed"]["module"]["contributions"].as_array_mut().unwrap().push(json!({"contribution_id":"acme.notification-fixture.data","contributor_module_id":"notification-fixture","point_id":"1flowbase.plugin-data.owned-collection","contract_version":"1flowbase.plugin-data-model/v1","mode":"append","required_permissions":["plugin_data.owned.write"]}));
    manifest["managed"]["execution_bindings"].as_array_mut().unwrap().push(json!({"contribution_id":"acme.notification-fixture.data","execution_mode":"declarative_only","runtime":{"protocol":"stdio_json","entry":"manifest.yaml"},"handler":"data","payload":{"kind":"data_models"}}));
    let bytes = archive_manifest(&f, &manifest);
    // Preview succeeds; only the transactional apply can see this failing write.
    sqlx::query("alter table plugin_schema_version_objects add constraint reject_candidate_schema check(owner_version <> '2.0.0')").execute(f.store.pool()).await.unwrap();
    for source in ["uploaded", "official_registry"] {
        let service = PluginManagementService::new(
            f.store.clone(),
            f.runtime.clone(),
            std::sync::Arc::new(NoDownload),
            f.root.join("artifacts"),
        )
        .with_node_id(NODE)
        .with_managed_activation();
        let error = service
            .install_extension_node_plugin_with_schema(InstallExtensionNodePluginCommand {
                actor_user_id: f.actor,
                category: ExtensionCatalogCategory::RuntimeExtensions,
                file_name: "notification.1flowbasepkg".into(),
                package_bytes: bytes.clone(),
                source_kind: source.into(),
            })
            .await
            .unwrap_err();
        assert!(
            format!("{error:#}").contains("reject_candidate_schema"),
            "{error:#}"
        );
        assert_selected(&f, old).await;
        f.assert_state(old, ACTIVE).await;
        assert_eq!(row(&f, id).await, before);
    }
}
