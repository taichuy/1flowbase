//! Final JSON projection. No restoration vault, placeholder identity or raw hit records.
use super::{matching_spans, CompiledRule, CompiledWorkspacePolicy};
use extension_contracts::{PrivacyMaskingFieldRuleDto, PrivacyMaskingPathStep as Step};
use serde_json::Value;
use std::collections::{HashMap, HashSet};

#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum OutputMaskingError {
    #[error("invalid privacy field selection")]
    Selection,
    #[error("privacy output does not match the declared shape")]
    Shape,
}

#[derive(Clone)]
pub struct CompiledOutputFields {
    fields: Vec<Field>,
    allowlist_lower: HashSet<String>,
}

#[derive(Clone)]
struct Field {
    path: Vec<Step>,
    rules: Vec<CompiledRule>,
    literals: Vec<String>,
}

impl CompiledWorkspacePolicy {
    /// Compile only after the host has resolved the target and authorized its paths.
    pub fn compile_output_fields(
        &self,
        fields: &[PrivacyMaskingFieldRuleDto],
    ) -> Result<CompiledOutputFields, OutputMaskingError> {
        let by_id: HashMap<_, _> = self.rules.iter().map(|r| (r.rule_id.as_str(), r)).collect();
        let mut paths = HashSet::new();
        let mut compiled = Vec::new();
        for field in fields {
            if field.path.is_empty()
                || !paths.insert(&field.path)
                || field.literals.iter().any(|s| s.trim().is_empty())
                || (field.rule_ids.is_empty() && field.literals.is_empty())
            {
                return Err(OutputMaskingError::Selection);
            }
            let mut rules = Vec::new();
            for id in &field.rule_ids {
                let rule = by_id
                    .get(id.as_str())
                    .ok_or(OutputMaskingError::Selection)?;
                if rule.enabled {
                    rules.push((*rule).clone());
                }
            }
            if self.enabled {
                compiled.push(Field {
                    path: field.path.clone(),
                    rules,
                    literals: field.literals.clone(),
                });
            }
        }
        Ok(CompiledOutputFields {
            fields: compiled,
            allowlist_lower: self.allowlist_lower.clone(),
        })
    }
}

impl CompiledOutputFields {
    /// Returns only a masked interval count. On error discard the response, never send it.
    pub fn redact(&self, response: &mut Value) -> Result<usize, OutputMaskingError> {
        self.redact_under(response, &[])
    }
    pub(crate) fn redact_under(
        &self,
        response: &mut Value,
        prefix: &[Step],
    ) -> Result<usize, OutputMaskingError> {
        let mut count = 0;
        for field in &self.fields {
            let rules: Vec<_> = field.rules.iter().collect();
            let path;
            let steps = if prefix.is_empty() {
                field.path.as_slice()
            } else {
                path = [prefix, field.path.as_slice()].concat();
                &path
            };
            let mut pending = vec![(&mut *response, steps)];
            while let Some((value, path)) = pending.pop() {
                match (value, path) {
                    (Value::Null, _) => (),
                    (Value::Object(map), [Step::Key(key), rest @ ..]) => {
                        if let Some(child) = map.get_mut(key) {
                            pending.push((child, rest));
                        }
                    }
                    (Value::Array(items), [Step::Each, rest @ ..]) => {
                        pending.extend(items.iter_mut().map(|child| (child, rest)));
                    }
                    (Value::String(text), []) => {
                        count += redact_text(text, &rules, &field.literals, &self.allowlist_lower);
                    }
                    _ => return Err(OutputMaskingError::Shape),
                }
            }
        }
        Ok(count)
    }
}

fn redact_text(
    text: &mut String,
    rules: &[&CompiledRule],
    literals: &[String],
    allowlist: &HashSet<String>,
) -> usize {
    let mut spans: Vec<_> = matching_spans(text, allowlist, rules, &[])
        .into_iter()
        .map(|m| (m.start, m.end))
        .collect();
    for word in literals {
        if allowlist.contains(&word.to_ascii_lowercase()) {
            continue;
        }
        // Include overlapping literal occurrences: "aba" protects all of "ababa".
        let mut from = 0;
        while let Some(offset) = text[from..].find(word) {
            let start = from + offset;
            spans.push((start, start + word.len()));
            from = start
                + word
                    .chars()
                    .next()
                    .expect("validated nonempty literal")
                    .len_utf8();
        }
    }
    if spans.is_empty() {
        return 0;
    }
    // Unlike restorable model placeholders, overlapping secrets must cover their union.
    spans.sort_unstable();
    let mut masked = String::new();
    let mut end = 0;
    let mut count = 0;
    for (start, next) in spans {
        if start >= end {
            masked.push_str(&text[end..start]);
            masked.push_str("***");
            count += 1;
        }
        end = end.max(next);
    }
    masked.push_str(&text[end..]);
    *text = masked;
    count
}
