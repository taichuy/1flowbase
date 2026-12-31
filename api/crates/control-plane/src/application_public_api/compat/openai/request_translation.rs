use std::num::NonZeroU64;

use domain::{AiNativeGenerateProfile, AiNativeOperation};
use plugin_framework::provider_contract::{NativeModelRequestContext, NativePromptBlock};
use serde_json::{Map, Value};

use super::{
    chat_max_output_tokens, classify_response_envelope_operation, classify_response_operation,
    openai_inputs, openai_message_content, openai_reasoning, response_max_output_tokens,
    response_stream_mode, responses_compaction_v2_input_to_run_input,
    responses_input_to_native_run_input, responses_native_input_to_run_input,
    responses_omitted_optional_tools, responses_opaque_input_to_run_input,
    responses_previous_history, responses_transport_requirement, system_from_parts,
    validate_chat_message_fields, validate_chat_root_fields,
    validate_native_mcp_approval_continuation, validate_native_responses_input,
    validate_response_transport_fields, validate_responses_compaction_v2_input,
    validate_responses_input, OpenAiCompatError, OpenAiPreviousResponseContext,
    OpenAiResponsesOperationDecision, OpenAiResponsesRequestContext, OPENAI_CHAT_TYPED_ROOT_FIELDS,
    OPENAI_RESPONSES_OPTIONAL_TOOLS_CONTEXT_FIELD, OPENAI_RESPONSES_TYPED_ROOT_FIELDS,
};
use crate::application_public_api::client_protocol_envelope::{
    capture_client_protocol_body, merge_client_protocol_envelopes, ClientProtocolIngressPolicy,
};
use crate::application_public_api::native::{
    compaction_intent, CompactionProfile, NativeExecution, NativeObject, NativeRequestMetadata,
    NativeRunRequest, NativeStreamOptions,
};
use crate::application_public_api::protocol_translation::{
    TranslatedNativeRunRequest, TranslationDecisionKind, TranslationProtocol,
    TranslationReportBuilder, TranslationSafeRepresentation,
};
use crate::ports::ProviderTransportPayload;

pub fn translate_chat_completion_request(
    request: Value,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    let mut report = TranslationReportBuilder::new(TranslationProtocol::OpenAiChat);
    let object = openai_request_object(&request, &mut report)?;
    validate_chat_root_fields(object, &mut report)?;
    let protocol_context = capture_client_protocol_body(
        ClientProtocolIngressPolicy::OpenAiChat,
        object,
        OPENAI_CHAT_TYPED_ROOT_FIELDS,
    );
    let model = required_openai_string(object, "model", &mut report)?;
    let messages = required_openai_array(object, "messages", &mut report)?;

    for (index, message) in messages.iter().enumerate() {
        validate_chat_message_fields(message, index, &mut report).map_err(|error| {
            report.record(
                "$.messages",
                None,
                TranslationDecisionKind::Rejected,
                Some("Chat messages contain an invalid message"),
                TranslationSafeRepresentation::Present,
            );
            error.with_report(report.clone())
        })?;
    }
    let last_user_index = messages
        .iter()
        .rposition(|message| message.get("role").and_then(Value::as_str) == Some("user"))
        .ok_or_else(|| {
            reject_openai_required_field(
                &mut report,
                "messages",
                "user message is required",
                TranslationSafeRepresentation::Present,
            )
        })?;
    report.record(
        "$.messages",
        Some("$.query,$.history,$.system"),
        TranslationDecisionKind::Normalized,
        None,
        TranslationSafeRepresentation::Redacted,
    );
    let mut system_parts = Vec::new();
    let mut history = Vec::new();
    let mut latest_user_content = None;
    for (index, message) in messages.iter().enumerate() {
        let role = message
            .get("role")
            .and_then(Value::as_str)
            .expect("validated Chat message has a role");
        let role_path = format!("$.messages[{index}].role");
        report.record(
            &role_path,
            Some("$.query,$.history,$.system"),
            TranslationDecisionKind::Normalized,
            None,
            TranslationSafeRepresentation::Present,
        );
        let mut content =
            openai_message_content(message).map_err(|error| error.with_report(report.clone()))?;
        let content_path = format!("$.messages[{index}].content");
        if !message.get("content").is_none_or(Value::is_null) {
            report.record(
                &content_path,
                Some("$.query,$.history,$.system"),
                TranslationDecisionKind::Normalized,
                None,
                TranslationSafeRepresentation::Redacted,
            );
        }
        if index == last_user_index {
            latest_user_content = Some(content);
            continue;
        }
        if matches!(role, "system" | "developer") {
            if !content.trim().is_empty() {
                system_parts.push(content.text);
            }
            continue;
        }
        if let Some(reasoning) = message.get("reasoning_content") {
            let reasoning_path = format!("$.messages[{index}].reasoning_content");
            if let Some(text) = reasoning.as_str() {
                // Canonical blocks own reasoning independently of visible text.
                // Include the visible blocks as well because content_blocks is
                // the complete ordered representation consumed by providers.
                let mut blocks = match content.content_blocks.take() {
                    Some(Value::Array(blocks)) => blocks,
                    _ if content.text.is_empty() => Vec::new(),
                    _ => vec![serde_json::json!({"type":"text","text":content.text})],
                };
                blocks.insert(0, serde_json::json!({"type":"reasoning","text":text}));
                content.content_blocks = Some(Value::Array(blocks));
                report.record(
                    &reasoning_path,
                    Some("$.history[].content_blocks"),
                    TranslationDecisionKind::Normalized,
                    None,
                    TranslationSafeRepresentation::Redacted,
                );
            } else {
                // Validation allows null only as an absent assistant value.
                report.record(
                    &reasoning_path,
                    None,
                    TranslationDecisionKind::Dropped,
                    Some("null reasoning_content is an absent optional parameter"),
                    TranslationSafeRepresentation::Present,
                );
            }
        }
        let mut history_entry = serde_json::json!({ "role": role });
        history_entry["content"] = Value::String(content.text);
        if let Some(content_blocks) = content.content_blocks {
            history_entry["content_blocks"] = content_blocks;
        }
        if let Some(tool_calls) = message.get("tool_calls").filter(|value| value.is_array()) {
            history_entry["tool_calls"] = super::openai_chat_history_tool_calls(tool_calls);
        }
        if let Some(tool_call_id) = message.get("tool_call_id").and_then(Value::as_str) {
            history_entry["tool_call_id"] =
                Value::String(super::openai_chat_history_tool_call_id(tool_call_id));
        }
        history.push(history_entry);
    }
    let latest_user_content =
        latest_user_content.expect("last user message was mapped during traversal");
    let query = latest_user_content.text;
    if let Some(content_blocks) = latest_user_content.content_blocks {
        let mut history_entry = serde_json::json!({ "role": "user" });
        history_entry["content"] = Value::String(query.clone());
        history_entry["content_blocks"] = content_blocks;
        history.push(history_entry);
    }

    let response_mode = match object.get("stream") {
        Some(Value::Bool(true)) => {
            report.record(
                "$.stream",
                Some("$.response_mode"),
                TranslationDecisionKind::Normalized,
                None,
                TranslationSafeRepresentation::Present,
            );
            Some("streaming".to_string())
        }
        Some(Value::Bool(false)) => {
            report.record(
                "$.stream",
                Some("$.response_mode"),
                TranslationDecisionKind::Normalized,
                None,
                TranslationSafeRepresentation::Present,
            );
            None
        }
        Some(_) => {
            report.record(
                "$.stream",
                None,
                TranslationDecisionKind::Rejected,
                Some("stream must be a boolean"),
                TranslationSafeRepresentation::Present,
            );
            return Err(
                OpenAiCompatError::invalid("stream", "stream must be a boolean")
                    .with_report(report),
            );
        }
        None => {
            report.record(
                "$.stream",
                Some("$.response_mode"),
                TranslationDecisionKind::Defaulted,
                Some("blocking is the default response mode"),
                TranslationSafeRepresentation::Defaulted,
            );
            None
        }
    };
    let conversation = openai_conversation(object, &mut report)?;
    let mut metadata = openai_metadata(object, &mut report)?;
    metadata.chat_tool_policy = object.contains_key("tools") || object.contains_key("tool_choice");
    let execution = native_execution(
        chat_max_output_tokens(object, &mut report)?,
        openai_reasoning(object, true, &mut report)?,
        AiNativeOperation::Generate(AiNativeGenerateProfile::Standard),
    );
    let request = NativeRunRequest {
        query,
        system: system_from_parts(system_parts)
            .map(NativePromptBlock::text)
            .into_iter()
            .collect(),
        model: Some(model),
        inputs: openai_inputs(
            object,
            super::OpenAiToolMapping::ChatCompletions,
            &mut report,
        )?,
        history,
        attachments: Vec::new(),
        conversation,
        expand_id: None,
        response_mode,
        stream_options: NativeStreamOptions::default(),
        execution,
        metadata,
        request_context: NativeModelRequestContext::default(),
        title: None,
        client_protocol_envelope: protocol_context,
    };
    report
        .ensure_consistent()
        .map_err(|_| OpenAiCompatError::translation_invariant(report.clone()))?;
    Ok(TranslatedNativeRunRequest {
        request,
        report: report.into_report(),
    })
}

pub fn translate_response_request(
    request: Value,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    translate_response_request_with_context(request, OpenAiResponsesRequestContext::responses())
}

pub fn translate_response_request_with_context(
    request: Value,
    context: OpenAiResponsesRequestContext,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    translate_response_request_with_context_and_previous(request, context, None)
}

pub fn translate_response_request_with_context_and_previous(
    request: Value,
    context: OpenAiResponsesRequestContext,
    previous_response: Option<OpenAiPreviousResponseContext>,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    let mut report = TranslationReportBuilder::new(TranslationProtocol::OpenAiResponses);
    let request_index =
        super::responses_index::ResponsesRequestIndex::build(&request).map_err(|error| {
            if let Some(source_path) = error.receipt_source_path() {
                report.record(
                    &source_path,
                    None,
                    TranslationDecisionKind::Rejected,
                    Some(error.message()),
                    TranslationSafeRepresentation::Present,
                );
            }
            OpenAiCompatError::invalid(error.param(), error.message()).with_report(report.clone())
        })?;
    let object = request.as_object().expect("indexed Responses object");
    let operation = classify_response_operation(object, &context, &mut report)?;
    translate_indexed_response_request(
        ResponsesRequestBody::Owned(request),
        request_index,
        operation,
        context,
        previous_response,
        None,
        report,
    )
}

pub fn translate_response_envelope_with_context_and_previous(
    envelope: super::responses_index::OpenAiResponsesEnvelope,
    context: OpenAiResponsesRequestContext,
    previous_response: Option<OpenAiPreviousResponseContext>,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    let decision = classify_response_envelope_operation(&envelope, context)?;
    translate_response_envelope_with_decision_and_previous(envelope, decision, previous_response)
}

pub fn translate_response_envelope_with_decision_and_previous(
    envelope: super::responses_index::OpenAiResponsesEnvelope,
    decision: OpenAiResponsesOperationDecision,
    previous_response: Option<OpenAiPreviousResponseContext>,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    translate_recovery_envelope(envelope, decision, previous_response, None)
}

/// A verified recovery has already proved its suffix and predecessor. The
/// execution input comes from the frozen checkpoint, never a detached tool delta.
pub fn translate_recovery_envelope(
    envelope: super::responses_index::OpenAiResponsesEnvelope,
    decision: OpenAiResponsesOperationDecision,
    previous_response: Option<OpenAiPreviousResponseContext>,
    recovery: Option<&crate::application_public_api::callback_resume::NativeInferenceRecoveryGrant>,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    let (transport, request_index) = envelope.into_parts();
    let (operation, report, context) = decision.into_parts();
    translate_indexed_response_request(
        ResponsesRequestBody::Captured(Box::new(transport)),
        request_index,
        operation,
        context,
        previous_response,
        recovery
            .filter(|grant| grant.semantic_rebuild)
            .map(|grant| &grant.history),
        report,
    )
}

enum ResponsesRequestBody {
    Owned(Value),
    Captured(Box<ProviderTransportPayload>),
}

fn translate_indexed_response_request(
    body: ResponsesRequestBody,
    request_index: super::responses_index::ResponsesRequestIndex,
    operation: AiNativeOperation,
    context: OpenAiResponsesRequestContext,
    previous_response: Option<OpenAiPreviousResponseContext>,
    semantic_history: Option<&Value>,
    mut report: TranslationReportBuilder,
) -> Result<TranslatedNativeRunRequest, OpenAiCompatError> {
    let request = match &body {
        ResponsesRequestBody::Owned(request) => request,
        ResponsesRequestBody::Captured(transport) => transport.wire_body(),
    };
    let object = openai_request_object(request, &mut report)?;
    if let (Some(requested), Some(previous)) = (
        object.get("previous_response_id").and_then(Value::as_str),
        previous_response.as_ref(),
    ) {
        if requested != previous.response_id {
            return Err(OpenAiCompatError::invalid(
                "previous_response_id",
                "previous_response_context_mismatch",
            )
            .with_report(report));
        }
    }
    let mut protocol_context = capture_client_protocol_body(
        ClientProtocolIngressPolicy::OpenAiResponses,
        object,
        OPENAI_RESPONSES_TYPED_ROOT_FIELDS,
    );
    let transport_requirement = if previous_response
        .as_ref()
        .is_some_and(|previous| previous.provider_continuation.is_some())
    {
        crate::application_public_api::native::ResponsesTransportRequirement::NativePassthrough
    } else {
        responses_transport_requirement(object)
    };
    let omitted_optional_tools = responses_omitted_optional_tools(object);
    if transport_requirement
        == crate::application_public_api::native::ResponsesTransportRequirement::SemanticCompatible
        && !omitted_optional_tools.is_empty()
    {
        let optional_tool_context = Map::from_iter([(
            OPENAI_RESPONSES_OPTIONAL_TOOLS_CONTEXT_FIELD.to_string(),
            Value::Array(omitted_optional_tools),
        )]);
        protocol_context = merge_client_protocol_envelopes(
            ClientProtocolIngressPolicy::OpenAiResponses,
            protocol_context,
            capture_client_protocol_body(
                ClientProtocolIngressPolicy::OpenAiResponses,
                &optional_tool_context,
                &[],
            ),
        );
    }
    let verbosity_hint = super::responses_verbosity_hint(object, &mut report)?;
    validate_response_transport_fields(object, transport_requirement, &mut report)?;
    let model = required_openai_string(object, "model", &mut report)?;
    let input = required_openai_value(object, "input", &mut report)?;
    if let Some(items) = input.as_array() {
        for item in items {
            if item.get("type").and_then(Value::as_str) == Some("function_call_output") {
                if !super::is_standalone_function_output(item)
                    && !item
                        .get("call_id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.trim().is_empty())
                {
                    return Err(OpenAiCompatError::invalid(
                        "input",
                        "function_call_output call_id must be non-empty text",
                    )
                    .with_report(report));
                }
                if !item
                    .as_object()
                    .is_some_and(|object| object.contains_key("output"))
                {
                    return Err(OpenAiCompatError::invalid(
                        "input",
                        "function_call_output output is required",
                    )
                    .with_report(report));
                }
            }
        }
    }
    let is_v2_compaction = compaction_intent(operation)
        .is_some_and(|intent| intent.profile() == CompactionProfile::ResponsesCompactionV2);
    // Operation and representation are independent decisions. Codex local-summary
    // compaction is a Generate operation, but its full Responses history can still
    // require provider-opaque transport (for example custom tool items).
    let supports_native_input_representation = compaction_intent(operation)
        .is_none_or(|intent| intent.profile() == CompactionProfile::LocalSummary);
    let uses_native_transport = transport_requirement
        == crate::application_public_api::native::ResponsesTransportRequirement::NativePassthrough
        && supports_native_input_representation;
    let uses_opaque_local_summary = uses_native_transport
        && matches!(
            operation,
            domain::AiNativeOperation::Generate(domain::AiNativeGenerateProfile::LocalSummary)
        );
    let prefix_len = if previous_response.is_some() {
        0
    } else {
        super::instruction_prefix_len(input)
    };
    let input_mapping = if semantic_history.is_some() {
        if uses_native_transport || is_v2_compaction {
            return Err(OpenAiCompatError::invalid(
                "input",
                "semantic_recovery_transport_mismatch",
            ));
        }
        report.record(
            "$.input",
            Some("$.history"),
            TranslationDecisionKind::Normalized,
            Some("owned semantic callback checkpoint"),
            TranslationSafeRepresentation::Redacted,
        );
        responses_opaque_input_to_run_input()
    } else if is_v2_compaction {
        validate_responses_compaction_v2_input(input, &mut report)?;
        responses_compaction_v2_input_to_run_input()
    } else if uses_native_transport {
        validate_native_mcp_approval_continuation(input, previous_response.as_ref(), &mut report)?;
        validate_native_responses_input(input, request_index.input(), &mut report)?;
        if uses_opaque_local_summary {
            responses_opaque_input_to_run_input()
        } else {
            responses_native_input_to_run_input(input, prefix_len)
        }
    } else {
        validate_responses_input(input, is_v2_compaction, prefix_len, &mut report)?;
        responses_input_to_native_run_input(input, prefix_len, is_v2_compaction)
            .map_err(|error| error.with_report(report.clone()))?
    };
    let query = input_mapping.query;
    let mut history = if uses_opaque_local_summary {
        Vec::new()
    } else {
        responses_previous_history(previous_response.as_ref())
    };
    let history_offset = history.len();
    history.extend(input_mapping.history);
    let instructions = match object.get("instructions") {
        Some(Value::String(value)) if !value.trim().is_empty() => {
            report.record(
                "$.instructions",
                Some("$.system"),
                TranslationDecisionKind::Normalized,
                None,
                TranslationSafeRepresentation::Redacted,
            );
            Some(value.trim().to_string())
        }
        Some(Value::String(_)) | None => {
            report.record(
                "$.instructions",
                Some("$.system"),
                TranslationDecisionKind::Defaulted,
                Some("no system instructions"),
                TranslationSafeRepresentation::Defaulted,
            );
            None
        }
        Some(_) => {
            report.record(
                "$.instructions",
                None,
                TranslationDecisionKind::Rejected,
                Some("instructions must be text"),
                TranslationSafeRepresentation::Present,
            );
            return Err(
                OpenAiCompatError::invalid("instructions", "instructions must be text")
                    .with_report(report),
            );
        }
    };
    let semantic_verbosity_hint = if !uses_native_transport {
        if verbosity_hint.is_some() {
            report.record(
                "$.text.verbosity",
                Some("$.system"),
                TranslationDecisionKind::Normalized,
                Some("adapted to a request-owned response style prompt; model adherence is best effort"),
                TranslationSafeRepresentation::Present,
            );
        }
        verbosity_hint
    } else {
        None
    };
    let system = (!uses_opaque_local_summary)
        .then(|| {
            system_from_parts(
                instructions
                    .into_iter()
                    .chain(input_mapping.system_parts)
                    .chain(semantic_verbosity_hint.map(str::to_string))
                    .collect(),
            )
        })
        .flatten();

    let response_mode = response_stream_mode(object, &mut report)?;
    let mut conversation = openai_conversation(object, &mut report)?;
    if conversation
        .as_value()
        .as_object()
        .is_some_and(Map::is_empty)
    {
        if let Some(previous) = previous_response.as_ref() {
            let mut inherited = Map::new();
            if let Some(user) = previous.external_user.as_ref() {
                inherited.insert("user".to_string(), Value::String(user.clone()));
            }
            if let Some(conversation_id) = previous.external_conversation_id.as_ref() {
                inherited.insert(
                    "conversation_id".to_string(),
                    Value::String(conversation_id.clone()),
                );
            }
            conversation = NativeObject::from_map(inherited);
        }
    }
    let mut metadata = openai_metadata(object, &mut report)?;
    metadata.responses_query_from_media = input_mapping.query_from_media;
    metadata.responses_query_text_bytes = input_mapping.query_text_bytes;
    metadata.responses_history_text_bytes = input_mapping
        .history_text_bytes
        .into_iter()
        .map(|(index, lengths)| (history_offset + index, lengths))
        .collect();
    metadata.set_responses_transport_requirement(transport_requirement);
    if !uses_native_transport {
        metadata.set_responses_configuration_digest(
            ProviderTransportPayload::openai_responses_configuration_digest(request)
                .map_err(|_| OpenAiCompatError::translation_invariant(report.clone()))?,
        );
        if let Some(history) = semantic_history {
            metadata.set_responses_input_history(Some(history.clone()));
        } else {
            let predecessor = previous_response
                .as_ref()
                .and_then(|previous| previous.history.as_ref());
            if object
                .get("previous_response_id")
                .is_some_and(|id| !id.is_null())
                && predecessor.is_none()
            {
                return Err(OpenAiCompatError::invalid(
                    "previous_response_id",
                    "previous_response_history_unavailable",
                )
                .with_report(report));
            }
            let predecessor = predecessor
                .map(serde_json::to_value)
                .transpose()
                .map_err(|_| OpenAiCompatError::translation_invariant(report.clone()))?;
            metadata.set_responses_input_history(
                super::history::completed_history(request, predecessor.as_ref(), &[])
                    .map_err(|_| OpenAiCompatError::translation_invariant(report.clone()))?,
            );
        }
    }
    metadata.set_application_run_log_context(
        super::log_context::capture_application_run_log_context(
            request,
            context.captured_codex_turn_metadata(),
        ),
        operation,
    );
    let execution = native_execution(
        response_max_output_tokens(object, &mut report)?,
        openai_reasoning(object, false, &mut report)?,
        operation,
    );
    let inputs = openai_inputs(
        object,
        match transport_requirement {
            crate::application_public_api::native::ResponsesTransportRequirement::SemanticCompatible => {
                super::OpenAiToolMapping::ResponsesSemantic
            }
            crate::application_public_api::native::ResponsesTransportRequirement::NativePassthrough => {
                super::OpenAiToolMapping::ResponsesNative
            }
        },
        &mut report,
    )?;
    let prefers_native_transport = semantic_history.is_none()
        && !uses_native_transport
        && ((previous_response.is_none()
            && history
                .iter()
                .any(|message| message["__ordered_instruction"] == true))
            || object.contains_key("text")
            || input
                .as_array()
                .is_some_and(|items| items.iter().any(super::is_standalone_function_output)));
    if uses_native_transport
        || prefers_native_transport
        || matches!(operation, domain::AiNativeOperation::Compact(_))
    {
        let payload = match body {
            ResponsesRequestBody::Owned(request) => {
                ProviderTransportPayload::openai_responses(request)
                    .map_err(|_| OpenAiCompatError::translation_invariant(report.clone()))?
            }
            ResponsesRequestBody::Captured(transport) => *transport,
        };
        metadata.set_provider_transport_payload(if prefers_native_transport {
            payload.preferred()
        } else {
            payload
        });
    }
    let request = NativeRunRequest {
        query,
        system: system.map(NativePromptBlock::text).into_iter().collect(),
        model: Some(model),
        inputs,
        history,
        attachments: Vec::new(),
        conversation,
        expand_id: None,
        response_mode,
        stream_options: NativeStreamOptions::default(),
        execution,
        metadata,
        request_context: NativeModelRequestContext::default(),
        title: None,
        client_protocol_envelope: protocol_context,
    };
    report
        .ensure_consistent()
        .map_err(|_| OpenAiCompatError::translation_invariant(report.clone()))?;
    Ok(TranslatedNativeRunRequest {
        request,
        report: report.into_report(),
    })
}

fn openai_request_object<'a>(
    request: &'a Value,
    report: &mut TranslationReportBuilder,
) -> Result<&'a Map<String, Value>, OpenAiCompatError> {
    let Some(object) = request.as_object() else {
        report.record(
            "$.body",
            None,
            TranslationDecisionKind::Rejected,
            Some("request body must be an object"),
            TranslationSafeRepresentation::Present,
        );
        return Err(
            OpenAiCompatError::invalid("body", "request body must be an object")
                .with_report(report.clone()),
        );
    };
    Ok(object)
}

fn required_openai_string(
    object: &Map<String, Value>,
    field: &'static str,
    report: &mut TranslationReportBuilder,
) -> Result<String, OpenAiCompatError> {
    match object.get(field) {
        Some(Value::String(value)) => {
            report.record(
                &format!("$.{field}"),
                Some(&format!("$.{field}")),
                TranslationDecisionKind::Exact,
                None,
                TranslationSafeRepresentation::Present,
            );
            Ok(value.clone())
        }
        Some(_) => Err(reject_openai_required_field(
            report,
            field,
            &format!("{field} is required and must be text"),
            TranslationSafeRepresentation::Present,
        )),
        None => Err(reject_openai_required_field(
            report,
            field,
            &format!("{field} is required and must be text"),
            TranslationSafeRepresentation::Absent,
        )),
    }
}

fn required_openai_array<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
    report: &mut TranslationReportBuilder,
) -> Result<&'a Vec<Value>, OpenAiCompatError> {
    match object.get(field) {
        Some(Value::Array(values)) => Ok(values),
        Some(_) => Err(reject_openai_required_field(
            report,
            field,
            &format!("{field} is required"),
            TranslationSafeRepresentation::Present,
        )),
        None => Err(reject_openai_required_field(
            report,
            field,
            &format!("{field} is required"),
            TranslationSafeRepresentation::Absent,
        )),
    }
}

fn required_openai_value<'a>(
    object: &'a Map<String, Value>,
    field: &'static str,
    report: &mut TranslationReportBuilder,
) -> Result<&'a Value, OpenAiCompatError> {
    object.get(field).ok_or_else(|| {
        reject_openai_required_field(
            report,
            field,
            &format!("{field} is required"),
            TranslationSafeRepresentation::Absent,
        )
    })
}

fn reject_openai_required_field(
    report: &mut TranslationReportBuilder,
    field: &'static str,
    reason: &str,
    effective_value: TranslationSafeRepresentation,
) -> OpenAiCompatError {
    report.record(
        &format!("$.{field}"),
        None,
        TranslationDecisionKind::Rejected,
        Some(reason),
        effective_value,
    );
    OpenAiCompatError::invalid(field, reason).with_report(report.clone())
}

fn openai_conversation(
    object: &Map<String, Value>,
    report: &mut TranslationReportBuilder,
) -> Result<NativeObject, OpenAiCompatError> {
    let mut conversation = NativeObject::default();
    match object.get("user") {
        Some(Value::String(user)) if !user.trim().is_empty() => {
            report.record(
                "$.user",
                Some("$.conversation.user"),
                TranslationDecisionKind::Normalized,
                None,
                TranslationSafeRepresentation::Redacted,
            );
            conversation.insert_string("user", user.trim());
        }
        Some(_) => {
            report.record(
                "$.user",
                None,
                TranslationDecisionKind::Rejected,
                Some("user must be non-empty text"),
                TranslationSafeRepresentation::Present,
            );
            return Err(
                OpenAiCompatError::invalid("user", "user must be non-empty text")
                    .with_report(report.clone()),
            );
        }
        None => report.record(
            "$.user",
            Some("$.conversation.user"),
            TranslationDecisionKind::Defaulted,
            Some("no external user"),
            TranslationSafeRepresentation::Defaulted,
        ),
    }
    Ok(conversation)
}

fn openai_metadata(
    object: &Map<String, Value>,
    report: &mut TranslationReportBuilder,
) -> Result<NativeRequestMetadata, OpenAiCompatError> {
    let Some(metadata) = object.get("metadata") else {
        report.record(
            "$.metadata",
            Some("$.metadata"),
            TranslationDecisionKind::Defaulted,
            Some("empty metadata"),
            TranslationSafeRepresentation::Defaulted,
        );
        return Ok(NativeRequestMetadata::default());
    };
    let Some(metadata) = metadata.as_object() else {
        report.record(
            "$.metadata",
            None,
            TranslationDecisionKind::Rejected,
            Some("metadata must be an object"),
            TranslationSafeRepresentation::Present,
        );
        return Err(
            OpenAiCompatError::invalid("metadata", "metadata must be an object")
                .with_report(report.clone()),
        );
    };
    report.record(
        "$.metadata",
        Some("$.metadata"),
        TranslationDecisionKind::Normalized,
        None,
        TranslationSafeRepresentation::Redacted,
    );
    let unknown_fields = metadata
        .keys()
        .filter(|field| field.as_str() != "trace_id")
        .collect::<Vec<_>>();
    if report.record_anonymous_unknown_fields(
        "$.metadata",
        unknown_fields,
        TranslationDecisionKind::Rejected,
        "OpenAI metadata field has no canonical owner",
        TranslationSafeRepresentation::Present,
    ) > 0
    {
        return Err(
            OpenAiCompatError::invalid("metadata", "unsupported OpenAI metadata field")
                .with_report(report.clone()),
        );
    }
    if let Some(value) = metadata.get("trace_id") {
        if !value.is_string() {
            report.record(
                "$.metadata.trace_id",
                None,
                TranslationDecisionKind::Rejected,
                Some("OpenAI metadata trace_id must be text"),
                TranslationSafeRepresentation::Present,
            );
            return Err(OpenAiCompatError::invalid(
                "metadata",
                "OpenAI metadata trace_id must be text",
            )
            .with_report(report.clone()));
        }
        report.record(
            "$.metadata.trace_id",
            Some("$.metadata.trace_id"),
            TranslationDecisionKind::Exact,
            None,
            TranslationSafeRepresentation::Redacted,
        );
        return Ok(NativeRequestMetadata::with_trace_id(Some(
            value.as_str().expect("validated text metadata").to_owned(),
        )));
    }
    Ok(NativeRequestMetadata::default())
}

fn native_execution(
    max_output_tokens: Option<u64>,
    reasoning: Option<crate::application_public_api::native::NativeReasoningParameters>,
    operation: AiNativeOperation,
) -> NativeExecution {
    let mut execution = NativeExecution::with_model_parameters(
        max_output_tokens.and_then(NonZeroU64::new),
        None,
        reasoning,
    );
    execution.set_execution_operation(operation);
    execution
}
