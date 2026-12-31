use super::*;
use extension_contracts::provider_contract::ProtocolContextEnvelope;

pub(super) fn explicit_chat_tool_policy(pool: &Map<String, Value>) -> Option<&Value> {
    pool.get(extension_contracts::provider_contract::NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY)
        .filter(|policy| policy["chat_tool_policy"] == true)
}

#[derive(Clone)]
pub(super) struct BuiltProviderInvocation {
    pub(super) input: ProviderInvocationInput,
    pub(super) debug_context: LlmInvocationDebugContext,
}

#[derive(Debug, Clone)]
pub(super) struct LlmInvocationDebugContext {
    context_policy: Value,
    effective_system: Vec<NativePromptBlock>,
    provider_messages: Vec<Value>,
    compatibility_promotions: Vec<Value>,
    system_sources: Vec<Value>,
    previous_response_id: Option<String>,
    effective_max_output_tokens: Option<u64>,
    max_output_tokens_source: &'static str,
    context_epoch: Value,
    provider_input_pipeline_receipt:
        Option<crate::provider_input_pipeline::PipelineExecutionReceipt>,
}

#[derive(Debug, Clone, Copy)]
pub(super) struct LlmDebugInvocation<'a> {
    pub(super) messages: &'a [Value],
    pub(super) context: Option<&'a LlmInvocationDebugContext>,
}

impl LlmInvocationDebugContext {
    pub(super) fn pipeline(
        &self,
    ) -> Option<&crate::provider_input_pipeline::PipelineExecutionReceipt> {
        self.provider_input_pipeline_receipt.as_ref()
    }

    pub(super) fn record_rebuild(&mut self, input: &ProviderInvocationInput) {
        self.previous_response_id = None;
        self.replace_persisted_prompt_snapshot(input);
    }

    fn from_provider_context(
        context_policy: Value,
        previous_response_id: Option<String>,
        context: &ProviderPromptContext,
        model_parameters: &ResolvedLlmModelParameters,
        context_epoch: Value,
    ) -> Self {
        Self {
            context_policy,
            effective_system: context.system.clone(),
            provider_messages: prompt_messages_from_provider_messages(&context.messages),
            compatibility_promotions: context.compatibility_promotions.clone(),
            system_sources: context.system_sources.clone(),
            previous_response_id,
            effective_max_output_tokens: model_parameters.effective_max_output_tokens,
            max_output_tokens_source: model_parameters.max_output_tokens_source,
            context_epoch,
            provider_input_pipeline_receipt: None,
        }
    }

    pub(super) fn replace_persisted_prompt_snapshot(&mut self, input: &ProviderInvocationInput) {
        self.effective_system = input.system.clone();
        self.provider_messages = prompt_messages_from_provider_messages(&input.messages);
    }

    pub(super) fn to_payload(&self, result: Option<&ProviderInvocationResult>) -> Value {
        let mut payload = Map::new();
        payload.insert("context_policy".to_string(), self.context_policy.clone());
        payload.insert(
            "effective_system".to_string(),
            serde_json::to_value(&self.effective_system).unwrap_or(Value::Null),
        );
        payload.insert(
            "provider_messages".to_string(),
            Value::Array(self.provider_messages.clone()),
        );
        payload.insert(
            "compatibility_promotions".to_string(),
            Value::Array(self.compatibility_promotions.clone()),
        );
        payload.insert(
            "system_sources".to_string(),
            Value::Array(self.system_sources.clone()),
        );
        if let Some(previous_response_id) = &self.previous_response_id {
            payload.insert(
                "previous_response_id".to_string(),
                Value::String(previous_response_id.clone()),
            );
        }
        let effective_max_output_tokens = result
            .and_then(|result| {
                result
                    .provider_metadata
                    .get("effective_max_output_tokens")
                    .and_then(Value::as_u64)
            })
            .or(self.effective_max_output_tokens);
        payload.insert(
            "effective_max_output_tokens".to_string(),
            effective_max_output_tokens.map_or(Value::Null, Value::from),
        );
        payload.insert(
            "max_output_tokens_source".to_string(),
            Value::String(self.max_output_tokens_source.to_string()),
        );
        payload.insert("context_epoch".to_string(), self.context_epoch.clone());
        if let Some(receipt) = &self.provider_input_pipeline_receipt {
            payload.insert(
                "provider_input_pipeline".to_string(),
                serde_json::to_value(receipt).unwrap_or(Value::Null),
            );
        }
        Value::Object(payload)
    }
}

#[derive(Debug, Clone)]
pub(super) struct ProviderPromptContext {
    pub(super) system: Vec<NativePromptBlock>,
    pub(super) messages: Vec<ProviderMessage>,
    pub(super) compatibility_promotions: Vec<Value>,
    pub(super) system_sources: Vec<Value>,
}

#[derive(Debug, Clone)]
pub(super) struct SystemPromptPart {
    pub(super) blocks: Vec<NativePromptBlock>,
    pub(super) source: Value,
}

#[allow(clippy::too_many_arguments)]
pub(super) async fn build_provider_invocation<I>(
    plan: &CompiledPlan,
    node: &CompiledNode,
    runtime: &CompiledLlmRuntime,
    resolved_inputs: &Map<String, Value>,
    rendered_templates: &Map<String, Value>,
    variable_pool: &Map<String, Value>,
    runtime_context: &ExecutionRuntimeContext,
    invoker: &I,
) -> Result<BuiltProviderInvocation, Value>
where
    I: ProviderInvoker + ?Sized,
{
    validate_chat_dispatch_choice(
        plan,
        node,
        resolved_inputs,
        rendered_templates,
        variable_pool,
        runtime_context,
    )
    .map_err(|code| {
        json!({
            "error_code": code,
            "message": "tool_choice must select an available, unambiguous external tool",
        })
    })?;
    let (operation, profile) = provider_operation(runtime_context.operation());
    let previous_response_id =
        pending_llm_tool_callback_previous_response_id(node, runtime, variable_pool);
    let mut context_policy = llm_context_policy(node, runtime);
    // Only the compiled node configuration grants this permission. Routing defaults,
    // client inputs and assistant compatibility mode cannot opt a node in.
    let auto_compact = super::internal_compaction::policy_enabled(
        node.config.pointer("/context_policy/auto_compact"),
    );
    context_policy["auto_compact"] = json!(auto_compact);
    let mut provider_context = if previous_response_id.is_some() {
        let prompt_messages = pending_llm_tool_callback_delta_messages(node, variable_pool)
            .ok_or_else(|| {
                json!({
                    "error_code": "native_continuation_delta_missing",
                    "message": "native Provider continuation requires a correlated delta transcript",
                })
            })?;
        provider_context_from_prompt_messages(prompt_messages)?
    } else {
        provider_context_from_prompt_messages(binding_prompt_messages_with_context_sources(
            plan,
            node,
            rendered_templates,
            resolved_inputs,
            variable_pool,
            &context_policy,
            runtime_context,
        )?)?
    };
    project_visible_internal_llm_tool_shared_messages(
        &mut provider_context.messages,
        variable_pool,
    );
    if provider_context.system.is_empty() {
        if let Some(system) = pending_llm_tool_callback_system(node, variable_pool)? {
            provider_context.system = system;
            provider_context.system_sources.push(json!({
                "source": format!("{}.{}", node.node_id, LLM_TOOL_CALLBACK_STATE_KEY),
                "source_kind": "pending_tool_callback_transcript",
                "target": "effective_system"
            }));
        }
    }

    let trace_context = BTreeMap::from([
        ("node_id".to_string(), node.node_id.clone()),
        ("node_alias".to_string(), node.alias.clone()),
    ]);
    let model_parameters = resolve_model_parameters(plan, node, resolved_inputs, variable_pool)?;
    let mut run_context = BTreeMap::from([(
        "resolved_inputs".to_string(),
        Value::Object(resolved_inputs.clone()),
    )]);
    if let Some(recovery) = variable_pool
        .get("sys")
        .and_then(|sys| sys.get("native_inference_recovery"))
        .filter(|grant| grant.get("node_id").and_then(Value::as_str) == Some(node.node_id.as_str()))
        .filter(|grant| {
            let pending = pending_llm_tool_callback_state(variable_pool, &node.node_id);
            if grant.get("semantic_rebuild") == Some(&Value::Bool(true)) {
                pending.and_then(|state| state.get("semantic_rebuild")) == Some(&Value::Bool(true))
            } else {
                pending.is_none()
            }
        })
    {
        run_context.insert("native_inference_recovery".to_string(), recovery.clone());
        if let Some(deadline) = recovery.get("absolute_deadline_unix_ms") {
            run_context.insert("task_deadline_unix_ms".to_string(), deadline.clone());
        }
    }
    if let Some(media_tools) = visible_internal_llm_media_tool_context(node) {
        run_context.insert("visible_internal_llm_media_tools".to_string(), media_tools);
    }

    let protocol_context =
        resolve_protocol_context(node, variable_pool, runtime_context, invoker).await?;
    let context_epoch = client_context_epoch(protocol_context.as_ref())?;
    let mut debug_context = LlmInvocationDebugContext::from_provider_context(
        context_policy,
        previous_response_id.clone(),
        &provider_context,
        &model_parameters,
        context_epoch,
    );
    let mut required_capabilities = runtime_context.provider_invocation_capabilities.clone();
    let protocol_context_capability =
        extension_contracts::provider_contract::ProviderInvocationCapability::ProtocolContext;
    if protocol_context.is_some() {
        required_capabilities.insert(protocol_context_capability);
    } else {
        required_capabilities.remove(&protocol_context_capability);
    }
    if previous_response_id.is_some() {
        required_capabilities.insert(
            extension_contracts::provider_contract::ProviderInvocationCapability::NativeContinuationSupported,
        );
    }

    let mut input = ProviderInvocationInput {
        operation,
        contract_version: Default::default(),
        profile,
        provider_instance_id: runtime.provider_instance_id.clone(),
        provider_code: runtime.provider_code.clone(),
        protocol: runtime.protocol.clone(),
        model: runtime.model.clone(),
        previous_response_id,
        provider_config: Value::Null,
        messages: provider_context.messages,
        system: provider_context.system,
        request_context: runtime_context.native_model_request_context.clone(),
        required_capabilities,
        tools: provider_tools(
            plan,
            node,
            resolved_inputs,
            rendered_templates,
            variable_pool,
            runtime_context,
        ),
        mcp_bindings: Vec::new(),
        response_format: build_response_format(&node.config),
        model_parameters: model_parameters.values,
        client_protocol_envelope: protocol_context,
        native_transport: None,
        client_transport: None,
        trace_context,
        run_context,
    };
    if input.operation == ProviderWireOperation::Generate {
        inject_visible_internal_llm_tool_media_content_blocks(&mut input, variable_pool).await;
    }
    input
        .synchronize_required_capabilities()
        .map_err(|message| {
            json!({
                "error_code": "invalid_canonical_message_block",
                "message": message,
            })
        })?;

    let expected_identity = (
        input.operation,
        input.profile,
        input.provider_instance_id.clone(),
        input.provider_code.clone(),
        input.protocol.clone(),
        input.model.clone(),
    );
    let pipelined = invoker
        .pipeline_provider_input(input)
        .await
        .map_err(|error| {
            json!({
                "error_code": "provider_input_pipeline_failed",
                "message": "provider input pipeline failed closed",
                "pipeline_error": error.code,
                "pipeline_receipt": error.receipt,
            })
        })?;
    let mut input = pipelined.input;
    // Derive eligibility from the external-tool owner, never from transformed
    // run_context or supplier output. A transform may remove tools, not grant
    // progress visibility to a host/visible internal tool.
    // No argument fragment can prove compliance with the complete schema.
    let progress_names = if explicit_chat_tool_policy(variable_pool).is_some() {
        Vec::new()
    } else {
        client_tool_progress_names(
            node,
            resolved_inputs,
            rendered_templates,
            variable_pool,
            runtime_context,
        )
    };
    let effective_names = input
        .tools
        .iter()
        .flat_map(provider_tool_identities)
        .collect::<std::collections::HashSet<_>>();
    input.run_context.insert(
        CLIENT_TOOL_PROGRESS_NAMES_KEY.to_string(),
        json!(progress_names
            .into_iter()
            .filter(|name| effective_names.contains(name))
            .collect::<Vec<_>>()),
    );
    // Native history is proved against client-visible output, not every provider slot.
    // Seal the same unqualified identities used by the inline callback owner.
    input.run_context.remove(VISIBLE_INTERNAL_NAMES_KEY);
    let inline = visible_internal_llm_provider_tools(node);
    if !inline.is_empty() {
        input.run_context.insert(
            VISIBLE_INTERNAL_NAMES_KEY.to_owned(),
            json!(inline
                .iter()
                .filter_map(provider_tool_name)
                .collect::<Vec<_>>()),
        );
    }
    // Seal after the general input pipeline. Only summary_request may create the
    // internal summary marker; neither clients nor input transforms can mint it.
    input
        .run_context
        .remove(super::internal_compaction::SUMMARY_KEY);
    input.run_context.insert(
        super::internal_compaction::POLICY_KEY.to_string(),
        json!({ "enabled": auto_compact }),
    );
    let pipeline_receipt = pipelined.receipt;
    if expected_identity
        != (
            input.operation,
            input.profile,
            input.provider_instance_id.clone(),
            input.provider_code.clone(),
            input.protocol.clone(),
            input.model.clone(),
        )
    {
        return Err(json!({
            "error_code": "provider_input_pipeline_identity_mismatch",
            "message": "provider input pipeline changed provider routing identity",
            "pipeline_receipt": &pipeline_receipt,
        }));
    }
    input
        .synchronize_required_capabilities()
        .map_err(|message| {
            json!({
                "error_code": "invalid_pipelined_message_block",
                "message": message,
                "pipeline_receipt": pipeline_receipt.clone(),
            })
        })?;
    debug_context.provider_input_pipeline_receipt = pipeline_receipt;
    debug_context.effective_system = input.system.clone();
    debug_context.provider_messages = prompt_messages_from_provider_messages(&input.messages);

    Ok(BuiltProviderInvocation {
        input,
        debug_context,
    })
}

fn client_context_epoch(
    envelope: Option<&ProtocolContextEnvelope>,
) -> std::result::Result<Value, Value> {
    let Some(declaration) = envelope
        .and_then(|envelope| envelope.body.get("context_management"))
        .and_then(Value::as_object)
        .and_then(|context| context.get("one_flow_context"))
    else {
        return Ok(json!({ "declaration": "unknown" }));
    };
    let object = declaration.as_object().ok_or_else(|| {
        json!({ "error_code": "invalid_context_epoch_declaration", "message": "context_management.one_flow_context must be an object" })
    })?;
    let allowed = ["epoch", "parent_epoch", "transition", "provenance"];
    if object.keys().any(|key| !allowed.contains(&key.as_str()))
        || object.get("epoch").and_then(Value::as_u64).is_none()
        || object
            .get("parent_epoch")
            .is_some_and(|value| !value.is_null() && !value.is_u64())
        || object.get("transition").and_then(Value::as_str) != Some("compaction")
        || object
            .get("provenance")
            .is_some_and(|value| !value.is_object())
    {
        return Err(json!({
            "error_code": "invalid_context_epoch_declaration",
            "message": "context_management.one_flow_context is invalid"
        }));
    }
    Ok(json!({
        "declaration": "explicit",
        "epoch": object.get("epoch"),
        "parent_epoch": object.get("parent_epoch").cloned().unwrap_or(Value::Null),
        "transition": "compaction",
        "provenance": object.get("provenance").cloned().unwrap_or_else(|| json!({})),
    }))
}

async fn resolve_protocol_context<I>(
    node: &CompiledNode,
    variable_pool: &Map<String, Value>,
    runtime_context: &ExecutionRuntimeContext,
    invoker: &I,
) -> Result<Option<extension_contracts::provider_contract::ProtocolContextEnvelope>, Value>
where
    I: ProviderInvoker + ?Sized,
{
    let reference = node.protocol_context_reference().map_err(|error| {
        protocol_context_resolution_error(node, None, format!("invalid VariableReference: {error}"))
    })?;
    let Some(reference) = reference else {
        return Ok(None);
    };
    if reference.is_system_protocol_context() {
        return runtime_context
            .resolved_protocol_context()
            .map_err(|reason| {
                protocol_context_resolution_error(
                    node,
                    Some(reference.selector_path()),
                    reason.into(),
                )
            });
    }

    let selector = reference.selector_path();
    let value = crate::binding_runtime::lookup_selector_value(variable_pool, selector).map_err(
        |error| protocol_context_resolution_error(node, Some(selector), error.to_string()),
    )?;
    if value.is_null() {
        return Ok(None);
    }

    match crate::output_schema::validate_protocol_context_value(&value) {
        Ok(protocol_context) => Ok(Some(protocol_context)),
        Err(_) => match invoker.resolve_protocol_context_locator(&value).await {
            Ok(Some(raw_value)) => {
                crate::output_schema::validate_protocol_context_value(&raw_value)
                    .map(Some)
                    .map_err(|error| {
                        protocol_context_resolution_error(
                            node,
                            Some(selector),
                            format!(
                        "selected ephemeral value does not match ProtocolContextEnvelope: {error}"
                    ),
                        )
                    })
            }
            Ok(None) => Err(protocol_context_resolution_error(
                node,
                Some(selector),
                "selected JSON does not match ProtocolContextEnvelope".to_string(),
            )),
            Err(error) => Err(protocol_context_resolution_error(
                node,
                Some(selector),
                error.to_string(),
            )),
        },
    }
}

fn protocol_context_resolution_error(
    node: &CompiledNode,
    selector: Option<&[String]>,
    runtime_message: String,
) -> Value {
    json!({
        "error_code": "protocol_context_resolution_failed",
        "message": "LLM protocol context resolution failed",
        "node_id": node.node_id,
        "selector": selector.map(|selector| selector.join(".")),
        "runtime_message": runtime_message,
    })
}

fn provider_operation(
    operation: domain::AiNativeOperation,
) -> (ProviderWireOperation, Option<ProviderCompactProfile>) {
    match operation {
        domain::AiNativeOperation::Generate(_) => (ProviderWireOperation::Generate, None),
        domain::AiNativeOperation::CountTokens => (ProviderWireOperation::CountTokens, None),
        domain::AiNativeOperation::Compact(domain::AiNativeCompactProfile::ResponsesCompact) => (
            ProviderWireOperation::Compact,
            Some(ProviderCompactProfile::ResponsesCompact),
        ),
        domain::AiNativeOperation::Compact(
            domain::AiNativeCompactProfile::ResponsesCompactionV2,
        ) => (
            ProviderWireOperation::Compact,
            Some(ProviderCompactProfile::ResponsesCompactionV2),
        ),
    }
}

pub(super) fn prompt_messages_from_provider_messages(messages: &[ProviderMessage]) -> Vec<Value> {
    messages
        .iter()
        .map(|message| {
            let mut payload = Map::new();
            payload.insert(
                "role".to_string(),
                serde_json::to_value(&message.role).unwrap_or(Value::Null),
            );
            payload.insert(
                "content".to_string(),
                Value::String(message.content.clone()),
            );
            if let Some(name) = &message.name {
                payload.insert("name".to_string(), Value::String(name.clone()));
            }
            if let Some(tool_call_id) = &message.tool_call_id {
                payload.insert(
                    "tool_call_id".to_string(),
                    Value::String(tool_call_id.clone()),
                );
            }
            if let Some(is_error) = message.is_error {
                payload.insert("is_error".to_string(), Value::Bool(is_error));
            }
            if let Some(tool_calls) = &message.tool_calls {
                payload.insert("tool_calls".to_string(), tool_calls.clone());
            }
            if let Some(content_blocks) = &message.content_blocks {
                payload.insert("content_blocks".to_string(), content_blocks.clone());
            }

            Value::Object(payload)
        })
        .collect()
}

pub(super) fn build_llm_debug_invocation_messages(
    node: &CompiledNode,
    resolved_inputs: &Map<String, Value>,
    rendered_templates: &Map<String, Value>,
    variable_pool: &Map<String, Value>,
    invocation_input: &ProviderInvocationInput,
) -> Vec<Value> {
    if invocation_input.previous_response_id.is_some()
        || pending_llm_tool_callback_state(variable_pool, &node.node_id).is_some()
    {
        return binding_prompt_messages(node, rendered_templates, resolved_inputs, variable_pool);
    }

    prompt_messages_from_provider_messages(&invocation_input.messages)
}

pub(super) fn has_pending_tool_calls(output_payload: &Value) -> bool {
    output_payload
        .get("tool_calls")
        .and_then(Value::as_array)
        .is_some_and(|tool_calls| !tool_calls.is_empty())
}

#[cfg(test)]
mod context_epoch_tests {
    use super::*;

    fn envelope(declaration: Value) -> ProtocolContextEnvelope {
        ProtocolContextEnvelope {
            source_protocol: "anthropic_messages".into(),
            body: BTreeMap::from([("context_management".into(), declaration)]),
            ..ProtocolContextEnvelope::default()
        }
    }

    #[test]
    fn legacy_client_is_unknown_without_content_length_inference() {
        assert_eq!(
            client_context_epoch(None).unwrap(),
            json!({ "declaration": "unknown" })
        );
    }

    #[test]
    fn explicit_client_compaction_preserves_epoch_provenance() {
        let parsed = client_context_epoch(Some(&envelope(json!({
            "one_flow_context": {
                "epoch": 4,
                "parent_epoch": 3,
                "transition": "compaction",
                "provenance": { "client": "claude-code", "reason": "automatic" }
            }
        }))))
        .unwrap();
        assert_eq!(parsed["declaration"], "explicit");
        assert_eq!(parsed["epoch"], 4);
        assert_eq!(parsed["parent_epoch"], 3);
    }

    #[test]
    fn malformed_explicit_client_compaction_is_rejected() {
        let error = client_context_epoch(Some(&envelope(json!({
            "one_flow_context": { "epoch": "four", "transition": "compaction" }
        }))))
        .unwrap_err();
        assert_eq!(error["error_code"], "invalid_context_epoch_declaration");
    }
}
