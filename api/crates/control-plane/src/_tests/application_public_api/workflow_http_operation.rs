use super::*;

#[tokio::test]
async fn workflow_http_operation_runs_with_authenticated_user_api_key_principal() {
    let harness = ApplicationPublicApiTestHarness::new_with_console_policies(vec![
        application_console_policy(vec![
            application_simple_operation("publish_application_api", true),
            application_row_operation("get_application", domain::ConsoleOperationRowScope::Own),
        ]),
    ]);
    let application = harness.seed_workflow_application(actor_user_id(), "Ticket Workflow");
    let repository = harness.repository();
    let mapping = ApplicationApiMappingConfig {
        input: ApplicationApiMappingInput {
            query_target: "node-start.query".into(),
            model_target: None,
            inputs_target: None,
            history_target: None,
            attachments_target: None,
        },
        output: ApplicationApiMappingOutput::default(),
        extension: Some(WorkflowExtensionApiConfig {
            invoke_role_codes: Vec::new(),
            slug: "open-ticket".into(),
            method: WorkflowExtensionHttpMethod::Post,
            response_mode: WorkflowExtensionResponseMode::Async,
        }),
    };
    ApplicationPublicationService::new(repository.clone())
        .publish_active_version(PublishApplicationCommand {
            actor_user_id: actor_user_id(),
            application_id: application.id,
            mapping,
            api_enabled: true,
        })
        .await
        .unwrap();

    harness.set_application_policies(vec![(
        application_console_policy(vec![application_simple_operation(
            "invoke_workflow_extension",
            true,
        )]),
        domain::RoleApplicationScope::new(
            [(
                domain::ApplicationKind::WorkflowExtension,
                domain::RoleApplicationKindScope::OwnPlusAllowlist(Default::default()),
            )]
            .into(),
        ),
    )]);
    WorkflowExtensionRunService::new(repository.clone())
        .authorize_operation(
            &domain::ActorContext::scoped(
                actor_user_id(),
                application.workspace_id,
                "member",
                Vec::new(),
            ),
            WorkflowExtensionHttpMethod::Post,
            "open-ticket",
        )
        .await
        .expect("invoke plus own_plus_allowlist(empty) admits the owner");

    let forbidden = WorkflowExtensionRunService::new(repository.clone())
        .create_run(CreateWorkflowExtensionRunCommand {
            actor: domain::ActorContext {
                console_policy_fingerprint: None,
                user_id: other_user_id(),
                tenant_id: Uuid::nil(),
                current_workspace_id: application.workspace_id,
                effective_display_role: "member".into(),
                is_root: false,
                permissions: std::collections::HashSet::new(),
            },
            principal: control_plane::application_public_api::workflow_extension::WorkflowHttpPrincipal::UserApiKey {
                api_key_id: Uuid::now_v7(),
            },
            request_path: "open-ticket".into(),
            method: WorkflowExtensionHttpMethod::Post,
            parameters: WorkflowExtensionRequestParameters::default(),
        })
        .await
        .unwrap_err();
    assert!(matches!(
        forbidden,
        control_plane::application_public_api::workflow_extension::WorkflowExtensionRunError::Forbidden
    ));

    let api_key_id = Uuid::now_v7();
    let run = WorkflowExtensionRunService::new(repository.clone())
        .create_run(CreateWorkflowExtensionRunCommand {
            actor: domain::ActorContext::root(actor_user_id(), application.workspace_id, "root"),
            principal: control_plane::application_public_api::workflow_extension::WorkflowHttpPrincipal::UserApiKey {
                api_key_id,
            },
            request_path: "open-ticket".into(),
            method: WorkflowExtensionHttpMethod::Post,
            parameters: WorkflowExtensionRequestParameters::default(),
        })
        .await
        .unwrap();
    let stored = repository
        .get_flow_run(application.id, run.id)
        .await
        .unwrap()
        .unwrap();

    assert_eq!(run.status, domain::FlowRunStatus::Queued);
    assert_eq!(
        stored.input_payload["node-workflow-start"],
        serde_json::json!({})
    );
    assert_eq!(
        stored.input_payload["trigger"],
        serde_json::json!({ "type": "extension" })
    );
    let expected_trace = format!(
        "workflow-http:published_workflow_operation:{}",
        application.id
    );
    assert_eq!(
        stored.external_trace_id.as_deref(),
        Some(expected_trace.as_str())
    );
    assert_eq!(stored.compatibility_mode, None);
    assert_eq!(run.api_key_id, Some(api_key_id));
}

#[tokio::test]
async fn workflow_extension_invocation_intersects_the_dedicated_operation_with_its_own_kind() {
    use control_plane::application_public_api::workflow_extension::WorkflowExtensionRunError;
    use domain::{ConsoleOperationRowScope::ScopeAll, RoleApplicationScope};

    let harness = ApplicationPublicApiTestHarness::new();
    let app = harness.seed_workflow_application(other_user_id(), "Role-granted workflow");
    let mut mapping = workflow_extension_mapping("role-access");
    mapping.extension.as_mut().unwrap().invoke_role_codes = vec!["operator".into()];
    ApplicationPublicationService::new(harness.repository())
        .publish_active_version(PublishApplicationCommand {
            actor_user_id: root_user_id(),
            application_id: app.id,
            mapping,
            api_enabled: true,
        })
        .await
        .unwrap();
    let get_policy =
        application_console_policy(vec![application_row_operation("get_application", ScopeAll)]);
    let service = WorkflowExtensionRunService::new(harness.repository());
    let invoke = |actor| {
        let service = &service;
        async move {
            service
                .authorize_operation(&actor, WorkflowExtensionHttpMethod::Post, "role-access")
                .await
        }
    };
    let actor = |workspace, role: &str| {
        domain::ActorContext::scoped(actor_user_id(), workspace, role, Vec::new())
    };
    use domain::{ApplicationKind::WorkflowExtension, RoleApplicationKindScope as Rule};
    let invoke_policy = application_console_policy(vec![application_simple_operation(
        "invoke_workflow_extension",
        true,
    )]);
    let scoped = |rule| RoleApplicationScope::new([(WorkflowExtension, rule)].into());
    for (policy, rule, allowed) in [
        (get_policy, Rule::Allowlist([app.id].into()), false),
        (
            invoke_policy.clone(),
            Rule::Allowlist(Default::default()),
            false,
        ),
        (
            invoke_policy.clone(),
            Rule::OwnPlusAllowlist(Default::default()),
            false,
        ),
        (
            invoke_policy.clone(),
            Rule::OwnPlusAllowlist([app.id].into()),
            true,
        ),
        (invoke_policy, Rule::Allowlist([app.id].into()), true),
    ] {
        harness.set_application_policies(vec![(policy, scoped(rule))]);
        for role in ["operator", "unlisted"] {
            let result = invoke(actor(app.workspace_id, role)).await;
            if allowed {
                result.unwrap();
            } else {
                assert!(matches!(result, Err(WorkflowExtensionRunError::Forbidden)));
            }
        }
    }
    invoke(domain::ActorContext::root(
        root_user_id(),
        app.workspace_id,
        "root",
    ))
    .await
    .unwrap();
    assert!(matches!(
        invoke(actor(Uuid::now_v7(), "operator")).await,
        Err(WorkflowExtensionRunError::Forbidden)
    ));
}

async fn frozen_operation_fixture() -> (ApplicationPublicApiTestHarness, domain::ApplicationRecord)
{
    let harness = ApplicationPublicApiTestHarness::new();
    let application = harness.seed_workflow_application(actor_user_id(), "Frozen HTTP workflow");
    ApplicationPublicationService::new(harness.repository())
        .publish_active_version(PublishApplicationCommand {
            actor_user_id: actor_user_id(),
            application_id: application.id,
            mapping: workflow_extension_mapping("frozen-http"),
            api_enabled: true,
        })
        .await
        .unwrap();
    (harness, application)
}
#[tokio::test]
async fn workflow_preparation_freezes_actual_publication_even_when_same_row_is_republished() {
    use control_plane::application_public_api::workflow_extension::WorkflowHttpPrincipal;
    let (harness, application) = frozen_operation_fixture().await;
    let repository = harness.repository();
    let service = WorkflowExtensionRunService::new(repository.clone());
    let actor = domain::ActorContext::root(actor_user_id(), application.workspace_id, "root");
    let authorized = service
        .authorize_operation(&actor, WorkflowExtensionHttpMethod::Post, "frozen-http")
        .await
        .unwrap();
    let original_id = authorized.operation().publication_version_id;
    let original_generation = authorized.generation().to_string();
    let original_plan = authorized.operation().publication.compiled_plan_id;
    let prepared = service
        .prepare_authorized_run(
            authorized,
            WorkflowHttpPrincipal::User,
            &WorkflowExtensionRequestParameters::default(),
            "frozen-http",
        )
        .unwrap();
    repository.set_active_publication_document_snapshot(application.id,serde_json::json!({"graph":{"nodes":[{"id":"replacement-start","type":"workflow_start","config":{"input_fields":[{"key":"new_required","source":"body","valueType":"string","required":true}]}},{"id":"end","type":"workflow_end","outputs":[]}]}}));
    let replacement = service
        .authorize_operation(&actor, WorkflowExtensionHttpMethod::Post, "frozen-http")
        .await
        .unwrap();
    assert_eq!(
        replacement.operation().publication_version_id,
        original_id,
        "publication row UUID is not a generation"
    );
    assert_ne!(replacement.generation(), original_generation);
    assert!(service
        .prepare_authorized_run(
            replacement,
            WorkflowHttpPrincipal::User,
            &WorkflowExtensionRequestParameters::default(),
            "frozen-http"
        )
        .is_err());
    let run = service.create_prepared_run(prepared).await.unwrap();
    let stored = repository
        .get_flow_run(application.id, run.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.publication_version_id, Some(original_id));
    assert_eq!(stored.compiled_plan_id, Some(original_plan));
    assert!(stored.input_payload.get("replacement-start").is_none());
    assert_eq!(
        stored.input_payload["node-workflow-start"],
        serde_json::json!({})
    );
}
#[tokio::test]
async fn withdraw_blocks_new_authorization_without_replacing_an_already_prepared_target() {
    use control_plane::application_public_api::workflow_extension::{
        WorkflowExtensionRunError, WorkflowHttpPrincipal,
    };
    let (harness, application) = frozen_operation_fixture().await;
    let repository = harness.repository();
    let service = WorkflowExtensionRunService::new(repository.clone());
    let actor = domain::ActorContext::root(actor_user_id(), application.workspace_id, "root");
    let authorized = service
        .authorize_operation_id(
            &actor,
            &format!("published_workflow_operation:{}", application.id),
        )
        .await
        .unwrap();
    let prepared = service
        .prepare_authorized_run(
            authorized,
            WorkflowHttpPrincipal::User,
            &WorkflowExtensionRequestParameters::default(),
            "frozen-http",
        )
        .unwrap();
    ApplicationPublicationService::new(repository.clone())
        .set_api_enabled(SetApplicationApiEnabledCommand {
            actor_user_id: actor_user_id(),
            application_id: application.id,
            api_enabled: false,
        })
        .await
        .unwrap();
    assert!(matches!(
        service
            .authorize_operation(&actor, WorkflowExtensionHttpMethod::Post, "frozen-http")
            .await,
        Err(WorkflowExtensionRunError::ExtensionNotFound)
    ));
    assert!(service.create_prepared_run(prepared).await.is_ok());
}
#[tokio::test]
async fn authorized_workflow_input_uses_resolved_path_coercions_and_declared_values_only() {
    use control_plane::application_public_api::workflow_extension::WorkflowHttpPrincipal;
    let (harness, application) = frozen_operation_fixture().await;
    let repository = harness.repository();
    repository.set_active_publication_document_snapshot(application.id,serde_json::json!({"graph":{"nodes":[{"id":"start","type":"workflow_start","config":{"input_fields":[{"key":"count","source":"query","valueType":"number","required":true},{"key":"enabled","source":"query","valueType":"boolean","defaultValue":true}]}},{"id":"end","type":"workflow_end","outputs":[]}]}}));
    let service = WorkflowExtensionRunService::new(repository.clone());
    let actor = domain::ActorContext::root(actor_user_id(), application.workspace_id, "root");
    let authorized = service
        .authorize_operation(&actor, WorkflowExtensionHttpMethod::Post, "frozen-http")
        .await
        .unwrap();
    let mut parameters = WorkflowExtensionRequestParameters {
        query: serde_json::from_value(
            serde_json::json!({"count":"7","credential-sentinel":"must-not-project"}),
        )
        .unwrap(),
        ..Default::default()
    };
    parameters
        .path
        .insert("injected".into(), serde_json::json!("other-target"));
    let prepared = service
        .prepare_authorized_run(
            authorized,
            WorkflowHttpPrincipal::User,
            &parameters,
            "frozen-http",
        )
        .unwrap();
    let expected = serde_json::json!({"start":{"count":7.0,"enabled":true}});
    assert_eq!(prepared.node_input_payload(), &expected);
    let run = service.create_prepared_run(prepared).await.unwrap();
    let stored = repository
        .get_flow_run(application.id, run.id)
        .await
        .unwrap()
        .unwrap();
    assert_eq!(stored.input_payload["start"], expected["start"]);
    assert!(!stored
        .input_payload
        .to_string()
        .contains("credential-sentinel"));
}
#[tokio::test]
async fn workflow_operation_proof_rejects_cross_workspace_even_for_root() {
    use control_plane::application_public_api::workflow_extension::WorkflowExtensionRunError;
    let (harness, application) = frozen_operation_fixture().await;
    let service = WorkflowExtensionRunService::new(harness.repository());
    let actor = domain::ActorContext::root(actor_user_id(), Uuid::now_v7(), "root");
    assert!(matches!(
        service
            .authorize_operation_id(
                &actor,
                &format!("published_workflow_operation:{}", application.id)
            )
            .await,
        Err(WorkflowExtensionRunError::Forbidden)
    ));
}
