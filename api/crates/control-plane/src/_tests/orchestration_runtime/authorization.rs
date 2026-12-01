use control_plane::errors::ControlPlaneError;
use control_plane::orchestration_runtime::{
    CancelFlowRunCommand, CompleteCallbackTaskCommand, OrchestrationRuntimeService,
    PrepareFlowDebugRunCommand, ResumeFlowRunCommand, StartFlowDebugRunCommand,
    StartNodeDebugPreviewCommand,
};
use domain::{ConsoleOperationId, ConsoleOperationPolicy, ConsolePolicyGroup};
use serde_json::json;
use uuid::Uuid;

fn applications_group() -> ConsolePolicyGroup {
    ConsolePolicyGroup::settings_feature(access_control::SYSTEM_APPLICATIONS_SETTINGS_FEATURE_ID)
        .expect("applications settings feature id must be valid")
}

fn simple_policy(operation: &str, enabled: bool) -> domain::RoleConsolePolicy {
    domain::RoleConsolePolicy::new(
        Uuid::now_v7(),
        vec![domain::RoleConsoleGroupPolicy::custom(
            applications_group(),
            vec![ConsoleOperationPolicy::simple(
                ConsoleOperationId::try_from(operation).expect("valid runtime operation id"),
                enabled,
            )],
        )],
    )
}

fn view_policy(scope: domain::ConsoleOperationRowScope) -> domain::RoleConsolePolicy {
    domain::RoleConsolePolicy::new(
        Uuid::now_v7(),
        vec![domain::RoleConsoleGroupPolicy::custom(
            applications_group(),
            vec![ConsoleOperationPolicy::row(
                ConsoleOperationId::try_from(access_control::APPLICATIONS_VIEW_OPERATION_ID)
                    .expect("applications view operation id must be valid"),
                scope,
            )],
        )],
    )
}

#[tokio::test]
async fn ac_007_stream_start_grant_allows_same_workspace_application_without_view() {
    let service = OrchestrationRuntimeService::for_tests_with_application_console_policies(
        Vec::new(),
        vec![
            simple_policy("start_flow_debug_run_stream", false),
            simple_policy("start_flow_debug_run_stream", true),
        ],
    );
    let seeded = service.seed_application_with_flow("Simple run only").await;
    let same_workspace = service
        .seed_application_with_flow("Same workspace run")
        .await;

    let shell = service
        .open_flow_debug_run_shell(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect("stream start requires neither view nor non-stream start");

    assert_eq!(shell.status, domain::FlowRunStatus::Queued);

    let same_workspace_shell = service
        .open_flow_debug_run_shell(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: same_workspace.application_id,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect("stream start must not depend on the application creator");

    assert_eq!(same_workspace_shell.status, domain::FlowRunStatus::Queued);
}

#[tokio::test]
async fn ac_007_flow_and_node_debug_require_their_own_grants_without_view() {
    let service = OrchestrationRuntimeService::for_tests_with_application_console_policies(
        Vec::new(),
        vec![simple_policy("start_flow_debug_run", true)],
    );
    let seeded = service
        .seed_application_with_flow("Simple debug only")
        .await;

    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect("only the non-stream start grant is needed");
    assert_eq!(started.flow_run.status, domain::FlowRunStatus::Running);

    let denied = service
        .open_flow_debug_run_shell(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({}),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect_err("non-stream start cannot open a streaming shell");
    assert!(matches!(
        denied.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::PermissionDenied(_))
    ));

    service.replace_application_console_policies_for_tests(vec![simple_policy(
        "start_node_debug_preview",
        true,
    )]);
    let preview = service
        .start_node_debug_preview(StartNodeDebugPreviewCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            node_id: "node-llm".to_string(),
            input_payload: json!({ "node-start": { "query": "hello" } }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect("node preview needs neither flow start nor view");
    assert_eq!(preview.node_run.status, domain::NodeRunStatus::Succeeded);
}

#[tokio::test]
async fn ac_007_cancel_resume_and_callback_accept_only_their_own_grant_without_view() {
    let service = OrchestrationRuntimeService::for_tests();
    let cancellable = service.seed_application_with_flow("Cancellable").await;
    let started = service
        .start_flow_debug_run(StartFlowDebugRunCommand {
            actor_user_id: cancellable.actor_user_id,
            application_id: cancellable.application_id,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect("seed cancellable run");
    let resumable = service.seed_waiting_human_run("Resumable").await;
    let callback = service.seed_waiting_callback_run("Callback").await;
    service.replace_application_console_policies_for_tests(vec![simple_policy(
        "cancel_flow_run",
        true,
    )]);

    let cancelled = service
        .cancel_flow_run(CancelFlowRunCommand {
            actor_user_id: cancellable.actor_user_id,
            application_id: cancellable.application_id,
            flow_run_id: started.flow_run.id,
        })
        .await
        .expect("cancel must accept its concrete grant independently");
    assert_eq!(cancelled.flow_run.status, domain::FlowRunStatus::Cancelled);

    service.replace_application_console_policies_for_tests(vec![simple_policy(
        "resume_flow_run",
        true,
    )]);
    let resumed = service
        .resume_flow_run(ResumeFlowRunCommand {
            actor_user_id: resumable.actor_user_id,
            application_id: resumable.application_id,
            flow_run_id: resumable.flow_run_id,
            checkpoint_id: resumable.checkpoint_id,
            input_payload: json!({ "node-human": { "input": "approved" } }),
        })
        .await
        .expect("resume must accept its concrete grant independently");
    assert_eq!(resumed.flow_run.status, domain::FlowRunStatus::Succeeded);

    service.replace_application_console_policies_for_tests(vec![simple_policy(
        "complete_callback_task",
        true,
    )]);
    let completed = service
        .complete_callback_task(CompleteCallbackTaskCommand {
            anthropic_continuation: None,
            responses_continuation: None,
            transport_connection_scope: None,
            observation_context: None,
            native_transport: None,
            actor_user_id: callback.actor_user_id,
            application_id: callback.application_id,
            callback_task_id: callback.callback_task_id,
            response_payload: json!({ "result": { "status": "ok" } }),
        })
        .await
        .expect("callback completion must accept its concrete grant independently");
    assert_eq!(completed.callback_tasks[0].status.as_str(), "completed");
}

#[tokio::test]
async fn ac_1271_legacy_view_does_not_authorize_debug_shell_when_run_simple_is_disabled() {
    let service = OrchestrationRuntimeService::for_tests_with_application_console_policies(
        vec!["application.view.all", "application.create.all"],
        vec![
            view_policy(domain::ConsoleOperationRowScope::ScopeAll),
            simple_policy("applications.run", true),
        ],
    );
    let seeded = service.seed_application_with_flow("Legacy view only").await;

    let error = service
        .open_flow_debug_run_shell(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: json!({ "node-start": { "query": "hello" } }),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect_err("neither view nor the aggregate run grant authorizes stream start");

    assert!(matches!(
        error.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::PermissionDenied("permission_denied"))
    ));
}

#[tokio::test]
async fn ac_1271_aggregate_run_cannot_authorize_console_run_task_checkpoint_or_node_lookup() {
    let service = OrchestrationRuntimeService::for_tests();
    let seeded = service
        .seed_application_with_flow("Denied runtime actions")
        .await;
    service.replace_application_console_policies_for_tests(vec![
        view_policy(domain::ConsoleOperationRowScope::ScopeAll),
        simple_policy("applications.run", true),
    ]);

    let cancel_error = service
        .cancel_flow_run(CancelFlowRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_run_id: Uuid::now_v7(),
        })
        .await
        .expect_err("disabled run must reject cancel before loading the run");
    let resume_error = service
        .resume_flow_run(ResumeFlowRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_run_id: Uuid::now_v7(),
            checkpoint_id: Uuid::now_v7(),
            input_payload: json!({}),
        })
        .await
        .expect_err("disabled run must reject resume before loading run or checkpoint");
    let callback_error = service
        .complete_callback_task(CompleteCallbackTaskCommand {
            anthropic_continuation: None,
            responses_continuation: None,
            transport_connection_scope: None,
            observation_context: None,
            native_transport: None,
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            callback_task_id: Uuid::now_v7(),
            response_payload: json!({}),
        })
        .await
        .expect_err("disabled run must reject before loading callback task");
    let node_error = service
        .start_node_debug_preview(StartNodeDebugPreviewCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            node_id: "missing-node".to_string(),
            input_payload: json!({}),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect_err("disabled run must reject before resolving node");

    for error in [cancel_error, resume_error, callback_error, node_error] {
        assert!(matches!(
            error.downcast_ref::<ControlPlaneError>(),
            Some(ControlPlaneError::PermissionDenied("permission_denied"))
        ));
    }
}

#[tokio::test]
async fn ac_1271_revoked_run_is_rejected_before_preparing_existing_shell() {
    let service = OrchestrationRuntimeService::for_tests_with_application_console_policies(
        Vec::new(),
        vec![simple_policy("start_flow_debug_run_stream", true)],
    );
    let seeded = service
        .seed_application_with_flow("Revoked before prepare")
        .await;
    let input_payload = json!({ "node-start": { "query": "hello" } });
    let shell = service
        .open_flow_debug_run_shell(StartFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            input_payload: input_payload.clone(),
            document_snapshot: None,
            debug_session_id: None,
        })
        .await
        .expect("run policy should allow opening the shell");

    service.replace_application_console_policies_for_tests(vec![
        view_policy(domain::ConsoleOperationRowScope::Own),
        simple_policy("start_flow_debug_run", true),
    ]);
    let error = service
        .prepare_flow_debug_run_from_shell(PrepareFlowDebugRunCommand {
            actor_user_id: seeded.actor_user_id,
            application_id: seeded.application_id,
            flow_run_id: shell.id,
            input_payload,
            document_snapshot: None,
            debug_session_id: String::new(),
        })
        .await
        .expect_err("non-stream start cannot prepare an existing streaming shell");

    assert!(matches!(
        error.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::PermissionDenied("permission_denied"))
    ));
}

#[tokio::test]
async fn console_callback_grant_is_not_a_published_callback_execution_grant() {
    let service = OrchestrationRuntimeService::for_tests();
    let waiting = service
        .seed_waiting_callback_run("Separate callback authority")
        .await;
    let command = || CompleteCallbackTaskCommand {
        anthropic_continuation: None,
        responses_continuation: None,
        transport_connection_scope: None,
        observation_context: None,
        native_transport: None,
        actor_user_id: waiting.actor_user_id,
        application_id: waiting.application_id,
        callback_task_id: waiting.callback_task_id,
        response_payload: json!({ "result": { "status": "ok" } }),
    };
    let group_policy = |group| domain::RoleConsolePolicy::new(Uuid::now_v7(), vec![group]);
    for denied_policy in [
        simple_policy("complete_callback_task", true),
        group_policy(domain::RoleConsoleGroupPolicy::disabled(
            applications_group(),
        )),
        group_policy(domain::RoleConsoleGroupPolicy::full(
            ConsolePolicyGroup::settings_feature("system.notifications").unwrap(),
        )),
    ] {
        service.replace_application_console_policies_for_tests(vec![denied_policy]);
        let denied = service
            .complete_callback_task_run(command())
            .await
            .unwrap_err();
        assert!(matches!(
            denied.downcast_ref::<ControlPlaneError>(),
            Some(ControlPlaneError::PermissionDenied("permission_denied"))
        ));
    }
    service.replace_application_console_policies_for_tests(vec![group_policy(
        domain::RoleConsoleGroupPolicy::full(applications_group()),
    )]);
    service
        .complete_callback_task_run(command())
        .await
        .expect("published execution retains its original owner grant");
}

#[tokio::test]
async fn log_delete_does_not_grant_preview_or_job_operations_and_vice_versa() {
    use crate::{
        agent_logs::AgentLogsService,
        orchestration_runtime::test_support::InMemoryOrchestrationRuntimeRepository,
        ports::{
            AgentLogsDeleteJobCreate, AgentLogsDeleteScope, ApplicationRepository,
            CreateApplicationInput,
        },
    };

    let repo = InMemoryOrchestrationRuntimeRepository::with_permissions_and_console_policies(
        vec![],
        vec![simple_policy("applications.logs.delete", true)],
    );
    let actor = ApplicationRepository::load_actor_context_for_user(&repo, Uuid::now_v7())
        .await
        .unwrap();
    let app = repo
        .create_application(&CreateApplicationInput {
            actor_user_id: actor.user_id,
            workspace_id: actor.current_workspace_id,
            application_type: domain::ApplicationType::AgentLogs,
            workflow_trigger_type: None,
            workflow_trigger_config: None,
            name: "Deletion permissions".into(),
            description: String::new(),
            icon: None,
            icon_type: None,
            icon_background: None,
        })
        .await
        .unwrap()
        .id;
    let service = AgentLogsService::new(repo.clone());
    let job_id = Uuid::now_v7();
    let scope = AgentLogsDeleteScope::AllTime {
        batch_size: std::num::NonZeroU32::new(10),
        ingested_at_before: None,
    };
    let assert_denied = |error: anyhow::Error| {
        assert!(
            matches!(
                error.downcast_ref::<ControlPlaneError>(),
                Some(ControlPlaneError::PermissionDenied("permission_denied"))
            ),
            "{error:#}"
        )
    };
    assert_denied(
        service
            .preview_deletion(&actor, app, scope.clone())
            .await
            .unwrap_err(),
    );
    assert_denied(
        service
            .start_deletion(
                &actor,
                app,
                AgentLogsDeleteJobCreate {
                    job_id,
                    scope: scope.clone(),
                },
            )
            .await
            .unwrap_err(),
    );
    assert_denied(
        service
            .stop_deletion(&actor, app, job_id)
            .await
            .unwrap_err(),
    );

    repo.replace_console_policies(vec![simple_policy(
        "applications.logs.delete.jobs.get",
        true,
    )]);
    assert_denied(service.deletion_job(&actor, app, None).await.unwrap_err());
    assert_denied(service.delete(&actor, app, scope).await.unwrap_err());
    repo.replace_console_policies(vec![simple_policy(
        "applications.logs.delete.jobs.latest",
        true,
    )]);
    assert_denied(
        service
            .deletion_job(&actor, app, Some(job_id))
            .await
            .unwrap_err(),
    );
}

#[tokio::test]
async fn ac_1271_run_authorization_never_crosses_actor_current_workspace() {
    let service = OrchestrationRuntimeService::for_tests();
    let actor_user_id = Uuid::now_v7();
    let foreign = service
        .seed_application_in_workspace_for_tests(Uuid::now_v7(), actor_user_id, "Foreign workspace")
        .await;

    let error = service
        .cancel_flow_run(CancelFlowRunCommand {
            actor_user_id,
            application_id: foreign.id,
            flow_run_id: Uuid::now_v7(),
        })
        .await
        .expect_err("run grant must not cross actor workspace");

    assert!(matches!(
        error.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::NotFound("application"))
    ));
}

#[tokio::test]
async fn ac_1271_root_bypasses_run_policy_but_remains_in_current_workspace() {
    let workspace_id = Uuid::now_v7();
    let root_user_id = Uuid::now_v7();
    let service = OrchestrationRuntimeService::for_tests_as_root_in_workspace(workspace_id);
    let local = service
        .seed_application_in_workspace_for_tests(workspace_id, root_user_id, "Root local")
        .await;
    service.replace_application_console_policies_for_tests(Vec::new());

    let local_error = service
        .cancel_flow_run(CancelFlowRunCommand {
            actor_user_id: root_user_id,
            application_id: local.id,
            flow_run_id: Uuid::now_v7(),
        })
        .await
        .expect_err("root reaches the run state check without a role policy");
    assert!(local_error.to_string().contains("flow run not found"));

    let foreign = service
        .seed_application_in_workspace_for_tests(Uuid::now_v7(), root_user_id, "Root foreign")
        .await;
    let foreign_error = service
        .cancel_flow_run(CancelFlowRunCommand {
            actor_user_id: root_user_id,
            application_id: foreign.id,
            flow_run_id: Uuid::now_v7(),
        })
        .await
        .expect_err("root must not cross current workspace");
    assert!(matches!(
        foreign_error.downcast_ref::<ControlPlaneError>(),
        Some(ControlPlaneError::NotFound("application"))
    ));
}
