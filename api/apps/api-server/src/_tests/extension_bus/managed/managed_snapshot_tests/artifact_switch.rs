use super::*;

pub(super) async fn verify_artifact_replacement() {
    use runtime_core::runtime_backend::{RuntimeArtifactReference, RuntimeBackendError};
    use runtime_extension_host::RuntimeArtifactResolver;

    struct ReplacingResolver {
        resolver: ApiRuntimeArtifactResolver,
        store: MainDurableStore,
        node_id: String,
        target: std::sync::OnceLock<Uuid>,
    }
    #[async_trait::async_trait]
    impl RuntimeArtifactResolver for ReplacingResolver {
        async fn resolve(
            &self,
            artifact: &RuntimeArtifactReference,
        ) -> Result<PathBuf, RuntimeBackendError> {
            let path = self.resolver.resolve(artifact).await?;
            if let Some(&target) = self
                .target
                .get()
                .filter(|target| target.to_string() == artifact.as_str())
            {
                // prepare_package has already captured the row, and the first switch lease is released.
                let result = sqlx::query("update extension_artifact_instances set manifest_fingerprint = 'sha256:replacement' where node_id = $1 and installation_id = $2 and artifact_status = 'ready'")
                    .bind(&self.node_id).bind(target).execute(self.store.pool()).await.unwrap();
                assert_eq!(result.rows_affected(), 1);
            }
            Ok(path)
        }
    }

    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let actor_id = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(state.store.pool())
        .await
        .unwrap();
    let actor = AuthRepository::load_actor_context_for_user(&state.store, actor_id)
        .await
        .unwrap();
    let resolver = Arc::new(ReplacingResolver {
        resolver: ApiRuntimeArtifactResolver::new(
            state.store.clone(),
            &state.api_node_id,
            &state.provider_install_root,
        ),
        store: state.store.clone(),
        node_id: state.api_node_id.clone(),
        target: std::sync::OnceLock::new(),
    });
    let runtime = RuntimeFixture::with_artifact_resolver(&state, resolver.clone(), false);
    let management = management_for_snapshot(&state, &runtime);
    let current = install_event_candidate(&runtime, &management, &actor, "a", "1.0.0").await;
    management
        .enable_plugin(EnablePluginCommand {
            actor_user_id: actor_id,
            installation_id: current,
        })
        .await
        .unwrap();
    let target = install_event_candidate(&runtime, &management, &actor, "a", "2.0.0").await;
    resolver.target.set(target).unwrap();
    let workspace = actor.current_workspace_id;
    let before = runtime.composition.snapshot(workspace).await.unwrap();
    let authority_facts = || async {
        sqlx::query_as::<_, (time::OffsetDateTime, i64)>(
            "select i.updated_at, r.revision from extension_installations i join plugin_contribution_authorization_revisions r on r.installation_id = i.id where i.id = $1 and r.workspace_id = $2",
        ).bind(target).bind(workspace).fetch_one(runtime.store.pool()).await.unwrap()
    };
    let expected = authority_facts().await;
    let result = management
        .for_plugin_console_operation(
            domain::ConsolePolicyGroup::other("other.plugins").unwrap(),
            "plugins.families.switch",
        )
        .switch_version(SwitchPluginVersionCommand {
            actor_user_id: actor_id,
            provider_code: "acme.composition-a".into(),
            target_installation_id: target,
        })
        .await;
    let replacement = runtime
        .store
        .get_local_installation(&state.api_node_id, target)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        replacement.artifact.manifest_fingerprint.as_deref(),
        Some("sha256:replacement")
    );
    let error = result.expect_err("switch committed against a different Ready artifact row");
    assert!(
        error
            .to_string()
            .contains("managed candidate node artifact changed during preparation"),
        "{error:#}"
    );
    assert_eq!(authority_facts().await, expected);
    assert_eq!(
        replacement.artifact.artifact_status,
        domain::PluginArtifactInstanceStatus::Ready
    );
    assert_eq!(
        replacement.artifact.runtime_status,
        domain::PluginRuntimeStatus::Inactive
    );
    let source = runtime
        .store
        .get_local_installation(&state.api_node_id, current)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        source.installation.desired_state,
        domain::PluginDesiredState::ActiveRequested
    );
    assert_eq!(
        source.artifact.runtime_status,
        domain::PluginRuntimeStatus::Active
    );
    let assignments = runtime.store.list_assignments(workspace).await.unwrap();
    assert_eq!(
        assignments
            .iter()
            .find(|assignment| assignment.provider_code == "acme.composition-a")
            .unwrap()
            .installation_id,
        current
    );
    assert!(Arc::ptr_eq(
        &before,
        &runtime.composition.snapshot(workspace).await.unwrap()
    ));
    runtime.host.stop().await.unwrap();
}
