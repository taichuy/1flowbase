use super::*;
use crate::capability_plugin_runtime::CapabilityExecutionOutput;

fn credit_command_runtime(
    installation_id: Uuid,
) -> orchestration_runtime::compiled_plan::CompiledPluginRuntime {
    orchestration_runtime::compiled_plan::CompiledPluginRuntime {
        installation_id,
        plugin_unique_identifier: "fixture_capability".to_string(),
        package_id: "fixture_capability@0.1.0".to_string(),
        plugin_id: "fixture_capability@0.1.0".to_string(),
        plugin_version: "0.1.0".to_string(),
        contribution_code: "fixture_action".to_string(),
        node_shell: "action".to_string(),
        schema_version: "1flowbase.node-contribution/v2".to_string(),
        contribution_checksum: "sha256:contribution".to_string(),
        compiled_contribution_hash: "sha256:compiled".to_string(),
        output_schema_snapshot: Vec::new(),
        side_effect_policy: "external_write".to_string(),
    }
}

fn credit_command_invoker(
    repository: test_support::InMemoryOrchestrationRuntimeRepository,
    output: CapabilityExecutionOutput,
) -> RuntimeProviderInvoker<
    test_support::InMemoryOrchestrationRuntimeRepository,
    test_support::InMemoryProviderRuntime,
> {
    RuntimeProviderInvoker {
        response_round_id: None,
        native_user_messages_digest: None,
        native_history: None,
        repository,
        runtime: test_support::InMemoryProviderRuntime::with_capability_output(output),
        workspace_id: Uuid::nil(),
        provider_secret_master_key: "test-master-key".to_string(),
        live_provider_events: None,
        runtime_event_stream: None,
        flow_run_id: None,
        active_node_id: None,
        active_node_run_id: None,
        api_node_id: Some("local:test".to_string()),
        provider_install_root: Some(std::env::temp_dir()),
        provider_session_scope: None,
        flow_execution_context: None,
        answer_presentation: None,
        transport_connection_scope_override: None,
        observation_context: None,
        provider_transport_payload: None,
        provider_transport_store: None,
        provider_continuation: None,
        model_pricing_cache_store: None,
    }
}

#[tokio::test]
async fn capability_payload_cannot_issue_credit_commands_even_for_verified_plugins() {
    let repository = test_support::InMemoryOrchestrationRuntimeRepository::with_permissions(vec![]);
    let installation_id = repository.verify_fixture_capability();
    let payload = json!({"_1flowbase_credit_command": {"command": "grant"}});
    let output = CapabilityExecutionOutput {
        output_payload: payload.clone(),
    };
    let invoker = credit_command_invoker(repository.clone(), output);
    let runtime = credit_command_runtime(installation_id);

    let first = orchestration_runtime::execution_engine::CapabilityInvoker::invoke_capability_node(
        &invoker,
        &runtime,
        json!({}),
        json!({}),
    )
    .await
    .unwrap();
    assert_eq!(first.output_payload, payload);
    assert!(repository.plugin_credit_rejections().is_empty());
}
