use super::*;
use std::{
    collections::VecDeque,
    sync::{Arc, Mutex},
};

#[derive(Clone, Default)]
pub(crate) struct InMemoryProviderRuntime {
    capability_output: Option<CapabilityExecutionOutput>,
    invoke_delay: Option<std::time::Duration>,
    provider_events: Option<Vec<ProviderStreamEvent>>,
    provider_result: Option<ProviderInvocationResult>,
    provider_results: Option<Arc<Mutex<VecDeque<ProviderInvocationResult>>>>,
    provider_outputs: Option<Arc<Mutex<VecDeque<crate::ports::ProviderRuntimeInvocationOutput>>>>,
    live_events_then_error: Option<Vec<ProviderStreamEvent>>,
    fail_before_token_models: Vec<String>,
    captured_inputs: Option<Arc<Mutex<Vec<ProviderInvocationInput>>>>,
    count_tokens_fixture: Option<Arc<Mutex<CountTokensFixture>>>,
    before_invocation_return: Option<Arc<dyn Fn() + Send + Sync>>,
}

type CountTokensMeasurement = dyn Fn(&ProviderInvocationInput) -> u64 + Send + Sync;

struct CountTokensFixture {
    measure: Option<Arc<CountTokensMeasurement>>,
    results: VecDeque<plugin_framework::provider_contract::ProviderCountTokensResult>,
    captured: Arc<Mutex<Vec<ProviderInvocationInput>>>,
}

impl InMemoryProviderRuntime {
    /// Script upstream counts without reproducing any host admission policy.
    pub(crate) fn with_count_tokens_results(
        mut self,
        results: Vec<plugin_framework::provider_contract::ProviderCountTokensResult>,
    ) -> (Self, Arc<Mutex<Vec<ProviderInvocationInput>>>) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        self.count_tokens_fixture = Some(Arc::new(Mutex::new(CountTokensFixture {
            measure: None,
            results: results.into(),
            captured: captured.clone(),
        })));
        (self, captured)
    }

    /// Controlled provider token semantics derived from each actual request.
    pub(crate) fn with_count_tokens_measurement(
        mut self,
        measure: impl Fn(&ProviderInvocationInput) -> u64 + Send + Sync + 'static,
    ) -> (Self, Arc<Mutex<Vec<ProviderInvocationInput>>>) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        self.count_tokens_fixture = Some(Arc::new(Mutex::new(CountTokensFixture {
            measure: Some(Arc::new(measure)),
            results: VecDeque::new(),
            captured: captured.clone(),
        })));
        (self, captured)
    }

    pub(crate) fn before_invocation_return(
        mut self,
        hook: impl Fn() + Send + Sync + 'static,
    ) -> Self {
        self.before_invocation_return = Some(Arc::new(hook));
        self
    }

    pub(crate) fn with_capability_output(capability_output: CapabilityExecutionOutput) -> Self {
        Self {
            capability_output: Some(capability_output),
            ..Self::default()
        }
    }

    pub(crate) fn with_invoke_delay(invoke_delay: std::time::Duration) -> Self {
        Self {
            capability_output: None,
            invoke_delay: Some(invoke_delay),
            provider_events: None,
            provider_result: None,
            provider_results: None,
            provider_outputs: None,
            live_events_then_error: None,
            fail_before_token_models: Vec::new(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn with_provider_events(provider_events: Vec<ProviderStreamEvent>) -> Self {
        Self {
            capability_output: None,
            invoke_delay: None,
            provider_events: Some(provider_events),
            provider_result: None,
            provider_results: None,
            provider_outputs: None,
            live_events_then_error: None,
            fail_before_token_models: Vec::new(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn with_provider_result(provider_result: ProviderInvocationResult) -> Self {
        Self {
            capability_output: None,
            invoke_delay: None,
            provider_events: None,
            provider_result: Some(provider_result),
            provider_results: None,
            provider_outputs: None,
            live_events_then_error: None,
            fail_before_token_models: Vec::new(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn with_provider_events_and_result(
        provider_events: Vec<ProviderStreamEvent>,
        provider_result: ProviderInvocationResult,
    ) -> Self {
        Self {
            capability_output: None,
            invoke_delay: None,
            provider_events: Some(provider_events),
            provider_result: Some(provider_result),
            provider_results: None,
            provider_outputs: None,
            live_events_then_error: None,
            fail_before_token_models: Vec::new(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn with_provider_results(provider_results: Vec<ProviderInvocationResult>) -> Self {
        Self {
            capability_output: None,
            invoke_delay: None,
            provider_events: None,
            provider_result: None,
            provider_results: Some(Arc::new(Mutex::new(provider_results.into()))),
            provider_outputs: None,
            live_events_then_error: None,
            fail_before_token_models: Vec::new(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn with_provider_outputs(
        provider_outputs: Vec<crate::ports::ProviderRuntimeInvocationOutput>,
    ) -> Self {
        Self {
            capability_output: None,
            invoke_delay: None,
            provider_events: None,
            provider_result: None,
            provider_results: None,
            provider_outputs: Some(Arc::new(Mutex::new(provider_outputs.into()))),
            live_events_then_error: None,
            fail_before_token_models: Vec::new(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn with_live_events_then_error(live_events: Vec<ProviderStreamEvent>) -> Self {
        Self {
            capability_output: None,
            invoke_delay: None,
            provider_events: None,
            provider_result: None,
            provider_results: None,
            provider_outputs: None,
            live_events_then_error: Some(live_events),
            fail_before_token_models: Vec::new(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn with_fail_before_token_models(models: Vec<&str>) -> Self {
        Self {
            capability_output: None,
            invoke_delay: None,
            provider_events: None,
            provider_result: None,
            provider_results: None,
            provider_outputs: None,
            live_events_then_error: None,
            fail_before_token_models: models.into_iter().map(str::to_string).collect(),
            captured_inputs: None,
            count_tokens_fixture: None,
            before_invocation_return: None,
        }
    }

    pub(crate) fn capturing_invocations(
        mut self,
    ) -> (Self, Arc<Mutex<Vec<ProviderInvocationInput>>>) {
        let captured = Arc::new(Mutex::new(Vec::new()));
        self.captured_inputs = Some(captured.clone());
        (self, captured)
    }

    pub(crate) fn with_invocation_capture() -> (Self, Arc<Mutex<Vec<ProviderInvocationInput>>>) {
        let captured_inputs = Arc::new(Mutex::new(Vec::new()));
        (
            Self {
                captured_inputs: Some(captured_inputs.clone()),
                ..Self::default()
            },
            captured_inputs,
        )
    }
}

fn events_for_result(result: &ProviderInvocationResult) -> Vec<ProviderStreamEvent> {
    let mut events = Vec::new();
    if let Some(content) = result
        .final_content
        .as_ref()
        .filter(|content| !content.is_empty())
    {
        events.push(ProviderStreamEvent::TextDelta {
            delta: content.clone(),
        });
    }
    events.extend(
        result
            .tool_calls
            .iter()
            .cloned()
            .map(|call| ProviderStreamEvent::ToolCallCommit { call }),
    );
    events.extend(
        result
            .mcp_calls
            .iter()
            .cloned()
            .map(|call| ProviderStreamEvent::McpCallCommit { call }),
    );
    events.push(ProviderStreamEvent::UsageSnapshot {
        usage: result.usage.clone(),
    });
    if let Some(reason) = &result.finish_reason {
        events.push(ProviderStreamEvent::Finish {
            reason: reason.clone(),
        });
    }
    events
}

#[async_trait]
impl ProviderRuntimePort for InMemoryProviderRuntime {
    async fn reconcile_provider_worker_demand(
        &self,
        _installation: &domain::PluginInstallationRecord,
        _revision: u64,
        _selectable: Option<bool>,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    async fn ensure_loaded(
        &self,
        _installation: &domain::LocalPluginInstallationRecord,
    ) -> Result<Option<domain::LoadedRuntimeArtifactIdentity>> {
        Ok(None)
    }

    async fn validate_provider(
        &self,
        _installation: &domain::LocalPluginInstallationRecord,
        _provider_config: Value,
    ) -> Result<Value> {
        Ok(json!({ "ok": true }))
    }

    async fn list_models(
        &self,
        _installation: &domain::LocalPluginInstallationRecord,
        _provider_config: Value,
    ) -> Result<Vec<plugin_framework::provider_contract::ProviderModelDescriptor>> {
        Ok(vec![])
    }

    async fn count_tokens(
        &self,
        _installation: &domain::LocalPluginInstallationRecord,
        input: plugin_framework::provider_contract::ProviderCountTokensInput,
    ) -> Result<plugin_framework::provider_contract::ProviderCountTokensResult> {
        let Some(fixture) = &self.count_tokens_fixture else {
            anyhow::bail!("provider CountTokens is not implemented by this runtime");
        };
        let mut fixture = fixture.lock().expect("count fixture mutex poisoned");
        let measured = fixture
            .measure
            .as_ref()
            .map(|measure| measure(input.as_invocation()));
        fixture
            .captured
            .lock()
            .expect("count capture mutex poisoned")
            .push(input.into_invocation());
        if let Some(input_tokens) = measured {
            return Ok(
                plugin_framework::provider_contract::ProviderCountTokensResult {
                    input_tokens,
                    ..Default::default()
                },
            );
        }
        fixture.results.pop_front().ok_or_else(|| {
            anyhow::anyhow!("scripted CountTokens results exhausted; use host fallback")
        })
    }

    async fn invoke_stream(
        &self,
        _installation: &domain::LocalPluginInstallationRecord,
        input: ProviderInvocationInput,
    ) -> Result<crate::ports::ProviderRuntimeInvocationOutput> {
        if let Some(captured_inputs) = &self.captured_inputs {
            captured_inputs
                .lock()
                .expect("provider input capture mutex should not be poisoned")
                .push(input.clone());
        }
        if self
            .fail_before_token_models
            .iter()
            .any(|model| model == &input.model)
        {
            // This failover fixture models a known upstream rejection, not an
            // unacknowledged invocation whose outcome cannot be established.
            let error = plugin_framework::provider_contract::ProviderRuntimeError::new(
                plugin_framework::provider_contract::ProviderRuntimeErrorKind::ProviderUpstreamError,
                "provider unavailable before first token",
            ).with_provider_details(json!({"status": 502}));
            return Err(plugin_framework::PluginFrameworkError::runtime(error).into());
        }
        if let Some(delay) = self.invoke_delay {
            tokio::time::sleep(delay).await;
        }
        if let Some(hook) = &self.before_invocation_return {
            hook();
        }

        if let Some(mut output) = self
            .provider_outputs
            .as_ref()
            .and_then(|provider_outputs| provider_outputs.lock().ok()?.pop_front())
        {
            if let Some(failure) = output
                .result
                .provider_metadata
                .get("__fixture_recovery_failure")
            {
                let directive: plugin_framework::provider_contract::ProviderRecoveryDirective =
                    serde_json::from_value(input.run_context["provider_recovery"].clone())?;
                let mut receipt = failure.clone();
                receipt["transport_epoch"] = serde_json::to_value(directive.transport_epoch)?;
                let error_kind = if output.result.provider_metadata["__fixture_auth_failure"]
                    == true
                {
                    plugin_framework::provider_contract::ProviderRuntimeErrorKind::AuthFailed
                } else {
                    plugin_framework::provider_contract::ProviderRuntimeErrorKind::ProviderTransportUnavailable
                };
                let error = plugin_framework::provider_contract::ProviderRuntimeError::new(
                    error_kind,
                    "scripted continuation owner unavailable",
                )
                .with_provider_details(json!({"1flowbase_provider_recovery":receipt.clone()}));
                if output.result.provider_metadata["__fixture_recovery_streamed"] == true {
                    output.events.push(ProviderStreamEvent::Error { error });
                    output
                        .result
                        .set_recovery_receipt(serde_json::from_value(receipt)?)
                        .map_err(anyhow::Error::msg)?;
                    return Ok(output);
                }
                return Err(plugin_framework::PluginFrameworkError::runtime(error).into());
            }
            return Ok(output);
        }

        let prompt = input
            .messages
            .first()
            .map(|message| message.content.clone())
            .unwrap_or_default();
        let default_result = plugin_framework::provider_contract::ProviderInvocationResult {
            final_content: Some(format!("echo:{}:{}", input.model, prompt)),
            usage: plugin_framework::provider_contract::ProviderUsage {
                input_tokens: Some(5),
                output_tokens: Some(7),
                total_tokens: Some(12),
                ..plugin_framework::provider_contract::ProviderUsage::default()
            },
            finish_reason: Some(plugin_framework::provider_contract::ProviderFinishReason::Stop),
            ..plugin_framework::provider_contract::ProviderInvocationResult::default()
        };
        let queued_result = self
            .provider_results
            .as_ref()
            .and_then(|provider_results| provider_results.lock().ok()?.pop_front());

        let mut result = queued_result
            .or_else(|| self.provider_result.clone())
            .unwrap_or(default_result);
        if !result.provider_metadata.is_object() {
            result.provider_metadata = json!({});
        }
        let events = self
            .provider_events
            .clone()
            .unwrap_or_else(|| events_for_result(&result));

        Ok(crate::ports::ProviderRuntimeInvocationOutput { events, result })
    }

    async fn invoke_stream_with_live_events(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        input: ProviderInvocationInput,
        live_events: Option<crate::ports::ProviderLiveEventSenders>,
    ) -> Result<crate::ports::ProviderRuntimeInvocationOutput> {
        if let Some(events) = &self.live_events_then_error {
            if let Some(live_events) = live_events {
                for event in events.iter().cloned() {
                    let sender = if matches!(event, ProviderStreamEvent::NativeEvent { .. }) {
                        &live_events.diagnostic
                    } else {
                        &live_events.required
                    };
                    sender.send(event).await.unwrap();
                }
            }
            anyhow::bail!("provider failed after live events");
        }
        let output = self.invoke_stream(installation, input).await?;
        if let Some(live_events) = live_events {
            for event in output.events.iter().cloned() {
                let sender = if matches!(event, ProviderStreamEvent::NativeEvent { .. }) {
                    &live_events.diagnostic
                } else {
                    &live_events.required
                };
                sender.send(event).await.unwrap();
            }
        }
        Ok(output)
    }
}

#[async_trait]
impl CapabilityPluginRuntimePort for InMemoryProviderRuntime {
    async fn validate_config(&self, input: ValidateCapabilityConfigInput) -> Result<Value> {
        Ok(json!({
            "installation_id": input.installation.id,
            "plugin_id": input.installation.plugin_id,
            "contribution_code": input.contribution_code,
            "config_payload": input.config_payload,
        }))
    }

    async fn resolve_dynamic_options(&self, input: ResolveCapabilityOptionsInput) -> Result<Value> {
        Ok(json!({
            "installation_id": input.installation.id,
            "plugin_id": input.installation.plugin_id,
            "contribution_code": input.contribution_code,
            "config_payload": input.config_payload,
        }))
    }

    async fn resolve_output_schema(
        &self,
        input: ResolveCapabilityOutputSchemaInput,
    ) -> Result<Value> {
        Ok(json!({
            "installation_id": input.installation.id,
            "plugin_id": input.installation.plugin_id,
            "contribution_code": input.contribution_code,
            "config_payload": input.config_payload,
        }))
    }

    async fn execute_node(
        &self,
        input: ExecuteCapabilityNodeInput,
    ) -> Result<CapabilityExecutionOutput> {
        if let Some(output) = &self.capability_output {
            return Ok(output.clone());
        }
        let answer = input
            .input_payload
            .get("query")
            .cloned()
            .unwrap_or(Value::Null);
        Ok(CapabilityExecutionOutput {
            output_payload: json!({
                "answer": answer,
            }),
            granted_credit_permissions: Default::default(),
        })
    }
}
