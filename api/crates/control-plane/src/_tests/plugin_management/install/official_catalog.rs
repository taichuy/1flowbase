use super::*;

#[tokio::test]
async fn plugin_management_service_lists_official_catalog_and_installs_latest_release_asset() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let runtime = MemoryProviderRuntime::default();
    let service = PluginManagementService::new(
        repository.clone(),
        runtime,
        Arc::new(MemoryOfficialPluginSource::default()),
        std::env::temp_dir().join(format!("plugin-installed-{}", Uuid::now_v7())),
    );

    let catalog = service
        .list_official_catalog(
            repository.actor.user_id,
            OfficialPluginCatalogFilter::default(),
            requested_locales(),
        )
        .await
        .unwrap();
    assert_eq!(catalog.source_kind, "official_registry");
    assert_eq!(catalog.source_label, "官方源");
    assert_eq!(catalog.entries.len(), 1);
    assert_eq!(catalog.entries[0].plugin_id, "1flowbase.openai_compatible");

    let expected_package_bytes = build_openai_compatible_package_bytes("0.1.0", false);

    let install = service
        .install_official_plugin(InstallOfficialPluginCommand {
            actor_user_id: repository.actor.user_id,
            plugin_id: "1flowbase.openai_compatible".to_string(),
            compatibility_override: None,
            risk_override: Some(PluginRiskOverride {
                reason: "test acknowledges unsigned fixture".into(),
                acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
            }),
        })
        .await
        .unwrap();

    assert_eq!(install.installation.provider_code, "openai_compatible");
    assert_eq!(install.installation.source_kind, "official_registry");
    assert_eq!(
        install.installation.expected_checksum.as_deref(),
        Some(
            format!(
                "sha256:{:x}",
                base16ct::HexDisplay(&Sha256::digest(&expected_package_bytes))
            )
            .as_str()
        )
    );
    assert_eq!(
        install.installation.signature_status,
        ExtensionSignatureStatus::Missing
    );
    assert_eq!(install.installation.trust_level, "unverified");
    assert_eq!(install.task.status, PluginTaskStatus::Succeeded);
}

#[tokio::test]
async fn plugin_management_service_marks_official_catalog_entry_below_minimum_host_version() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        Arc::new(MemoryOfficialPluginSource::with_minimum_host_version(
            ">=999.0.0",
        )),
        std::env::temp_dir().join(format!("plugin-installed-{}", Uuid::now_v7())),
    );

    let catalog = service
        .list_official_catalog(
            repository.actor.user_id,
            OfficialPluginCatalogFilter::default(),
            requested_locales(),
        )
        .await
        .unwrap();

    let entry = &catalog.entries[0];
    assert_eq!(entry.minimum_host_version, "999.0.0");
    assert_eq!(
        entry.current_host_version,
        crate::plugin_management::current_plugin_host_version()
    );
    assert_eq!(entry.compatibility_status, "below_minimum_host_version");
    assert_eq!(
        entry.compatibility_warning_reason.as_deref(),
        Some("below_minimum_host_version")
    );
}

#[tokio::test]
async fn official_install_rejects_hard_minimum_even_with_exact_override() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        Arc::new(MemoryOfficialPluginSource::with_minimum_host_version(
            "999.0.0",
        )),
        std::env::temp_dir().join(format!("plugin-installed-{}", Uuid::now_v7())),
    );

    let current = crate::plugin_management::current_plugin_host_version();
    let exact = PluginCompatibilityOverride {
        reason: "below_minimum_host_version".into(),
        acknowledged_current_host_version: current.clone(),
        acknowledged_minimum_host_version: "999.0.0".into(),
    };
    for compatibility_override in [None, Some(exact)] {
        let blocked = service
            .install_official_plugin(InstallOfficialPluginCommand {
                actor_user_id: repository.actor.user_id,
                plugin_id: "1flowbase.openai_compatible".into(),
                compatibility_override,
                risk_override: Some(PluginRiskOverride {
                    reason: "test acknowledges unsigned fixture".into(),
                    acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
                }),
            })
            .await
            .expect_err("a hard host minimum cannot be acknowledged");
        assert!(matches!(
            blocked.downcast_ref::<ControlPlaneError>(),
            Some(ControlPlaneError::Conflict(
                "plugin_host_version_below_minimum"
            ))
        ));
        let message = blocked.to_string();
        assert!(
            message.contains(&current) && message.contains("999.0.0"),
            "{message}"
        );
    }
    assert!(repository.list_installations().await.unwrap().is_empty());
    assert!(repository.list_tasks().await.unwrap().is_empty());
}

#[tokio::test]
async fn legacy_official_minimum_requires_exact_confirmation_and_reuses_receipt_at_boot() {
    use crate::plugin_management::{
        validate_boot_requirement, validate_official_plugin_compatibility_override,
    };
    use crate::ports::OfficialPluginSourcePort;

    // The running test binary may already be newer than all pre-0.7 packages.
    let source = MemoryOfficialPluginSource::with_minimum_host_version(">=0.6.13");
    let catalog = source.list_official_catalog().await.unwrap();
    let entry = &catalog.entries[0];
    let validate = |ack: Option<&PluginCompatibilityOverride>| {
        validate_official_plugin_compatibility_override(entry, "0.6.12", ack)
    };
    let missing = validate(None).unwrap_err();
    assert!(matches!(
        missing.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::Conflict(
            "plugin_host_version_below_minimum"
        ))
    ));
    let exact = PluginCompatibilityOverride {
        reason: "below_minimum_host_version".into(),
        acknowledged_current_host_version: "0.6.12".into(),
        acknowledged_minimum_host_version: "0.6.13".into(),
    };
    let stale = PluginCompatibilityOverride {
        acknowledged_minimum_host_version: "0.6.14".into(),
        ..exact.clone()
    };
    assert!(matches!(
        validate(Some(&stale))
            .unwrap_err()
            .downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::InvalidInput(
            "plugin_compatibility_override"
        ))
    ));
    let receipt = validate(Some(&exact))
        .unwrap()
        .expect("legacy confirmation receipt");
    assert_eq!(
        receipt,
        serde_json::json!({
            "reason":"below_minimum_host_version",
            "acknowledged_current_host_version":"0.6.12",
            "acknowledged_minimum_host_version":"0.6.13"
        })
    );
    let metadata = serde_json::json!({"compatibility_override":receipt});
    assert!(validate_boot_requirement("0.6.13", "0.6.12", &metadata).is_ok());
    assert!(validate_boot_requirement("0.6.13", "0.6.11", &metadata).is_err());

    // Keep the host fixed and change only the floor and its matching acknowledgement.
    let mut hard_entry = entry.clone();
    hard_entry.minimum_host_version = ">=0.7.0".into();
    let hard_ack = PluginCompatibilityOverride {
        acknowledged_minimum_host_version: "0.7.0".into(),
        ..exact
    };
    let blocked =
        validate_official_plugin_compatibility_override(&hard_entry, "0.6.12", Some(&hard_ack))
            .expect_err("the first hard floor cannot be acknowledged");
    assert!(matches!(
        blocked.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::Conflict(
            "plugin_host_version_below_minimum"
        ))
    ));
}

#[tokio::test]
async fn official_install_accepts_legacy_archive_without_reissuing_an_obsolete_override() {
    // Both the catalog and the archive declare 0.1.0. A newer host accepts the
    // old package without recording an acknowledgement for a different host.
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        Uuid::now_v7(),
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let root = std::env::temp_dir().join(format!("legacy-official-{}", Uuid::now_v7()));
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        Arc::new(MemoryOfficialPluginSource::with_minimum_host_version(
            ">=0.1.0",
        )),
        &root,
    );
    let install = service
        .install_official_plugin(InstallOfficialPluginCommand {
            actor_user_id: repository.actor.user_id,
            plugin_id: "1flowbase.openai_compatible".into(),
            compatibility_override: Some(PluginCompatibilityOverride {
                reason: "below_minimum_host_version".into(),
                acknowledged_current_host_version: "0.0.9".into(),
                acknowledged_minimum_host_version: "0.1.0".into(),
            }),
            risk_override: Some(PluginRiskOverride {
                reason: "test acknowledges unsigned fixture".into(),
                acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
            }),
        })
        .await
        .unwrap();
    let metadata = &install.installation.metadata_json;
    assert_eq!(metadata["minimum_host_version"], "0.1.0");
    assert!(metadata.get("compatibility_override").is_none());
    let task = repository
        .list_tasks()
        .await
        .unwrap()
        .into_iter()
        .find(|task| task.task_kind == domain::PluginTaskKind::Install)
        .unwrap();
    assert_eq!(task.status, PluginTaskStatus::Succeeded);
    assert!(task.detail_json.get("compatibility_override").is_none());
    fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn ac_be_4_plugin_management_service_requires_confirmation_for_unsigned_official_package() {
    let workspace_id = Uuid::now_v7();
    let repository = MemoryPluginManagementRepository::new(actor_with_permissions(
        workspace_id,
        &["plugin_config.view.all", "plugin_config.configure.all"],
    ));
    let service = PluginManagementService::new(
        repository.clone(),
        MemoryProviderRuntime::default(),
        Arc::new(MemoryOfficialPluginSource::unsigned_required()),
        std::env::temp_dir().join(format!("plugin-installed-{}", Uuid::now_v7())),
    );

    let error = service
        .install_official_plugin(InstallOfficialPluginCommand {
            actor_user_id: repository.actor.user_id,
            plugin_id: "1flowbase.openai_compatible".into(),
            compatibility_override: None,
            risk_override: None,
        })
        .await
        .expect_err("unsigned official package must require confirmation");

    assert!(matches!(
        error.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::Conflict(
            "plugin_risk_confirmation_required"
        ))
    ));

    let result = service
        .install_official_plugin(InstallOfficialPluginCommand {
            actor_user_id: repository.actor.user_id,
            plugin_id: "1flowbase.openai_compatible".into(),
            compatibility_override: None,
            risk_override: Some(PluginRiskOverride {
                reason: "operator accepted unsigned package".into(),
                acknowledged_warnings: vec![PLUGIN_RISK_SIGNATURE_MISSING.into()],
            }),
        })
        .await
        .expect("confirmed warning should allow installation");
    assert_eq!(
        result.installation.metadata_json["risk_warnings"][0],
        PLUGIN_RISK_SIGNATURE_MISSING
    );
}
