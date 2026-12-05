use super::*;

pub(super) async fn verify_initial_binding_race() {
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let actor_id = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(state.store.pool())
        .await
        .unwrap();
    let actor = AuthRepository::load_actor_context_for_user(&state.store, actor_id)
        .await
        .unwrap();
    let runtime = RuntimeFixture::new(&state);
    runtime
        .composition
        .attach_interface_module(
            plugin_framework::extension_bus::compile_managed_interface_module([
                "notifications.instances.list",
            ])
            .unwrap(),
        )
        .unwrap();
    assert!(runtime.composition.current_snapshots().await.is_empty());
    let pinned = Arc::new(std::sync::OnceLock::new());
    let pin = pinned.clone();
    let writer_state = state.clone();
    let error = runtime
        .composition
        .refresh_boot_snapshots_with_event_catalog_and_pin(
            move |snapshots| {
                Box::pin(async move {
                    assert!(snapshots.is_empty());
                    let writer = RuntimeFixture::new(&writer_state);
                    let management = management_for_snapshot(&writer_state, &writer);
                    let id =
                        install_event_candidate(&writer, &management, &actor, "a", "1.0.0").await;
                    management
                        .enable_plugin(EnablePluginCommand {
                            actor_user_id: actor_id,
                            installation_id: id,
                        })
                        .await
                        .unwrap();
                    writer.host.stop().await.unwrap();
                    crate::event_center::persistence::snapshot(&writer_state, &snapshots).await
                })
            },
            move |published| {
                assert!(pin.set(published.clone()).is_ok());
                Ok(())
            },
        )
        .await
        .err()
        .expect("empty boot unexpectedly published before observing the new binding");
    assert!(
        error
            .to_string()
            .contains("managed candidate authority scope changed"),
        "{error:#}"
    );
    assert!(pinned.get().is_none());
    assert!(runtime.composition.current_snapshots().await.is_empty());
    let catalog_rows = || async {
        sqlx::query_scalar::<_, i64>("select count(*) from event_catalog")
            .fetch_one(state.store.pool())
            .await
            .unwrap()
    };
    assert_eq!(catalog_rows().await, 0);

    let writer = RuntimeFixture::new(&state);
    let id = sqlx::query_scalar("select id from extension_installations where desired_state = 'active_requested' and plugin_id like 'acme.composition-a%'")
        .fetch_one(state.store.pool()).await.unwrap();
    management_for_snapshot(&state, &writer)
        .disable_plugin(DisablePluginCommand {
            actor_user_id: actor_id,
            installation_id: id,
        })
        .await
        .unwrap();
    let boot_state = state.clone();
    let pin = pinned.clone();
    let visible = runtime
        .composition
        .refresh_boot_snapshots_with_event_catalog_and_pin(
            move |snapshots| {
                Box::pin(async move {
                    crate::event_center::persistence::snapshot(&boot_state, &snapshots).await
                })
            },
            move |published| {
                assert!(pin.set(published.clone()).is_ok());
                Ok(())
            },
        )
        .await
        .unwrap();
    assert!(visible.is_empty());
    assert!(runtime.composition.current_snapshots().await.is_empty());
    assert!(pinned.get().unwrap().is_empty());
    assert!(
        catalog_rows().await > 0,
        "empty boot still commits the host catalog"
    );
    writer.host.stop().await.unwrap();
    runtime.host.stop().await.unwrap();
}

pub(super) async fn verify_added_binding(new_workspace: bool) {
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let actor_id = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(state.store.pool())
        .await
        .unwrap();
    let actor = AuthRepository::load_actor_context_for_user(&state.store, actor_id)
        .await
        .unwrap();
    let runtime = RuntimeFixture::new(&state);
    let management = management_for_snapshot(&state, &runtime);
    let a = install_event_candidate(&runtime, &management, &actor, "a", "1.0.0").await;
    management
        .enable_plugin(EnablePluginCommand {
            actor_user_id: actor_id,
            installation_id: a,
        })
        .await
        .unwrap();
    let workspace = actor.current_workspace_id;
    let before = runtime.composition.snapshot(workspace).await.unwrap();
    assert_eq!(before.bindings.len(), 1);
    runtime
        .composition
        .attach_interface_module(
            plugin_framework::extension_bus::compile_managed_interface_module([
                "notifications.instances.list",
            ])
            .unwrap(),
        )
        .unwrap();
    let pinned = Arc::new(std::sync::OnceLock::new());
    let pin = pinned.clone();
    let catalog_rows = |store: MainDurableStore| async move {
        sqlx::query_scalar::<_, i64>("select count(*) from event_catalog")
            .fetch_one(store.pool())
            .await
            .unwrap()
    };
    assert_eq!(catalog_rows(runtime.store.clone()).await, 0);
    let writer_actor = if new_workspace {
        let workspace_id = Uuid::now_v7();
        sqlx::query(
            "insert into workspaces (id, tenant_id, name) values ($1, $2, 'new boot scope')",
        )
        .bind(workspace_id)
        .bind(actor.tenant_id)
        .execute(state.store.pool())
        .await
        .unwrap();
        let writer = state
            .store
            .upsert_root_user(
                workspace_id,
                "boot-scope-writer",
                "boot-scope-writer@example.test",
                "unused-test-password-hash",
                "Boot writer",
                "Boot writer",
            )
            .await
            .unwrap();
        let actor = AuthRepository::load_actor_context_for_user(&state.store, writer.id)
            .await
            .unwrap();
        assert_eq!(actor.current_workspace_id, workspace_id);
        actor
    } else {
        actor
    };
    let state_for_writer = state.clone();
    let error = runtime
        .composition
        .refresh_boot_snapshots_with_event_catalog_and_pin(
            move |snapshots| {
                Box::pin(async move {
                    assert_eq!(snapshots[&workspace].bindings.len(), 1);
                    // A separate composition owns the concurrent write; it does not share the boot assembly mutex.
                    let state = state_for_writer;
                    let writer = RuntimeFixture::new(&state);
                    let management = management_for_snapshot(&state, &writer);
                    let added = if new_workspace {
                        // A is already active in W1. Its first assignment in W2 is a new
                        // active authority scope even though the installation already exists.
                        management
                            .assign_plugin(AssignPluginCommand {
                                actor_user_id: writer_actor.user_id,
                                installation_id: a,
                            })
                            .await
                            .unwrap();
                        let authority = PluginContributionAuthorityService::new(
                            writer.store.clone(),
                            HostContributionGrantPolicy::root_composition(),
                        )
                        .with_node_id(&state.api_node_id);
                        for permission in ["event.subscribe", "event.publish"] {
                            authority
                                .grant(&writer_actor, a, grant("a", permission))
                                .await
                                .unwrap();
                        }
                        writer.composition.rebuild_installation(a).await.unwrap();
                        a
                    } else {
                        let b = install_event_candidate(
                            &writer,
                            &management,
                            &writer_actor,
                            "b",
                            "1.0.0",
                        )
                        .await;
                        management
                            .enable_plugin(EnablePluginCommand {
                                actor_user_id: writer_actor.user_id,
                                installation_id: b,
                            })
                            .await
                            .unwrap();
                        b
                    };
                    let new = writer
                        .composition
                        .snapshot(writer_actor.current_workspace_id)
                        .await
                        .unwrap();
                    assert!(new
                        .bindings
                        .values()
                        .any(|binding| binding.installation.id == added));
                    writer.host.stop().await.unwrap();
                    crate::event_center::persistence::snapshot(&state, &snapshots).await
                })
            },
            move |published| {
                pin.set(published.clone())
                    .map_err(|_| anyhow::anyhow!("already pinned"))
            },
        )
        .await
        .err()
        .expect("boot published a candidate that omits the concurrent binding");
    assert!(
        error
            .to_string()
            .contains("managed candidate authority scope changed"),
        "{error:#}"
    );
    assert_eq!(catalog_rows(runtime.store.clone()).await, 0);
    assert!(pinned.get().is_none());
    assert!(Arc::ptr_eq(
        &before,
        &runtime.composition.snapshot(workspace).await.unwrap()
    ));
    runtime.host.stop().await.unwrap();
}
