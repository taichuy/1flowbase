//! Read-only OTLP ingress. Exporters write only the neutral source fact.
use super::{
    attributes::Attributes,
    facts::{source_fact, SourceFact, SELF_NAMESPACE, SOURCE_FACT_ATTRIBUTE},
};
use anyhow::{ensure, Result};
use serde_json::json;

pub(super) fn read_source_fact(attrs: &Attributes) -> Result<Option<SourceFact>> {
    let neutral = attrs.get(SOURCE_FACT_ATTRIBUTE);
    ensure!(
        neutral.is_none_or(|value| value.is_string()),
        "agent_logs.source_fact_encoding"
    );
    // @field-contract-compat source=1flowbase.agent_log.source_fact alias=langfuse.observation.metadata remove_by=2027-06-30
    let legacy = attrs.get("langfuse.observation.metadata");
    ensure!(
        neutral.is_none() || legacy.is_none(),
        "agent_logs.source_fact_ambiguous"
    );
    match neutral {
        Some(value) => source_fact(Some(&json!({SELF_NAMESPACE: value}))),
        None => source_fact(legacy),
    }
}
