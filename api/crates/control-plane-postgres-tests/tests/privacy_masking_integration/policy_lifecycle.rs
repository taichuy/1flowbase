#[tokio::test]
async fn atomic_lifecycle_fencing_purges_policies_on_disable_revoke_and_uninstall() {
    let (store, kernel, actor_id, ws_a, _ws_b) = setup_store_and_workspaces().await;
    let instance_id = Uuid::now_v7();

    // 1. Disable purges runtime policy and invalidates in-process cache immediately
    let (inst_disable, _) = seed_active_privacy_plugin(&store, actor_id, "0.1.0").await;
    kernel
        .sync_workspace_policy(
            inst_disable,
            ws_a,
            Some(actor_id),
            &sample_policy_for_instance(instance_id, true),
        )
        .await
        .expect("sync");
    assert!(kernel.has_active_policies(ws_a).await.unwrap());

    PluginRepository::update_desired_state(
        &store,
        &UpdatePluginDesiredStateInput {
            installation_id: inst_disable,
            desired_state: PluginDesiredState::Disabled,
            actor_user_id: actor_id,
        },
    )
    .await
    .expect("disable installation");

    assert!(
        store
            .list_active_privacy_masking_policies(ws_a)
            .await
            .unwrap()
            .is_empty(),
        "disabling plugin must atomically remove active policies"
    );
    assert!(
        !kernel.has_active_policies(ws_a).await.unwrap(),
        "in-process kernel cache must be invalidated immediately on disable"
    );

    // 2. Revoking `privacy.policy.sync` purges runtime policy and invalidates cache
    let (inst_revoke, snapshot) = seed_active_privacy_plugin(&store, actor_id, "0.2.0").await;
    kernel
        .sync_workspace_policy(
            inst_revoke,
            ws_a,
            Some(actor_id),
            &sample_policy_for_instance(instance_id, true),
        )
        .await
        .expect("sync");
    assert!(kernel.has_active_policies(ws_a).await.unwrap());

    let auth_id = snapshot
        .authorizations
        .iter()
        .find(|a| a.permission == PRIVACY_POLICY_SYNC_PERMISSION)
        .expect("grant exists")
        .id;
    PluginContributionAuthorityRepository::revoke_contribution_authorization(
        &store,
        &RevokeContributionAuthorizationInput {
            installation_id: inst_revoke,
            workspace_id: domain::SYSTEM_SCOPE_ID,
            authorization_id: auth_id,
            expected_revision: snapshot.revision,
            actor_user_id: actor_id,
            audit_log: audit_log(
                None,
                Some(actor_id),
                "plugin_contribution_authorization",
                Some(auth_id),
                "revoke",
                json!({}),
            ),
        },
    )
    .await
    .expect("revoke");

    assert!(store
        .list_active_privacy_masking_policies(ws_a)
        .await
        .unwrap()
        .is_empty());
    assert!(!kernel.has_active_policies(ws_a).await.unwrap());

    // 3. Uninstall purges runtime policy and invalidates cache
    let (inst_uninstall, _) = seed_active_privacy_plugin(&store, actor_id, "0.3.0").await;
    kernel
        .sync_workspace_policy(
            inst_uninstall,
            ws_a,
            Some(actor_id),
            &sample_policy_for_instance(instance_id, true),
        )
        .await
        .expect("sync");
    assert!(kernel.has_active_policies(ws_a).await.unwrap());

    PluginRepository::commit_plugin_family_uninstall(
        &store,
        &CommitPluginFamilyUninstallInput {
            artifact_instances: vec![UpsertPluginArtifactInstanceInput {
                node_id: "test-node".to_string(),
                installation_id: inst_uninstall,
                local_version: None,
                local_checksum: None,
                local_path: None,
                package_path: None,
                manifest_fingerprint: None,
                artifact_status: PluginArtifactInstanceStatus::Missing,
                runtime_status: PluginRuntimeStatus::Inactive,
                availability_status: PluginAvailabilityStatus::ArtifactMissing,
                checked_at: OffsetDateTime::now_utc(),
                last_error: None,
                is_current: false,
            }],
            artifact_cleanups: vec![],
            audit_log: audit_log(
                None,
                Some(actor_id),
                "plugin_installation",
                Some(inst_uninstall),
                "uninstall",
                json!({}),
            ),
        },
    )
    .await
    .expect("commit uninstall");

    assert!(store
        .list_active_privacy_masking_policies(ws_a)
        .await
        .unwrap()
        .is_empty());
    assert!(!kernel.has_active_policies(ws_a).await.unwrap());
}

#[tokio::test]
async fn managed_version_switch_atomically_rebinds_live_policies_and_invalidates_cache() {
    verify_policy_switch("1flowbase", "privacy-masking").await;
}

#[tokio::test]
async fn community_provider_switch_preserves_policies_without_name_conventions() {
    verify_policy_switch("acme", "redactor").await;
}

async fn verify_policy_switch(publisher: &str, code: &str) {
    use control_plane::ports::ManagedInstallationSwitch;
    use control_plane_test_support::{
        managed_manifest_fixture, validate_installed_managed_manifest,
    };

    let (store, kernel, actor, workspace, other_workspace) = setup_store_and_workspaces().await;
    let (current, _) = seed_policy_provider(
        &store,
        actor,
        "0.1.0",
        PluginDesiredState::ActiveRequested,
        publisher,
        code,
    )
    .await;
    let (target, _) = seed_policy_provider(
        &store,
        actor,
        "0.2.0",
        PluginDesiredState::Disabled,
        publisher,
        code,
    )
    .await;
    let target = store.get_installation(target).await.unwrap().unwrap();
    let raw = managed_manifest_fixture(code, &target.plugin_version);
    let fingerprint =
        validate_installed_managed_manifest(&target, &raw).expect("valid fixture manifest");
    let root = std::env::temp_dir().join(format!("privacy-version-switch-{}", Uuid::now_v7()));
    tokio::fs::create_dir_all(&root).await.unwrap();
    tokio::fs::write(root.join("manifest.yaml"), raw)
        .await
        .unwrap();
    tokio::fs::write(
        root.join(".1flowbase-artifact.json"),
        json!({
            "plugin_id": target.plugin_id, "version": target.plugin_version,
            "checksum": target.expected_checksum, "manifest_fingerprint": fingerprint,
        })
        .to_string(),
    )
    .await
    .unwrap();
    store
        .upsert_artifact_instance(&UpsertPluginArtifactInstanceInput {
            node_id: "test-node".into(),
            installation_id: target.id,
            local_version: Some(target.plugin_version),
            local_checksum: None,
            local_path: Some(root.to_string_lossy().into_owned()),
            package_path: None,
            manifest_fingerprint: Some(fingerprint),
            artifact_status: PluginArtifactInstanceStatus::Ready,
            runtime_status: PluginRuntimeStatus::Inactive,
            availability_status: PluginAvailabilityStatus::Disabled,
            checked_at: OffsetDateTime::now_utc(),
            last_error: None,
            is_current: false,
        })
        .await
        .unwrap();
    let policies = [workspace, other_workspace]
        .map(|scope| (scope, sample_policy_for_instance(Uuid::now_v7(), true)));
    for (scope, policy) in &policies {
        // Use version 2 so a newly seeded version-1 snapshot cannot pass as a transfer.
        for _ in 0..2 {
            kernel
                .sync_workspace_policy(current, *scope, Some(actor), policy)
                .await
                .unwrap();
        }
        let cached = kernel.load_workspace_policies(*scope).await.unwrap();
        assert_eq!(cached.len(), 1);
        assert_eq!(cached[0].installation_id, Some(current));
        assert_eq!(cached[0].policy_version, 2);
    }
    let switch = ManagedInstallationSwitch {
        quarantined_installations: Default::default(),
        validate_manifest: validate_installed_managed_manifest,
        workspace_id: domain::SYSTEM_SCOPE_ID,
        current_installation_id: current,
        target_installation_id: target.id,
        node_id: "test-node".into(),
        installation_ids: vec![current, target.id],
    };
    let event = || {
        audit_log(
            None,
            Some(actor),
            "plugin_installation",
            Some(target.id),
            "plugin.version_switched",
            json!({}),
        )
    };
    let policy_count = |installation_id| {
        sqlx::query_scalar::<_, i64>(
            "select count(*) from privacy_masking_runtime_policies where installation_id=$1",
        )
        .bind(installation_id)
        .fetch_one(store.pool())
    };
    // A lookalike package must not receive the current publisher's policies.
    sqlx::query("UPDATE extension_installations SET organization='unrelated' WHERE id=$1")
        .bind(target.id)
        .execute(store.pool())
        .await
        .unwrap();
    let error = store
        .lock_managed_installation_switch(&switch)
        .await
        .err()
        .unwrap();
    assert!(
        error
            .to_string()
            .contains("managed_candidate_family_mismatch"),
        "{error}"
    );
    sqlx::query("UPDATE extension_installations SET organization=$2 WHERE id=$1")
        .bind(target.id)
        .bind(publisher)
        .execute(store.pool())
        .await
        .unwrap();

    // An active but incompatible grant must not turn a switch into a silent disable.
    sqlx::query("UPDATE plugin_contribution_authorizations SET permission_contract_version='2' WHERE installation_id=$1")
        .bind(target.id).execute(store.pool()).await.unwrap();
    let error = store
        .lock_managed_installation_switch(&switch)
        .await
        .unwrap()
        .commit(event())
        .await
        .unwrap_err();
    assert!(
        error
            .to_string()
            .contains("privacy_policy_migration_incompatible"),
        "{error}"
    );
    assert_eq!(policy_count(current).await.unwrap(), 2);
    assert_eq!(policy_count(target.id).await.unwrap(), 0);
    assert_eq!(
        store
            .get_installation(current)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
    sqlx::query("UPDATE plugin_contribution_authorizations SET permission_contract_version='1' WHERE installation_id=$1")
        .bind(target.id).execute(store.pool()).await.unwrap();

    // A duplicate audit ID fails after the snapshot transfer and deletion.
    let duplicate = event();
    sqlx::query("insert into audit_logs (id,target_type,target_id,event_code,payload) values ($1,$2,$3,$4,$5)")
        .bind(duplicate.id).bind(&duplicate.target_type).bind(duplicate.target_id).bind(&duplicate.event_code).bind(&duplicate.payload)
        .execute(store.pool()).await.unwrap();
    let error = store
        .lock_managed_installation_switch(&switch)
        .await
        .unwrap()
        .commit(duplicate)
        .await
        .unwrap_err();
    assert_eq!(
        error
            .downcast_ref::<sqlx::Error>()
            .and_then(sqlx::Error::as_database_error)
            .and_then(|error| error.code())
            .as_deref(),
        Some("23505")
    );
    assert_eq!(policy_count(current).await.unwrap(), 2);
    assert_eq!(policy_count(target.id).await.unwrap(), 0);
    assert_eq!(
        store
            .get_installation(current)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
    assert_eq!(
        store
            .get_installation(target.id)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::Disabled
    );
    for scope in [workspace, other_workspace] {
        assert!(kernel.has_active_policies(scope).await.unwrap());
    }

    store
        .lock_managed_installation_switch(&switch)
        .await
        .unwrap()
        .commit(event())
        .await
        .unwrap();
    tokio::fs::remove_dir_all(&root).await.unwrap();
    assert_eq!(
        policy_count(current).await.unwrap(),
        0,
        "retirement must delete the rows, not merely make them inactive"
    );
    assert_eq!(
        store
            .get_installation(current)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::Disabled
    );
    assert_eq!(
        store
            .get_installation(target.id)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
    for (scope, policy) in policies {
        let persisted = store
            .list_active_privacy_masking_policies(scope)
            .await
            .unwrap();
        assert_eq!(persisted.len(), 1);
        assert_eq!(persisted[0].installation_id, target.id);
        assert_eq!(persisted[0].policy_version, 2);
        assert_eq!(persisted[0].policy, policy);
        assert_eq!(persisted[0].updated_by, Some(actor));

        let compiled = kernel.load_workspace_policies(scope).await.unwrap();
        assert_eq!(compiled.len(), 1);
        assert_eq!(compiled[0].installation_id, Some(target.id));
        assert_eq!(compiled[0].policy_version, 2);
    }
}
