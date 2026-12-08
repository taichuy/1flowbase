use super::*;
use std::collections::BTreeSet;

async fn batch(
    store: &PgControlPlaneStore,
    node: &str,
    quarantine: &BTreeSet<Uuid>,
) -> anyhow::Result<Box<dyn ContributionAuthorityLease>> {
    store
        .lock_contribution_authority_batch(
            &[domain::SYSTEM_SCOPE_ID],
            &[],
            quarantine,
            false,
            Some(ManagedArtifactVerification {
                node_id: node,
                validate_manifest: control_plane_test_support::validate_installed_managed_manifest,
            }),
        )
        .await
}

// The writer's real slot key also protects a slot with no physical row. No sleeps or scheduling assumptions.
async fn can_write_slot(store: &PgControlPlaneStore, node: &str, id: Uuid) -> bool {
    sqlx::query_scalar("select pg_try_advisory_xact_lock(hashtextextended('node-artifact:' || $1 || ':' || $2::text, 201406))")
        .bind(node).bind(id.to_string()).fetch_one(store.pool()).await.unwrap()
}

#[tokio::test]
async fn quarantine_fences_absent_slots_and_rejects_membership_drift() {
    let store = store().await;
    let actor = actor(&store).await;
    let installation = store
        .commit_plugin_installation(&managed_input(actor, "1.0.0"))
        .await
        .unwrap();
    let id = installation.id;
    let active = desired(&store, id, actor, PluginDesiredState::ActiveRequested)
        .await
        .unwrap();
    let quarantine = BTreeSet::from([id]);
    let node = "node-without-install";
    assert!(
        batch(&store, node, &BTreeSet::new()).await.is_err(),
        "admitted artifact must exist"
    );
    let mut lease = batch(&store, node, &quarantine).await.unwrap();
    assert_eq!(lease.snapshots().len(), 1);
    assert_eq!(lease.snapshot().installation_id, id);
    assert_eq!(
        lease.installation(id).unwrap().updated_at,
        active.updated_at
    );
    assert!(lease.node_artifact(id).is_none());
    assert!(!can_write_slot(&store, node, id).await);
    assert!(lease
        .stage_managed_settings_templates(vec![id], None, None)
        .await
        .is_err());
    lease.release().await.unwrap();
    assert!(can_write_slot(&store, node, id).await);
    desired(&store, id, actor, PluginDesiredState::Disabled)
        .await
        .unwrap();
    let error = batch(&store, node, &quarantine)
        .await
        .err()
        .expect("stale quarantine");
    assert!(error
        .to_string()
        .contains("managed_workspace_candidate_changed"));
}

#[tokio::test]
async fn switch_fences_quarantined_peer_and_replaces_broken_source_only_with_verified_target() {
    let store = store().await;
    let actor = actor(&store).await;
    let old = managed_input(actor, "1.0.0");
    let current = store.commit_plugin_installation(&old).await.unwrap().id;
    let new = managed_input(actor, "2.0.0");
    let target = store.commit_plugin_installation(&new).await.unwrap().id;
    let mut unrelated = managed_input(actor, "3.0.0");
    unrelated.installation.provider_code = "unrelated".into();
    unrelated.settings_templates.clear();
    let peer = store
        .commit_plugin_installation(&unrelated)
        .await
        .unwrap()
        .id;
    for id in [current, peer] {
        desired(&store, id, actor, PluginDesiredState::ActiveRequested)
            .await
            .unwrap();
    }
    let workspace_id = domain::SYSTEM_SCOPE_ID;
    store
        .lock_installation_contribution_authority(target, workspace_id)
        .await
        .unwrap()
        .release()
        .await
        .unwrap();
    for input in [&old, &unrelated] {
        std::fs::remove_file(
            std::path::Path::new(input.artifact_instance.local_path.as_ref().unwrap())
                .join(".1flowbase-artifact.json"),
        )
        .unwrap();
    }
    // A bad peer must not disable verification of other active artifacts in the same batch.
    let peers_only = BTreeSet::from([peer]);
    let error = batch(&store, "test-node", &peers_only)
        .await
        .err()
        .expect("broken admitted source");
    assert!(error
        .to_string()
        .contains("managed_candidate_artifact_invalid"));
    let both = BTreeSet::from([current, peer]);
    let fenced = batch(&store, "test-node", &both).await.unwrap();
    assert_eq!(fenced.snapshots().len(), 2);
    assert!(fenced.node_artifact(current).is_some() && fenced.node_artifact(peer).is_some());
    fenced.release().await.unwrap();
    let mut command = ManagedInstallationSwitch {
        quarantined_installations: [current, target, peer].into(),
        validate_manifest: control_plane_test_support::validate_installed_managed_manifest,
        workspace_id,
        current_installation_id: current,
        target_installation_id: target,
        node_id: "test-node".into(),
        installation_ids: vec![target],
    };
    assert!(store
        .lock_managed_installation_switch(&command)
        .await
        .err()
        .unwrap()
        .to_string()
        .contains("managed_candidate_target_quarantined"));
    command.quarantined_installations.remove(&target);
    command.quarantined_installations.remove(&peer);
    assert!(store
        .lock_managed_installation_switch(&command)
        .await
        .err()
        .unwrap()
        .to_string()
        .contains("managed_workspace_candidate_changed"));
    command.quarantined_installations.insert(peer);
    let mut lease = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap();
    assert_eq!(lease.authority().snapshots().len(), 3);
    assert!(lease.authority().node_artifact(peer).is_some());
    assert!(!can_write_slot(&store, &command.node_id, peer).await);
    let admitted = BTreeSet::from([target]);
    let quarantined = [(peer, fault())].into();
    let peer_before = outcome(&store, &command.node_id, peer).await;
    lease
        .stage_runtime_partition(&command.node_id, &admitted, &quarantined)
        .await
        .unwrap();
    let marker = std::path::Path::new(new.artifact_instance.local_path.as_ref().unwrap())
        .join(".1flowbase-artifact.json");
    let original = std::fs::read(&marker).unwrap();
    std::fs::remove_file(&marker).unwrap();
    assert!(lease
        .commit(audit(actor, target))
        .await
        .unwrap_err()
        .to_string()
        .contains("managed_candidate_artifact_invalid"));
    assert!(selected(&store).await.contains(&current));
    assert_eq!(
        outcome(&store, &command.node_id, peer).await,
        peer_before,
        "target verification failure rolls back sibling status"
    );
    std::fs::write(marker, original).unwrap();
    let mut lease = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap();
    lease
        .stage_runtime_partition(&command.node_id, &admitted, &quarantined)
        .await
        .unwrap();
    lease.commit(audit(actor, target)).await.unwrap();
    assert_eq!(
        outcome(&store, &command.node_id, peer).await.unwrap().3,
        Some(fault().encode_last_error())
    );
    assert_eq!(
        outcome(&store, &command.node_id, target).await.unwrap(),
        ("ready".into(), "active".into(), "available".into(), None)
    );
    assert_eq!(
        selected(&store).await.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([target, peer])
    );
}

async fn outcome(
    store: &PgControlPlaneStore,
    node: &str,
    id: Uuid,
) -> Option<(String, String, String, Option<String>)> {
    sqlx::query_as("select artifact_status,runtime_status,availability_status,last_error from extension_artifact_instances where node_id=$1 and installation_id=$2")
        .bind(node).bind(id).fetch_optional(store.pool()).await.unwrap()
}
fn fault() -> domain::PluginFaultDiagnosis {
    domain::PluginFaultDiagnosis {
        fault_domain: domain::PluginFaultDomain::Graph,
        reason_code: domain::PluginQuarantineReasonCode::DependencyMissing,
        detail: Some("required module".into()),
    }
}

#[tokio::test]
async fn runtime_partition_is_atomic_and_confined_to_locked_node_and_members() {
    let store = store().await;
    let actor = actor(&store).await;
    let id = store
        .commit_plugin_installation(&managed_input(actor, "1.0.0"))
        .await
        .unwrap()
        .id;
    desired(&store, id, actor, PluginDesiredState::ActiveRequested)
        .await
        .unwrap();
    let q = [id].into();
    let faults = [(id, fault())].into();
    let empty = BTreeSet::new();
    let node = "node-without-artifact";
    let mut lease = batch(&store, node, &q).await.unwrap();
    assert!(lease
        .stage_runtime_partition("other-node", &empty, &faults)
        .await
        .is_err());
    assert!(lease
        .stage_runtime_partition(node, &q, &faults)
        .await
        .is_err());
    assert!(lease
        .stage_runtime_partition(node, &empty, &Default::default())
        .await
        .is_err());
    lease
        .stage_runtime_partition(node, &empty, &faults)
        .await
        .unwrap();
    assert!(outcome(&store, node, id).await.is_none());
    drop(lease);
    let mut lease = batch(&store, node, &q).await.unwrap();
    assert!(
        lease.node_artifact(id).is_none(),
        "drop rolled back a staged insert"
    );
    lease
        .stage_runtime_partition(node, &empty, &faults)
        .await
        .unwrap();
    lease.release().await.unwrap();
    assert_eq!(
        outcome(&store, node, id).await.unwrap(),
        (
            "missing".into(),
            "load_failed".into(),
            "artifact_missing".into(),
            Some(fault().encode_last_error())
        )
    );
    let local = "test-node";
    let mut lease = batch(&store, local, &q).await.unwrap();
    lease
        .stage_runtime_partition(local, &empty, &faults)
        .await
        .unwrap();
    lease.release().await.unwrap();
    assert_eq!(
        outcome(&store, local, id).await.unwrap(),
        (
            "ready".into(),
            "load_failed".into(),
            "load_failed".into(),
            Some(fault().encode_last_error())
        )
    );
    let mut lease = batch(&store, local, &empty).await.unwrap();
    lease
        .stage_runtime_partition(local, &q, &Default::default())
        .await
        .unwrap();
    lease.release().await.unwrap();
    assert_eq!(
        outcome(&store, local, id).await.unwrap(),
        ("ready".into(), "active".into(), "available".into(), None)
    );
}

#[tokio::test]
async fn staged_quarantine_preserves_each_existing_nonready_disk_state() {
    let store = store().await;
    let actor = actor(&store).await;
    let id = store
        .commit_plugin_installation(&managed_input(actor, "1.0.0"))
        .await
        .unwrap()
        .id;
    desired(&store, id, actor, PluginDesiredState::ActiveRequested)
        .await
        .unwrap();
    let node = "test-node";
    let ids = [id].into();
    let faults = [(id, fault())].into();
    for (disk, availability) in [
        ("missing", "artifact_missing"),
        ("outdated", "artifact_missing"),
        ("mismatched", "install_incomplete"),
        ("corrupted", "install_incomplete"),
        ("load_failed", "load_failed"),
    ] {
        sqlx::query("update extension_artifact_instances set artifact_status=$3 where node_id=$1 and installation_id=$2")
            .bind(node).bind(id).bind(disk).execute(store.pool()).await.unwrap();
        let mut lease = batch(&store, node, &ids).await.unwrap();
        lease
            .stage_runtime_partition(node, &BTreeSet::new(), &faults)
            .await
            .unwrap();
        lease.release().await.unwrap();
        assert_eq!(
            outcome(&store, node, id).await.unwrap(),
            (
                disk.into(),
                "load_failed".into(),
                availability.into(),
                Some(fault().encode_last_error())
            )
        );
    }
}
