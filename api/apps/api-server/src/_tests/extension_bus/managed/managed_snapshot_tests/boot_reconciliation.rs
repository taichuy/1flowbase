use super::*;

pub(super) async fn verify_locked_publication() {
    use futures_util::FutureExt;

    let (state, database_url) = crate::_tests::support::test_api_state_with_database_url().await;
    let actor_id: Uuid = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(state.store.pool())
        .await
        .unwrap();
    let actor = AuthRepository::load_actor_context_for_user(&state.store, actor_id)
        .await
        .unwrap();
    let runtime = RuntimeFixture::new(&state);
    let management = PluginManagementService::new(
        runtime.store.clone(),
        ApiProviderRuntime::new(runtime.services.clone()),
        state.official_plugin_source.clone(),
        &state.provider_install_root,
    )
    .with_node_id(&state.api_node_id)
    .with_managed_activation();
    let authority = PluginContributionAuthorityService::new(
        runtime.store.clone(),
        HostContributionGrantPolicy::root_composition(),
    );
    let id = management
        .stage_uploaded_plugin_for_test(InstallUploadedPluginCommand {
            actor_user_id: actor_id,
            file_name: "acme.composition-a.1flowbasepkg".into(),
            package_bytes: package(&manifest("a")),
        })
        .await
        .unwrap()
        .installation
        .id;
    management
        .assign_plugin(AssignPluginCommand {
            actor_user_id: actor_id,
            installation_id: id,
        })
        .await
        .unwrap();
    authority
        .grant(&actor, id, grant("a", "event.subscribe"))
        .await
        .unwrap();
    management
        .enable_plugin(EnablePluginCommand {
            actor_user_id: actor_id,
            installation_id: id,
        })
        .await
        .unwrap();

    let before = runtime
        .composition
        .snapshot(actor.current_workspace_id)
        .await
        .unwrap();
    let module = plugin_framework::extension_bus::compile_managed_interface_module([
        "notifications.instances.list",
    ])
    .unwrap();
    runtime
        .composition
        .attach_interface_module(module.clone())
        .unwrap();

    type PinnedSnapshots = std::collections::BTreeMap<
        Uuid,
        Arc<api_host_kernel::extension_bus::ManagedWorkspaceSnapshot>,
    >;
    let pinned_once: Arc<std::sync::OnceLock<PinnedSnapshots>> =
        Arc::new(std::sync::OnceLock::new());

    sqlx::query("delete from event_catalog")
        .execute(runtime.store.pool())
        .await
        .unwrap();
    eprintln!("boot lock probe: fixture ready; starting rollback refresh");
    // 1. Pre-commit failure after SQL staging rolls back visible state AND leaves OnceLock unpinned.
    *runtime.composition.before_authority_release.lock().unwrap() = Some(Box::pin(async {
        eprintln!("boot lock probe: rollback attempt reached pre-commit hook");
        anyhow::bail!("simulated pre-commit failure")
    }));
    let state_fail = state.clone();
    let pin_fail = pinned_once.clone();
    let err = runtime
        .composition
        .refresh_boot_snapshots_with_event_catalog_and_pin(
            move |snapshots| {
                Box::pin(async move {
                    let catalog =
                        crate::event_center::persistence::snapshot(&state_fail, &snapshots).await?;
                    eprintln!(
                        "boot lock probe: rollback catalog prepared; acquiring authority batch"
                    );
                    Ok(catalog)
                })
            },
            move |published| {
                pin_fail
                    .set(published.clone())
                    .map_err(|_| anyhow::anyhow!("already pinned"))
            },
        )
        .await
        .err()
        .unwrap();
    assert!(err.to_string().contains("simulated pre-commit failure"));
    assert!(pinned_once.get().is_none());
    assert!(Arc::ptr_eq(
        &before,
        &runtime
            .composition
            .snapshot(actor.current_workspace_id)
            .await
            .unwrap()
    ));

    let rolled_back_events: i64 = sqlx::query_scalar("select count(*) from event_catalog")
        .fetch_one(runtime.store.pool())
        .await
        .unwrap();
    assert_eq!(rolled_back_events, 0, "staged catalog must roll back");

    // 2. Real event_catalog SQL runs inside the authority transaction; before release, both
    //    local snapshots mutex AND PG locks are held and OnceLock is still unset; after commit,
    //    event_catalog rows are durable and OnceLock is pinned to the exact published snapshot.
    // Open the independent observer before acquiring the authority lease. Never check out
    // a second connection from the fixture's one-slot pool inside the publication barrier.
    let mut conn = <sqlx::PgConnection as sqlx::Connection>::connect(&database_url)
        .await
        .unwrap();
    eprintln!("boot lock probe: rollback verified; starting commit refresh");
    let composition_ref = runtime.composition.clone();
    let workspace_id = actor.current_workspace_id;
    let pin_check = pinned_once.clone();
    *runtime.composition.before_authority_release.lock().unwrap() = Some(Box::pin(async move {
        eprintln!("boot lock probe: SQL staged, before authority release");
        assert!(
            pin_check.get().is_none(),
            "OnceLock must not pin before COMMIT"
        );
        // Poll the actual reader without relying on scheduling a timer on another worker.
        assert!(
            tokio::task::unconstrained(composition_ref.current_snapshots())
                .now_or_never()
                .is_none(),
            "readers must remain blocked on snapshots mutex until authority lease commits"
        );
        let mut tx = sqlx::Acquire::begin(&mut conn).await.unwrap();
        sqlx::query("set local lock_timeout = '50ms'")
            .execute(&mut *tx)
            .await
            .unwrap();
        let event_lock_free: bool = sqlx::query_scalar(
            "select pg_try_advisory_xact_lock(hashtextextended('1flowbase.event_catalog', 0))",
        )
        .fetch_one(&mut *tx)
        .await
        .unwrap();
        assert!(
            !event_lock_free,
            "1flowbase.event_catalog advisory lock must be held inside stage_managed_settings_templates"
        );
        let uncommitted_visible: i64 = sqlx::query_scalar("select count(*) from event_catalog")
            .fetch_one(&mut *tx)
            .await
            .unwrap();
        assert_eq!(
            uncommitted_visible, 0,
            "event catalog SQL must be staged inside the uncommitted authority transaction"
        );
        let lock_err =
            sqlx::query("update extension_installations set updated_at = now() where id = $1")
                .bind(id)
                .execute(&mut *tx)
                .await
                .unwrap_err();
        assert_eq!(
            lock_err
                .as_database_error()
                .and_then(|error| error.code())
                .as_deref(),
            Some("55P03"),
            "competing installation write must fail with lock_not_available: {lock_err}"
        );
        tx.rollback().await.unwrap();
        Ok(())
    }));
    let state_ok = state.clone();
    let composition_at_pin = runtime.composition.clone();
    let pin_ok = pinned_once.clone();
    let returned = runtime
        .composition
        .refresh_boot_snapshots_with_event_catalog_and_pin(
            move |snapshots| {
                Box::pin(async move {
                    let catalog =
                        crate::event_center::persistence::snapshot(&state_ok, &snapshots).await?;
                    eprintln!(
                        "boot lock probe: commit catalog prepared; acquiring authority batch"
                    );
                    Ok(catalog)
                })
            },
            move |published| {
                eprintln!("boot lock probe: committed; pinning published snapshots");
                assert!(
                    tokio::task::unconstrained(composition_at_pin.current_snapshots())
                        .now_or_never()
                        .is_none(),
                    "readers must still be blocked while the committed snapshot is pinned"
                );
                pin_ok
                    .set(published.clone())
                    .map_err(|_| anyhow::anyhow!("already pinned"))
            },
        )
        .await
        .unwrap();
    eprintln!("boot lock probe: publication and inline reclamation returned");
    let after = runtime.composition.snapshot(workspace_id).await.unwrap();
    assert!(
        !Arc::ptr_eq(&before, &after),
        "refresh must replace the snapshot"
    );
    assert!(Arc::ptr_eq(&returned[&workspace_id], &after));
    assert!(Arc::ptr_eq(
        &pinned_once.get().unwrap()[&workspace_id],
        &after
    ));
    let committed_events: i64 = sqlx::query_scalar("select count(*) from event_catalog")
        .fetch_one(runtime.store.pool())
        .await
        .unwrap();
    assert!(
        committed_events > 0,
        "event catalog must commit with authority lease"
    );
    runtime.host.stop().await.unwrap();
}

pub(super) async fn reconcile(reenable_after_selection: bool) {
    use runtime_core::runtime_backend::{RuntimeArtifactReference, RuntimeBackendError};
    use runtime_extension_host::RuntimeArtifactResolver;
    use std::sync::atomic::{AtomicUsize, Ordering};

    struct CountingResolver {
        resolver: ApiRuntimeArtifactResolver,
        activations: AtomicUsize,
        store: MainDurableStore,
        reenable: std::sync::Mutex<Option<UpdatePluginDesiredStateInput>>,
    }
    #[async_trait::async_trait]
    impl RuntimeArtifactResolver for CountingResolver {
        async fn resolve(
            &self,
            artifact: &RuntimeArtifactReference,
        ) -> Result<PathBuf, RuntimeBackendError> {
            self.activations.fetch_add(1, Ordering::Relaxed);
            let reenable = self.reenable.lock().unwrap().take();
            if let Some(input) = reenable {
                // A surviving binding reaches the resolver only after prepare_packages has
                // filtered the disabled one. Simulate the other node's durable write now.
                self.store.update_desired_state(&input).await.unwrap();
            }
            self.resolver.resolve(artifact).await
        }
    }

    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let actor_id: Uuid = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(state.store.pool())
        .await
        .unwrap();
    let actor = AuthRepository::load_actor_context_for_user(&state.store, actor_id)
        .await
        .unwrap();
    let resolver = Arc::new(CountingResolver {
        resolver: ApiRuntimeArtifactResolver::new(
            state.store.clone(),
            &state.api_node_id,
            &state.provider_install_root,
        ),
        activations: AtomicUsize::new(0),
        store: state.store.clone(),
        reenable: std::sync::Mutex::new(None),
    });
    let runtime = RuntimeFixture::with_artifact_resolver(&state, resolver.clone(), false);
    let management = PluginManagementService::new(
        runtime.store.clone(),
        ApiProviderRuntime::new(runtime.services.clone()),
        state.official_plugin_source.clone(),
        &state.provider_install_root,
    )
    .with_node_id(&state.api_node_id)
    .with_managed_activation();
    let authority = PluginContributionAuthorityService::new(
        runtime.store.clone(),
        HostContributionGrantPolicy::root_composition(),
    );
    let mut ids = Vec::new();
    for name in ["a", "b"] {
        let id = management
            .stage_uploaded_plugin_for_test(InstallUploadedPluginCommand {
                actor_user_id: actor_id,
                file_name: format!("acme.composition-{name}.1flowbasepkg"),
                package_bytes: package(&manifest(name)),
            })
            .await
            .unwrap()
            .installation
            .id;
        management
            .assign_plugin(AssignPluginCommand {
                actor_user_id: actor_id,
                installation_id: id,
            })
            .await
            .unwrap();
        authority
            .grant(&actor, id, grant(name, "event.subscribe"))
            .await
            .unwrap();
        if name == "a" {
            authority
                .grant(&actor, id, grant(name, "event.publish"))
                .await
                .unwrap();
        }
        management
            .enable_plugin(EnablePluginCommand {
                actor_user_id: actor_id,
                installation_id: id,
            })
            .await
            .unwrap();
        ids.push(id);
    }
    let before = runtime
        .composition
        .snapshot(actor.current_workspace_id)
        .await
        .unwrap();
    assert!(ids
        .iter()
        .all(|id| before.bindings.values().any(|b| b.installation.id == *id)));
    let module = plugin_framework::extension_bus::compile_managed_interface_module([
        "notifications.instances.list",
    ])
    .unwrap();
    runtime
        .composition
        .attach_interface_module(module.clone())
        .unwrap();
    resolver.activations.store(0, Ordering::Relaxed);
    if reenable_after_selection {
        let target = UpdatePluginDesiredStateInput {
            installation_id: ids[1],
            desired_state: domain::PluginDesiredState::Disabled,
            actor_user_id: actor_id,
        };
        let disabled = runtime.store.update_desired_state(&target).await.unwrap();
        *resolver.reenable.lock().unwrap() = Some(UpdatePluginDesiredStateInput {
            desired_state: domain::PluginDesiredState::ActiveRequested,
            ..target
        });
        let error = runtime
            .composition
            .refresh_boot_snapshots()
            .await
            .unwrap_err();
        assert!(error
            .to_string()
            .contains("managed candidate authority or installation revision changed"));
        assert_eq!(resolver.activations.load(Ordering::Relaxed), 1);
        assert!(Arc::ptr_eq(
            &before,
            &runtime
                .composition
                .snapshot(actor.current_workspace_id)
                .await
                .unwrap()
        ));
        let reenabled = runtime
            .store
            .get_installation(ids[1])
            .await
            .unwrap()
            .unwrap();
        assert_eq!(
            reenabled.desired_state,
            domain::PluginDesiredState::ActiveRequested
        );
        assert_ne!(disabled.updated_at, reenabled.updated_at);
        runtime.host.stop().await.unwrap();
        return;
    }
    runtime.composition.refresh_boot_snapshots().await.unwrap();
    let after = runtime
        .composition
        .snapshot(actor.current_workspace_id)
        .await
        .unwrap();
    assert_eq!(
        resolver.activations.load(Ordering::Relaxed),
        before.bindings.len()
    );
    assert_eq!(before.bindings.len(), after.bindings.len());
    for (id, binding) in &before.bindings {
        assert_eq!(after.bindings[id].handle, binding.handle);
    }
    assert!(module.extension_points.iter().all(|declared| after
        .graph
        .points()
        .iter()
        .any(|point| point.descriptor() == declared)));
    runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn host_template_only_yields_the_exact_committed_boot_generation() {
    use crate::extension_bus::{ExtensionBootSnapshot, SnapshotAssembly};
    use crate::managed_publication::ManagedGenerationPublisher;

    let (base, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let actor_id = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(base.store.pool())
        .await
        .unwrap();
    let actor = AuthRepository::load_actor_context_for_user(&base.store, actor_id)
        .await
        .unwrap();
    let writer = RuntimeFixture::new(&base);
    let management = management_for_snapshot(&base, &writer);
    let id = install_event_candidate(&writer, &management, &actor, "a", "1.0.0").await;
    // Cold boot: durable intent but no pre-published runtime snapshot.
    sqlx::query("update extension_installations set desired_state='active_requested' where id=$1")
        .bind(id)
        .execute(base.store.pool())
        .await
        .unwrap();
    writer.host.stop().await.unwrap();
    for reject in [true, false] {
        let runtime = RuntimeFixture::new(&base);
        let mut state = base.as_ref().clone();
        state.provider_runtime = runtime.services.clone();
        state.store = runtime.store.clone();
        let template = Arc::new(
            ExtensionBootSnapshot::compile_for_test(
                base.extension_boot_snapshot
                    .as_ref()
                    .unwrap()
                    .graph_arc()
                    .clone(),
                &[],
            )
            .unwrap(),
        );
        state.extension_boot_snapshot = Some(template.clone());
        let state = Arc::new(state);
        let owner = template.publish_complete_catalog(&state).unwrap();
        let publisher = ManagedGenerationPublisher::from_host_template(
            &state,
            crate::_tests::support::default_test_config(),
            Vec::new(),
            crate::console_router(state.clone(), true),
        )
        .unwrap();
        if reject {
            *runtime.composition.before_authority_release.lock().unwrap() = Some(Box::pin(async {
                anyhow::bail!("boot commit rejected by fixture")
            }));
        }
        let result = runtime
            .composition
            .publish_boot_generation(&publisher)
            .await;
        if reject {
            let error = result
                .err()
                .expect("startup returned ingress after a rejected commit");
            assert!(format!("{error:#}").contains("boot commit rejected by fixture"));
            assert!(runtime.composition.current_snapshots().await.is_empty());
            assert_eq!(
                publisher
                    .current_generation()
                    .unwrap()
                    .owner
                    .generation_id(),
                owner.generation_id()
            );
        } else {
            let lease = result.unwrap();
            let pinned = lease.state.extension_boot_snapshot.as_ref().unwrap();
            assert_ne!(pinned.generation_id(), owner.generation_id());
            let visible = runtime
                .composition
                .snapshot(actor.current_workspace_id)
                .await
                .unwrap();
            let native_hooks = publisher.interface_module(&[]).unwrap();
            assert!(!native_hooks.extension_points.is_empty());
            assert!(native_hooks.extension_points.iter().all(|hook| visible
                .graph
                .points()
                .iter()
                .any(|p| p.descriptor() == hook)));
            assert!(visible.bindings.values().any(|b| b.installation.id == id));
            assert!(Arc::ptr_eq(
                &pinned.managed_snapshot(actor.current_workspace_id).unwrap(),
                &visible
            ));
            assert!(Arc::ptr_eq(
                &publisher.current_generation().unwrap().state,
                &lease.state
            ));
        }
        runtime.host.stop().await.unwrap();
    }
}
