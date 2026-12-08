use super::*;
use serde_json::json;
use std::collections::BTreeSet;

async fn lock(
    f: &Fixture,
    q: BTreeSet<Uuid>,
) -> anyhow::Result<Box<dyn ContributionAuthorityLease>> {
    f.store
        .lock_contribution_authority_batch(
            &[domain::SYSTEM_SCOPE_ID, f.workspace.id],
            &[],
            &q,
            false,
            Some(ManagedArtifactVerification {
                node_id: NODE,
                validate_manifest: validate_installed_managed_manifest,
            }),
        )
        .await
}

#[tokio::test]
async fn postgres_mixed_partition_locks_broken_member_without_trusting_it_as_executable() {
    let f = Fixture::new().await;
    let s =
        managed::seed_managed_version(&f, "1.0.0", ACTIVE, json!({"binding_targets":["system"]}))
            .await;
    let q = managed::seed_managed_version(
        &f,
        "2.0.0",
        ACTIVE,
        json!({"binding_targets":["workspace"]}),
    )
    .await;
    f.store
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: q.id,
            workspace_id: f.workspace.id,
            provider_code: q.provider_code.clone(),
            actor_user_id: f.actor,
        })
        .await
        .unwrap();
    let artifact = f
        .store
        .get_artifact_instance(NODE, q.id)
        .await
        .unwrap()
        .unwrap();
    tokio::fs::remove_file(
        std::path::Path::new(artifact.local_path.as_ref().unwrap())
            .join(".1flowbase-artifact.json"),
    )
    .await
    .unwrap();
    let error = lock(&f, BTreeSet::new())
        .await
        .err()
        .expect("omitting Q must verify the broken artifact");
    assert!(
        matches!(
            error.downcast_ref(),
            Some(
                control_plane_contracts::ControlPlaneContractError::Conflict(
                    "managed_candidate_artifact_invalid"
                )
            )
        ),
        "{error:#}"
    );
    let lease = lock(&f, BTreeSet::from([q.id])).await.unwrap();
    assert_eq!(
        lease
            .snapshots()
            .iter()
            .map(|s| (s.installation_id, s.workspace_id))
            .collect::<BTreeSet<_>>(),
        BTreeSet::from([(s.id, domain::SYSTEM_SCOPE_ID), (q.id, f.workspace.id)])
    );
    assert_eq!(
        lease.node_artifact(q.id).unwrap().manifest_fingerprint,
        artifact.manifest_fingerprint
    );
    assert_eq!(lease.installation(q.id).unwrap().updated_at, q.updated_at);
    // NOWAIT on a separate connection gives a deterministic concurrent repair probe.
    let probe = || {
        sqlx::query("select installation_id from extension_artifact_instances where installation_id=$1 and node_id=$2 for update nowait").bind(q.id).bind(NODE).fetch_one(f.store.pool())
    };
    let error = probe().await.err().expect("Q is locked against repair");
    assert_eq!(
        error.as_database_error().unwrap().code().as_deref(),
        Some("55P03")
    );
    lease.release().await.unwrap();
    probe().await.unwrap();
    // Preparing the same quarantine after the user disabled it must not admit a stale partition.
    f.service
        .disable_plugin(DisablePluginCommand {
            actor_user_id: f.actor,
            installation_id: q.id,
        })
        .await
        .unwrap();
    let error = lock(&f, BTreeSet::from([q.id]))
        .await
        .err()
        .expect("stale quarantined member");
    assert!(
        matches!(
            error.downcast_ref(),
            Some(
                control_plane_contracts::ControlPlaneContractError::Conflict(
                    "managed_workspace_candidate_changed"
                )
            )
        ),
        "{error:#}"
    );
}
