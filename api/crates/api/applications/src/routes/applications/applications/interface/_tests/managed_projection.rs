use interface_runtime::BindingId;

use super::*;

struct UnavailableApplicationsPort;

impl ConsoleInterfacePort<ApplicationsInput, ApplicationsOutput> for UnavailableApplicationsPort {
    fn execute<'a>(
        &'a self,
        _principal: &'a UserPrincipal,
        _input: ApplicationsInput,
    ) -> ConsoleInterfaceFuture<'a, ApplicationsOutput> {
        Box::pin(async {
            Err(ConsoleInterfaceTargetError(
                anyhow::anyhow!("applications fixture unavailable").into(),
            ))
        })
    }
}

#[test]
fn deletion_controls_project_the_persisted_status_without_reactivating_the_application() {
    for (input, variant, lifecycle_state) in [
        (
            ApplicationsInput::StopDeletion {
                application_id: Uuid::nil(),
            },
            "StopDeletion",
            "delete_paused",
        ),
        (
            ApplicationsInput::ResumeDeletion {
                application_id: Uuid::nil(),
            },
            "ResumeDeletion",
            "deleting",
        ),
    ] {
        assert_eq!(
            input.project_for_managed_hook().unwrap()["variant"],
            variant
        );
        let status = super::super::ApplicationDeletionStatusResponse {
            lifecycle_state: lifecycle_state.into(),
            deletion_total_units: 41,
            deletion_completed_units: 17,
        };
        let payload = serde_json::json!({"lifecycle_state":lifecycle_state,"deletion_total_units":41,"deletion_completed_units":17});
        assert_eq!(serde_json::json!(&status), payload);
        let output = ApplicationsOutput::DeletionStatus(status)
            .project_for_managed_hook()
            .unwrap();
        assert_eq!(output["0"], payload);
        assert!(jsonschema::validator_for(
            &ApplicationsOutput::managed_projection_schema().unwrap()
        )
        .unwrap()
        .is_valid(&output));
    }
}

#[test]
fn schedule_creation_accepts_omitted_or_empty_timezone() {
    for input in [
        serde_json::json!({"cron": "0 9 * * *"}),
        serde_json::json!({"cron": "0 9 * * *", "timezone": ""}),
    ] {
        let config = serde_json::from_value(input).unwrap();
        let parsed = parse_create_workflow_trigger_config(
            Some(domain::WorkflowTriggerType::Schedule),
            Some(config),
        )
        .unwrap();
        assert!(matches!(
            parsed,
            Some(CreateWorkflowTriggerConfig::Schedule { timezone, .. }) if timezone.is_empty()
        ));
    }
}

#[test]
fn f09a_registry_freezes_all_console_application_bindings() {
    let registry = compile_registry(Arc::new(UnavailableApplicationsPort)).unwrap();
    for declaration in DECLARATIONS {
        assert!(registry
            .binding(&BindingId::new(declaration.binding_id).unwrap())
            .is_some());
    }
    assert_eq!(registry.bindings().count(), DECLARATIONS.len());
}

#[test]
fn managed_hook_projection_validates_forty_agent_logs_and_agent_flow_applications() {
    use crate::routes::applications_group::applications::{
        ApplicationEnvironmentVariableBody, ApplicationTagResponse,
    };
    use extension_contracts::ManagedProjectionContract;

    let output_contract = ManagedProjectionContract {
        contract_id: ApplicationsOutput::CONTRACT_ID.into(),
        contract_version: ApplicationsOutput::CONTRACT_VERSION.into(),
        schema: ApplicationsOutput::managed_projection_schema().unwrap(),
    }
    .compile_for_registration()
    .unwrap();

    let applications = (0..40)
        .map(|index| ApplicationSummaryResponse {
            shared: false,
            id: Uuid::from_u128((index + 1) as u128).to_string(),
            application_type: match index % 3 {
                0 => ApplicationTypeDto::AgentLogs,
                1 => ApplicationTypeDto::AgentFlow,
                _ => ApplicationTypeDto::Workflow,
            },
            name: format!("App {index}"),
            description: format!("Description {index}"),
            icon: None,
            icon_type: None,
            icon_background: None,
            created_by: "owner".into(),
            updated_at: "2026-08-02T00:00:00Z".into(),
            tags: (0..if index == 0 { 36 } else { 2 })
                .map(|tag_idx| ApplicationTagResponse {
                    id: Uuid::from_u128((1_000 + tag_idx) as u128).to_string(),
                    name: format!("tag-{tag_idx}"),
                })
                .collect(),
        })
        .collect();

    let projected_apps = ApplicationsOutput::Applications(applications)
        .project_for_managed_hook()
        .expect("40 applications must project bounded hook preview instead of failing");
    assert_eq!(projected_apps["0"].as_array().unwrap().len(), 32);
    assert_eq!(
        projected_apps["0"][0]["application_type"],
        serde_json::json!({"variant": "AgentLogs"})
    );
    assert_eq!(
        projected_apps["0"][1]["application_type"],
        serde_json::json!({"variant": "AgentFlow"})
    );
    assert_eq!(projected_apps["0"][0]["tags"].as_array().unwrap().len(), 32);
    output_contract.validate(&projected_apps).unwrap();

    let projected_catalog = ApplicationsOutput::Catalog(ApplicationCatalogResponse {
        kinds: application_kind_catalog(&domain::CatalogLocale::source()),
        collectors: Vec::new(),
        types: vec![
            ApplicationTypeOptionResponse {
                value: ApplicationTypeDto::AgentFlow,
                label: "Agent Flow".into(),
            },
            ApplicationTypeOptionResponse {
                value: ApplicationTypeDto::Workflow,
                label: "Workflow".into(),
            },
            ApplicationTypeOptionResponse {
                value: ApplicationTypeDto::AgentLogs,
                label: "Agent Logs".into(),
            },
        ],
        workflow_triggers: Vec::new(),
        tags: Vec::new(),
    })
    .project_for_managed_hook()
    .unwrap();
    output_contract.validate(&projected_catalog).unwrap();

    let input_contract = ManagedProjectionContract {
        contract_id: ApplicationsInput::CONTRACT_ID.into(),
        contract_version: ApplicationsInput::CONTRACT_VERSION.into(),
        schema: ApplicationsInput::managed_projection_schema().unwrap(),
    }
    .compile_for_registration()
    .unwrap();

    let projected_env_input = ApplicationsInput::ReplaceEnvironmentVariables {
        application_id: Uuid::from_u128(1),
        body: ReplaceApplicationEnvironmentVariablesBody {
            variables: (0..40)
                .map(|idx| ApplicationEnvironmentVariableBody {
                    name: format!("VAR_{idx}"),
                    value_type: "string".into(),
                    value: serde_json::json!("v"),
                    description: String::new(),
                })
                .collect(),
        },
    }
    .project_for_managed_hook()
    .expect("40 environment variables must project bounded hook preview");
    assert_eq!(
        projected_env_input["body"]["variables"]
            .as_array()
            .unwrap()
            .len(),
        32
    );
    input_contract.validate(&projected_env_input).unwrap();
}

#[test]
fn application_kinds_cover_each_creation_pair_once() {
    let options = application_kind_catalog(&domain::CatalogLocale::new("zh_Hans").unwrap());
    assert_eq!(
        options.iter().map(|o| o.label.as_str()).collect::<Vec<_>>(),
        ["LLM 网关", "定时任务", "事件触发", "API 扩展", "日志采集"]
    );
    let english = application_kind_catalog(&domain::CatalogLocale::new("en_US").unwrap());
    assert_eq!(english[0].label, "LLM Gateway");
    assert_eq!(english[0].value.as_str(), "agent_flow");
    assert_eq!(options[0].value.as_str(), "agent_flow");
    assert_eq!(options[4].value.as_str(), "agent_logs");
    let mut kinds = options.iter().map(|o| o.value).collect::<Vec<_>>();
    kinds.sort();
    assert_eq!(kinds, domain::ApplicationKind::ALL);
    for o in options {
        assert_eq!(
            serde_json::to_value(o.application_type).unwrap(),
            o.value.application_type().as_str()
        );
        assert_eq!(
            o.workflow_trigger_type
                .map(|t| serde_json::to_value(t).unwrap()),
            o.value
                .workflow_trigger_type()
                .map(|t| serde_json::json!(t.as_str()))
        );
    }
}
