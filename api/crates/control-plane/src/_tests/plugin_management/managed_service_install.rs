use super::support::{
    actor_with_permissions, seed_test_installation, MemoryOfficialPluginSource,
    MemoryPluginManagementRepository, MemoryProviderRuntime,
};
use crate::{
    plugin_management::{
        ExtensionCatalogCategory, InstallExtensionNodePluginCommand, PluginManagementService,
    },
    ports::{PluginRepository, UpdatePluginDesiredStateInput},
};
use domain::PluginDesiredState;
use std::sync::Arc;
use uuid::Uuid;

// These lifecycle unit tests start after approval. Real approval/schema behavior is
// exercised by the API + PostgreSQL activation_permissions fixture.
struct PreparedManagedFixture;
#[async_trait::async_trait]
impl crate::plugin_management::ManagedPluginActivationPort for PreparedManagedFixture {
    async fn prepare(&self, _: &domain::ActorContext, _: Uuid) -> anyhow::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn managed_upgrade_and_enable_replace_the_active_owner_without_preactivating_target() {
    for source in [
        Some("uploaded"),
        Some("official_registry"),
        Some("mirror_registry"),
        None,
    ] {
        let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
            Uuid::now_v7(),
            &["plugin_config.configure.all"],
        ));
        let runtime = MemoryProviderRuntime::default();
        let install_root =
            std::env::temp_dir().join(format!("managed-owner-switch-{}", Uuid::now_v7()));
        let service = PluginManagementService::new(
            repository.clone(),
            runtime.clone(),
            Arc::new(MemoryOfficialPluginSource::default()),
            &install_root,
        )
        .with_managed_activation_preparation(Arc::new(PreparedManagedFixture));
        let command = |version: &str, source: &str| InstallExtensionNodePluginCommand {
            actor_user_id: repository.actor.user_id,
            category: ExtensionCatalogCategory::RuntimeExtensions,
            file_name: "managed.1flowbasepkg".into(),
            package_bytes: package(version),
            source_kind: source.into(),
        };
        let target = service
            .stage_extension_node_for_test(command("0.1.0", "official_registry"))
            .await
            .unwrap();
        assert_eq!(
            target.installation.desired_state,
            PluginDesiredState::Disabled
        );
        assert!(runtime.loaded_installations().await.is_empty());
        let previous = service
            .install_extension_node_plugin(command("0.2.0", "uploaded"))
            .await
            .unwrap();
        assert_eq!(
            previous.installation.desired_state,
            PluginDesiredState::ActiveRequested
        );
        let error = if let Some(source) = source {
            service
                .install_extension_node_plugin(command("0.1.0", source))
                .await
                .unwrap_err()
        } else {
            service
                .enable_plugin(crate::plugin_management::EnablePluginCommand {
                    actor_user_id: repository.actor.user_id,
                    installation_id: target.installation.id,
                })
                .await
                .unwrap_err()
        };
        // The inert runtime rejects switching. Both real entry points must reach that port,
        // preserving the old owner instead of calling ordinary activation for the target.
        assert!(error
            .to_string()
            .contains("managed installation switching is not configured"));
        assert_eq!(
            runtime.loaded_installations().await,
            vec![previous.installation.id]
        );
        let installations = repository.list_installations().await.unwrap();
        let active = installations
            .iter()
            .filter(|i| i.desired_state == PluginDesiredState::ActiveRequested)
            .map(|i| i.id)
            .collect::<Vec<_>>();
        assert_eq!(active, vec![previous.installation.id]);
        assert_eq!(
            installations
                .iter()
                .find(|i| i.id == target.installation.id)
                .unwrap()
                .desired_state,
            PluginDesiredState::Disabled
        );
        let task = repository
            .list_tasks()
            .await
            .unwrap()
            .into_iter()
            .find(|task| task.task_kind == domain::PluginTaskKind::SwitchVersion)
            .unwrap();
        assert_eq!(task.status, domain::PluginTaskStatus::Failed);
        assert_eq!(
            task.status_message.as_deref(),
            Some(error.to_string().as_str())
        );
        assert_eq!(task.workspace_id, None);
        assert_eq!(
            task.detail_json["previous_installation_id"],
            previous.installation.id.to_string()
        );
        assert_eq!(
            task.detail_json["target_installation_id"],
            target.installation.id.to_string()
        );
        std::fs::remove_dir_all(install_root).unwrap();
    }
}

fn package(version: &str) -> Vec<u8> {
    package_variant(version, false)
}

fn package_variant(version: &str, exported: bool) -> Vec<u8> {
    let mut manifest = format!(
        r#"manifest_version: 2
plugin_id: managed_fixture
version: {version}
publisher_namespace: acme
vendor: acme
display_name: Managed fixture
description: Managed installation lifecycle fixture
source_kind: uploaded
trust_level: unverified
consumption_kind: runtime_extension
execution_mode: process_per_call
slot_codes: []
binding_targets: [system]
selection_mode: assignment_then_select
minimum_host_version: 0.1.0
contract_version: 1flowbase.extension-bus/v1
schema_version: 1flowbase.plugin.manifest/v2
permissions: {{network: none, secrets: none, storage: none, mcp: none, subprocess: deny}}
runtime: {{protocol: stdio_json_multiplex_v1, entry: bin/fixture}}
managed:
  module:
    bus_version: v1
    module_id: managed_fixture
    module_version: {version}
    module_kind: runtime
    contributions:
      - contribution_id: managed_fixture.list
        contributor_module_id: managed_fixture
        point_id: 1flowbase.managed-service.operation
        contract_version: "1"
        mode: append
        required_permissions: [service.execute]
  execution_bindings:
    - contribution_id: managed_fixture.list
      execution_mode: process_per_call
      runtime: {{protocol: stdio_json_multiplex_v1, entry: bin/fixture}}
      handler: list
managed_service:
  scope: system
  feature: {{feature_id: managed_fixture.settings, label: Fixture, description: Manage fixture, route_id: fixture, path: /settings/fixture}}
  operations:
    - interface_id: managed_fixture.list
      contribution_id: managed_fixture.list
      method: GET
      path: /api/console/managed-services/managed_fixture/items
      summary: List items
      description: List shared items.
      input_schema: {{type: object}}
      output_schema: {{type: object}}
"#
    );
    if exported {
        manifest = manifest.replace("storage: none", "storage: host_managed");
        manifest = manifest.replace(
            "  execution_bindings:\n",
            r#"      - contribution_id: managed_fixture.data
        contributor_module_id: managed_fixture
        point_id: 1flowbase.plugin-data.owned-collection
        contract_version: 1flowbase.plugin-data-model/v1
        mode: append
        required_permissions: [plugin_data.owned.write]
  execution_bindings:
    - contribution_id: managed_fixture.data
      execution_mode: declarative_only
      runtime: {protocol: stdio_json, entry: manifest.yaml}
      handler: data
      payload: {kind: data_models}
"#,
        );
        manifest.push_str(
            r#"
data_models:
  - contribution_version: 1flowbase.plugin-data-model/v1
    storage_binding: main
    owned_collections:
      - collection_code: connections
        fields: [{field_code: host_id, field_type: string, nullable: false}]
resource_exports:
  - resource_code: connections-v1
    collections:
      - collection_code: connections
        access: read_only
"#,
        );
    }
    let encoder = flate2::GzBuilder::new()
        .mtime(0)
        .write(Vec::new(), flate2::Compression::default());
    let mut archive = tar::Builder::new(encoder);
    for (name, bytes, mode) in [
        ("manifest.yaml", manifest.as_bytes(), 0o644),
        ("bin/fixture", b"#!/bin/sh\nexit 0\n".as_slice(), 0o755),
    ] {
        let mut header = tar::Header::new_gnu();
        header.set_size(bytes.len() as u64);
        header.set_mode(mode);
        header.set_cksum();
        archive.append_data(&mut header, name, bytes).unwrap();
    }
    archive.into_inner().unwrap().finish().unwrap()
}

#[tokio::test]
async fn generic_official_system_managed_first_install_enables_and_retry_preserves_intent() {
    use crate::plugin_management::{
        InstallResolvedOfficialPluginCommand, PluginRiskOverride, PLUGIN_RISK_SIGNATURE_MISSING,
    };
    use sha2::Digest;
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        Uuid::now_v7(),
        &["plugin_config.configure.all"],
    ));
    let runtime = MemoryProviderRuntime::default();
    let install_root =
        std::env::temp_dir().join(format!("generic-system-install-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        runtime.clone(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    )
    .with_managed_activation_preparation(Arc::new(PreparedManagedFixture));
    let bytes = package("0.1.0");
    let command = || InstallResolvedOfficialPluginCommand {
        actor_user_id: repository.actor.user_id,
        plugin_id: "acme.managed_fixture".into(),
        plugin_type: "runtime_extension".into(),
        minimum_host_version: "0.1.0".into(),
        source_kind: "official_registry".into(),
        file_name: "managed.1flowbasepkg".into(),
        package_bytes: bytes.clone(),
        expected_checksum: format!(
            "sha256:{:x}",
            base16ct::HexDisplay(&sha2::Sha256::digest(&bytes))
        ),
        compatibility_override: None,
        risk_override: Some(PluginRiskOverride {
            reason: "isolated unsigned fixture".into(),
            acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
        }),
    };
    let first = service
        .install_resolved_official_plugin(command())
        .await
        .unwrap();
    assert_eq!(
        first.installation.desired_state,
        PluginDesiredState::ActiveRequested
    );
    for state in [
        PluginDesiredState::Disabled,
        PluginDesiredState::ActiveRequested,
    ] {
        repository
            .update_desired_state(&UpdatePluginDesiredStateInput {
                installation_id: first.installation.id,
                actor_user_id: repository.actor.user_id,
                desired_state: state,
            })
            .await
            .unwrap();
        let retry = service
            .install_resolved_official_plugin(command())
            .await
            .unwrap();
        assert_eq!(retry.installation.id, first.installation.id);
        assert_eq!(retry.installation.desired_state, state);
    }
    assert_eq!(
        runtime.loaded_installations().await,
        vec![first.installation.id]
    );
    assert!(repository
        .list_assigned_installation_ids()
        .await
        .unwrap()
        .is_empty());
    let tasks = repository.list_tasks().await.unwrap();
    assert_eq!(
        tasks
            .iter()
            .filter(|task| task.task_kind == domain::PluginTaskKind::Enable)
            .count(),
        1
    );
    assert_eq!(
        tasks
            .iter()
            .filter(|task| task.task_kind == domain::PluginTaskKind::Install)
            .count(),
        3
    );
    std::fs::remove_dir_all(install_root).unwrap();
}

#[tokio::test]
async fn failed_upload_and_retry_report_activation_failure_and_leave_target_disabled() {
    let repository =
        MemoryPluginManagementRepository::new(actor_with_permissions(Uuid::now_v7(), &[]));
    repository
        .set_console_operation(
            domain::ConsolePolicyGroup::settings_feature("system.extension-center").unwrap(),
            "extension_center.install.upload",
        )
        .await;
    let runtime = MemoryProviderRuntime::default();
    let install_root = std::env::temp_dir().join(format!("managed-install-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        runtime.clone(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    )
    .for_extension_center_console_operation("extension_center.install.upload");
    let command = |version: &str| InstallExtensionNodePluginCommand {
        actor_user_id: repository.actor.user_id,
        category: ExtensionCatalogCategory::RuntimeExtensions,
        file_name: "managed.1flowbasepkg".into(),
        package_bytes: package(version),
        source_kind: "uploaded".into(),
    };
    for _ in 0..2 {
        let error = service
            .install_extension_node_plugin(command("0.1.0"))
            .await
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("managed_activation_not_configured"));
    }
    let records = repository.list_installations().await.unwrap();
    assert_eq!(records.len(), 1);
    let first = &records[0];
    assert_eq!(first.desired_state, PluginDesiredState::Disabled);
    repository
        .update_desired_state(&UpdatePluginDesiredStateInput {
            installation_id: first.id,
            actor_user_id: repository.actor.user_id,
            desired_state: PluginDesiredState::ActiveRequested,
        })
        .await
        .unwrap();
    let upgrade = service
        .install_extension_node_plugin(command("0.2.0"))
        .await
        .unwrap_err();
    assert!(upgrade
        .to_string()
        .contains("managed_activation_not_configured"));
    let upgrade = repository
        .list_installations()
        .await
        .unwrap()
        .into_iter()
        .find(|installation| installation.plugin_version == "0.2.0")
        .unwrap();
    assert_eq!(upgrade.desired_state, PluginDesiredState::Disabled);
    assert_eq!(
        repository
            .get_installation(first.id)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
    assert!(runtime.loaded_installations().await.is_empty());
    assert!(repository
        .list_tasks()
        .await
        .unwrap()
        .iter()
        .any(
            |task| task.task_kind == domain::PluginTaskKind::SwitchVersion
                && task.status == domain::PluginTaskStatus::Failed
        ));
    assert!(repository
        .audit_events()
        .await
        .iter()
        .all(|event| event == "plugin.installed"));
    // Every common-service entry fails closed if managed preparation was not composed.
    let error = service
        .enable_plugin(crate::plugin_management::EnablePluginCommand {
            actor_user_id: repository.actor.user_id,
            installation_id: upgrade.id,
        })
        .await
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("managed_activation_not_configured"));
    assert_eq!(
        repository
            .get_installation(upgrade.id)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::Disabled
    );
    assert!(runtime.loaded_installations().await.is_empty());
    std::fs::remove_dir_all(install_root).unwrap();
}

#[tokio::test]
async fn boot_scans_system_service_without_individual_runtime_activation() {
    let repository =
        MemoryPluginManagementRepository::new(actor_with_permissions(Uuid::now_v7(), &[]));
    repository
        .set_console_operation(
            domain::ConsolePolicyGroup::settings_feature("system.extension-center").unwrap(),
            "extension_center.install.upload",
        )
        .await;
    let runtime = MemoryProviderRuntime::default();
    let install_root = std::env::temp_dir().join(format!("managed-boot-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        runtime.clone(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    )
    .for_extension_center_console_operation("extension_center.install.upload");
    let mut managed_ids = Vec::new();
    for version in ["0.1.0", "0.2.0"] {
        let installed = service
            .stage_extension_node_for_test(InstallExtensionNodePluginCommand {
                actor_user_id: repository.actor.user_id,
                category: ExtensionCatalogCategory::RuntimeExtensions,
                file_name: "managed.1flowbasepkg".into(),
                package_bytes: package(version),
                source_kind: "official_registry".into(),
            })
            .await
            .unwrap();
        managed_ids.push(installed.installation.id);
    }
    repository
        .update_desired_state(&UpdatePluginDesiredStateInput {
            installation_id: managed_ids[0],
            actor_user_id: repository.actor.user_id,
            desired_state: PluginDesiredState::ActiveRequested,
        })
        .await
        .unwrap();
    let legacy_id = seed_test_installation(
        &repository,
        &install_root,
        "legacy_fixture",
        "0.1.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    let legacy = repository
        .get_installation(legacy_id)
        .await
        .unwrap()
        .unwrap();
    // A legacy record's storage scope alone must never opt it into system managed activation.
    assert_eq!(legacy.scope_id, domain::SYSTEM_SCOPE_ID);
    assert!(repository
        .list_assigned_installation_ids()
        .await
        .unwrap()
        .is_empty());
    assert!(runtime.loaded_installations().await.is_empty());
    service.reconcile_all_installations().await.unwrap();
    assert!(
        runtime.loaded_installations().await.is_empty(),
        "managed packages must be activated by the scope composition, not individually"
    );
    assert_eq!(
        repository
            .get_installation(managed_ids[1])
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::Disabled
    );
    assert_eq!(
        repository
            .get_installation(legacy_id)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
    std::fs::remove_dir_all(install_root).unwrap();
}

#[tokio::test]
async fn system_family_switch_selects_enabled_version_without_workspace_assignment() {
    use crate::plugin_management::SwitchPluginVersionCommand;

    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        Uuid::now_v7(),
        &["plugin_config.configure.all"],
    ));
    repository
        .set_console_operation(
            domain::ConsolePolicyGroup::settings_feature("system.extension-center").unwrap(),
            "extension_center.install.upload",
        )
        .await;
    let install_root = std::env::temp_dir().join(format!("managed-switch-{}", Uuid::now_v7()));
    let source = Arc::new(MemoryOfficialPluginSource::default());
    let installer = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        source.clone(),
        &install_root,
    )
    .for_extension_center_console_operation("extension_center.install.upload");
    let mut ids = Vec::new();
    for version in ["0.1.0", "0.2.0"] {
        ids.push(
            installer
                .stage_extension_node_for_test(InstallExtensionNodePluginCommand {
                    actor_user_id: repository.actor.user_id,
                    category: ExtensionCatalogCategory::RuntimeExtensions,
                    file_name: "managed.1flowbasepkg".into(),
                    package_bytes: package(version),
                    source_kind: "official_registry".into(),
                })
                .await
                .unwrap()
                .installation
                .id,
        );
    }
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        source,
        &install_root,
    )
    .with_managed_activation_preparation(Arc::new(PreparedManagedFixture));
    let switch = || SwitchPluginVersionCommand {
        actor_user_id: repository.actor.user_id,
        provider_code: "managed_fixture".into(),
        target_installation_id: ids[1],
    };
    // No system owner and no workspace selection: the first switch activates
    // its target without manufacturing a workspace assignment.
    let initial = service
        .switch_version(SwitchPluginVersionCommand {
            actor_user_id: repository.actor.user_id,
            provider_code: "managed_fixture".into(),
            target_installation_id: ids[0],
        })
        .await
        .unwrap();
    assert_eq!(initial.task_kind, domain::PluginTaskKind::SwitchVersion);
    assert_eq!(initial.status, domain::PluginTaskStatus::Succeeded);
    assert_eq!(initial.workspace_id, None);
    assert_eq!(
        repository
            .get_installation(ids[0])
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
    assert!(repository
        .list_assigned_installation_ids()
        .await
        .unwrap()
        .is_empty());
    // The inert fixture runtime intentionally cannot publish: reaching this error proves
    // selection succeeded; the durable task identifies the exact source and system scope.
    let unavailable = service.switch_version(switch()).await.unwrap_err();
    assert!(unavailable
        .to_string()
        .contains("managed installation switching is not configured"));
    let task = repository
        .list_tasks()
        .await
        .unwrap()
        .into_iter()
        .find(|task| {
            task.task_kind == domain::PluginTaskKind::SwitchVersion
                && task.installation_id == Some(ids[1])
        })
        .unwrap();
    assert_eq!(task.status, domain::PluginTaskStatus::Failed);
    assert_eq!(
        task.status_message.as_deref(),
        Some(unavailable.to_string().as_str())
    );
    assert_eq!(task.workspace_id, None);
    assert_eq!(
        task.detail_json["previous_installation_id"],
        ids[0].to_string()
    );
    assert_eq!(
        task.detail_json["target_installation_id"],
        ids[1].to_string()
    );
    assert!(repository
        .list_assigned_installation_ids()
        .await
        .unwrap()
        .is_empty());
    repository
        .update_desired_state(&UpdatePluginDesiredStateInput {
            installation_id: ids[1],
            actor_user_id: repository.actor.user_id,
            desired_state: PluginDesiredState::ActiveRequested,
        })
        .await
        .unwrap();
    let ambiguous = service.switch_version(switch()).await.unwrap_err();
    assert!(ambiguous
        .to_string()
        .contains("managed_active_installation_ambiguous"));
    std::fs::remove_dir_all(install_root).unwrap();
}

#[tokio::test]
async fn rejected_managed_enable_restores_only_its_own_selection() {
    use crate::plugin_management::EnablePluginCommand;
    for (prior, concurrent, activation_fails, audit_fails) in [
        (PluginDesiredState::Disabled, None, true, false),
        (PluginDesiredState::ActiveRequested, None, true, false),
        (
            PluginDesiredState::Disabled,
            Some(PluginDesiredState::ActiveRequested),
            true,
            false,
        ),
        (PluginDesiredState::Disabled, None, false, false),
        (PluginDesiredState::Disabled, None, false, true),
    ] {
        let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
            Uuid::now_v7(),
            &["plugin_config.configure.all"],
        ));
        repository
            .set_console_operation(
                domain::ConsolePolicyGroup::settings_feature("system.extension-center").unwrap(),
                "extension_center.install.upload",
            )
            .await;
        let runtime = MemoryProviderRuntime::default();
        let source = Arc::new(MemoryOfficialPluginSource::default());
        let install_root =
            std::env::temp_dir().join(format!("managed-rejected-enable-{}", Uuid::now_v7()));
        let installer = PluginManagementService::new(
            repository.clone(),
            runtime.clone(),
            source.clone(),
            &install_root,
        )
        .for_extension_center_console_operation("extension_center.install.upload");
        let installation = installer
            .stage_extension_node_for_test(InstallExtensionNodePluginCommand {
                actor_user_id: repository.actor.user_id,
                category: ExtensionCatalogCategory::RuntimeExtensions,
                file_name: "managed.1flowbasepkg".into(),
                package_bytes: package("0.1.0"),
                source_kind: "official_registry".into(),
            })
            .await
            .unwrap()
            .installation;
        repository
            .update_desired_state(&UpdatePluginDesiredStateInput {
                installation_id: installation.id,
                actor_user_id: repository.actor.user_id,
                desired_state: prior,
            })
            .await
            .unwrap();
        if activation_fails {
            runtime
                .fail_activation(concurrent.map(|state| (repository.clone(), state)))
                .await;
        }
        if audit_fails {
            repository.fail_next_audit().await;
        }
        let service = PluginManagementService::new(
            repository.clone(),
            runtime.clone(),
            source.clone(),
            &install_root,
        )
        .with_managed_activation_preparation(Arc::new(PreparedManagedFixture));
        let result = service
            .enable_plugin(EnablePluginCommand {
                actor_user_id: repository.actor.user_id,
                installation_id: installation.id,
            })
            .await;
        if activation_fails {
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("fixture managed candidate rejected"));
        } else if audit_fails {
            assert!(result
                .unwrap_err()
                .to_string()
                .contains("fixture audit write rejected"));
        } else {
            assert!(result.is_ok());
        }
        let expected = if activation_fails {
            concurrent.unwrap_or(prior)
        } else {
            PluginDesiredState::ActiveRequested
        };
        assert_eq!(
            repository
                .get_installation(installation.id)
                .await
                .unwrap()
                .unwrap()
                .desired_state,
            expected
        );
        if expected == PluginDesiredState::Disabled {
            let boot_runtime = MemoryProviderRuntime::default();
            PluginManagementService::new(
                repository.clone(),
                boot_runtime.clone(),
                source,
                &install_root,
            )
            .reconcile_all_installations()
            .await
            .unwrap();
            assert!(
                boot_runtime.loaded_installations().await.is_empty(),
                "rejected ready artifact must not be boot-selected"
            );
        }
        std::fs::remove_dir_all(install_root).unwrap();
    }
}

#[tokio::test]
async fn provider_archive_install_persists_verified_schema_for_live_resource_resolution_without_grants(
) {
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        Uuid::now_v7(),
        &["plugin_config.configure.all"],
    ));
    let install_root =
        std::env::temp_dir().join(format!("provider-export-install-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    );
    let receipt = service
        .stage_extension_node_for_test(InstallExtensionNodePluginCommand {
            actor_user_id: repository.actor.user_id,
            category: ExtensionCatalogCategory::RuntimeExtensions,
            file_name: "provider.1flowbasepkg".into(),
            package_bytes: package_variant("0.1.25", true),
            source_kind: "official_registry".into(),
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.installation.desired_state,
        PluginDesiredState::Disabled
    );
    assert_eq!(
        receipt.installation.metadata_json["resource_exports"][0]["resource_code"],
        "connections-v1"
    );
    assert_eq!(
        receipt.installation.metadata_json["data_models"][0]["owned_collections"][0]
            ["collection_code"],
        "connections"
    );
    assert_eq!(
        receipt.installation.metadata_json["plugin_dependencies"],
        serde_json::json!([])
    );
    assert_eq!(
        receipt.installation.metadata_json["resource_imports"],
        serde_json::json!([])
    );
    std::fs::remove_dir_all(install_root).unwrap();
}

#[tokio::test]
async fn binaryless_shell_surface_installs_and_toggles_as_a_managed_system_module() {
    use crate::plugin_management::{
        DeletePluginFamilyCommand, DisablePluginCommand, EnablePluginCommand,
    };
    let source = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/fixtures/acme.shell-surface");
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::default(),
    ));
    for name in ["manifest.yaml", "ui/overlay.tsx"] {
        archive
            .append_path_with_name(source.join(name), name)
            .unwrap();
    }
    let bytes = archive.into_inner().unwrap().finish().unwrap();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        Uuid::now_v7(),
        &["plugin_config.configure.all"],
    ));
    let actor_user_id = repository.actor.user_id;
    let install_root =
        std::env::temp_dir().join(format!("shell-surface-install-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::with_deactivated_removal(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    )
    .with_managed_activation_preparation(Arc::new(PreparedManagedFixture));
    let installation = service
        .install_extension_node_plugin(InstallExtensionNodePluginCommand {
            actor_user_id,
            category: ExtensionCatalogCategory::RuntimeExtensions,
            file_name: "surface.tar.gz".into(),
            package_bytes: bytes,
            source_kind: "uploaded".into(),
        })
        .await
        .unwrap()
        .installation;
    let installation_id = installation.id;
    assert_eq!(
        installation.desired_state,
        PluginDesiredState::ActiveRequested
    );
    assert_eq!(installation.provider_code, "acme.shell-surface");
    assert_eq!(
        installation
            .metadata_json
            .pointer("/managed/module/module_id")
            .unwrap(),
        "acme.shell-surface"
    );
    assert_eq!(
        installation
            .metadata_json
            .pointer("/managed/execution_bindings/0/runtime/entry")
            .unwrap(),
        "manifest.yaml"
    );
    assert_eq!(
        domain::managed_installation_scope(&installation, Uuid::now_v7()),
        domain::SYSTEM_SCOPE_ID
    );
    service
        .enable_plugin(EnablePluginCommand {
            actor_user_id,
            installation_id,
        })
        .await
        .unwrap();
    assert_eq!(
        repository
            .get_installation(installation_id)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
    service
        .disable_plugin(DisablePluginCommand {
            actor_user_id,
            installation_id,
        })
        .await
        .unwrap();
    assert_eq!(
        repository
            .get_installation(installation_id)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::Disabled
    );
    let task = service
        .delete_family(DeletePluginFamilyCommand {
            actor_user_id,
            provider_code: installation.provider_code,
        })
        .await
        .unwrap();
    assert_eq!(task.status, domain::PluginTaskStatus::Succeeded);
    let artifact = repository
        .get_artifact_instance(
            &format!("local:{}", install_root.display()),
            installation_id,
        )
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        artifact.artifact_status,
        domain::PluginArtifactInstanceStatus::Missing
    );
    assert!(artifact.local_path.is_none());
    std::fs::remove_dir_all(install_root).unwrap();
}

#[tokio::test]
async fn registry_first_install_enables_but_disabled_family_stays_off_across_reinstall_and_update()
{
    use crate::plugin_management::DisablePluginCommand;
    for source in ["official_registry", "mirror_registry"] {
        let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
            Uuid::now_v7(),
            &["plugin_config.configure.all"],
        ));
        let root = std::env::temp_dir().join(format!("managed-first-{}", Uuid::now_v7()));
        let service = PluginManagementService::new(
            repository.clone(),
            MemoryProviderRuntime::default(),
            Arc::new(MemoryOfficialPluginSource::default()),
            &root,
        )
        .with_managed_activation_preparation(Arc::new(PreparedManagedFixture));
        let command = |version| InstallExtensionNodePluginCommand {
            actor_user_id: repository.actor.user_id,
            category: ExtensionCatalogCategory::RuntimeExtensions,
            file_name: "managed.1flowbasepkg".into(),
            package_bytes: package(version),
            source_kind: source.into(),
        };
        let first = service
            .install_extension_node_plugin(command("0.1.0"))
            .await
            .unwrap();
        assert_eq!(
            first.installation.desired_state,
            PluginDesiredState::ActiveRequested
        );
        assert_eq!(first.task.status, domain::PluginTaskStatus::Succeeded);
        service
            .disable_plugin(DisablePluginCommand {
                actor_user_id: repository.actor.user_id,
                installation_id: first.installation.id,
            })
            .await
            .unwrap();
        for version in ["0.1.0", "0.2.0"] {
            let other = service
                .install_extension_node_plugin(command(version))
                .await
                .unwrap();
            assert_eq!(
                other.installation.desired_state,
                PluginDesiredState::Disabled
            );
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
