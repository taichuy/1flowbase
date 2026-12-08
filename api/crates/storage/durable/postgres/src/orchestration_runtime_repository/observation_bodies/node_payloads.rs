//! Transition-local immutable I/O; a mutable node record is never a replay source.
use super::*;
use anyhow::Context;

pub(super) async fn archive(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    input: &AppendRuntimeEventInput,
) -> Result<(Value, Option<Uuid>, Option<Uuid>)> {
    archive_node_event_payload(tx, input.flow_run_id, &input.payload).await
}

pub(in crate::orchestration_runtime_repository) async fn archive_node_event_payload(
    tx: &mut sqlx::Transaction<'_, Postgres>,
    flow_run_id: Uuid,
    payload: &Value,
) -> Result<(Value, Option<Uuid>, Option<Uuid>)> {
    let Some(body) = node_body(payload) else {
        return Ok((payload.clone(), None, None));
    };
    let (scope, application) = sqlx::query_as::<_, (Uuid, Uuid)>(
        "select scope_id,application_id from flow_runs where id=$1",
    )
    .bind(flow_run_id)
    .fetch_one(&mut **tx)
    .await?;
    let (content, _, _, created) =
        put_canonical_runtime_content_with_creation(tx, scope, application, &body).await?;
    if created {
        sqlx::query("insert into runtime_observation_body_ownership(content_id) values($1)")
            .bind(content)
            .execute(&mut **tx)
            .await?;
    }
    let mut payload = payload
        .as_object()
        .context("node payload is not an object")?
        .clone();
    for name in NAMES {
        payload.remove(name);
    }
    payload.insert(
        "_node_payload_ref".into(),
        json!({
            "version":1,"content_id":content,"application_id":application
        }),
    );
    Ok((Value::Object(payload), Some(content), None))
}

const NAMES: [&str; 4] = [
    "input_payload",
    "output_payload",
    "error_payload",
    "metrics_payload",
];
pub(in crate::orchestration_runtime_repository) fn node_body(payload: &Value) -> Option<Value> {
    let fields = payload.as_object()?;
    if fields.keys().any(|key| key.contains('\0')) || fields.contains_key("_node_payload_ref") {
        return None;
    }
    let body: serde_json::Map<String, Value> = NAMES
        .iter()
        .filter_map(|name| {
            fields
                .get(*name)
                .map(|value| ((*name).into(), Value::String(value.to_string())))
        })
        .collect();
    if body.is_empty() {
        return None;
    }
    // JSON text operators in PostgreSQL cannot inspect NUL-bearing metadata.
    // Keep this exceptional shape inline; archived field values use source strings.
    let mut metadata = fields.clone();
    for name in NAMES {
        metadata.remove(name);
    }
    if lossless_json_value(&Value::Object(metadata))[1].is_string() {
        return None;
    }
    Some(Value::Object(body))
}
