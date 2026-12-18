#[path = "../support/mod.rs"]
mod support;

mod artifact_integrity;
mod concurrency_fences;
mod fixture;
mod managed;
mod managed_transitions;
#[path = "../support/plugin_lifecycle_runtime.rs"]
mod plugin_lifecycle_runtime;
mod provider_switch_races;
mod quarantine_partition;
mod reference_fences;
mod request_workspace;

use control_plane::{i18n::RequestedLocales, plugin_management::*};
use control_plane_contracts::ports::*;
use domain::{PluginAvailabilityStatus, PluginDesiredState, PluginRuntimeStatus};
use fixture::*;
use uuid::Uuid;

#[tokio::test]
async fn postgres_single_workspace_provider_switch_and_rollback_retires_both_versions() {
    let f = Fixture::new().await;
    let old = f.install("fixture_provider", "1.0.0").await;
    let new = f.install("fixture_provider", "2.0.0").await;
    f.enable(old).await;
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: old,
        })
        .await
        .unwrap();
    f.switch(f.actor, new).await;
    f.assert_state(old, DISABLED).await;
    f.assert_state(new, ACTIVE).await;
    f.switch(f.actor, old).await;
    f.assert_state(old, ACTIVE).await;
    f.assert_state(new, DISABLED).await;
    assert_eq!(f.store.list_installations().await.unwrap().len(), 2);
}

#[tokio::test]
async fn postgres_provider_switch_preserves_other_workspaces_and_rolls_back() {
    let f = Fixture::new().await;
    let old = f.install("fixture_provider", "1.0.0").await;
    let new = f.install("fixture_provider", "2.0.0").await;
    f.enable(old).await;
    let workspace_b = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Workspace B")
        .await
        .unwrap();
    control_plane_test_support::upsert_builtin_roles(&f.store, workspace_b.id)
        .await
        .unwrap();
    let actor_b = f
        .store
        .upsert_root_user(
            workspace_b.id,
            "root_b",
            "root-b@example.com",
            "$argon2id$v=19$m=19456,t=2,p=1$test$test",
            "Root B",
            "Root B",
        )
        .await
        .unwrap()
        .id;
    for actor in [f.actor, actor_b] {
        f.service
            .assign_plugin(AssignPluginCommand {
                actor_user_id: actor,
                installation_id: old,
            })
            .await
            .unwrap();
    }
    f.switch(f.actor, new).await;
    f.assert_state(old, ACTIVE).await;
    assert!(f.runtime.retired.lock().unwrap().is_empty());
    f.switch(actor_b, new).await;
    f.assert_state(old, DISABLED).await;
    f.assert_state(new, ACTIVE).await;
    let family = f
        .service
        .list_families(
            actor_b,
            PluginCatalogFilter::default(),
            RequestedLocales::new("en_US", "en_US"),
        )
        .await
        .unwrap();
    assert_eq!(
        family.entries[0]
            .installed_versions
            .iter()
            .map(|v| v.installation_id)
            .collect::<std::collections::HashSet<_>>(),
        [old, new].into()
    );
    f.switch(f.actor, old).await;
    f.assert_state(old, ACTIVE).await;
    f.assert_state(new, ACTIVE).await;
    f.switch(actor_b, old).await;
    f.assert_state(new, DISABLED).await;
    assert_eq!(*f.runtime.retired.lock().unwrap(), [old, new]);
}

#[tokio::test]
async fn postgres_boot_retires_orphans_but_keeps_first_install_and_builtin() {
    let f = Fixture::new().await;
    let ghost = f.install("fixture_provider", "0.9.0").await;
    let orphan = f.install("fixture_provider", "1.0.0").await;
    let selected = f.install("fixture_provider", "2.0.0").await;
    let fresh = f.install("fresh_provider", "1.0.0").await;
    for id in [orphan, selected, fresh] {
        f.enable(id).await;
    }
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: selected,
        })
        .await
        .unwrap();
    sqlx::query("update extension_artifact_instances set runtime_status='active',availability_status='available' where installation_id=$1 and node_id=$2")
        .bind(ghost).bind(NODE).execute(f.store.pool()).await.unwrap();
    let builtin = f
        .service
        .ensure_builtin_plugin(EnsureBuiltinPluginCommand {
            actor_user_id: f.actor,
            package_root: concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../plugins/capability-plugins/1flowbase"
            )
            .into(),
        })
        .await
        .unwrap()
        .id;
    let projection = f
        .store
        .get_plugin_package_catalog_projection(ghost)
        .await
        .unwrap()
        .unwrap();
    f.runtime.activated.lock().unwrap().clear();
    f.service.reconcile_all_installations().await.unwrap();
    for id in [ghost, orphan] {
        f.assert_state(id, DISABLED).await;
    }
    for id in [builtin, selected] {
        f.assert_state(id, ACTIVE).await;
    }
    f.assert_state(
        fresh,
        (
            PluginDesiredState::ActiveRequested,
            PluginRuntimeStatus::Inactive,
            PluginAvailabilityStatus::InstallIncomplete,
        ),
    )
    .await;
    assert_eq!(*f.runtime.activated.lock().unwrap(), [selected]);
    let checked = f
        .store
        .get_artifact_instance(NODE, ghost)
        .await
        .unwrap()
        .unwrap()
        .checked_at;
    f.service.reconcile_all_installations().await.unwrap();
    assert_eq!(
        f.store
            .get_artifact_instance(NODE, ghost)
            .await
            .unwrap()
            .unwrap()
            .checked_at,
        checked
    );
    assert_eq!(
        f.store
            .get_plugin_package_catalog_projection(ghost)
            .await
            .unwrap()
            .unwrap(),
        projection
    );
}

#[tokio::test]
async fn postgres_boot_reactivates_provider_referenced_only_by_instance() {
    let f = Fixture::new().await;
    let pinned = f.install("fixture_provider", "1.0.0").await;
    let selected = f.install("fixture_provider", "2.0.0").await;
    for id in [pinned, selected] {
        f.enable(id).await;
    }
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: pinned,
        })
        .await
        .unwrap();
    ModelProviderRepository::create_instance(
        &f.store,
        &CreateModelProviderInstanceInput {
            instance_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            installation_id: pinned,
            provider_code: "fixture_provider".into(),
            protocol: "openai_compatible".into(),
            display_name: "Pinned previous provider".into(),
            status: domain::ModelProviderInstanceStatus::Ready,
            config_json: serde_json::json!({}),
            configured_models: Vec::new(),
            enabled_model_ids: Vec::new(),
            included_in_main: Some(false),
            created_by: f.actor,
        },
    )
    .await
    .unwrap();
    // Only an instance pins this version. With a selected sibling boot instead
    // projects the instance onto that sibling; bypassing switch is no longer legal.
    sqlx::query("delete from plugin_assignments where workspace_id=$1 and installation_id=$2")
        .bind(f.workspace.id)
        .bind(pinned)
        .execute(f.store.pool())
        .await
        .unwrap();
    f.runtime.activated.lock().unwrap().clear();
    f.service.reconcile_all_installations().await.unwrap();
    f.assert_state(pinned, ACTIVE).await;
    assert!(f.runtime.activated.lock().unwrap().contains(&pinned));
}

#[tokio::test]
async fn postgres_reference_inventory_excludes_expired_previews() {
    let f = Fixture::new().await;
    let live = f.install("fixture_provider", "1.0.0").await;
    let expired = f.install("fixture_provider", "2.0.0").await;
    let current = f.install("fixture_provider", "3.0.0").await;
    for id in [live, expired, current] {
        f.enable(id).await;
    }
    let now = time::OffsetDateTime::now_utc();
    for (id, expires_at) in [
        (live, now + time::Duration::hours(1)),
        (expired, now - time::Duration::hours(1)),
    ] {
        f.store
            .create_assignment(&CreatePluginAssignmentInput {
                installation_id: id,
                workspace_id: f.workspace.id,
                provider_code: "fixture_provider".into(),
                actor_user_id: f.actor,
            })
            .await
            .unwrap();
        ModelProviderRepository::create_preview_session(
            &f.store,
            &CreateModelProviderPreviewSessionInput {
                session_id: Uuid::now_v7(),
                workspace_id: f.workspace.id,
                actor_user_id: f.actor,
                installation_id: Some(id),
                instance_id: None,
                config_fingerprint: "fixture".into(),
                models_json: serde_json::json!([]),
                expires_at,
            },
        )
        .await
        .unwrap();
    }
    f.store
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: current,
            workspace_id: f.workspace.id,
            provider_code: "fixture_provider".into(),
            actor_user_id: f.actor,
        })
        .await
        .unwrap();
    let ids = f.store.list_referenced_installation_ids().await.unwrap();
    assert!(ids.contains(&live));
    assert!(!ids.contains(&expired));
}

#[tokio::test]
async fn postgres_retirement_waits_for_a_concurrent_assignment_and_rejects_later_assignment() {
    let f = Fixture::new().await;
    let referenced = f.install("fixture_provider", "1.0.0").await;
    let unreferenced = f.install("fixture_provider", "2.0.0").await;
    for id in [referenced, unreferenced] {
        f.enable(id).await;
    }
    let workspace = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Retirement race")
        .await
        .unwrap()
        .id;
    let retire = |installation_id| UpdatePluginDesiredStateInput {
        installation_id,
        desired_state: PluginDesiredState::Disabled,
        actor_user_id: f.actor,
    };

    let mut writer = f.store.pool().begin().await.unwrap();
    // The FK's KEY SHARE is held by connection A until commit; do not take the advisory lock
    // here, so this test specifically verifies the installation row fence.
    sqlx::query("insert into plugin_assignments (id,installation_id,workspace_id,provider_code,assigned_by) values ($1,$2,$3,'fixture_provider',$4)")
        .bind(Uuid::now_v7()).bind(referenced).bind(workspace).bind(f.actor).execute(&mut *writer).await.unwrap();
    let input = retire(referenced);
    let mut retirement = std::pin::pin!(f.store.retire_unreferenced_installation(&input));
    // Drive connection B until PostgreSQL confirms it is blocked by A, not just slow.
    let writer_pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *writer)
        .await
        .unwrap();
    let blocked = async {
        loop {
            let waiting: bool = sqlx::query_scalar("select exists (select 1 from pg_stat_activity where $1 = any(pg_blocking_pids(pid)) and query like 'select desired_state, category,%')")
                .bind(writer_pid).fetch_one(f.store.pool()).await.unwrap();
            if waiting {
                break;
            }
            tokio::time::sleep(std::time::Duration::from_millis(10)).await;
        }
    };
    tokio::select! {
        result = &mut retirement => panic!("retirement escaped the row lock: {result:?}"),
        result = tokio::time::timeout(std::time::Duration::from_secs(5), blocked) => result.expect("retirement must block on connection A"),
    }
    writer.commit().await.unwrap();
    assert!(retirement.await.unwrap().is_none());
    f.assert_state(referenced, ACTIVE).await;

    assert!(f
        .store
        .retire_unreferenced_installation(&retire(unreferenced))
        .await
        .unwrap()
        .is_some());
    let error = f
        .store
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: unreferenced,
            workspace_id: workspace,
            provider_code: "fixture_provider".into(),
            actor_user_id: f.actor,
        })
        .await
        .unwrap_err();
    assert!(error.to_string().contains("plugin_installation_disabled"));
    assert_eq!(
        f.store.list_assignments(workspace).await.unwrap()[0].installation_id,
        referenced
    );
}

#[tokio::test]
async fn postgres_boot_preserves_first_install_when_disabled_sibling_retains_assignment() {
    let f = Fixture::new().await;
    let old = f.install("fixture_provider", "1.0.0").await;
    let fresh = f.install("fixture_provider", "2.0.0").await;
    for id in [old, fresh] {
        f.enable(id).await;
    }
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: old,
        })
        .await
        .unwrap();
    f.service
        .disable_plugin(DisablePluginCommand {
            actor_user_id: f.actor,
            installation_id: old,
        })
        .await
        .unwrap();
    f.service.reconcile_all_installations().await.unwrap();
    f.assert_state(old, DISABLED).await;
    f.assert_state(
        fresh,
        (
            PluginDesiredState::ActiveRequested,
            PluginRuntimeStatus::Inactive,
            PluginAvailabilityStatus::InstallIncomplete,
        ),
    )
    .await;
    assert_eq!(
        f.store.list_assignments(f.workspace.id).await.unwrap()[0].installation_id,
        old
    );
}

#[tokio::test]
async fn postgres_retirement_rejects_stale_provider_instance_and_preview_writes() {
    use control_plane_contracts::ports::{
        CreateModelProviderInstanceInput, CreateModelProviderPreviewSessionInput,
        ModelProviderRepository,
    };
    let f = Fixture::new().await;
    let serving = f.install("fixture_provider", "1.0.0").await;
    let retiring = f.install("fixture_provider", "2.0.0").await;
    for id in [serving, retiring] {
        f.enable(id).await;
    }
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: serving,
        })
        .await
        .unwrap();
    assert!(f
        .store
        .retire_unreferenced_installation(&UpdatePluginDesiredStateInput {
            installation_id: retiring,
            desired_state: PluginDesiredState::Disabled,
            actor_user_id: f.actor,
        })
        .await
        .unwrap()
        .is_some());

    let inst_err = ModelProviderRepository::create_instance(
        &f.store,
        &CreateModelProviderInstanceInput {
            instance_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            installation_id: retiring,
            provider_code: "fixture_provider".into(),
            protocol: "openai_compatible".into(),
            display_name: "Stale Instance".into(),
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
    assert!(inst_err
        .to_string()
        .contains("plugin_installation_disabled"));

    let prev_err = ModelProviderRepository::create_preview_session(
        &f.store,
        &CreateModelProviderPreviewSessionInput {
            session_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            actor_user_id: f.actor,
            installation_id: Some(retiring),
            instance_id: None,
            config_fingerprint: "fp".into(),
            models_json: serde_json::json!([]),
            expires_at: time::OffsetDateTime::now_utc() + time::Duration::minutes(5),
        },
    )
    .await
    .unwrap_err();
    assert!(prev_err
        .to_string()
        .contains("plugin_installation_disabled"));
}

#[tokio::test]
async fn postgres_retirement_aborts_when_serving_sibling_is_concurrently_disabled() {
    let f = Fixture::new().await;
    let serving = f.install("fixture_provider", "1.0.0").await;
    let fresh = f.install("fixture_provider", "2.0.0").await;
    for id in [serving, fresh] {
        f.enable(id).await;
    }
    f.service
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor,
            installation_id: serving,
        })
        .await
        .unwrap();

    let mut disabler = f.store.pool().begin().await.unwrap();
    sqlx::query("select pg_advisory_xact_lock(hashtextextended('plugin-family:runtime-extensions:1flowbase-tests:fixture_provider', 0))")
        .execute(&mut *disabler)
        .await
        .unwrap();
    sqlx::query(
        "update extension_installations set desired_state='disabled', updated_at=now() where id=$1",
    )
    .bind(serving)
    .execute(&mut *disabler)
    .await
    .unwrap();
    let disabler_pid: i32 = sqlx::query_scalar("select pg_backend_pid()")
        .fetch_one(&mut *disabler)
        .await
        .unwrap();

    let retire_input = UpdatePluginDesiredStateInput {
        installation_id: fresh,
        desired_state: PluginDesiredState::Disabled,
        actor_user_id: f.actor,
    };
    let mut retirement = std::pin::pin!(f.store.retire_unreferenced_installation(&retire_input));
    let blocked = async {
        loop {
            let waiting: bool = sqlx::query_scalar(
                "select exists (select 1 from pg_stat_activity where $1 = any(pg_blocking_pids(pid)))",
            )
            .bind(disabler_pid)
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
        res = &mut retirement => panic!("retirement did not wait on family lock: {res:?}"),
        res = tokio::time::timeout(std::time::Duration::from_secs(5), blocked) => res.expect("retirement must wait on family lock"),
    }
    disabler.commit().await.unwrap();
    assert!(retirement.await.unwrap().is_none());
    assert_eq!(
        f.store
            .get_installation(fresh)
            .await
            .unwrap()
            .unwrap()
            .desired_state,
        PluginDesiredState::ActiveRequested
    );
}

async fn seed_test_provider_instance(
    store: &storage_durable_postgres::PgControlPlaneStore,
    workspace_id: Uuid,
    actor_id: Uuid,
    installation_id: Uuid,
    name: &str,
) -> Uuid {
    use control_plane_contracts::ports::{
        CreateModelProviderInstanceInput, ModelProviderRepository,
    };
    let id = Uuid::now_v7();
    ModelProviderRepository::create_instance(
        store,
        &CreateModelProviderInstanceInput {
            instance_id: id,
            workspace_id,
            installation_id,
            provider_code: "fixture_provider".into(),
            protocol: "openai_compatible".into(),
            display_name: name.into(),
            status: domain::ModelProviderInstanceStatus::Ready,
            config_json: serde_json::json!({ "base_url": "https://api.example.com/v1" }),
            configured_models: Vec::new(),
            enabled_model_ids: Vec::new(),
            included_in_main: None,
            created_by: actor_id,
        },
    )
    .await
    .unwrap();
    id
}

#[tokio::test]
async fn postgres_instance_preview_rejects_migrated_or_retired_installation() {
    use control_plane_contracts::ports::{
        CommitProviderVersionSwitchInput, CreateModelProviderPreviewSessionInput,
        ModelProviderRepository,
    };
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    let v2 = f.install("fixture_provider", "2.0.0").await;
    for id in [v1, v2] {
        f.enable(id).await;
    }
    let second_ws = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Second Preview Workspace")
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
            workspace_id: second_ws,
            provider_code: "fixture_provider".into(),
            actor_user_id: f.actor,
        })
        .await
        .unwrap();
    let instance_id =
        seed_test_provider_instance(&f.store, f.workspace.id, f.actor, v1, "Primary").await;

    // Switch workspace 1 from v1 -> v2 while second_ws keeps v1 active_requested.
    f.switch(f.actor, v2).await;
    f.assert_state(v1, ACTIVE).await;

    let mismatch_err = ModelProviderRepository::create_preview_session(
        &f.store,
        &CreateModelProviderPreviewSessionInput {
            session_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            actor_user_id: f.actor,
            installation_id: Some(v1),
            instance_id: Some(instance_id),
            config_fingerprint: "stale-instance-binding".into(),
            models_json: serde_json::json!([]),
            expires_at: time::OffsetDateTime::now_utc() + time::Duration::minutes(5),
        },
    )
    .await
    .unwrap_err();
    assert!(mismatch_err
        .to_string()
        .contains("model_provider_instance_installation_changed"));

    // Now switch second_ws from v1 -> v2 so v1 retires to Disabled; stale preview must also fail.
    let target_artifact = f
        .store
        .get_artifact_instance(NODE, v2)
        .await
        .unwrap()
        .unwrap();
    let switched = f
        .store
        .commit_provider_version_switch(&CommitProviderVersionSwitchInput {
            validate_manifest: validate_installed_artifact_manifest,
            node_id: fixture::NODE.into(),
            workspace_id: second_ws,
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
    assert!(switched.retired_previous.is_some());

    let retired_err = ModelProviderRepository::create_preview_session(
        &f.store,
        &CreateModelProviderPreviewSessionInput {
            session_id: Uuid::now_v7(),
            workspace_id: f.workspace.id,
            actor_user_id: f.actor,
            installation_id: Some(v1),
            instance_id: Some(instance_id),
            config_fingerprint: "retired-v1".into(),
            models_json: serde_json::json!([]),
            expires_at: time::OffsetDateTime::now_utc() + time::Duration::minutes(5),
        },
    )
    .await
    .unwrap_err();
    assert!(retired_err
        .to_string()
        .contains("plugin_installation_disabled"));
    assert!(!f
        .store
        .list_referenced_installation_ids()
        .await
        .unwrap()
        .contains(&v1));
}

#[tokio::test]
async fn postgres_boot_activation_concurrent_retirement_never_writes_ghost_active() {
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;
    let v2 = f.install("fixture_provider", "2.0.0").await;
    for id in [v1, v2] {
        f.enable(id).await;
    }
    let ws_b = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Boot Retirement Race WS")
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

    // Simulate another node switching Workspace A from v1 -> v2 (retiring v1) right while this
    // booting node is mid-way through `reconcile_all_installations` activating v1!
    let store_other = f.store.clone();
    let workspace_a = f.workspace.id;
    let actor = f.actor;
    let target_artifact = f
        .store
        .get_artifact_instance(NODE, v2)
        .await
        .unwrap()
        .unwrap();
    f.store
        .upsert_artifact_instance(&UpsertPluginArtifactInstanceInput {
            node_id: "other-node".into(),
            installation_id: v2,
            local_version: target_artifact.local_version.clone(),
            local_checksum: target_artifact.local_checksum.clone(),
            local_path: target_artifact.local_path.clone(),
            package_path: target_artifact.package_path.clone(),
            manifest_fingerprint: target_artifact.manifest_fingerprint.clone(),
            artifact_status: target_artifact.artifact_status,
            runtime_status: target_artifact.runtime_status,
            availability_status: target_artifact.availability_status,
            checked_at: target_artifact.checked_at,
            last_error: target_artifact.last_error.clone(),
            is_current: target_artifact.is_current,
        })
        .await
        .unwrap();
    *f.runtime.on_ensure_loaded.lock().unwrap() = Some((
        v1,
        Box::new(move |loaded_id| {
            if loaded_id == v1 {
                Box::pin(async move {
                    let outcome = store_other
                        .commit_provider_version_switch(
                            &control_plane_contracts::ports::CommitProviderVersionSwitchInput {
                                validate_manifest: validate_installed_artifact_manifest,
                                node_id: "other-node".into(),
                                workspace_id: workspace_a,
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
                            },
                        )
                        .await
                        .unwrap();
                    assert!(outcome.retired_previous.is_some());
                })
            } else {
                Box::pin(async {})
            }
        }),
    ));
    f.runtime.retired.lock().unwrap().clear();

    f.service.reconcile_all_installations().await.unwrap();
    assert!(f.runtime.retired.lock().unwrap().contains(&v1));
    f.assert_state(v1, DISABLED).await;
    f.assert_state(v2, ACTIVE).await;
}

#[tokio::test]
async fn postgres_stale_artifact_refresh_preserves_live_enable_and_disable_transitions() {
    use control_plane::plugin_management::{
        refresh_current_node_plugin_artifact_instance, DisablePluginCommand,
    };
    let f = Fixture::new().await;
    let v1 = f.install("fixture_provider", "1.0.0").await;

    // Counterexample 1: caller holds stale Disabled snapshot of v1, then enable_plugin completes;
    // running refresh with the stale Disabled record must preserve Active, NOT clobber to Inactive!
    let stale_disabled = f.store.get_installation(v1).await.unwrap().unwrap();
    assert_eq!(stale_disabled.desired_state, PluginDesiredState::Disabled);
    f.enable(v1).await;
    f.assert_state(v1, ACTIVE).await;

    let refreshed_after_enable = refresh_current_node_plugin_artifact_instance(
        &f.store,
        fixture::NODE,
        &f.root.join("artifacts"),
        &stale_disabled,
    )
    .await
    .unwrap();
    assert_eq!(
        refreshed_after_enable.runtime_status,
        PluginRuntimeStatus::Active
    );
    assert_eq!(
        refreshed_after_enable.availability_status,
        PluginAvailabilityStatus::Available
    );
    f.assert_state(v1, ACTIVE).await;

    // Counterexample 2: caller holds stale ActiveRequested snapshot of v1, then disable_plugin
    // completes; running refresh with the stale ActiveRequested record must preserve Inactive!
    let stale_active = f.store.get_installation(v1).await.unwrap().unwrap();
    assert_eq!(
        stale_active.desired_state,
        PluginDesiredState::ActiveRequested
    );
    f.service
        .disable_plugin(DisablePluginCommand {
            actor_user_id: f.actor,
            installation_id: v1,
        })
        .await
        .unwrap();
    f.assert_state(v1, DISABLED).await;

    let refreshed_after_disable = refresh_current_node_plugin_artifact_instance(
        &f.store,
        fixture::NODE,
        &f.root.join("artifacts"),
        &stale_active,
    )
    .await
    .unwrap();
    assert_eq!(
        refreshed_after_disable.runtime_status,
        PluginRuntimeStatus::Inactive
    );
    assert_eq!(
        refreshed_after_disable.availability_status,
        PluginAvailabilityStatus::Disabled
    );
    f.assert_state(v1, DISABLED).await;
}

#[tokio::test]
async fn postgres_boot_propagates_projection_failure_and_repairs_on_retry() {
    let f = Fixture::new().await;
    let old = f.install("fixture_provider", "1.0.0").await;
    let target = f.install("fixture_provider", "2.0.0").await;
    f.enable(target).await;
    let remote = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Projection retry")
        .await
        .unwrap()
        .id;
    f.store
        .create_assignment(&CreatePluginAssignmentInput {
            workspace_id: remote,
            installation_id: target,
            provider_code: "fixture_provider".into(),
            actor_user_id: f.actor,
        })
        .await
        .unwrap();
    let id = Uuid::now_v7();
    let db = f.store.pool();
    sqlx::query("insert into data_source_instances(id,workspace_id,installation_id,source_code,display_name,status,created_by) values($1,$2,$3,'fixture_provider','Historical','active',$4)").bind(id).bind(remote).bind(old).bind(f.actor).execute(db).await.unwrap();
    sqlx::query("alter table data_source_instances add constraint projection_fault check (display_name <> 'Historical') not valid").execute(db).await.unwrap();
    let error = f.service.reconcile_all_installations().await.unwrap_err();
    assert!(format!("{error:#}").contains("projection_fault"));
    sqlx::query("alter table data_source_instances drop constraint projection_fault")
        .execute(db)
        .await
        .unwrap();
    f.service.reconcile_all_installations().await.unwrap();
    let repaired: Uuid =
        sqlx::query_scalar("select installation_id from data_source_instances where id=$1")
            .bind(id)
            .fetch_one(db)
            .await
            .unwrap();
    assert_eq!(repaired, target);
}
