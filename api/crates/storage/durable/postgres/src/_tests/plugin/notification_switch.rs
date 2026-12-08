use super::*;
use serde_json::Value;
use std::time::Duration;

async fn fixture() -> (PgControlPlaneStore, Uuid, ManagedInstallationSwitch, Uuid) {
    let store = store().await;
    let actor = actor(&store).await;
    let tenant = store.upsert_root_tenant().await.unwrap();
    let workspace = store
        .upsert_workspace(tenant.id, "settings-fixture")
        .await
        .unwrap()
        .id;
    let mut installations = Vec::new();
    for version in ["8.0.0", "9.0.0"] {
        let mut input = managed_input(actor, version);
        input.installation.metadata_json = json!({"binding_targets":["workspace"]});
        input.settings_templates.clear();
        installations.push(store.commit_plugin_installation(&input).await.unwrap());
    }
    let current = &installations[0];
    let target = &installations[1];
    store
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: current.id,
            workspace_id: workspace,
            provider_code: current.provider_code.clone(),
            actor_user_id: actor,
        })
        .await
        .unwrap();
    desired(
        &store,
        current.id,
        actor,
        PluginDesiredState::ActiveRequested,
    )
    .await
    .unwrap();
    sqlx::query("insert into plugin_contribution_authorization_revisions(installation_id,workspace_id) values($1,$2)")
        .bind(target.id).bind(workspace).execute(store.pool()).await.unwrap();
    let instance = Uuid::now_v7();
    sqlx::query("insert into notification_instances(id,workspace_id,type_code,installation_id,display_name,config_json,encrypted_secret_json,encrypted_managed_secret_json,authorization_json,authorization_revision) values($1,$2,'fixture/private',$3,'Keep channel','{\"mode\":\"private\"}','{\"ciphertext\":\"config\"}','{\"ciphertext\":\"managed\"}','{\"status\":\"authorized\"}',7)")
        .bind(instance).bind(workspace).bind(current.id).execute(store.pool()).await.unwrap();
    (
        store,
        actor,
        ManagedInstallationSwitch {
            quarantined_installations: Default::default(),
            validate_manifest: control_plane_test_support::validate_installed_managed_manifest,
            workspace_id: workspace,
            current_installation_id: current.id,
            target_installation_id: target.id,
            node_id: "test-node".into(),
            installation_ids: vec![current.id, target.id],
        },
        instance,
    )
}

async fn state(store: &PgControlPlaneStore, instance: Uuid) -> Value {
    sqlx::query_scalar("select to_jsonb(n) from notification_instances n where id=$1")
        .bind(instance)
        .fetch_one(store.pool())
        .await
        .unwrap()
}

#[tokio::test]
async fn notification_switch_preserves_channel_credentials_history_and_scope() {
    let (store, actor, command, instance) = fixture().await;
    let disabled = Uuid::now_v7();
    let unrelated = Uuid::now_v7();
    let other_workspace = store
        .upsert_workspace(store.upsert_root_tenant().await.unwrap().id, "other")
        .await
        .unwrap()
        .id;
    let outside = Uuid::now_v7();
    for (id, workspace, installation, status) in [
        (
            disabled,
            command.workspace_id,
            command.current_installation_id,
            "disabled",
        ),
        (
            unrelated,
            command.workspace_id,
            command.target_installation_id,
            "enabled",
        ),
        (
            outside,
            other_workspace,
            command.current_installation_id,
            "enabled",
        ),
    ] {
        sqlx::query("insert into notification_instances(id,workspace_id,type_code,installation_id,display_name,status) values($1,$2,'fixture/private',$3,'Other',$4)")
            .bind(id).bind(workspace).bind(installation).bind(status).execute(store.pool()).await.unwrap();
    }
    let conversation = Uuid::now_v7();
    sqlx::query("insert into communication_conversations(id,scope_id,instance_id,external_identity,external_conversation_key) values($1,$2,$3,'user','chat')")
        .bind(conversation).bind(command.workspace_id).bind(instance).execute(store.pool()).await.unwrap();
    sqlx::query("insert into communication_messages(id,scope_id,instance_id,external_identity,conversation_id,input_id,type,direction,occurred_at_ms,content) values($1,$2,$3,'user',$4,$1,'text','inbound',1,'Keep history')")
        .bind(Uuid::now_v7()).bind(command.workspace_id).bind(instance).bind(conversation).execute(store.pool()).await.unwrap();
    let before = state(&store, instance).await;
    let outside_before = state(&store, outside).await;
    let unrelated_before = state(&store, unrelated).await;
    let count = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap()
        .commit_with_catalog(
            audit(actor, command.target_installation_id),
            None,
            vec!["fixture/private".into()],
            None,
        )
        .await
        .unwrap();
    assert_eq!(count, 2);
    let mut after = state(&store, instance).await;
    assert_eq!(
        after["installation_id"],
        json!(command.target_installation_id)
    );
    assert_eq!(after["authorization_revision"], 8);
    for key in ["installation_id", "authorization_revision", "updated_at"] {
        after[key] = before[key].clone();
    }
    assert_eq!(
        after, before,
        "all other channel fields, including ciphertext, survive"
    );
    let disabled_after = state(&store, disabled).await;
    assert_eq!(
        disabled_after["installation_id"],
        json!(command.target_installation_id)
    );
    assert_eq!(disabled_after["status"], "disabled");
    assert_eq!(state(&store, outside).await, outside_before);
    assert_eq!(state(&store, unrelated).await, unrelated_before);
    assert_eq!(
        store.list_assignments(command.workspace_id).await.unwrap()[0].installation_id,
        command.target_installation_id
    );
    let history: String =
        sqlx::query_scalar("select content from communication_messages where conversation_id=$1")
            .bind(conversation)
            .fetch_one(store.pool())
            .await
            .unwrap();
    assert_eq!(history, "Keep history");
    let stale = sqlx::query("update notification_instances set authorization_json='{}' where id=$1 and authorization_revision=7")
        .bind(instance).execute(store.pool()).await.unwrap();
    assert_eq!(stale.rows_affected(), 0, "old-version writes are fenced");
    let count: i64 = sqlx::query_scalar("select (payload->>'migrated_instance_count')::bigint from audit_logs where event_code='plugin.version_switched'")
        .fetch_one(store.pool()).await.unwrap();
    assert_eq!(count, 2);
}

#[tokio::test]
async fn notification_switch_rejects_incompatible_channels_and_rolls_back_audit_failure() {
    let (store, actor, command, instance) = fixture().await;
    let before = state(&store, instance).await;
    let error = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap()
        .commit(audit(actor, command.target_installation_id))
        .await
        .unwrap_err();
    assert!(error
        .to_string()
        .contains("notification_type_migration_incompatible"));
    assert_eq!(state(&store, instance).await, before);
    assert_eq!(
        store.list_assignments(command.workspace_id).await.unwrap()[0].installation_id,
        command.current_installation_id
    );
    sqlx::query("create function reject_channel_switch() returns trigger language plpgsql as $$ begin raise exception 'fixture audit rejected'; end $$")
        .execute(store.pool()).await.unwrap();
    sqlx::query("create trigger reject_channel_switch before insert on audit_logs for each row execute function reject_channel_switch()")
        .execute(store.pool()).await.unwrap();
    let error = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap()
        .commit_with_catalog(
            audit(actor, command.target_installation_id),
            None,
            vec!["fixture/private".into()],
            None,
        )
        .await
        .unwrap_err();
    assert!(error.to_string().contains("fixture audit rejected"));
    assert_eq!(state(&store, instance).await, before);
    assert_eq!(
        store.list_assignments(command.workspace_id).await.unwrap()[0].installation_id,
        command.current_installation_id
    );
}

#[tokio::test]
async fn notification_switch_serializes_creation_and_rejects_stale_installation() {
    let (store, actor, command, instance) = fixture().await;
    let mut record = store
        .get_notification_instance(command.workspace_id, instance)
        .await
        .unwrap()
        .unwrap();
    record.id = Uuid::now_v7();
    let lease = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap();
    let writer_store = store.clone();
    let mut writer = tokio::spawn(async move {
        writer_store
            .save_notification_instance(SaveNotificationInstanceInput {
                record,
                secret_config_json: json!({}),
                master_key: "fixture".into(),
                create: true,
                initial_authorization: None,
            })
            .await
    });
    assert!(
        tokio::time::timeout(Duration::from_millis(150), &mut writer)
            .await
            .is_err()
    );
    lease
        .commit_with_catalog(
            audit(actor, command.target_installation_id),
            None,
            vec!["fixture/private".into()],
            None,
        )
        .await
        .unwrap();
    let error = tokio::time::timeout(Duration::from_secs(5), writer)
        .await
        .unwrap()
        .unwrap()
        .unwrap_err();
    assert!(error.to_string().contains("type_unavailable"));
}

#[tokio::test]
async fn workspace_notification_switch_excludes_assigned_system_execution() {
    let (store, actor, command, _) = fixture().await;
    let mut system = managed_input(actor, "10.0.0");
    system.installation.provider_code = "system-fixture".into();
    system.installation.plugin_id = "northwind.system-fixture@10.0.0".into();
    system.installation.metadata_json = json!({"binding_targets":["system"]});
    system.settings_templates.clear();
    let installed = store.commit_plugin_installation(&system).await.unwrap();
    store
        .create_assignment(&CreatePluginAssignmentInput {
            installation_id: installed.id,
            workspace_id: command.workspace_id,
            provider_code: installed.provider_code.clone(),
            actor_user_id: actor,
        })
        .await
        .unwrap();
    desired(
        &store,
        installed.id,
        actor,
        PluginDesiredState::ActiveRequested,
    )
    .await
    .unwrap();
    // Such assignments expose system-package UI; execution is absent from the workspace graph.
    let lease = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap();
    lease.release().await.unwrap();
    let mut wrong = command;
    wrong.installation_ids.push(installed.id);
    let rejected = store.lock_managed_installation_switch(&wrong).await;
    assert!(
        matches!(rejected, Err(ref error) if error.to_string().contains("managed_workspace_candidate_changed"))
    );
}

#[tokio::test]
async fn family_adoption_checks_each_orphan_declaration_and_audits_only_changes() {
    let (store, actor, command, current_channel) = fixture().await;
    let target = command.target_installation_id;
    let workspace = command.workspace_id;
    let descriptor = |code: &str| {
        json!({
            "type_code":code,"display_name":"Channel","description":"",
            "config_schema":{"type":"object","properties":{}}, "config_form":{"schema_version":"1.0.0","fields":[]},
            "input_schema":{"type":"object","properties":{}}, "input_form":{"schema_version":"1.0.0","fields":[]},
            "output_schema":{"type":"object"},"contribution_id":"fixture.send"
        })
    };
    let target_types = json!([descriptor("fixture/private"), descriptor("fixture/changed")]);
    sqlx::query("update extension_installations set metadata_json=jsonb_set(metadata_json,'{notification_types}',$2) where id=$1")
        .bind(target).bind(&target_types).execute(store.pool()).await.unwrap();
    let historical = |version: &'static str, incompatible_index: usize| {
        let mut types = target_types.clone();
        types[incompatible_index]["contribution_id"] = json!("fixture.legacy");
        let mut old = managed_input(actor, version);
        old.installation.metadata_json =
            json!({"binding_targets":["workspace"],"notification_types":types});
        old.settings_templates.clear();
        let store = &store;
        async move { store.commit_plugin_installation(&old).await.unwrap().id }
    };
    let a = historical("7.0.0", 1).await;
    let b = historical("6.0.0", 0).await;
    let add = |orphan: Uuid, code: &'static str| {
        let db = store.pool();
        async move {
            let id = Uuid::now_v7();
            sqlx::query("insert into notification_instances(id,workspace_id,type_code,installation_id,display_name,authorization_revision) values($1,$2,$3,$4,'Historical',5)")
                .bind(id).bind(workspace).bind(code).bind(orphan).execute(db).await.unwrap();
            id
        }
    };
    let ax = add(a, "fixture/private").await;
    let ay = add(a, "fixture/changed").await;
    let bx = add(b, "fixture/private").await;
    let by = add(b, "fixture/changed").await;
    let retained_ay = state(&store, ay).await;
    let retained_bx = state(&store, bx).await;
    assert_eq!(
        store
            .reconcile_family_instances(workspace, target)
            .await
            .unwrap(),
        0
    );
    assert!(store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap()
        .commit(audit(actor, target))
        .await
        .is_err());
    assert_eq!(state(&store, ax).await["installation_id"], json!(a));
    assert_eq!(state(&store, by).await["installation_id"], json!(b));
    let count = store
        .lock_managed_installation_switch(&command)
        .await
        .unwrap()
        .commit_with_catalog(
            audit(actor, target),
            None,
            vec!["fixture/private".into()],
            None,
        )
        .await
        .unwrap();
    assert_eq!(count, 3);
    for (id, rev) in [(current_channel, 8), (ax, 6), (by, 6)] {
        let after = state(&store, id).await;
        assert_eq!(after["installation_id"], json!(target));
        assert_eq!(after["authorization_revision"], rev);
    }
    let later = add(a, "fixture/private").await;
    assert_eq!(
        store
            .reconcile_family_instances(workspace, target)
            .await
            .unwrap(),
        1
    );
    let once = state(&store, later).await;
    assert_eq!(once["authorization_revision"], 6);
    assert_eq!(once["installation_id"], json!(target));
    assert_eq!(
        store
            .reconcile_family_instances(workspace, target)
            .await
            .unwrap(),
        0
    );
    assert_eq!(state(&store, later).await, once);
    assert_eq!(state(&store, ay).await, retained_ay);
    assert_eq!(state(&store, bx).await, retained_bx);
    let audits: Vec<i64> = sqlx::query_scalar("select (payload->>'migrated_instance_count')::bigint from audit_logs where workspace_id=$1 and target_id=$2 and event_code='plugin.family_instances_reconciled'")
        .bind(workspace).bind(target).fetch_all(store.pool()).await.unwrap();
    assert_eq!(audits, vec![1]);
}

#[tokio::test]
async fn managed_switch_rejects_matching_publisher_and_artifact_from_another_category() {
    let (store, _, command, _) = fixture().await;
    sqlx::query("update extension_installations set category='capability-plugins' where id=$1")
        .bind(command.current_installation_id)
        .execute(store.pool())
        .await
        .unwrap();
    let result = store.lock_managed_installation_switch(&command).await;
    assert!(
        matches!(result, Err(ref error) if error.to_string().contains("managed_candidate_family_mismatch"))
    );
}
