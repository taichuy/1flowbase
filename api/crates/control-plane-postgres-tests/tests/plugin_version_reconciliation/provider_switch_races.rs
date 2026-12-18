use super::*;

#[tokio::test]
async fn postgres_concurrent_provider_switches_never_partially_migrate_into_retired_target() {
    use control_plane_contracts::ports::{
        CommitProviderVersionSwitchInput, ModelProviderRepository,
    };
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    let v2 = f.install("fixture_provider", "2.0.0").await;
    let v3 = f.install("fixture_provider", "3.0.0").await;
    for id in [v1, v2, v3] {
        f.enable(id).await;
    }
    let ws_b = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Workspace B")
        .await
        .unwrap()
        .id;
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: v1,
        })
        .await
        .unwrap();
    f.store
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: v2,
            workspace_id: ws_b,
            provider_code: "fixture_provider".into(),
            actor_user_id: f.actor,
        })
        .await
        .unwrap();
    let inst_a =
        seed_test_provider_instance(&f.store, f.workspace.id, f.actor, v1, "WS-A Instance").await;
    let _inst_b = seed_test_provider_instance(&f.store, ws_b, f.actor, v2, "WS-B Instance").await;

    let mut switcher_b = f.store.pool().begin().await.unwrap();
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('plugin-family:runtime-extensions:1flowbase-tests:fixture_provider', 0))")
        .execute(&mut *switcher_b)
        .await
        .unwrap();
    sqlx::query("update model_provider_instances set installation_id=$2, updated_at=now() where workspace_id=$1 and provider_code='fixture_provider'")
        .bind(ws_b)
        .bind(v3)
        .execute(&mut *switcher_b)
        .await
        .unwrap();
    sqlx::query("update plugin_assignments set installation_id=$2 where workspace_id=$1 and provider_code='fixture_provider'")
        .bind(ws_b)
        .bind(v3)
        .execute(&mut *switcher_b)
        .await
        .unwrap();
    sqlx::query(
        "update extension_installations set desired_state='disabled', updated_at=now() where id=$1",
    )
    .bind(v2)
    .execute(&mut *switcher_b)
    .await
    .unwrap();
    let b_pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *switcher_b)
        .await
        .unwrap();

    let target_artifact = f
        .store
        .get_artifact_instance(NODE, v2)
        .await
        .unwrap()
        .unwrap();
    let input_a = CommitProviderVersionSwitchInput {
        validate_manifest: validate_installed_artifact_manifest,
        node_id: fixture::NODE.into(),
        workspace_id: f.workspace.id,
        provider_code: "fixture_provider".into(),
        current_installation_id: v1,
        target_installation_id: v2,
        target_local_version: target_artifact.local_version,
        target_local_checksum: target_artifact.local_checksum,
        target_local_path: target_artifact.local_path.unwrap(),
        target_manifest_fingerprint: target_artifact.manifest_fingerprint,
        target_protocol: "openai_compatible".into(),
        provider_catalog: Some((
            domain::ModelProviderDiscoveryMode::Hybrid,
            domain::ModelProviderCatalogSource::Hybrid,
        )),
        actor_user_id: f.actor,
    };
    let mut switch_a = std::pin::pin!(f.store.commit_provider_version_switch(&input_a));
    let blocked = async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "select exists (select 1 from pg_stat_activity where $1 = any(pg_blocking_pids(pid)))",
            )
            .bind(b_pid)
            .fetch_one(f.store.pool())
            .await
            .unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        res = &mut switch_a => panic!("switch A escaped family lock: {res:?}"),
        res = tokio::time::timeout(std::time::Duration::from_secs(5), blocked) => res.expect("switch A must wait on switcher B"),
    }
    switcher_b.commit().await.unwrap();
    let err_a = switch_a.await.unwrap_err();
    assert!(err_a.to_string().contains("plugin_installation_disabled"));
    assert_eq!(
        f.store.list_assignments(f.workspace.id).await.unwrap()[0].installation_id,
        v1
    );
    assert_eq!(
        ModelProviderRepository::get_instance(&f.store, f.workspace.id, inst_a)
            .await
            .unwrap()
            .unwrap()
            .installation_id,
        v1,
        "failed switch must never leave provider instances pointing to retired target"
    );
}

#[tokio::test]
async fn postgres_switched_workspace_rejects_stale_writes_even_when_other_workspace_keeps_old_active(
) {
    use control_plane_contracts::ports::{
        ApplicationJsDependencySelectionRepository, CreateDataSourceInstanceInput,
        CreateModelProviderInstanceInput, CreateModelProviderPreviewSessionInput,
        DataSourceRepository, ModelProviderRepository,
        ReplaceApplicationJsDependencySelectionInput,
    };
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    let v2 = f.install("fixture_provider", "2.0.0").await;
    let unreferenced_v3 = f.install("fixture_provider", "3.0.0").await;
    for id in [v1, v2, unreferenced_v3] {
        f.enable(id).await;
    }
    let ws_b = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Workspace B Keeps V1 Active")
        .await
        .unwrap()
        .id;
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: v1,
        })
        .await
        .unwrap();
    f.store
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: v1,
            workspace_id: ws_b,
            provider_code: "fixture_provider".into(),
            actor_user_id: f.actor,
        })
        .await
        .unwrap();

    // Workspace A switches v1 -> v2; Workspace B still holds v1 active_requested.
    f.switch(f.actor, v2).await;
    f.assert_state(v1, ACTIVE).await;

    // Stale Workspace A create_instance & preview(None) targeting v1 must fail with plugin_assignment_required!
    let stale_inst = ModelProviderRepository::create_instance(
        &f.store,
        &CreateModelProviderInstanceInput {
            instance_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            installation_id: v1,
            provider_code: "fixture_provider".into(),
            protocol: "openai_compatible".into(),
            display_name: "Stale V1 in WS-A".into(),
            status: domain::ModelProviderInstanceStatus::Draft,
            config_json: serde_json::json!({}),
            configured_models: Vec::new(),
            enabled_model_ids: Vec::new(),
            included_in_main: None,
            created_by: f.actor,
        },
    )
    .await
    .unwrap_err();
    assert!(stale_inst
        .to_string()
        .contains("plugin_assignment_required"));

    let stale_prev = ModelProviderRepository::create_preview_session(
        &f.store,
        &CreateModelProviderPreviewSessionInput {
            session_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            actor_user_id: f.actor,
            installation_id: Some(v1),
            instance_id: None,
            config_fingerprint: "stale-ws-a-v1".into(),
            models_json: serde_json::json!([]),
            expires_at: time::OffsetDateTime::now_utc() + time::Duration::minutes(5),
        },
    )
    .await
    .unwrap_err();
    assert!(stale_prev
        .to_string()
        .contains("plugin_assignment_required"));

    // Retire v3 and prove data_source, js_dependency_selection, and reassign_instances also reject disabled targets.
    assert!(f
        .store
        .retire_unreferenced_installation(&UpdatePluginDesiredStateInput {
            installation_id: unreferenced_v3,
            desired_state: PluginDesiredState::Disabled,
            actor_user_id: f.actor,
        })
        .await
        .unwrap()
        .is_some());

    let ds_err = DataSourceRepository::create_instance(
        &f.store,
        &CreateDataSourceInstanceInput {
            instance_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            installation_id: unreferenced_v3,
            source_code: "fixture_provider".into(),
            display_name: "Retired DS".into(),
            status: domain::DataSourceInstanceStatus::Draft,
            config_json: serde_json::json!({}),
            metadata_json: serde_json::json!({}),
            defaults: domain::DataSourceDefaults {
                data_model_status: domain::DataModelStatus::Draft,
            },
            created_by: f.actor,
        },
    )
    .await
    .unwrap_err();
    assert!(ds_err.to_string().contains("plugin_installation_disabled"));

    let js_err =
        ApplicationJsDependencySelectionRepository::replace_application_js_dependency_selection(
            &f.store,
            &ReplaceApplicationJsDependencySelectionInput {
                workspace_id: f.workspace.id,
                application_id: Uuid::now_v7(),
                installation_id: unreferenced_v3,
                provider_code: "fixture_provider".into(),
                plugin_id: "fixture_provider@3.0.0".into(),
                plugin_version: "3.0.0".into(),
                alias: "lodash".into(),
                package: "lodash".into(),
                version: "4.17.21".into(),
                target: "browser".into(),
                artifact_path: "dist/index.js".into(),
                artifact_hash: "00".repeat(32),
                integrity: "sha256-test".into(),
                permissions: domain::JsDependencyPermissions {
                    network: "deny".into(),
                    filesystem: "deny".into(),
                    env: "deny".into(),
                },
                actor_user_id: f.actor,
            },
        )
        .await
        .unwrap_err();
    assert!(js_err.to_string().contains("plugin_installation_disabled"));

    let target_artifact = f
        .store
        .get_artifact_instance(NODE, unreferenced_v3)
        .await
        .unwrap()
        .unwrap();
    let switch_disabled_err = f
        .store
        .commit_provider_version_switch(
            &control_plane_contracts::ports::CommitProviderVersionSwitchInput {
                validate_manifest: validate_installed_artifact_manifest,
                node_id: fixture::NODE.into(),
                workspace_id: f.workspace.id,
                provider_code: "fixture_provider".into(),
                current_installation_id: v2,
                target_installation_id: unreferenced_v3,
                target_local_version: target_artifact.local_version,
                target_local_checksum: target_artifact.local_checksum,
                target_local_path: target_artifact.local_path.unwrap(),
                target_manifest_fingerprint: target_artifact.manifest_fingerprint,
                target_protocol: "openai_compatible".into(),
                provider_catalog: Some((
                    domain::ModelProviderDiscoveryMode::Hybrid,
                    domain::ModelProviderCatalogSource::Hybrid,
                )),
                actor_user_id: f.actor,
            },
        )
        .await
        .unwrap_err();
    assert!(switch_disabled_err
        .to_string()
        .contains("plugin_installation_disabled"));
}

#[tokio::test]
async fn postgres_delayed_post_switch_cleanup_never_clobbers_rolled_back_version() {
    use control_plane_contracts::ports::CommitProviderVersionSwitchInput;
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    let v2 = f.install("fixture_provider", "2.0.0").await;
    for id in [v1, v2] {
        f.enable(id).await;
    }
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: v1,
        })
        .await
        .unwrap();

    let target_artifact = f
        .store
        .get_artifact_instance(NODE, v2)
        .await
        .unwrap()
        .unwrap();
    // Simulate Switch 1 (v1 -> v2) committing DB state and pausing before its runtime cleanup runs.
    let outcome = f
        .store
        .commit_provider_version_switch(&CommitProviderVersionSwitchInput {
            validate_manifest: validate_installed_artifact_manifest,
            node_id: fixture::NODE.into(),
            workspace_id: f.workspace.id,
            provider_code: "fixture_provider".into(),
            current_installation_id: v1,
            target_installation_id: v2,
            target_local_version: target_artifact.local_version,
            target_local_checksum: target_artifact.local_checksum,
            target_local_path: target_artifact.local_path.unwrap(),
            target_manifest_fingerprint: target_artifact.manifest_fingerprint,
            target_protocol: "openai_compatible".into(),
            provider_catalog: Some((
                domain::ModelProviderDiscoveryMode::Hybrid,
                domain::ModelProviderCatalogSource::Hybrid,
            )),
            actor_user_id: f.actor,
        })
        .await
        .unwrap();
    assert!(outcome.retired_previous.is_some());
    f.assert_state(v1, DISABLED).await;

    // Concurrent Switch 2 (v2 -> v1 rollback) runs to completion while Switch 1 is still paused.
    f.switch(f.actor, v1).await;
    f.assert_state(v1, ACTIVE).await;
    f.runtime.retired.lock().unwrap().clear();

    // Now Switch 1 wakes up and runs its delayed post-commit cleanup for v1: must be a no-op!
    let deactivated = f
        .service
        .deactivate_retired_installation_if_still_disabled(v1)
        .await
        .unwrap();
    assert!(!deactivated);
    assert!(!f.runtime.retired.lock().unwrap().contains(&v1));
    f.assert_state(v1, ACTIVE).await;
    let local_v1 = f
        .store
        .get_local_installation(fixture::NODE, v1)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        local_v1.artifact.runtime_status,
        domain::PluginRuntimeStatus::Active
    );
}

#[tokio::test]
async fn postgres_switch_and_concurrent_instance_create_follow_lock_order_without_deadlock() {
    use control_plane_contracts::ports::{
        CommitProviderVersionSwitchInput, ModelProviderRepository,
    };
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    let v2 = f.install("fixture_provider", "2.0.0").await;
    for id in [v1, v2] {
        f.enable(id).await;
    }
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: v1,
        })
        .await
        .unwrap();

    // Connection A takes step 1 of create_instance (FOR SHARE on extension_installations(v1))
    // BEFORE locking plugin_assignments.
    let mut writer = f.store.pool().begin().await.unwrap();
    let _: (String, String) = sqlx::query_as(
        "select desired_state, source_kind from extension_installations where id=$1 for share",
    )
    .bind(v1)
    .fetch_one(&mut *writer)
    .await
    .unwrap();

    // Concurrent switch v1 -> v2 starts: because switch locks extension_installations BEFORE
    // plugin_assignments, it blocks on v1's row lock WITHOUT holding plugin_assignments!
    let store_for_switch = f.store.clone();
    let workspace_id = f.workspace.id;
    let actor = f.actor;
    let target_artifact = f
        .store
        .get_artifact_instance(NODE, v2)
        .await
        .unwrap()
        .unwrap();
    let switch_task = tokio::spawn(async move {
        store_for_switch
            .commit_provider_version_switch(&CommitProviderVersionSwitchInput {
                validate_manifest: validate_installed_artifact_manifest,
                node_id: fixture::NODE.into(),
                workspace_id,
                provider_code: "fixture_provider".into(),
                current_installation_id: v1,
                target_installation_id: v2,
                target_local_version: target_artifact.local_version,
                target_local_checksum: target_artifact.local_checksum,
                target_local_path: target_artifact.local_path.unwrap(),
                target_manifest_fingerprint: target_artifact.manifest_fingerprint,
                target_protocol: "openai_compatible".into(),
                provider_catalog: Some((
                    domain::ModelProviderDiscoveryMode::Hybrid,
                    domain::ModelProviderCatalogSource::Hybrid,
                )),
                actor_user_id: actor,
            })
            .await
    });
    tokio::time::sleep(std::time::Duration::from_millis(60)).await;
    assert!(!switch_task.is_finished());

    // Connection A now acquires FOR SHARE on plugin_assignments with zero deadlock, inserts its
    // instance, and commits; switch then wakes up, migrates the new instance to v2, and retires v1.
    let assigned: bool = sqlx::query_scalar(
        "select exists(select 1 from plugin_assignments where workspace_id=$1 and installation_id=$2 for share)",
    )
    .bind(f.workspace.id)
    .bind(v1)
    .fetch_one(&mut *writer)
    .await
    .unwrap();
    assert!(assigned);
    let inst_id = Uuid::now_v7();
    sqlx::query(
        r#"
        insert into model_provider_instances (
            id, workspace_id, installation_id, provider_code, protocol,
            display_name, status, config_json, configured_models_json, enabled_model_ids,
            included_in_main, created_by, updated_by
        ) values ($1, $2, $3, 'fixture_provider', 'openai_compatible', 'Concurrent V1 Inst', 'draft', '{}'::jsonb, '[]'::jsonb, '{}'::text[], false, $4, $4)
        "#,
    )
    .bind(inst_id)
    .bind(f.workspace.id)
    .bind(v1)
    .bind(f.actor)
    .execute(&mut *writer)
    .await
    .unwrap();
    writer.commit().await.unwrap();

    let outcome = switch_task.await.unwrap().unwrap();
    assert_eq!(outcome.migrated_instance_count, 1);
    assert!(outcome.retired_previous.is_some());
    f.assert_state(v1, DISABLED).await;
    let migrated = ModelProviderRepository::get_instance(&f.store, f.workspace.id, inst_id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(migrated.installation_id, v2);
}

#[tokio::test]
async fn postgres_concurrent_switch_during_enable_never_writes_ghost_active() {
    use control_plane_contracts::ports::CommitProviderVersionSwitchInput;
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    let v2 = f.install("fixture_provider", "2.0.0").await;
    f.enable(v2).await;

    // Seed v1 as Disabled in DB while assigned to workspace (simulating cross-node mid-enable window).
    f.enable(v1).await;
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: v1,
        })
        .await
        .unwrap();
    f.store
        .update_desired_state(&UpdatePluginDesiredStateInput {
            installation_id: v1,
            desired_state: PluginDesiredState::Disabled,
            actor_user_id: f.actor,
        })
        .await
        .unwrap();

    // Right inside Runtime::ensure_loaded(v1) (after enable_plugin set v1 ActiveRequested, before
    // enable_plugin writes runtime_status = Active), another node commits switch v1 -> v2!
    let store_other_node = f.store.clone();
    let workspace_id = f.workspace.id;
    let actor = f.actor;
    let target_artifact = f
        .store
        .get_artifact_instance(NODE, v2)
        .await
        .unwrap()
        .unwrap();
    *f.runtime.on_ensure_loaded.lock().unwrap() = Some((
        v1,
        Box::new(move |loaded_id| {
            assert_eq!(loaded_id, v1);
            Box::pin(async move {
                let outcome = store_other_node
                    .commit_provider_version_switch(&CommitProviderVersionSwitchInput {
                        validate_manifest: validate_installed_artifact_manifest,
                        node_id: fixture::NODE.into(),
                        workspace_id,
                        provider_code: "fixture_provider".into(),
                        current_installation_id: v1,
                        target_installation_id: v2,
                        target_local_version: target_artifact.local_version,
                        target_local_checksum: target_artifact.local_checksum,
                        target_local_path: target_artifact.local_path.unwrap(),
                        target_manifest_fingerprint: target_artifact.manifest_fingerprint,
                        target_protocol: "openai_compatible".into(),
                        provider_catalog: Some((
                            domain::ModelProviderDiscoveryMode::Hybrid,
                            domain::ModelProviderCatalogSource::Hybrid,
                        )),
                        actor_user_id: actor,
                    })
                    .await
                    .unwrap();
                assert!(outcome.retired_previous.is_some());
            })
        }),
    ));
    f.runtime.retired.lock().unwrap().clear();

    let err = f
        .service
        .enable_plugin(EnablePluginCommand {
            actor_user_id: f.actor,
            installation_id: v1,
        })
        .await
        .unwrap_err();
    assert!(err.to_string().contains("plugin_installation_disabled"));
    assert!(f.runtime.retired.lock().unwrap().contains(&v1));
    f.assert_state(v1, DISABLED).await;
}
