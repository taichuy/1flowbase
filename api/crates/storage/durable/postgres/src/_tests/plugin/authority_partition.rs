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
    let lease = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap();
    assert_eq!(lease.authority().snapshots().len(), 3);
    assert!(lease.authority().node_artifact(peer).is_some());
    assert!(!can_write_slot(&store, &command.node_id, peer).await);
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
    std::fs::write(marker, original).unwrap();
    store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap()
        .commit(audit(actor, target))
        .await
        .unwrap();
    assert_eq!(
        selected(&store).await.into_iter().collect::<BTreeSet<_>>(),
        BTreeSet::from([target, peer])
    );
}
