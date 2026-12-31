use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc,
    },
};

use anyhow::Result;
use async_trait::async_trait;
use uuid::Uuid;

use crate::{
    host_extension::is_model_provider_installation,
    plugin_management::{
        AssignPluginCommand, DeletePluginFamilyCommand, EnablePluginCommand,
        InstallCurrentNodePluginArtifactCommand, InstallOfficialPluginCommand,
        InstallPluginCommand, InstallUploadedPluginCommand, PluginCatalogFilter,
        PluginCompatibilityOverride, PluginManagementService, PluginRiskOverride,
        SwitchPluginVersionCommand, UpgradeLatestPluginFamilyCommand,
        PLUGIN_RISK_SIGNATURE_MISSING,
    },
    ports::{
        CreatePluginAssignmentInput, DownloadedOfficialPluginPackage, ModelProviderRepository,
        OfficialPluginCatalogSnapshot, OfficialPluginCatalogSource, OfficialPluginSourceEntry,
        OfficialPluginSourcePort, PluginRepository, UpsertPluginArtifactInstanceInput,
        UpsertPluginInstallationInput,
    },
};
use domain::{
    ExtensionCategory, ExtensionSignatureStatus, PluginArtifactInstanceStatus,
    PluginAvailabilityStatus, PluginDesiredState, PluginRuntimeStatus, PluginTaskKind,
    PluginTaskStatus, PluginVerificationStatus,
};
use plugin_framework::provider_contract::CURRENT_PROVIDER_CONTRACT;

use super::support::{
    actor_with_permissions, build_openai_compatible_package_bytes, create_provider_fixture,
    requested_locales, seed_test_installation, MemoryOfficialPluginSource,
    MemoryPluginManagementRepository, MemoryProviderRuntime,
};

#[tokio::test]
async fn ac_1785_reinstalling_a_missing_artifact_reactivates_the_retained_family() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let runtime = MemoryProviderRuntime::default();
    let install_root =
        std::env::temp_dir().join(format!("plugin-artifact-reinstall-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        runtime.clone(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    );
    let installed = service
        .install_official_plugin(InstallOfficialPluginCommand {
            actor_user_id: repository.actor.user_id,
            plugin_id: "1flowbase.openai_compatible".into(),
            compatibility_override: None,
            risk_override: Some(PluginRiskOverride {
                reason: "fixture accepts unsigned official package".into(),
                acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
            }),
        })
        .await
        .unwrap();

    service
        .delete_family(DeletePluginFamilyCommand {
            actor_user_id: repository.actor.user_id,
            provider_code: "openai_compatible".into(),
        })
        .await
        .unwrap();
    let reinstalled = service
        .install_current_node_artifact(InstallCurrentNodePluginArtifactCommand {
            actor_user_id: repository.actor.user_id,
            installation_id: installed.installation.id,
        })
        .await
        .unwrap();

    assert_eq!(
        reinstalled.artifact_status,
        PluginArtifactInstanceStatus::Ready
    );
    assert_eq!(reinstalled.runtime_status, PluginRuntimeStatus::Active);
    assert_eq!(
        reinstalled.availability_status,
        PluginAvailabilityStatus::Available
    );
    assert!(runtime
        .loaded_installations()
        .await
        .contains(&installed.installation.id));
}

#[tokio::test]
async fn switch_from_missing_current_to_local_target_does_not_redownload() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let runtime = MemoryProviderRuntime::default();
    let install_root = std::env::temp_dir().join(format!("plugin-switch-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        runtime,
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    );

    let current_installation = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.1.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    repository
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: current_installation,
            workspace_id,
            provider_code: "fixture_provider".into(),
            actor_user_id: repository.actor.user_id,
        })
        .await
        .unwrap();

    fs::remove_dir_all(install_root.join("installed/fixture_provider/0.1.0")).unwrap();
    let current = service
        .refresh_current_node_artifact(
            crate::plugin_management::RefreshCurrentNodePluginArtifactCommand {
                actor_user_id: repository.actor.user_id,
                installation_id: current_installation,
            },
        )
        .await
        .unwrap();
    assert_eq!(
        current.artifact_status,
        PluginArtifactInstanceStatus::Missing
    );
    let target_installation = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.2.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    let task = service
        .switch_version(SwitchPluginVersionCommand {
            actor_user_id: repository.actor.user_id,
            provider_code: "fixture_provider".into(),
            target_installation_id: target_installation,
        })
        .await
        .unwrap();

    let assignments = repository.list_assignments(workspace_id).await.unwrap();
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].installation_id, target_installation);
    assert_eq!(task.task_kind, PluginTaskKind::SwitchVersion);
    assert_eq!(task.status, PluginTaskStatus::Succeeded);
}

#[tokio::test]
async fn plugin_management_service_switches_version_and_invalidates_provider_caches() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let runtime = MemoryProviderRuntime::default();
    let install_root =
        std::env::temp_dir().join(format!("plugin-switch-migrate-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        runtime,
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    );

    let current_installation = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.1.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    let target_installation = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.2.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    repository
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: current_installation,
            workspace_id,
            provider_code: "fixture_provider".into(),
            actor_user_id: repository.actor.user_id,
        })
        .await
        .unwrap();
    repository
        .seed_instance_with_ready_cache(
            current_installation,
            "fixture_provider",
            "Fixture Provider Prod",
        )
        .await;
    repository
        .seed_instance_with_ready_cache(
            current_installation,
            "fixture_provider",
            "Fixture Provider Staging",
        )
        .await;

    let task = service
        .switch_version(SwitchPluginVersionCommand {
            actor_user_id: repository.actor.user_id,
            provider_code: "fixture_provider".into(),
            target_installation_id: target_installation,
        })
        .await
        .unwrap();

    assert_eq!(task.task_kind, PluginTaskKind::SwitchVersion);
    assert_eq!(task.detail_json["migrated_instance_count"], 2);
    assert_eq!(
        repository
            .assignment_installation_id("fixture_provider")
            .await,
        target_installation
    );
    assert_eq!(
        repository.cache_refresh_statuses().await,
        vec!["idle", "idle"]
    );
}

#[tokio::test]
async fn plugin_management_service_upgrades_to_latest_without_redownloading_when_already_installed_locally(
) {
    #[derive(Clone)]
    struct LatestAlreadyInstalledSource {
        download_calls: Arc<AtomicUsize>,
    }

    #[async_trait]
    impl OfficialPluginSourcePort for LatestAlreadyInstalledSource {
        async fn list_official_catalog(&self) -> Result<OfficialPluginCatalogSnapshot> {
            Ok(OfficialPluginCatalogSnapshot {
                source: OfficialPluginCatalogSource {
                    source_kind: "official_registry".into(),
                    source_label: "官方源".into(),
                    registry_url: "https://example.com/official-registry.json".into(),
                },
                freshness: crate::ports::OfficialPluginCatalogFreshness::Fresh,
                entries: vec![OfficialPluginSourceEntry {
                    plugin_id: "1flowbase.fixture_provider".into(),
                    plugin_type: "model_provider".into(),
                    provider_code: "fixture_provider".into(),
                    namespace: "plugin.fixture_provider".into(),
                    protocol: "openai_compatible".into(),
                    latest_version: "0.2.0".into(),
                    minimum_host_version: "0.1.0".into(),
                    icon: None,
                    selected_artifact: super::support::sample_artifact(
                        "linux",
                        "amd64",
                        Some("musl"),
                    ),
                    i18n_summary: super::support::sample_i18n_summary(),
                    release_tag: "fixture_provider-v0.2.0".into(),
                    trust_mode: "allow_unsigned".into(),
                    help_url: Some("https://example.com/help".into()),
                    model_discovery_mode: "hybrid".into(),
                }],
            })
        }

        async fn download_plugin(
            &self,
            _entry: &OfficialPluginSourceEntry,
        ) -> Result<DownloadedOfficialPluginPackage> {
            self.download_calls.fetch_add(1, Ordering::SeqCst);
            anyhow::bail!("download should not be called when latest is already installed")
        }

        fn trusted_public_keys(&self) -> Vec<plugin_framework::TrustedPublicKey> {
            Vec::new()
        }
    }

    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let runtime = MemoryProviderRuntime::default();
    let download_calls = Arc::new(AtomicUsize::new(0));
    let install_root =
        std::env::temp_dir().join(format!("plugin-upgrade-latest-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        runtime,
        Arc::new(LatestAlreadyInstalledSource {
            download_calls: download_calls.clone(),
        }),
        &install_root,
    );

    let current_installation = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.1.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    let target_installation = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.2.0",
        PluginDesiredState::Disabled,
    )
    .await;
    repository
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: current_installation,
            workspace_id,
            provider_code: "fixture_provider".into(),
            actor_user_id: repository.actor.user_id,
        })
        .await
        .unwrap();

    let task = service
        .upgrade_latest(UpgradeLatestPluginFamilyCommand {
            actor_user_id: repository.actor.user_id,
            provider_code: "fixture_provider".into(),
            compatibility_override: None,
            risk_override: Some(PluginRiskOverride {
                reason: "test acknowledges unsigned fixture".into(),
                acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
            }),
        })
        .await
        .unwrap();

    let assignments = repository.list_assignments(workspace_id).await.unwrap();
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].installation_id, target_installation);
    assert_eq!(task.task_kind, PluginTaskKind::SwitchVersion);
    assert_eq!(task.status, PluginTaskStatus::Succeeded);
    assert_eq!(download_calls.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn ac_001_ac_002_upgrade_latest_installs_and_loads_existing_global_target_on_current_node() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let root_with_latest =
        std::env::temp_dir().join(format!("plugin-upgrade-global-latest-{}", Uuid::now_v7()));
    let current_node_root =
        std::env::temp_dir().join(format!("plugin-upgrade-current-node-{}", Uuid::now_v7()));
    let runtime = MemoryProviderRuntime::default();
    let global_service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &root_with_latest,
    )
    .with_node_id("node-with-latest");
    let current_node_service = PluginManagementService::new(
        repository.clone(),
        runtime.clone(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &current_node_root,
    )
    .with_node_id("current-node");

    let target = global_service
        .install_uploaded_plugin(InstallUploadedPluginCommand {
            actor_user_id: repository.actor.user_id,
            file_name: "openai_compatible-0.1.0.1flowbasepkg".into(),
            package_bytes: build_openai_compatible_package_bytes("0.1.0", false),
        })
        .await
        .unwrap()
        .installation;
    // Admit both versions from the same publisher. The previous version is
    // selected globally, while the target artifact is absent on current-node.
    let current = global_service
        .install_uploaded_plugin(InstallUploadedPluginCommand {
            actor_user_id: repository.actor.user_id,
            file_name: "openai_compatible-0.0.9.1flowbasepkg".into(),
            package_bytes: build_openai_compatible_package_bytes("0.0.9", false),
        })
        .await
        .unwrap()
        .installation;
    assert_eq!(
        repository
            .assignment_installation_id("openai_compatible")
            .await,
        current.id
    );

    let task = current_node_service
        .upgrade_latest(UpgradeLatestPluginFamilyCommand {
            actor_user_id: repository.actor.user_id,
            provider_code: "openai_compatible".into(),
            compatibility_override: None,
            risk_override: Some(PluginRiskOverride {
                reason: "test acknowledges unsigned fixture".into(),
                acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
            }),
        })
        .await
        .unwrap();

    assert_eq!(task.status, PluginTaskStatus::Succeeded);
    assert_eq!(
        repository
            .assignment_installation_id("openai_compatible")
            .await,
        target.id
    );
    // The initial enable loads the new target; cutover then revalidates its host identity.
    assert_eq!(
        runtime.loaded_installations().await,
        vec![target.id, target.id]
    );
    let artifact = repository
        .get_artifact_instance("current-node", target.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(artifact.local_version.as_deref(), Some("0.1.0"));
    assert_eq!(artifact.artifact_status.as_str(), "ready");
    assert_eq!(artifact.runtime_status.as_str(), "active");
    assert!(current_node_root
        .join("installed/openai_compatible/0.1.0")
        .is_dir());
}

#[tokio::test]
async fn upgrade_latest_rejects_hard_minimum_for_already_installed_target() {
    #[derive(Clone)]
    struct InstalledTargetSource(&'static str);

    #[async_trait]
    impl OfficialPluginSourcePort for InstalledTargetSource {
        async fn list_official_catalog(&self) -> Result<OfficialPluginCatalogSnapshot> {
            Ok(OfficialPluginCatalogSnapshot {
                source: OfficialPluginCatalogSource {
                    source_kind: "official_registry".into(),
                    source_label: "官方源".into(),
                    registry_url: "https://example.com/official-registry.json".into(),
                },
                freshness: crate::ports::OfficialPluginCatalogFreshness::Fresh,
                entries: vec![OfficialPluginSourceEntry {
                    plugin_id: "1flowbase.fixture_provider".into(),
                    plugin_type: "model_provider".into(),
                    provider_code: "fixture_provider".into(),
                    namespace: "plugin.fixture_provider".into(),
                    protocol: "openai_compatible".into(),
                    latest_version: "0.2.0".into(),
                    minimum_host_version: self.0.into(),
                    icon: None,
                    selected_artifact: super::support::sample_artifact(
                        "linux",
                        "amd64",
                        Some("musl"),
                    ),
                    i18n_summary: super::support::sample_i18n_summary(),
                    release_tag: "fixture_provider-v0.2.0".into(),
                    trust_mode: "allow_unsigned".into(),
                    help_url: Some("https://example.com/help".into()),
                    model_discovery_mode: "hybrid".into(),
                }],
            })
        }

        async fn download_plugin(
            &self,
            _entry: &OfficialPluginSourceEntry,
        ) -> Result<DownloadedOfficialPluginPackage> {
            anyhow::bail!("download should not be called when latest is already installed")
        }

        fn trusted_public_keys(&self) -> Vec<plugin_framework::TrustedPublicKey> {
            Vec::new()
        }
    }

    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let install_root =
        std::env::temp_dir().join(format!("plugin-upgrade-incompatible-{}", Uuid::now_v7()));
    let service_for = |minimum: &'static str| {
        PluginManagementService::new(
            repository.clone(),
            MemoryProviderRuntime::default(),
            Arc::new(InstalledTargetSource(minimum)),
            &install_root,
        )
    };
    let service = service_for(">=999.0.0");

    let current_installation = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.1.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    let legacy = PluginCompatibilityOverride {
        reason: "below_minimum_host_version".into(),
        acknowledged_current_host_version: "0.6.12".into(),
        acknowledged_minimum_host_version: "0.6.13".into(),
    };
    let receipt = crate::plugin_management::validate_plugin_compatibility_requirement(
        ">=0.6.13",
        "0.6.12",
        Some(&legacy),
    )
    .unwrap()
    .unwrap();
    let target_installation = super::support::seed_provider_with_compatibility(
        &repository,
        &install_root,
        "fixture_provider",
        "0.2.0",
        PluginDesiredState::Disabled,
        "0.6.13",
        Some(receipt.clone()),
    )
    .await;
    repository
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: current_installation,
            workspace_id,
            provider_code: "fixture_provider".into(),
            actor_user_id: repository.actor.user_id,
        })
        .await
        .unwrap();

    let exact = PluginCompatibilityOverride {
        reason: "below_minimum_host_version".into(),
        acknowledged_current_host_version: crate::plugin_management::current_plugin_host_version(),
        acknowledged_minimum_host_version: "999.0.0".into(),
    };
    for compatibility_override in [None, Some(exact)] {
        let blocked = service
            .upgrade_latest(UpgradeLatestPluginFamilyCommand {
                actor_user_id: repository.actor.user_id,
                provider_code: "fixture_provider".into(),
                compatibility_override,
                risk_override: Some(PluginRiskOverride {
                    reason: "test acknowledges unsigned fixture".into(),
                    acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
                }),
            })
            .await
            .expect_err("a cached target cannot bypass its catalog minimum");
        assert!(matches!(
            blocked.downcast_ref::<crate::errors::ControlPlaneError>(),
            Some(crate::errors::ControlPlaneError::Conflict(
                "plugin_host_version_below_minimum"
            ))
        ));
        let assignments = repository.list_assignments(workspace_id).await.unwrap();
        assert_eq!(assignments.len(), 1);
        assert_eq!(assignments[0].installation_id, current_installation);
        assert_eq!(
            repository
                .get_installation(target_installation)
                .await
                .unwrap()
                .unwrap()
                .desired_state,
            PluginDesiredState::Disabled
        );
    }
    assert!(repository
        .list_tasks()
        .await
        .unwrap()
        .iter()
        .all(|task| task.task_kind != PluginTaskKind::SwitchVersion));
    // The same cached package remains selectable when its catalog floor matches
    // its pre-0.7 manifest. A rejected attempt must not destroy the old receipt.
    let task = service_for(">=0.6.13")
        .upgrade_latest(UpgradeLatestPluginFamilyCommand {
            actor_user_id: repository.actor.user_id,
            provider_code: "fixture_provider".into(),
            compatibility_override: Some(legacy),
            risk_override: None,
        })
        .await
        .unwrap();
    assert_eq!(task.task_kind, PluginTaskKind::SwitchVersion);
    assert_eq!(task.status, PluginTaskStatus::Succeeded);
    assert_eq!(
        repository
            .assignment_installation_id("fixture_provider")
            .await,
        target_installation
    );
    let selected = repository
        .get_installation(target_installation)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(selected.metadata_json["compatibility_override"], receipt);
    fs::remove_dir_all(install_root).unwrap();
}

#[tokio::test]
async fn plugin_management_service_installs_enables_assigns_and_lists_tasks() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let runtime = MemoryProviderRuntime::default();
    let nonce = Uuid::now_v7().to_string();
    let package_root = std::env::temp_dir().join(format!("plugin-source-{nonce}"));
    let install_root = std::env::temp_dir().join(format!("plugin-installed-{nonce}"));
    create_provider_fixture(&package_root);

    let service = PluginManagementService::new(
        repository.clone(),
        runtime.clone(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    );

    let install = service
        .install_plugin(InstallPluginCommand {
            actor_user_id: repository.actor.user_id,
            package_root: package_root.display().to_string(),
        })
        .await
        .unwrap();
    assert_eq!(install.task.status, PluginTaskStatus::Succeeded);
    assert!(matches!(
        install.installation.desired_state,
        PluginDesiredState::Disabled
    ));
    let artifact = repository
        .get_artifact_instance(
            &format!("local:{}", install_root.display()),
            install.installation.id,
        )
        .await
        .unwrap()
        .unwrap();
    let installed_path = PathBuf::from(artifact.local_path.unwrap());
    assert!(installed_path.is_dir());
    assert!(!installed_path.join("demo").exists());
    assert!(!installed_path.join("scripts").exists());

    let enable = service
        .enable_plugin(EnablePluginCommand {
            actor_user_id: repository.actor.user_id,
            installation_id: install.installation.id,
        })
        .await
        .unwrap();
    assert_eq!(enable.status, PluginTaskStatus::Succeeded);

    let assign = service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: repository.actor.user_id,
            installation_id: install.installation.id,
        })
        .await
        .unwrap();
    assert_eq!(assign.status, PluginTaskStatus::Succeeded);

    let catalog = service
        .list_catalog(
            repository.actor.user_id,
            PluginCatalogFilter::default(),
            requested_locales(),
        )
        .await
        .unwrap();
    assert_eq!(catalog.entries.len(), 1);
    assert!(catalog.entries[0].assigned_to_current_workspace);
    assert_eq!(catalog.entries[0].model_discovery_mode, "hybrid");

    let tasks = service.list_tasks(repository.actor.user_id).await.unwrap();
    assert_eq!(tasks.len(), 3);
    let fetched = service
        .get_task(repository.actor.user_id, install.task.id)
        .await
        .unwrap();
    assert_eq!(fetched.task_kind, PluginTaskKind::Install);
    assert_eq!(
        runtime.loaded_installations().await,
        vec![install.installation.id]
    );
    assert_eq!(
        repository.audit_events().await,
        vec!["plugin.installed", "plugin.enabled", "plugin.assigned"]
    );
}

#[tokio::test]
async fn assign_plugin_allows_data_source_runtime_installation() {
    let (service, repository, actor_user_id, installation_id, workspace_id) =
        seed_data_source_runtime_installation().await;

    service
        .enable_plugin(EnablePluginCommand {
            actor_user_id,
            installation_id,
        })
        .await
        .expect("data source runtime should enable");

    service
        .assign_plugin(AssignPluginCommand {
            actor_user_id,
            installation_id,
        })
        .await
        .expect("data source runtime should assign");

    let assignments = repository.list_assignments(workspace_id).await.unwrap();
    assert!(assignments
        .iter()
        .any(|item| item.installation_id == installation_id));
}

#[tokio::test]
async fn ac_002_model_provider_recognition_accepts_only_current_contract() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let install_root =
        std::env::temp_dir().join(format!("plugin-provider-recognition-{}", Uuid::now_v7()));
    let installation_id = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.1.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    let current = repository
        .get_installation(installation_id)
        .await
        .unwrap()
        .expect("current provider installation should exist");
    assert_eq!(current.contract_version, CURRENT_PROVIDER_CONTRACT);
    assert!(is_model_provider_installation(&current));

    let mut legacy = current;
    legacy.contract_version = "1flowbase.provider/v1".to_string();
    assert!(!is_model_provider_installation(&legacy));
}

#[tokio::test]
async fn ac_002_workspace_assignment_rejects_legacy_provider_contract() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let actor_user_id = repository.actor.user_id;
    let install_root =
        std::env::temp_dir().join(format!("plugin-legacy-assignment-{}", Uuid::now_v7()));
    let installation_id = seed_test_installation(
        &repository,
        &install_root,
        "fixture_provider",
        "0.1.0",
        PluginDesiredState::ActiveRequested,
    )
    .await;
    repository
        .set_installation_contract_version(installation_id, "1flowbase.provider/v1")
        .await;
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    );

    let error = service
        .assign_plugin(AssignPluginCommand {
            actor_user_id,
            installation_id,
        })
        .await
        .expect_err("legacy provider contract must not be workspace assignable");

    assert!(error
        .to_string()
        .contains("plugin_assignment_not_supported"));
    assert!(repository
        .list_assignments(workspace_id)
        .await
        .unwrap()
        .is_empty());
}

fn data_source_version(
    version: &str,
    desired_state: PluginDesiredState,
    actor_user_id: Uuid,
) -> UpsertPluginInstallationInput {
    UpsertPluginInstallationInput {
        installation_id: Uuid::now_v7(),
        category: ExtensionCategory::RuntimeExtensions,
        organization: "1flowbase".into(),
        provider_code: "http_source".into(),
        plugin_id: format!("http_source@{version}"),
        plugin_version: version.into(),
        contract_version: "1flowbase.data_source/v1".into(),
        protocol: "data_source".into(),
        display_name: "HTTP Source".into(),
        source_kind: "uploaded".into(),
        trust_level: "checksum_only".into(),
        verification_status: PluginVerificationStatus::Valid,
        desired_state,
        expected_checksum: None,
        signature_status: ExtensionSignatureStatus::Missing,
        signature_algorithm: None,
        signing_key_id: None,
        metadata_json: serde_json::json!({}),
        is_system_reserved: false,
        actor_user_id,
    }
}

#[tokio::test]
async fn data_source_switch_needs_no_model_provider_package_or_catalog() {
    let (service, repository, actor_user_id, target, workspace_id) =
        seed_data_source_runtime_installation().await;
    let previous = repository
        .upsert_installation(&data_source_version(
            "0.0.9",
            PluginDesiredState::ActiveRequested,
            actor_user_id,
        ))
        .await
        .unwrap();
    repository
        .create_assignment(&CreatePluginAssignmentInput {
            workspace_id,
            installation_id: previous.id,
            provider_code: "http_source".into(),
            actor_user_id,
        })
        .await
        .unwrap();
    let task = service
        .switch_version(SwitchPluginVersionCommand {
            actor_user_id,
            provider_code: "http_source".into(),
            target_installation_id: target,
        })
        .await
        .unwrap();
    assert_eq!(task.status, PluginTaskStatus::Succeeded);
    assert_eq!(
        repository.list_assignments(workspace_id).await.unwrap()[0].installation_id,
        target
    );
    assert!(repository
        .get_plugin_package_catalog_projection(target)
        .await
        .unwrap()
        .is_none());
    assert!(!repository
        .audit_events()
        .await
        .iter()
        .any(|e| e == "provider.instances_migrated_after_plugin_switch"));
}

async fn seed_data_source_runtime_installation() -> (
    PluginManagementService<MemoryPluginManagementRepository, MemoryProviderRuntime>,
    MemoryPluginManagementRepository,
    Uuid,
    Uuid,
    Uuid,
) {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let actor_user_id = repository.actor.user_id;
    let runtime = MemoryProviderRuntime::default();
    let install_root =
        std::env::temp_dir().join(format!("plugin-data-source-assignment-{}", Uuid::now_v7()));
    let installed_path = install_root.join("installed/http_source/0.1.0");
    fs::create_dir_all(&installed_path).unwrap();
    fs::create_dir_all(installed_path.join("bin")).unwrap();
    fs::create_dir_all(installed_path.join("datasource")).unwrap();
    fs::write(
        installed_path.join("manifest.yaml"),
        r#"
manifest_version: 1
plugin_id: http_source@0.1.0
version: 0.1.0
publisher_namespace: acme
vendor: acme
display_name: HTTP Source
description: HTTP source runtime extension
source_kind: uploaded
trust_level: checksum_only
consumption_kind: runtime_extension
execution_mode: process_per_call
slot_codes: [data_source]
binding_targets: [workspace]
selection_mode: assignment_then_select
minimum_host_version: 0.1.0
contract_version: 1flowbase.data_source/v1
schema_version: 1flowbase.plugin.manifest/v1
permissions:
  network: outbound_only
  secrets: provider_instance_only
  storage: none
  mcp: none
  subprocess: deny
runtime:
  protocol: stdio_json
  entry: bin/http_source
"#,
    )
    .unwrap();
    fs::write(installed_path.join("bin/http_source"), "#!/bin/sh\n").unwrap();
    fs::write(
        installed_path.join("datasource/http_source.yaml"),
        r#"
source_code: http_source
display_name: HTTP Source
auth_modes: [api_key]
capabilities: [preview_read]
supports_sync: false
supports_webhook: false
resource_kinds: [table]
config_schema: []
"#,
    )
    .unwrap();
    let manifest_fingerprint =
        plugin_framework::compute_manifest_fingerprint(&installed_path.join("manifest.yaml"))
            .await
            .unwrap();
    fs::write(
        installed_path.join(".1flowbase-artifact.json"),
        serde_json::to_vec_pretty(&serde_json::json!({
            "plugin_id": "http_source@0.1.0",
            "version": "0.1.0",
            "checksum": null,
            "manifest_fingerprint": manifest_fingerprint,
        }))
        .unwrap(),
    )
    .unwrap();
    let service = PluginManagementService::new(
        repository.clone(),
        runtime,
        Arc::new(MemoryOfficialPluginSource::default()),
        &install_root,
    );
    let installation = repository
        .upsert_installation(&data_source_version(
            "0.1.0",
            PluginDesiredState::Disabled,
            actor_user_id,
        ))
        .await
        .unwrap();
    repository
        .upsert_artifact_instance(&UpsertPluginArtifactInstanceInput {
            node_id: "test-node".into(),
            installation_id: installation.id,
            local_version: Some("0.1.0".into()),
            local_checksum: None,
            local_path: Some(installed_path.display().to_string()),
            package_path: None,
            manifest_fingerprint: Some(manifest_fingerprint),
            artifact_status: PluginArtifactInstanceStatus::Ready,
            runtime_status: PluginRuntimeStatus::Inactive,
            availability_status: PluginAvailabilityStatus::Disabled,
            checked_at: time::OffsetDateTime::now_utc(),
            last_error: None,
            is_current: false,
        })
        .await
        .unwrap();
    let installation_id = installation.id;

    (
        service,
        repository,
        actor_user_id,
        installation_id,
        workspace_id,
    )
}

#[tokio::test]
async fn ac_2153_version_switch_publishes_all_workspace_demand_and_retains_artifacts() {
    for (other_workspace_selects_old, query_fails) in [(true, false), (false, false), (false, true)]
    {
        let workspace_id = Uuid::now_v7();
        let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
            workspace_id,
            &["plugin_config.view.all", "plugin_config.configure.all"],
        ));
        let runtime = MemoryProviderRuntime::default();
        let install_root =
            std::env::temp_dir().join(format!("plugin-worker-demand-{}", Uuid::now_v7()));
        let service = PluginManagementService::new(
            repository.clone(),
            runtime.clone(),
            Arc::new(MemoryOfficialPluginSource::default()),
            &install_root,
        );
        let previous = seed_test_installation(
            &repository,
            &install_root,
            "fixture_provider",
            "0.1.0",
            PluginDesiredState::ActiveRequested,
        )
        .await;
        let target = seed_test_installation(
            &repository,
            &install_root,
            "fixture_provider",
            "0.2.0",
            PluginDesiredState::ActiveRequested,
        )
        .await;
        repository
            .create_assignment(&CreatePluginAssignmentInput {
                installation_id: previous,
                workspace_id,
                provider_code: "fixture_provider".into(),
                actor_user_id: repository.actor.user_id,
            })
            .await
            .unwrap();
        if other_workspace_selects_old {
            repository
                .create_assignment(&CreatePluginAssignmentInput {
                    installation_id: previous,
                    workspace_id: Uuid::now_v7(),
                    provider_code: "fixture_provider".into(),
                    actor_user_id: repository.actor.user_id,
                })
                .await
                .unwrap();
        }
        if query_fails {
            repository.fail_worker_demand_query().await;
        }
        let task = service
            .switch_version(SwitchPluginVersionCommand {
                actor_user_id: repository.actor.user_id,
                provider_code: "fixture_provider".into(),
                target_installation_id: target,
            })
            .await
            .unwrap();
        assert_eq!(task.status, PluginTaskStatus::Succeeded);
        let demand = runtime.worker_demands().await;
        let old = demand.iter().find(|row| row.0 == previous).unwrap();
        let new = demand.iter().find(|row| row.0 == target).unwrap();
        assert_eq!(
            old.2,
            if query_fails {
                None
            } else {
                Some(other_workspace_selects_old)
            }
        );
        assert_eq!(new.2, if query_fails { None } else { Some(true) });
        assert_eq!(old.1, new.1);
        assert!(old.1 > 0);
        assert_eq!(
            runtime.unloaded_installations().await,
            if other_workspace_selects_old {
                vec![]
            } else {
                vec![previous]
            }
        );
        assert!(repository
            .get_installation(previous)
            .await
            .unwrap()
            .is_some());
        assert!(repository.get_installation(target).await.unwrap().is_some());
    }
}
#[path = "family/family_uninstall.rs"]
mod family_uninstall;

#[path = "family/current_selection.rs"]
mod current_selection;

#[tokio::test]
async fn version_switch_retires_only_after_last_workspace_and_can_roll_back() {
    let repo_a = MemoryPluginManagementRepository::new(actor_with_permissions(
        Uuid::now_v7(),
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let mut repo_b = repo_a.clone();
    repo_b.actor = actor_with_permissions(
        Uuid::now_v7(),
        &["plugin_config.view.all", "plugin_config.configure.all"],
    );
    let root = std::env::temp_dir().join(format!("plugin-retirement-{}", Uuid::now_v7()));
    let runtime = MemoryProviderRuntime::default();
    let service = |repo: &MemoryPluginManagementRepository| {
        PluginManagementService::new(
            repo.clone(),
            runtime.clone(),
            Arc::new(MemoryOfficialPluginSource::default()),
            &root,
        )
    };
    let code = "fixture_provider";
    let old =
        seed_test_installation(&repo_a, &root, code, "1.0.0", PluginDesiredState::Disabled).await;
    let new =
        seed_test_installation(&repo_a, &root, code, "2.0.0", PluginDesiredState::Disabled).await;
    service(&repo_a)
        .enable_plugin(EnablePluginCommand {
            actor_user_id: repo_a.actor.user_id,
            installation_id: old,
        })
        .await
        .unwrap();
    for repo in [&repo_a, &repo_b] {
        service(repo)
            .assign_plugin(AssignPluginCommand {
                actor_user_id: repo.actor.user_id,
                installation_id: old,
            })
            .await
            .unwrap();
    }
    let switch = |repo: &MemoryPluginManagementRepository, installation_id| {
        (
            service(repo),
            SwitchPluginVersionCommand {
                actor_user_id: repo.actor.user_id,
                provider_code: code.into(),
                target_installation_id: installation_id,
            },
        )
    };
    let state = |id| {
        let (repo_a, root) = (&repo_a, &root);
        async move {
            let desired = repo_a
                .get_installation(id)
                .await
                .unwrap()
                .unwrap()
                .desired_state;
            let artifact = repo_a
                .get_artifact_instance(&format!("local:{}", root.display()), id)
                .await
                .unwrap()
                .unwrap();
            (
                desired,
                artifact.runtime_status,
                artifact.availability_status,
            )
        }
    };
    let active = (
        PluginDesiredState::ActiveRequested,
        PluginRuntimeStatus::Active,
        PluginAvailabilityStatus::Available,
    );
    let disabled = (
        PluginDesiredState::Disabled,
        PluginRuntimeStatus::Inactive,
        PluginAvailabilityStatus::Disabled,
    );
    let (svc, input) = switch(&repo_a, new);
    svc.switch_version(input).await.unwrap();
    assert_eq!(state(old).await, active);
    assert!(runtime.unloaded_installations().await.is_empty());
    let (svc, input) = switch(&repo_b, new);
    svc.switch_version(input).await.unwrap();
    assert_eq!(state(old).await, disabled);
    assert_eq!(runtime.unloaded_installations().await, vec![old]);
    let families = service(&repo_b)
        .list_families(
            repo_b.actor.user_id,
            PluginCatalogFilter::default(),
            requested_locales(),
        )
        .await
        .unwrap();
    let family = families
        .entries
        .iter()
        .find(|entry| entry.provider_code == code)
        .unwrap();
    assert_eq!(
        family
            .installed_versions
            .iter()
            .map(|v| v.installation_id)
            .collect::<std::collections::HashSet<_>>(),
        [old, new].into()
    );
    let (svc, input) = switch(&repo_a, old);
    svc.switch_version(input).await.unwrap();
    assert_eq!(state(old).await, active);
    assert_eq!(state(new).await, active);
    let (svc, input) = switch(&repo_b, old);
    svc.switch_version(input).await.unwrap();
    assert_eq!(state(old).await, active);
    assert_eq!(state(new).await, disabled);
    assert_eq!(runtime.unloaded_installations().await, vec![old, new]);
    fs::remove_dir_all(root).unwrap();
}
