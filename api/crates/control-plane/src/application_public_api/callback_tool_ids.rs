use uuid::Uuid;

pub const OPENAI_CALLBACK_TOOL_CALL_PREFIX: &str = "calltask_";
pub const ANTHROPIC_CALLBACK_TOOL_USE_PREFIX: &str = "toolu_task_";

pub fn encode_openai_callback_tool_call_id(
    callback_task_id: Uuid,
    original_tool_call_id: &str,
) -> String {
    format!(
        "{OPENAI_CALLBACK_TOOL_CALL_PREFIX}{}_{}",
        callback_task_id.simple(),
        original_tool_call_id
    )
}

pub fn decode_openai_callback_tool_call_id(value: &str) -> Option<(Uuid, String)> {
    let rest = value.strip_prefix(OPENAI_CALLBACK_TOOL_CALL_PREFIX)?;
    decode_callback_bound_id(rest)
}

pub fn encode_anthropic_callback_tool_use_id(
    callback_task_id: Uuid,
    original_tool_use_id: &str,
) -> String {
    format!(
        "{ANTHROPIC_CALLBACK_TOOL_USE_PREFIX}{}_{}",
        callback_task_id.simple(),
        original_tool_use_id
    )
}

pub fn decode_anthropic_callback_tool_use_id(value: &str) -> Option<(Uuid, String)> {
    let rest = value.strip_prefix(ANTHROPIC_CALLBACK_TOOL_USE_PREFIX)?;
    decode_callback_bound_id(rest)
}

fn decode_callback_bound_id(value: &str) -> Option<(Uuid, String)> {
    let (callback_task_id, original_id) = value.split_once('_')?;
    if callback_task_id.len() != 32 || original_id.is_empty() {
        return None;
    }
    Some((
        Uuid::parse_str(callback_task_id).ok()?,
        original_id.to_string(),
    ))
}

/// External result sets must be a bijection, not merely a subset of issued IDs.
/// Never let duplicate or unidentifiable calls confer continuation authority.
pub(super) fn verify_external_tool_round(
    callback: &domain::CallbackTaskRecord,
    results: &serde_json::Value,
    invalid: &'static str,
    mismatch: &'static str,
) -> anyhow::Result<()> {
    use crate::errors::ControlPlaneError;
    let calls = callback.request_payload["tool_calls"]
        .as_array()
        .ok_or(ControlPlaneError::Conflict(invalid))?;
    let mut expected = std::collections::BTreeSet::new();
    for call in calls
        .iter()
        .filter(|call| !super::compat::openai::projection::llm_tool_call_is_internal(call))
    {
        let id = call["id"]
            .as_str()
            .filter(|id| !id.is_empty())
            .ok_or(ControlPlaneError::Conflict(invalid))?;
        if !expected.insert(id) {
            return Err(ControlPlaneError::Conflict(invalid).into());
        }
    }
    let submitted = results
        .as_array()
        .ok_or(ControlPlaneError::InvalidInput("tool_results"))?;
    if callback.callback_kind != "llm_tool_calls"
        || expected.is_empty()
        || submitted.len() != expected.len()
        || !submitted.iter().all(|r| {
            r["tool_call_id"]
                .as_str()
                .is_some_and(|id| expected.remove(id))
        })
    {
        return Err(ControlPlaneError::Conflict(mismatch).into());
    }
    Ok(())
}
