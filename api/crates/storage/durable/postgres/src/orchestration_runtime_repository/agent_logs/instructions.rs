use super::{AgentLogEvent, AgentLogEventKind, PgControlPlaneStore, Uuid};
use control_plane_contracts::ports::{AgentLogMessage, ApplicationLogRecordOverview};
use futures_util::TryStreamExt;
use serde_json::Value;

#[derive(Debug, serde::Serialize)]
pub struct AgentLogInstruction {
    pub record_id: Uuid,
    pub sequence: i64,
    pub kind: String,
    pub content: String,
}

impl PgControlPlaneStore {
    pub async fn agent_log_instructions(
        &self,
        application_id: Uuid,
        record_id: Uuid,
    ) -> anyhow::Result<Option<Vec<AgentLogInstruction>>> {
        let mut items = Vec::new();
        let found = self
            .visit_instructions(application_id, &[record_id], true, |id, codex, event| {
                project(&mut items, id, codex, event)
            })
            .await?;
        Ok(found.then_some(items))
    }

    /// Enrich an authorized page only. Never fan out to the history of each turn.
    pub async fn include_agent_log_instructions(
        &self,
        application_id: Uuid,
        turns: &mut [ApplicationLogRecordOverview],
    ) -> anyhow::Result<()> {
        let mut messages: std::collections::HashMap<_, _> = turns
            .iter_mut()
            .filter(|turn| turn.source_kind == "imported")
            .map(|turn| (turn.record_id, &mut turn.messages))
            .collect();
        let ids: Vec<_> = messages.keys().copied().collect();
        if ids.is_empty() {
            return Ok(());
        }
        self.visit_instructions(application_id, &ids, false, |id, codex, event| {
            if event.inherited {
                return;
            }
            let Some(turn) = messages.get_mut(&id) else {
                return;
            };
            let mut fragments = Vec::new();
            project(&mut fragments, id, codex, event);
            let Some(first) = fragments.first() else {
                return;
            };
            let role = match first.kind.as_str() {
                "base" | "system" => "system",
                "developer" => "developer",
                _ => "context",
            };
            // Older Codex collectors joined injected and human parts into one user
            // message. Keep only its typed human parts when showing context separately.
            if event.kind == AgentLogEventKind::User && role == "context" {
                let payload = &event.raw["payload"];
                let parts = payload["content"].as_array().into_iter().flatten();
                let kinds = payload["internal_chat_message_metadata_passthrough"]
                    ["content_item_kinds"]
                    .as_array()
                    .into_iter()
                    .flatten();
                let human = parts
                    .zip(kinds)
                    .filter(|(_, kind)| kind.as_str().is_some_and(|k| k.starts_with("user.")))
                    .filter_map(|(part, _)| part["text"].as_str())
                    .collect::<Vec<_>>()
                    .join("\n");
                turn.retain_mut(|m| {
                    if m.role != "user" || m.sequence != event.sequence {
                        return true;
                    }
                    m.content = human.clone();
                    !m.content.trim().is_empty()
                });
            }
            turn.push(AgentLogMessage {
                role: role.into(),
                sequence: event.sequence,
                content: fragments
                    .into_iter()
                    .map(|part| part.content)
                    .collect::<Vec<_>>()
                    .join("\n"),
            });
        })
        .await?;
        for turn in messages.into_values() {
            turn.sort_by_key(|m| (m.sequence, m.role == "user" || m.role == "assistant"));
        }
        Ok(())
    }

    async fn visit_instructions(
        &self,
        application_id: Uuid,
        record_ids: &[Uuid],
        include_history: bool,
        mut visit: impl FnMut(Uuid, bool, &AgentLogEvent),
    ) -> anyhow::Result<bool> {
        // Same turn order as conversation paging. Children can inherit a conversation
        // across session boundaries; an unowned turn must never join other NULL owners.
        let mut rows = sqlx::query_as::<_, (Uuid, Option<String>, Option<Value>)>(
            r#"select t.id,t.source_client,runtime_original_json(c.content,c.raw_json_payloads,'content')
            from application_run_log_tasks a
            join applications app on app.id=a.application_id and app.lifecycle_state='active'
            join application_run_log_tasks t on t.application_id=a.application_id
                and t.scope_id=a.scope_id and t.source_kind=a.source_kind
                and (t.id=a.id or ($3 and t.log_conversation_id=a.log_conversation_id
                    and t.source_id=a.source_id and t.source_client=a.source_client
                    and t.source_session_id=a.source_session_id
                    and (t.started_at,t.id)<(a.started_at,a.id)))
            left join lateral (
                select s.content_id,s.event_sequence,r.event_id
                from application_log_upload_receipts r
                join client_trajectory_steps p on p.id=r.step_id and p.record_id=t.id
                join client_trajectory_sections s on s.step_id=p.id and s.record_id=t.id and s.section='overview'
                where r.application_id=t.application_id and r.source_id=t.source_id and r.record_id=t.id
                  and p.metadata->>'category' in ('system','context','user')
            ) f on true
            left join runtime_canonical_contents c on c.id=f.content_id
                and c.application_id=t.application_id and c.scope_id=t.scope_id
            where a.application_id=$1 and a.id=any($2) and a.source_kind='imported'
            order by t.started_at,t.id,f.event_sequence,f.event_id"#,
        )
        .bind(application_id)
        .bind(record_ids)
        .bind(include_history)
        .fetch(self.pool());
        let mut found = false;
        let mut split_context: Option<(Uuid, Option<i64>, Value)> = None;
        while let Some((id, client, body)) = rows.try_next().await? {
            found = true;
            let Some(body) = body else { continue };
            let event: AgentLogEvent = serde_json::from_value(body)?;
            // The collector emits Context then User for a mixed line, with the
            // same raw payload. Legacy collectors emitted just one User fact.
            if let Some((previous_id, next_sequence, raw)) = split_context.take() {
                if event.kind == AgentLogEventKind::User
                    && previous_id == id
                    && next_sequence == Some(event.sequence)
                    && raw == event.raw
                {
                    continue;
                }
            }
            visit(id, client.as_deref() == Some("codex"), &event);
            if event.kind == AgentLogEventKind::Context && event.raw["payload"]["role"] == "user" {
                split_context = Some((id, event.sequence.checked_add(1), event.raw));
            }
        }
        Ok(found)
    }
}

fn project(
    items: &mut Vec<AgentLogInstruction>,
    record_id: Uuid,
    codex: bool,
    event: &AgentLogEvent,
) {
    let mut push = |kind: &str, text: &str| {
        if !text.trim().is_empty() {
            items.push(AgentLogInstruction {
                record_id,
                sequence: event.sequence,
                kind: kind.into(),
                content: text.into(),
            });
        }
    };
    let payload = &event.raw["payload"];
    if codex && event.raw["type"] == "session_meta" {
        if let Some(text) = payload["base_instructions"]["text"].as_str() {
            push("base", text);
        }
    } else if codex && event.raw["type"] == "response_item" && payload["type"] == "message" {
        match payload["role"].as_str() {
            Some(role @ ("developer" | "system")) => {
                if let Some(text) = event
                    .content
                    .as_deref()
                    .or_else(|| payload["content"].as_str())
                {
                    push(role, text);
                } else if let Some(parts) = payload["content"].as_array() {
                    push(
                        role,
                        &parts
                            .iter()
                            .filter_map(|part| part["text"].as_str())
                            .collect::<Vec<_>>()
                            .join("\n"),
                    );
                }
            }
            Some("user") => {
                let annotations =
                    &payload["internal_chat_message_metadata_passthrough"]["content_item_kinds"];
                let (Some(parts), Some(kinds)) =
                    (payload["content"].as_array(), annotations.as_array())
                else {
                    return;
                };
                // Never fall back to the combined content of a user-role message.
                for (part, annotation) in parts.iter().zip(kinds) {
                    let (Some(text), Some(kind)) = (part["text"].as_str(), annotation.as_str())
                    else {
                        continue;
                    };
                    match kind {
                        "agents_md.instructions" => push("project", text),
                        "environments.environment_context" => push("environment", text),
                        "" => (),
                        _ if kind.starts_with("user.") || kind.contains("{{") => (),
                        _ => push("context", text),
                    }
                }
            }
            _ => (),
        }
    } else if event.kind == AgentLogEventKind::System {
        if let Some(text) = &event.content {
            push("system", text);
        }
    }
}

// Preserve the v0.8 receipt for an identical rollout line, including when a
// workstation is upgraded or downgraded. Never ignore a different raw or body.
pub(super) fn receipt_event<'a>(
    client: &str,
    event: &AgentLogEvent,
    payload: &'a Value,
) -> std::borrow::Cow<'a, Value> {
    use std::borrow::Cow;
    if client != "codex" || event.kind != AgentLogEventKind::System {
        return Cow::Borrowed(payload);
    }
    let raw = &event.raw["payload"];
    let mut canonical = Cow::Borrowed(payload);
    match (event.raw["type"].as_str(), event.name.as_deref()) {
        (Some("session_meta"), Some("base_instructions"))
            if event.content.is_some()
                && raw["base_instructions"]["text"].as_str() == event.content.as_deref() =>
        {
            let value = canonical.to_mut();
            value["kind"] = Value::from("context");
            value["content"] = Value::Null;
            value["name"] = Value::Null;
        }
        (Some("response_item"), Some(role @ ("developer" | "system")))
            if raw["type"] == "message" && raw["role"] == role =>
        {
            canonical.to_mut()["name"] = Value::Null
        }
        _ => {}
    }
    canonical
}
