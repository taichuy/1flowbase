use super::*;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NativeInputMappingError {
    SelectorCollision { selector: String },
    InvalidSelector { selector: String },
    InvalidPromptContext,
    InvalidSystemPrompt,
    InvalidRequestContext,
    InvalidAttachments,
}

pub struct NativeInputMapper;

impl NativeInputMapper {
    /// Explicit host path: preserve the one session context as a separate system message.
    /// Public Native parsing cannot supply this internal marker.
    pub(crate) fn map_communication(
        request: &NativeRunRequest,
        mapping: &ApplicationApiMappingConfig,
    ) -> std::result::Result<NativeMappedInput, NativeInputMappingError> {
        let [session] = request.history.as_slice() else {
            return Err(NativeInputMappingError::InvalidPromptContext);
        };
        if session.get("role").and_then(Value::as_str) != Some("system")
            || session.get("content").and_then(Value::as_str).is_none()
        {
            return Err(NativeInputMappingError::InvalidPromptContext);
        }
        let mut base = request.clone();
        base.history.clear();
        let mut mapped = Self::map(&base, mapping)?;
        let mut session = session.clone();
        session["__communication_session"] = Value::Bool(true);
        let history = vec![session];
        // Replace only fields owned by this mapper after the ordinary selector collision checks.
        let payload = mapped
            .node_input_payload
            .as_object_mut()
            .ok_or(NativeInputMappingError::InvalidPromptContext)?;
        payload.insert(
            NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY.to_owned(),
            serde_json::to_value(NativeModelPromptContext {
                system: request.system.clone(),
                messages: history.clone(),
            })
            .map_err(|_| NativeInputMappingError::InvalidPromptContext)?,
        );
        if let Some(target) = mapping.input.history_target.as_deref() {
            replace_mapped_selector(
                &mut mapped.node_input_payload,
                target,
                Value::Array(history),
            )?;
        }
        Ok(mapped)
    }

    pub fn map(
        request: &NativeRunRequest,
        mapping: &ApplicationApiMappingConfig,
    ) -> std::result::Result<NativeMappedInput, NativeInputMappingError> {
        let mut node_input_payload = Value::Object(Map::new());
        let input = &mapping.input;

        write_selector(
            &mut node_input_payload,
            &input.query_target,
            Value::String(request.query.clone()),
        )?;
        if let (Some(model), Some(model_target)) = (&request.model, &input.model_target) {
            write_selector(
                &mut node_input_payload,
                model_target,
                Value::String(model.clone()),
            )?;
        }
        write_optional_selector(
            &mut node_input_payload,
            input.inputs_target.as_deref(),
            request.inputs.as_value(),
        )?;
        write_selector(
            &mut node_input_payload,
            &operation_target(input)?,
            serde_json::to_value(request.execution.execution_operation())
                .expect("canonical AI Native operation must serialize"),
        )?;
        if input.inputs_target.is_none() {
            let (start_selector, _) = input.query_target.rsplit_once('.').ok_or_else(|| {
                NativeInputMappingError::InvalidSelector {
                    selector: input.query_target.clone(),
                }
            })?;
            for field in ["tools", "tool_choice"] {
                if let Some(value) = request.inputs.get(field) {
                    write_selector(
                        &mut node_input_payload,
                        &format!("{start_selector}.{field}"),
                        value.clone(),
                    )?;
                }
            }
        }
        let boundaries = &request.metadata.responses_history_text_bytes;
        let (system, messages) = split_prompt_history(request, boundaries)?;
        let mut history = messages.clone();
        if !boundaries.is_empty() {
            for entry in history.iter_mut().filter_map(Value::as_object_mut) {
                entry.remove("__text_bytes");
            }
        }
        let mut native_model_prompt_context = NativeModelPromptContext {
            system: system.clone(),
            messages,
        };
        // Keep provenance on the host prompt only, not the application's history selector.
        if request.metadata.responses_query_from_media {
            let current = native_model_prompt_context
                .messages
                .last_mut()
                .ok_or(NativeInputMappingError::InvalidPromptContext)?;
            current["__derived_query_target"] = Value::String(input.query_target.clone());
        }
        if !request.metadata.responses_query_text_bytes.is_empty() {
            write_selector(
                &mut node_input_payload,
                "__native_direct_query_text",
                serde_json::json!([
                    input.query_target,
                    request.metadata.responses_query_text_bytes
                ]),
            )?;
        }
        if !native_model_prompt_context.is_empty() {
            write_selector(
                &mut node_input_payload,
                NATIVE_MODEL_PROMPT_CONTEXT_PAYLOAD_KEY,
                serde_json::to_value(native_model_prompt_context)
                    .map_err(|_| NativeInputMappingError::InvalidPromptContext)?,
            )?;
        }
        write_optional_selector(
            &mut node_input_payload,
            input.history_target.as_deref(),
            Value::Array(history),
        )?;
        write_optional_selector(
            &mut node_input_payload,
            system_target(input).as_deref(),
            serde_json::to_value(system)
                .map_err(|_| NativeInputMappingError::InvalidSystemPrompt)?,
        )?;
        write_optional_selector(
            &mut node_input_payload,
            input.attachments_target.as_deref(),
            serde_json::to_value(&request.attachments)
                .map_err(|_| NativeInputMappingError::InvalidAttachments)?,
        )?;
        if let Some(envelope) = &request.client_protocol_envelope {
            write_selector(
                &mut node_input_payload,
                CLIENT_PROTOCOL_ENVELOPE_PAYLOAD_KEY,
                client_protocol_envelope_payload(envelope),
            )?;
        }
        if !request.request_context.is_empty() {
            write_selector(
                &mut node_input_payload,
                NATIVE_MODEL_REQUEST_CONTEXT_PAYLOAD_KEY,
                serde_json::to_value(&request.request_context)
                    .map_err(|_| NativeInputMappingError::InvalidRequestContext)?,
            )?;
        }

        // Model tools are run-level AI Native context, independent of the application's
        // business input selector and its user-defined namespaces.
        let mut model_tools: Map<String, Value> = ["tools", "tool_choice"]
            .into_iter()
            .filter_map(|field| {
                request
                    .inputs
                    .get(field)
                    .map(|value| (field.into(), value.clone()))
            })
            .collect();
        if !model_tools.is_empty() {
            if request.metadata.chat_tool_policy {
                model_tools.insert("chat_tool_policy".into(), Value::Bool(true));
            }
            write_selector(
                &mut node_input_payload,
                NATIVE_MODEL_TOOL_CONTEXT_PAYLOAD_KEY,
                Value::Object(model_tools),
            )?;
        }

        // Routing identity belongs to the run, independently of protocol-context mounting.
        if let Some(identity) = request.metadata.provider_session_identity() {
            write_selector(
                &mut node_input_payload,
                "sys.provider_session_identity",
                Value::String(identity.to_owned()),
            )?;
        } else if node_input_payload
            .pointer("/sys/provider_session_identity")
            .is_some()
        {
            // Public input mappings cannot mint host identity when ingress supplied none.
            return Err(NativeInputMappingError::SelectorCollision {
                selector: "sys.provider_session_identity".into(),
            });
        }

        Ok(NativeMappedInput {
            node_input_payload,
            metadata: build_run_metadata(request),
        })
    }
}

pub(super) fn operation_target(
    input: &super::super::mapping::ApplicationApiMappingInput,
) -> std::result::Result<String, NativeInputMappingError> {
    if let Some(inputs_target) = &input.inputs_target {
        return Ok(format!("{inputs_target}.operation"));
    }
    let (start_selector, _) = input.query_target.rsplit_once('.').ok_or_else(|| {
        NativeInputMappingError::InvalidSelector {
            selector: input.query_target.clone(),
        }
    })?;
    Ok(format!("{start_selector}.operation"))
}

pub(super) fn client_protocol_envelope_payload(envelope: &ProtocolContextEnvelope) -> Value {
    ProviderProtocolContextValue::from_envelope(envelope.clone())
        .expect("the typed protocol context must serialize")
        .original_locator()
        .as_value()
}

pub(crate) fn split_system_context_from_history(
    request: &NativeRunRequest,
) -> std::result::Result<(Vec<NativePromptBlock>, Vec<Value>), NativeInputMappingError> {
    split_prompt_history(request, &[])
}

fn split_prompt_history(
    request: &NativeRunRequest,
    boundaries: &[(usize, Vec<usize>)],
) -> std::result::Result<(Vec<NativePromptBlock>, Vec<Value>), NativeInputMappingError> {
    // Sparse entries follow source order, not the compacted prompt position.
    let mut boundaries = boundaries.iter().peekable();
    let mut system_blocks = request.system.clone();
    let mut history = Vec::new();

    for (source, message) in request.history.iter().enumerate() {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .ok_or(NativeInputMappingError::InvalidPromptContext)?;
        if message.get("external_context").is_some() && role != "user" {
            return Err(NativeInputMappingError::InvalidPromptContext);
        }
        let content_value = message
            .get("content")
            .ok_or(NativeInputMappingError::InvalidPromptContext)?;
        if role == "system" && message.get("__ordered_instruction") == Some(&Value::Bool(true)) {
            // Host-only marker. NativeHistoryEntry rejects unknown client fields.
            history.push(message.clone());
            continue;
        }
        if role == "system" {
            system_blocks.extend(native_system_content_blocks(content_value)?);
            continue;
        }
        let content = content_value
            .as_str()
            .ok_or(NativeInputMappingError::InvalidPromptContext)?;
        if !matches!(role, "user" | "assistant" | "tool") {
            return Err(NativeInputMappingError::InvalidPromptContext);
        }
        let mut normalized = Map::new();
        normalized.insert("role".to_string(), Value::String(role.to_owned()));
        normalized.insert("content".to_string(), Value::String(content.to_owned()));
        for field in [
            "name",
            "tool_call_id",
            "is_error",
            "tool_calls",
            "content_blocks",
            "external_context",
        ] {
            if let Some(value) = message.get(field) {
                normalized.insert(field.to_string(), value.clone());
            }
        }
        if let Some((_, lengths)) = boundaries.next_if(|(index, _)| *index == source) {
            normalized.insert("__text_bytes".into(), serde_json::json!(lengths));
        }
        history.push(Value::Object(normalized));
    }

    if boundaries.next().is_some() {
        return Err(NativeInputMappingError::InvalidPromptContext);
    }
    Ok((system_blocks, history))
}

pub(super) fn native_system_content_blocks(
    value: &Value,
) -> std::result::Result<Vec<NativePromptBlock>, NativeInputMappingError> {
    parse_native_prompt_blocks(value).map_err(|_| NativeInputMappingError::InvalidSystemPrompt)
}

pub(super) fn system_target(
    input: &super::super::mapping::ApplicationApiMappingInput,
) -> Option<String> {
    if let Some(history_target) = input.history_target.as_deref() {
        if let Some(prefix) = history_target.strip_suffix(".history") {
            return Some(format!("{prefix}.system"));
        }
    }

    input
        .inputs_target
        .as_deref()
        .map(|target| format!("{target}.system"))
}

fn replace_mapped_selector(
    payload: &mut Value,
    selector: &str,
    value: Value,
) -> std::result::Result<(), NativeInputMappingError> {
    let mut target = payload;
    for segment in selector.split('.') {
        target = target
            .get_mut(segment)
            .ok_or(NativeInputMappingError::InvalidPromptContext)?;
    }
    *target = value;
    Ok(())
}
