#[tokio::test]
async fn workspace_isolation_log_pagination_and_zero_plaintext() {
    let (store, kernel, actor_id, ws_a, ws_b) = setup_store_and_workspaces().await;
    let (installation_id, _) = seed_active_privacy_plugin(&store, actor_id, "0.1.0").await;
    let instance_id = Uuid::now_v7();

    let summary = kernel
        .sync_workspace_policy(
            installation_id,
            ws_a,
            Some(actor_id),
            &sample_policy_for_instance(instance_id, true),
        )
        .await
        .expect("sync policy for ws_a");
    assert_eq!(summary.policy_version, 1);
    assert_eq!(summary.enabled_rule_count, 1);
    assert_eq!(summary.active_subject_count, 1);

    // Workspace B must NOT see Workspace A's policy
    let ws_b_policies = store
        .list_active_privacy_masking_policies(ws_b)
        .await
        .expect("list ws_b");
    assert!(ws_b_policies.is_empty());

    // Execute two masking invocations in Workspace A and write logs
    let flow_run_1 = Uuid::now_v7();
    for (email, run_id) in [
        ("secret1@acme.org", flow_run_1),
        ("secret2@acme.org", Uuid::now_v7()),
    ] {
        let mut input = ProviderInvocationInput {
            model: "gpt-4o".into(),
            protocol: "openai_chat".into(),
            provider_instance_id: instance_id.to_string(),
            messages: vec![ProviderMessage {
                role: ProviderMessageRole::User,
                content: format!("Please email {email} immediately"),
                name: None,
                tool_call_id: None,
                is_error: None,
                tool_calls: None,
                content_blocks: None,
            }],
            ..Default::default()
        };
        let ctx = PrivacyInvocationContext {
            workspace_id: ws_a,
            flow_run_id: Some(run_id),
            application_id: None,
            provider_instance_id: instance_id,
            provider_instance_name: "Prod Model".into(),
            model_id: "gpt-4o".into(),
            protocol: "openai_chat".into(),
        };
        let prepared = kernel
            .prepare_invocation(&ctx, &mut input)
            .await
            .expect("prepare")
            .expect("matched");
        assert!(!input.messages[0].content.contains(email));
        let restored = prepared
            .restoration_stack
            .restore_str(&input.messages[0].content);
        assert!(restored.contains(email));
        kernel.finalize_invocation(&prepared, None).await;
    }

    // Keyset pagination with limit = 1
    let page1 = store
        .list_privacy_masking_logs(&ListPrivacyMaskingLogsQuery {
            workspace_id: ws_a,
            limit: 1,
            ..Default::default()
        })
        .await
        .expect("page1");
    assert_eq!(page1.items.len(), 1);
    assert!(page1.next_cursor.is_some());

    let page2 = store
        .list_privacy_masking_logs(&ListPrivacyMaskingLogsQuery {
            workspace_id: ws_a,
            limit: 10,
            cursor: page1.next_cursor,
            ..Default::default()
        })
        .await
        .expect("page2");
    assert_eq!(page2.items.len(), 1);
    assert!(page2.next_cursor.is_none());

    // Zero plaintext in every persisted log record
    for entry in page1.items.iter().chain(page2.items.iter()) {
        let raw = serde_json::to_string(entry).unwrap();
        assert!(!raw.contains("secret1@acme.org"), "leaked plaintext: {raw}");
        assert!(!raw.contains("secret2@acme.org"), "leaked plaintext: {raw}");
        assert_eq!(entry.restored_count, 1);
    }

    // Workspace B sees zero logs
    let ws_b_logs = store
        .list_privacy_masking_logs(&ListPrivacyMaskingLogsQuery {
            workspace_id: ws_b,
            limit: 10,
            ..Default::default()
        })
        .await
        .expect("ws_b logs");
    assert!(ws_b_logs.items.is_empty());

    // Filter by flow_run_id & placeholder_kind
    let filtered = store
        .list_privacy_masking_logs(&ListPrivacyMaskingLogsQuery {
            workspace_id: ws_a,
            flow_run_id: Some(flow_run_1),
            placeholder_kind: Some("EMAIL".into()),
            limit: 10,
            ..Default::default()
        })
        .await
        .expect("filtered");
    assert_eq!(filtered.items.len(), 1);
    assert_eq!(
        filtered.items[0].flow_run_id.as_deref(),
        Some(flow_run_1.to_string().as_str())
    );
}

#[tokio::test]
async fn sync_policy_rejects_foreign_workspace_subjects_without_writing() {
    use control_plane::ports::{
        CreateModelProviderInstanceInput, CreatePluginAssignmentInput, ModelProviderRepository,
    };
    use extension_contracts::{
        ContributionId, ManagedContributionSubject, ManagedInstallationId, ManagedWorkspaceId,
    };

    let (store, kernel, actor, workspace, foreign_workspace) = setup_store_and_workspaces().await;
    let (installation, _) = seed_active_privacy_plugin(&store, actor, "0.1.0").await;
    let mut subjects_by_workspace = Vec::new();
    for scope in [workspace, foreign_workspace] {
        store
            .create_assignment(&CreatePluginAssignmentInput {
                installation_id: installation,
                workspace_id: scope,
                provider_code: "privacy-masking".into(),
                actor_user_id: actor,
            })
            .await
            .unwrap();
        let instance = store
            .create_instance(&CreateModelProviderInstanceInput {
                instance_id: Uuid::now_v7(),
                workspace_id: scope,
                installation_id: installation,
                provider_code: "privacy-masking".into(),
                protocol: "openai_chat".into(),
                display_name: "Fixture provider".into(),
                status: domain::ModelProviderInstanceStatus::Ready,
                config_json: json!({}),
                configured_models: vec![],
                enabled_model_ids: vec![],
                included_in_main: None,
                created_by: actor,
            })
            .await
            .unwrap();
        let app = create_privacy_fixture_app(&store, scope, actor).await;
        subjects_by_workspace.push((instance.id, app.id));
    }
    let [(instance, app), (foreign_instance, foreign_app)] =
        subjects_by_workspace.try_into().unwrap();
    let store = Arc::new(store);
    let service = ManagedPrivacyMaskingService::new(
        store.clone(),
        store.clone(),
        store.clone(),
        store.clone(),
        kernel,
    );
    let binding = PrivacyMaskingBinding {
        subject: ManagedContributionSubject::new(
            ManagedInstallationId::new(installation.to_string()).unwrap(),
            ManagedWorkspaceId::new(domain::SYSTEM_SCOPE_ID.to_string()).unwrap(),
            ContributionId::new("privacy-masking.service").unwrap(),
        ),
        publisher_namespace: "1flowbase".into(),
        plugin_code: "privacy-masking".into(),
        plugin_version: "0.1.0".into(),
        can_read_subjects: false,
        can_sync_policy: true,
        can_read_logs: false,
        deadline_unix_ms: (OffsetDateTime::now_utc().unix_timestamp() + 60) * 1000,
        caller: Some(PrivacyMaskingCallerDto {
            user_id: actor.to_string(),
            tenant_id: store.upsert_root_tenant().await.unwrap().id.to_string(),
            current_workspace_id: workspace.to_string(),
            is_root: true,
            effective_display_role: "root".into(),
        }),
    };
    let mut local = sample_policy_for_instance(instance, true);
    let mut flow = local.subject_bindings[0].clone();
    flow.binding_id = "flow-fixture".into();
    flow.subject_kind = PrivacyMaskingSubjectKind::AgentFlow;
    flow.subject_id = app.to_string();
    local.subject_bindings.push(flow);

    for (index, id) in [(0, foreign_instance), (1, foreign_app)] {
        let mut policy = local.clone();
        policy.subject_bindings[index].subject_id = id.to_string();
        // Disabled entries still must not bind subjects owned by another workspace.
        policy.subject_bindings[index].enabled = index == 0;
        let error = service
            .execute(&binding, &PrivacyMaskingRequest::SyncPolicy { policy })
            .await
            .expect_err("foreign subject must be rejected");
        assert_eq!(error.code, "privacy_subject_not_in_workspace");
        assert_eq!(error.status, Some(400));
        let count: i64 =
            sqlx::query_scalar("select count(*) from privacy_masking_runtime_policies")
                .fetch_one(store.pool())
                .await
                .unwrap();
        assert_eq!(count, 0, "must not partially persist the valid subject");
    }

    let result = service
        .execute(
            &binding,
            &PrivacyMaskingRequest::SyncPolicy {
                policy: local.clone(),
            },
        )
        .await
        .unwrap();
    assert!(matches!(
        result,
        PrivacyMaskingResponse::PolicySynced {
            policy_version: 1,
            active_subject_count: 2,
            ..
        }
    ));
    let persisted = store
        .list_active_privacy_masking_policies(workspace)
        .await
        .unwrap();
    assert_eq!(persisted.len(), 1);
    assert_eq!(persisted[0].policy, local);
}
