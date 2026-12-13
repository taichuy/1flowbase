//! A batch uses a single workspace snapshot. No restore map, audit snippets or second
//! copy of matching content; the same original string is evaluated by all policies.
use super::{
    deterministic_placeholder, matching_spans, CompiledRule, PrivacyMaskingRuleMode,
    PrivacyMaskingSubjectKind as Kind,
};
use crate::{
    ports::{AgentLogMask, AgentLogPrivacy},
    privacy_masking::PrivacyMaskingKernel,
};
use serde_json::Value;
use uuid::Uuid;

#[async_trait::async_trait]
impl AgentLogPrivacy for PrivacyMaskingKernel {
    async fn prepare_agent_log_mask(
        &self,
        workspace_id: Uuid,
    ) -> anyhow::Result<Option<AgentLogMask>> {
        let policies = self.load_workspace_policies(workspace_id).await?;
        let mut stages = Vec::new();
        for (idx, policy) in policies.iter().enumerate() {
            let Some(binding) = policy.matching_binding(Kind::AgentLogs, Kind::AGENT_LOG_ALL_ID)
            else {
                continue;
            };
            let rules: Vec<CompiledRule> = policy
                .rules
                .iter()
                .filter(|rule| {
                    rule.enabled
                        && (binding.rule_mode == PrivacyMaskingRuleMode::AllEnabled
                            || binding.rule_ids.contains(&rule.rule_id))
                })
                .cloned()
                .collect();
            if !rules.is_empty() {
                stages.push((idx, rules));
            }
        }
        if stages.is_empty() {
            return Ok(None);
        }
        let key = self.hmac_subkey;
        Ok(Some(Box::new(move |event| {
            let matchers = stages
                .iter()
                .map(|(idx, rules)| {
                    (
                        &policies[*idx].allowlist_lower,
                        rules.iter().collect::<Vec<_>>(),
                    )
                })
                .collect::<Vec<_>>();
            mask_event(event, |text| {
                let mut spans = matchers
                    .iter()
                    .flat_map(|(allow, rules)| matching_spans(text, allow, rules, &[]))
                    .collect::<Vec<_>>();
                if spans.is_empty() {
                    return;
                }
                // Coalesce overlaps: taking only the first match can leave a secret suffix.
                spans.sort_by_key(|s| (s.start, std::cmp::Reverse(s.end), s.rule.priority));
                let mut spans = spans.into_iter().peekable();
                let mut masked = String::new();
                let mut cursor = 0;
                while let Some(mut span) = spans.next() {
                    while let Some(next) = spans.next_if(|s| s.start < span.end) {
                        span.end = span.end.max(next.end);
                    }
                    masked.push_str(&text[cursor..span.start]);
                    masked.push_str(&deterministic_placeholder(
                        &key,
                        workspace_id,
                        &span.rule.placeholder_kind,
                        &text[span.start..span.end],
                    ));
                    cursor = span.end;
                }
                masked.push_str(&text[cursor..]);
                *text = masked;
            })
        })))
    }
}

fn mask_event(event: &mut Value, mask: impl Fn(&mut String)) -> anyhow::Result<()> {
    // Exemptions are anchored at the typed event root, never matched by name in raw.
    let fields = event
        .as_object_mut()
        .ok_or_else(|| anyhow::anyhow!("agent_logs.event_shape"))?;
    let mut pending = Vec::new();
    for (name, value) in fields {
        match name.as_str() {
            "event_id"
            | "source_session_id"
            | "source_task_id"
            | "parent_source_task_id"
            | "sequence"
            | "occurred_at"
            | "kind"
            | "model_id" // Authoritative key for re-pricing imported usage.
            | "provider_code"
            | "call_id"
            | "inherited" => (),
            "phase" if matches!(value.as_str(), Some("final_answer" | "cancelled")) => (),
            "usage" if value.is_object() => pending.extend(
                value
                    .as_object_mut()
                    .unwrap()
                    .iter_mut()
                    .filter_map(|(k, v)| {
                        (!matches!(k.as_str(), "response_id" | "basis")).then_some(v)
                    }),
            ),
            _ => pending.push(value),
        }
    }
    while let Some(value) = pending.pop() {
        match value {
            Value::String(s) => mask(s),
            Value::Array(items) => pending.extend(items),
            Value::Object(map) => pending.extend(map.values_mut()),
            _ => (),
        }
    }
    Ok(())
}
