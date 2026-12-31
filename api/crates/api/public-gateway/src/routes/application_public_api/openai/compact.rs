use axum::http::{HeaderMap, StatusCode};
use control_plane::application_public_api::compat::correlation;
use control_plane::application_public_api::{
    compat::openai::{OpenAiCompatError, OpenAiResponsesEndpoint, OpenAiResponsesRequestContext},
    protocol_translation::{
        TranslationDecisionKind, TranslationProtocol, TranslationReportBuilder,
        TranslationSafeRepresentation,
    },
};
use serde_json::Value;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    OpenAiResponseDelivery, OpenAiResponsesObject, OpenAiResponsesUsage, OpenAiRouteError,
};
use crate::routes::application_public_api::native;

const CODEX_TURN_METADATA_HEADER: &str = correlation::TURN;

/// Captures the trusted Codex turn header after the route has authenticated
/// the application key. Its value stays in the translation context only; it
/// is never copied into the Native request or a persisted run payload.
pub(super) fn responses_request_context(
    headers: &HeaderMap,
    endpoint: OpenAiResponsesEndpoint,
    body: &Value,
    delivery: OpenAiResponseDelivery,
) -> Result<OpenAiResponsesRequestContext, OpenAiRouteError> {
    let context = OpenAiResponsesRequestContext::new(endpoint);
    let body_metadata = body
        .get("client_metadata")
        .and_then(|metadata| metadata.get(CODEX_TURN_METADATA_HEADER))
        .map(|value| match value {
            Value::String(value) => serde_json::from_str::<Value>(value).map_err(|_| {
                invalid_codex_turn_metadata(
                    "client_metadata Codex turn metadata must contain valid JSON",
                )
            }),
            _ => Err(invalid_codex_turn_metadata(
                "client_metadata Codex turn metadata must be JSON text",
            )),
        })
        .transpose()?;
    // The WebSocket handshake may predate this response.create frame. Codex's
    // current turn metadata is carried in the frame's client_metadata.
    if matches!(delivery, OpenAiResponseDelivery::TypedEvents) {
        return Ok(match body_metadata {
            Some(metadata) => context.with_codex_turn_metadata_from_body(metadata),
            None => context,
        });
    }
    let mut values = headers.get_all(CODEX_TURN_METADATA_HEADER).iter();
    let Some(value) = values.next() else {
        return Ok(match body_metadata {
            Some(metadata) => context.with_codex_turn_metadata_from_body(metadata),
            None => context,
        });
    };
    if values.next().is_some() {
        return Err(invalid_codex_turn_metadata(
            "x-codex-turn-metadata must appear at most once",
        ));
    }
    let value = value.to_str().map_err(|_| {
        invalid_codex_turn_metadata("x-codex-turn-metadata must be valid header text")
    })?;
    let metadata = serde_json::from_str::<Value>(value).map_err(|_| {
        invalid_codex_turn_metadata("x-codex-turn-metadata must contain valid JSON")
    })?;
    if body_metadata.as_ref().is_some_and(|body| body != &metadata) {
        return Err(invalid_codex_turn_metadata(
            "Codex turn metadata header and client_metadata disagree",
        ));
    }
    Ok(context.with_captured_codex_turn_metadata(metadata))
}

/// The V2 item was already validated by the provider contract. Keep the
/// provider-produced JSON intact so the opaque encrypted content is neither
/// decoded nor synthesized by the HTTP adapter.
pub(super) fn completed_v2_compaction_response(
    model: String,
    response_id: Option<String>,
    compaction_item: Value,
) -> OpenAiResponsesObject {
    OpenAiResponsesObject {
        id: response_id.unwrap_or_else(|| format!("resp_{}", Uuid::now_v7())),
        object: "response",
        created_at: OffsetDateTime::now_utc().unix_timestamp(),
        status: "completed",
        model,
        output: vec![compaction_item],
        output_text: String::new(),
        usage: Some(OpenAiResponsesUsage::default()),
        incomplete_details: None,
        previous_response_id: None,
    }
}

pub(super) fn unexpected_compact_result_error() -> OpenAiRouteError {
    OpenAiRouteError::Native(native::NativeApiError::new(
        StatusCode::BAD_GATEWAY,
        "provider_compact_contract_invalid",
        "provider Compact result did not satisfy the requested profile",
    ))
}

fn invalid_codex_turn_metadata(message: &'static str) -> OpenAiRouteError {
    let mut report = TranslationReportBuilder::new(TranslationProtocol::OpenAiResponses);
    report.record(
        "$.ingress.x-codex-turn-metadata",
        None,
        TranslationDecisionKind::Rejected,
        Some(message),
        TranslationSafeRepresentation::Present,
    );
    OpenAiRouteError::Compat(Box::new(OpenAiCompatError {
        message: message.to_string(),
        error_type: "invalid_request_error".to_string(),
        param: Some(CODEX_TURN_METADATA_HEADER.to_string()),
        code: "invalid_request".to_string(),
        report: report.into_report(),
    }))
}
