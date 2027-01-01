use super::concurrency_fences::local;
use super::*;
use control_plane::plugin_lifecycle::reconcile_installation_snapshot;
use std::path::PathBuf;

#[tokio::test]
async fn postgres_runtime_refresh_demotes_active_plugin_when_manifest_fingerprint_changes_on_disk()
{
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    f.enable(v1).await;
    let initial = local(&f, v1).await;
    let path = PathBuf::from(initial.artifact.local_path.as_ref().unwrap());
    let manifest_path = path.join("manifest.yaml");
    let marker_path = path.join(".1flowbase-artifact.json");
    let original_manifest = std::fs::read_to_string(&manifest_path).unwrap();
    let original_marker = std::fs::read(&marker_path).unwrap();
    for update_marker in [false, true] {
        let active = local(&f, v1).await;
        assert_eq!(
            active.artifact.artifact_status,
            domain::PluginArtifactInstanceStatus::Ready
        );
        assert_eq!(active.artifact.runtime_status, PluginRuntimeStatus::Active);
        assert_eq!(
            active.artifact.availability_status,
            PluginAvailabilityStatus::Available
        );
        std::fs::write(
            &manifest_path,
            format!("{original_manifest}\n# manifest edited {update_marker}\n"),
        )
        .unwrap();
        let fingerprint = plugin_framework::compute_manifest_fingerprint(&manifest_path)
            .await
            .unwrap();
        assert_ne!(
            active.artifact.manifest_fingerprint.as_ref(),
            Some(&fingerprint)
        );
        if update_marker {
            let mut marker: serde_json::Value = serde_json::from_slice(&original_marker).unwrap();
            marker["manifest_fingerprint"] = serde_json::json!(&fingerprint);
            std::fs::write(&marker_path, serde_json::to_vec(&marker).unwrap()).unwrap();
        }
        let refreshed = refresh_current_node_plugin_artifact_instance(
            &f.store,
            NODE,
            &f.root.join("artifacts"),
            &active.installation,
        )
        .await
        .unwrap();
        assert_eq!(
            refreshed.artifact_status,
            domain::PluginArtifactInstanceStatus::Ready
        );
        assert_eq!(
            refreshed.last_error.as_deref(),
            (!update_marker).then_some("manifest_fingerprint_mismatch")
        );
        assert_eq!(refreshed.manifest_fingerprint.as_ref(), Some(&fingerprint));
        assert_eq!(refreshed.runtime_status, PluginRuntimeStatus::Inactive);
        assert_eq!(
            refreshed.availability_status,
            PluginAvailabilityStatus::InstallIncomplete
        );
        if !update_marker {
            std::fs::write(&manifest_path, &original_manifest).unwrap();
            f.enable(v1).await;
        }
    }
}

async fn install_artifact_with_warning(
    f: &Fixture,
    version: &str,
    warning: &str,
) -> (Uuid, domain::PluginArtifactInstanceRecord) {
    let target = f.install("fixture_provider", version).await;
    sqlx::query("update extension_installations set expected_checksum = 'expected' where id = $1")
        .bind(target)
        .execute(f.store.pool())
        .await
        .unwrap();
    let current = local(f, target).await;
    let marker =
        PathBuf::from(current.artifact.local_path.unwrap()).join(".1flowbase-artifact.json");
    let mut fields: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
    match warning {
        "manifest_fingerprint_mismatch" => {
            fields["checksum"] = "expected".into();
            fields["manifest_fingerprint"] = "stale".into();
        }
        "checksum_mismatch" => fields["checksum"] = "wrong".into(),
        "checksum_missing" => {
            fields.as_object_mut().unwrap().remove("checksum");
        }
        _ => unreachable!(),
    }
    std::fs::write(marker, serde_json::to_vec(&fields).unwrap()).unwrap();
    let artifact = refresh_current_node_plugin_artifact_instance(
        &f.store,
        NODE,
        &f.root.join("artifacts"),
        &current.installation,
    )
    .await
    .unwrap();
    (target, artifact)
}

#[tokio::test]
async fn postgres_runtime_reconcile_preserves_unrepaired_checksum_warning() {
    let f = Fixture::new().await;
    for (version, warning) in [
        ("1.0.0", "checksum_missing"),
        ("2.0.0", "checksum_mismatch"),
    ] {
        let (id, before) = install_artifact_with_warning(&f, version, warning).await;
        assert!(before.artifact_status.is_ready());
        assert_eq!(before.last_error.as_deref(), Some(warning));
        let after = reconcile_installation_snapshot(&f.store, NODE, id)
            .await
            .unwrap()
            .artifact;
        assert_eq!(after.last_error.as_deref(), Some(warning));
        assert_eq!(after.runtime_status, PluginRuntimeStatus::Inactive);
    }
}

#[tokio::test]
async fn postgres_runtime_status_write_preserves_unrepaired_checksum_warning() {
    let f = Fixture::new().await;
    for (version, warning) in [
        ("1.0.0", "checksum_missing"),
        ("2.0.0", "checksum_mismatch"),
    ] {
        let (id, before) = install_artifact_with_warning(&f, version, warning).await;
        assert!(before.artifact_status.is_ready());
        assert_eq!(before.last_error.as_deref(), Some(warning));
        let after = f
            .store
            .record_artifact_runtime_status(&RecordPluginRuntimeStatusInput {
                node_id: NODE.into(),
                installation_id: id,
                runtime_status: PluginRuntimeStatus::Inactive,
                last_error: None,
                checked_at: time::OffsetDateTime::now_utc(),
            })
            .await
            .unwrap();
        assert_eq!(after.last_error.as_deref(), Some(warning));
        assert_eq!(after.runtime_status, PluginRuntimeStatus::Inactive);
    }
}

#[tokio::test]
async fn postgres_local_artifact_warnings_fence_active_commit_and_version_switch() {
    let f = Fixture::new().await;
    let old = f.install("fixture_provider", "1.0.0").await;
    f.enable(old).await;
    for (version, warning) in [
        ("2.0.0", "manifest_fingerprint_mismatch"),
        ("3.0.0", "checksum_mismatch"),
        ("4.0.0", "checksum_missing"),
    ] {
        let (target, refreshed) = install_artifact_with_warning(&f, version, warning).await;
        assert!(refreshed.artifact_status.is_ready());
        assert_eq!(refreshed.runtime_status, PluginRuntimeStatus::Inactive);
        assert_eq!(refreshed.last_error.as_deref(), Some(warning));
        assert!(f
            .service
            .enable_plugin(EnablePluginCommand {
                actor_user_id: f.actor,
                installation_id: target
            })
            .await
            .is_err());
        assert!(f
            .service
            .switch_version(SwitchPluginVersionCommand {
                actor_user_id: f.actor,
                provider_code: "fixture_provider".into(),
                target_installation_id: target,
            })
            .await
            .is_err());
        // Bypass the service's initial checks: even an already-requested load that presents
        // the exact recorded identity cannot publish an artifact with a local warning.
        sqlx::query(
            "update extension_installations set desired_state = 'active_requested' where id = $1",
        )
        .bind(target)
        .execute(f.store.pool())
        .await
        .unwrap();
        let outcome = f
            .store
            .try_mark_active_artifact_instance(&ActivatePluginArtifactInstanceInput {
                validate_manifest: validate_installed_artifact_manifest,
                node_id: NODE.into(),
                installation_id: target,
                expected_local_version: refreshed.local_version,
                expected_local_checksum: refreshed.local_checksum,
                expected_local_path: refreshed.local_path.unwrap(),
                expected_manifest_fingerprint: refreshed.manifest_fingerprint,
                checked_at: time::OffsetDateTime::now_utc(),
            })
            .await
            .unwrap();
        assert!(
            matches!(outcome, ActivatePluginArtifactOutcome::ArtifactInvalidated),
            "{warning}: {outcome:?}"
        );
        let artifact = local(&f, target).await.artifact;
        assert_eq!(artifact.runtime_status, PluginRuntimeStatus::Inactive);
        assert_eq!(artifact.last_error.as_deref(), Some(warning));
        f.assert_state(old, ACTIVE).await;
        sqlx::query("update extension_installations set desired_state = 'disabled' where id = $1")
            .bind(target)
            .execute(f.store.pool())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn postgres_live_disk_change_fences_active_commit() {
    let f = Fixture::new().await;
    let target = f.install("fixture_provider", "1.0.0").await;
    let artifact = local(&f, target).await.artifact;
    sqlx::query(
        "update extension_installations set desired_state = 'active_requested' where id = $1",
    )
    .bind(target)
    .execute(f.store.pool())
    .await
    .unwrap();
    let path = artifact.local_path.unwrap();
    let manifest = PathBuf::from(&path).join("manifest.yaml");
    let raw = tokio::fs::read_to_string(&manifest).await.unwrap();
    tokio::fs::write(&manifest, format!("{raw}\n# changed after verification\n"))
        .await
        .unwrap();
    let outcome = f
        .store
        .try_mark_active_artifact_instance(&ActivatePluginArtifactInstanceInput {
            validate_manifest: validate_installed_artifact_manifest,
            node_id: NODE.into(),
            installation_id: target,
            expected_local_version: artifact.local_version,
            expected_local_checksum: artifact.local_checksum,
            expected_local_path: path,
            expected_manifest_fingerprint: artifact.manifest_fingerprint,
            checked_at: time::OffsetDateTime::now_utc(),
        })
        .await
        .unwrap();
    assert!(
        matches!(outcome, ActivatePluginArtifactOutcome::ArtifactInvalidated),
        "{outcome:?}"
    );
    assert_eq!(
        local(&f, target).await.artifact.runtime_status,
        PluginRuntimeStatus::Inactive
    );
}

#[tokio::test]
async fn postgres_live_disk_change_fences_switch_and_preserves_assignment_and_instance() {
    let f = Fixture::new().await;
    let current = f.install("fixture_provider", "1.0.0").await;
    let target = f.install("fixture_provider", "2.0.0").await;
    f.enable(current).await;
    f.enable(target).await;
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: current,
        })
        .await
        .unwrap();
    let instance =
        seed_test_provider_instance(&f.store, f.workspace.id, f.actor, current, "Stays on V1")
            .await;
    let artifact = local(&f, target).await.artifact;
    let path = artifact.local_path.unwrap();
    let marker = PathBuf::from(&path).join(".1flowbase-artifact.json");
    let mut stored: serde_json::Value =
        serde_json::from_slice(&tokio::fs::read(&marker).await.unwrap()).unwrap();
    stored["checksum"] = "tampered".into();
    tokio::fs::write(marker, serde_json::to_vec(&stored).unwrap())
        .await
        .unwrap();
    let result = f
        .store
        .commit_provider_version_switch(&CommitProviderVersionSwitchInput {
            validate_manifest: validate_installed_artifact_manifest,
            node_id: NODE.into(),
            workspace_id: f.workspace.id,
            provider_code: "fixture_provider".into(),
            current_installation_id: current,
            target_installation_id: target,
            target_local_version: artifact.local_version,
            target_local_checksum: artifact.local_checksum,
            target_local_path: path,
            target_manifest_fingerprint: artifact.manifest_fingerprint,
            target_protocol: "openai_compatible".into(),
            provider_catalog: Some((
                domain::ModelProviderDiscoveryMode::Hybrid,
                domain::ModelProviderCatalogSource::Hybrid,
            )),
            actor_user_id: f.actor,
        })
        .await;
    assert!(matches!(
        result.unwrap_err().downcast_ref(),
        Some(control_plane_contracts::ControlPlaneContractError::PluginUnavailable)
    ));
    assert_eq!(
        f.store.list_assignments(f.workspace.id).await.unwrap()[0].installation_id,
        current
    );
    let installed: Uuid =
        sqlx::query_scalar("select installation_id from model_provider_instances where id=$1")
            .bind(instance)
            .fetch_one(f.store.pool())
            .await
            .unwrap();
    assert_eq!(installed, current);
}

#[tokio::test]
async fn postgres_missing_manifest_is_corrupted_even_with_checksum_warning() {
    assert_corrupted_manifest("checksum_missing", "manifest_missing").await;
}

#[tokio::test]
async fn postgres_invalid_manifest_is_corrupted_even_with_fingerprint_warning() {
    assert_corrupted_manifest(
        "manifest_fingerprint_mismatch",
        "plugin_fault:contract:manifest_incompatible:",
    )
    .await;
}

async fn assert_corrupted_manifest(warning: &str, error: &str) {
    let f = Fixture::new().await;
    let (id, artifact) = install_artifact_with_warning(&f, "1.0.0", warning).await;
    assert!(artifact.artifact_status.is_ready());
    assert_eq!(artifact.last_error.as_deref(), Some(warning));
    let path = PathBuf::from(artifact.local_path.unwrap()).join("manifest.yaml");
    if error == "manifest_missing" {
        tokio::fs::remove_file(path).await.unwrap();
    } else {
        tokio::fs::write(path, "broken: [").await.unwrap();
    }
    let refreshed = refresh_current_node_plugin_artifact_instance(
        &f.store,
        NODE,
        &f.root.join("artifacts"),
        &local(&f, id).await.installation,
    )
    .await
    .unwrap();
    assert_eq!(
        refreshed.artifact_status,
        domain::PluginArtifactInstanceStatus::Corrupted
    );
    let actual = refreshed.last_error.as_deref().unwrap();
    if error.ends_with(':') {
        assert!(
            actual
                .strip_prefix(error)
                .is_some_and(|detail| !detail.trim().is_empty()),
            "{actual}"
        );
    } else {
        assert_eq!(actual, error);
    }
}

#[tokio::test]
async fn scanned_nonmanaged_manifest_owns_host_minimum_even_without_metadata_minimum() {
    let f = Fixture::new().await;
    let id = f.install("fixture_provider", "1.0.0").await;
    let initial = local(&f, id).await;
    let mut installation = initial.installation;
    let root = PathBuf::from(initial.artifact.local_path.unwrap());
    let path = root.join("manifest.yaml");
    let current = control_plane::plugin_management::current_plugin_host_version();
    let original = std::fs::read_to_string(&path).unwrap();
    let marker = root.join(".1flowbase-artifact.json");
    let mut fields: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&marker).unwrap()).unwrap();
    // Scan real artifacts on the same node. The legacy receipt survives a host
    // upgrade, but an exact receipt cannot excuse a new hard floor.
    for (minimum, acknowledged_host, rejected) in [
        ("0.6.13", Some("0.6.12"), false),
        ("99.0.0", Some(current.as_str()), true),
        ("99.0.0", None, true),
    ] {
        let raw = original.replace(
            "minimum_host_version: 0.1.0",
            &format!("minimum_host_version: {minimum}"),
        );
        assert_ne!(raw, original);
        std::fs::write(&path, &raw).unwrap();
        fields["manifest_fingerprint"] =
            plugin_framework::canonical_manifest_fingerprint(raw.as_bytes()).into();
        std::fs::write(&marker, serde_json::to_vec(&fields).unwrap()).unwrap();
        installation.metadata_json = if let Some(host) = acknowledged_host {
            serde_json::json!({"compatibility_override": {
                "reason": control_plane::plugin_management::PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM,
                "acknowledged_current_host_version": host,
                "acknowledged_minimum_host_version": minimum
            }})
        } else {
            serde_json::json!({})
        };
        let row = refresh_current_node_plugin_artifact_instance(
            &f.store,
            NODE,
            &f.root.join("artifacts"),
            &installation,
        )
        .await
        .unwrap();
        assert!(row.artifact_status.is_ready());
        let persisted = local(&f, id).await;
        assert_eq!(persisted.artifact.last_error, row.last_error);
        if !rejected {
            assert_eq!(row.last_error, None);
            continue;
        }
        let fault = row
            .last_error
            .expect("the verified manifest owns the hard minimum");
        assert!(
            fault.starts_with("plugin_fault:node:host_version_incompatible:"),
            "acknowledged_host={acknowledged_host:?}: {fault}"
        );
        assert!(
            fault.contains(&current) && fault.contains(minimum),
            "{fault}"
        );
    }
}
