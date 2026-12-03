use super::*;
use control_plane::model_provider::{CreateModelProviderInstanceCommand, ModelProviderService};
use control_plane_contracts::ControlPlaneContractError;
use domain::{ActorContext, ConsolePolicyGroup, PluginTaskStatus};
use std::sync::Arc;

#[tokio::test]
async fn postgres_provider_configuration_preserves_request_workspace_and_user() {
    let f = Fixture::new().await;
    let installation_id = f.install("fixture_provider", "1.0.0").await;
    f.enable(installation_id).await;
    let workspace_b = f
        .store
        .upsert_workspace(f.workspace.tenant_id, "Request Workspace B")
        .await
        .unwrap();
    control_plane_test_support::upsert_builtin_roles(&f.store, workspace_b.id)
        .await
        .unwrap();
    let other_user = f
        .store
        .upsert_root_user(
            workspace_b.id,
            "other_root",
            "other-root@example.com",
            "$argon2id$v=19$m=19456,t=2,p=1$test$test",
            "Other root",
            "Other root",
        )
        .await
        .unwrap();
    assert_eq!(
        AuthRepository::default_scope_for_user(&f.store, f.actor)
            .await
            .unwrap()
            .workspace_id,
        f.workspace.id
    );
    let actor = ActorContext::root_in_scope(f.actor, workspace_b.tenant_id, workspace_b.id, "root");
    let scoped = f.store.for_actor(actor);
    let plugin_service = |operation| {
        PluginManagementService::new(
            scoped.clone(),
            f.runtime.clone(),
            Arc::new(NoDownload),
            f.root.join("artifacts"),
        )
        .with_node_id(NODE)
        .for_plugin_console_operation(
            ConsolePolicyGroup::other("other.plugins").unwrap(),
            operation,
        )
    };
    let model_service = |operation| {
        ModelProviderService::for_console_operation(
            scoped.clone(),
            f.runtime.clone(),
            "test-key",
            ConsolePolicyGroup::settings_feature("system.model-providers").unwrap(),
            operation,
        )
        .with_node_artifact_context(NODE, f.root.join("artifacts"))
    };
    let assign = |actor_user_id| AssignPluginCommand {
        actor_user_id,
        installation_id,
    };
    let assignment_service = plugin_service("plugins.assign");
    let instances_service = model_service("model_providers.instances.view");
    for error in [
        assignment_service
            .assign_plugin(assign(other_user.id))
            .await
            .unwrap_err(),
        instances_service
            .list_instances(other_user.id)
            .await
            .unwrap_err(),
    ] {
        assert!(matches!(
            error.downcast_ref::<ControlPlaneContractError>(),
            Some(ControlPlaneContractError::PermissionDenied(
                "workspace_access_denied"
            ))
        ));
    }
    assert!(f
        .store
        .list_assignments(workspace_b.id)
        .await
        .unwrap()
        .is_empty());

    let task = assignment_service
        .assign_plugin(assign(f.actor))
        .await
        .unwrap();
    assert_eq!(task.status, PluginTaskStatus::Succeeded);
    assert_eq!(task.workspace_id, Some(workspace_b.id));
    let assignments = f.store.list_assignments(workspace_b.id).await.unwrap();
    assert_eq!(assignments.len(), 1);
    assert_eq!(assignments[0].installation_id, installation_id);
    assert_eq!(assignments[0].assigned_by, f.actor);
    assert!(f
        .store
        .list_assignments(f.workspace.id)
        .await
        .unwrap()
        .is_empty());

    let catalog = plugin_service("plugins.catalog.view")
        .list_catalog(
            f.actor,
            PluginCatalogFilter::default(),
            RequestedLocales::new("en_US", "en_US"),
        )
        .await
        .unwrap();
    assert!(catalog.entries.iter().any(
        |entry| entry.installation.id == installation_id && entry.assigned_to_current_workspace
    ));

    let created = model_service("model_providers.instances.create")
        .create_instance(CreateModelProviderInstanceCommand {
            actor_user_id: f.actor,
            installation_id,
            display_name: "Request-workspace fixture".into(),
            config_json: serde_json::json!({"base_url": "http://127.0.0.1:9/v1"}),
            configured_models: vec![],
            enabled_model_ids: vec![],
            included_in_main: Some(false),
            preview_token: None,
        })
        .await
        .unwrap();
    assert_eq!(created.instance.workspace_id, workspace_b.id);
    let instances = instances_service.list_instances(f.actor).await.unwrap();
    assert_eq!(instances.len(), 1);
    assert_eq!(instances[0].instance.id, created.instance.id);
    assert!(
        ModelProviderRepository::list_instances(&f.store, f.workspace.id)
            .await
            .unwrap()
            .is_empty()
    );
}
