use super::{lossless_json_value, JsonParameter};
use crate::PgControlPlaneStore;
use anyhow::Result;
use serde_json::{json, Value};
use sqlx::{Postgres, Transaction};
use uuid::Uuid;

/// The owner is read from the durable run, never from JSON supplied by a client.
/// Small values keep the existing packet without a database round trip.
impl PgControlPlaneStore {
    pub(crate) async fn run_json_parameter(
        tx: &mut Transaction<'_, Postgres>,
        run: Uuid,
        field: &str,
        value: &impl JsonParameter,
    ) -> Result<Option<Value>> {
        let Some(value) = value.json_value() else {
            return Ok(None);
        };
        let threshold = if field == "callback_request" {
            4096
        } else {
            1024
        };
        Self::encode_run_json(tx, run, field, value, threshold).await
    }

    pub(crate) async fn historical_json_parameter(
        tx: &mut Transaction<'_, Postgres>,
        run: Uuid,
        field: &str,
        value: &Value,
    ) -> Result<Option<Value>> {
        Self::encode_run_json(tx, run, field, value, 1024).await
    }

    async fn encode_run_json(
        tx: &mut Transaction<'_, Postgres>,
        run: Uuid,
        field: &str,
        value: &Value,
        threshold: usize,
    ) -> Result<Option<Value>> {
        if serde_json::to_vec(value)?.len() < threshold {
            return Ok(Some(lossless_json_value(value)));
        }
        // Privacy reconciliation takes the same parent lock. Do not publish a
        // previously retained child while its last run reference is being pruned.
        let (scope, app) = sqlx::query_as(
            "select scope_id,application_id from flow_runs where id=$1 for no key update",
        )
        .bind(run)
        .fetch_one(&mut **tx)
        .await?;
        let mut retained = Vec::new();
        if let Some(object) = value.as_object() {
            for (key, child) in object {
                let keep = match (field, key.as_str()) {
                    ("input_payload", "sys" | "query" | "model")
                    | (
                        "log_context",
                        "log_conversation_id"
                        | "log_task_run_id"
                        | "identity_status"
                        | "request_kind",
                    ) => true,
                    ("error_payload", "native_inference_binding") => {
                        serde_json::to_vec(child)?.len() < 2048
                    }
                    ("event", "item") | ("trace", _) | ("callback_response", _) => false,
                    _ => serde_json::to_vec(child)?.len() < 1024,
                };
                if keep {
                    retained.push(key.as_str())
                }
            }
        }
        let mut packet =
            Self::merkle_json_parameter_in_tx(tx, scope, app, run, value, &retained).await?;
        if packet[1].is_object() {
            if field == "event" && value.is_object() {
                // The item stays an empty existence stub; log counters need only two scalars.
                let mut index = json!({});
                for key in ["type", "call_id"] {
                    if let Some(v) = value["item"].get(key) {
                        index[key] = lossless_json_value(v)[0].clone();
                    }
                }
                if let Some(projection) = packet[0].as_object_mut() {
                    for marker in [
                        "_observation_body_ref",
                        "_client_archive_ref",
                        "_node_payload_ref",
                        "_context_occurrences",
                    ] {
                        projection.remove(marker);
                    }
                    projection.insert("_output_item_index".into(), index);
                }
            }
            let paths: &[(&str, &[&str])] = match field {
                "input_payload" => &[
                    ("node-start", &["query", "model"]),
                    ("start", &["query", "model"]),
                    ("presentation", &["materialized_from"]),
                ],
                "error_payload" => &[("error", &["message"])],
                "log_context" => &[("prompt", &["kind"])],
                "debug_payload" => &[("answer_presentation", &["materialized_from"])],
                "native_message" => &[("_source_item", &["call_id", "type", "phase", "role"])],
                _ => &[],
            };
            for (parent, keys) in paths {
                if !retained.contains(parent) && value[*parent].is_object() {
                    for &key in *keys {
                        if let Some(child) = value[*parent].get(key) {
                            if field != "error_payload" || serde_json::to_vec(child)?.len() < 2048 {
                                packet[0][*parent][key] = lossless_json_value(child)[0].clone();
                            }
                        }
                    }
                }
            }
            if matches!(field, "output_payload" | "callback_request") {
                for path in ["responses_round", "provider_metadata"] {
                    let original = if path == "responses_round" {
                        &value[path]
                    } else {
                        &value[path]["native_response"]
                    };
                    if retained.contains(&path) || !original.is_object() {
                        continue;
                    }
                    let mut stub = json!({});
                    if let Some(id) = original.get("response_id") {
                        stub["response_id"] = lossless_json_value(id)[0].clone();
                    }
                    if let Some(proof) = original.get("history").filter(|v| v.is_object()) {
                        let mut projection = json!({});
                        for key in ["version", "item_count", "digest"] {
                            if let Some(v) = proof.get(key) {
                                projection[key] = lossless_json_value(v)[0].clone();
                            }
                        }
                        stub["history"] = projection;
                    }
                    if path == "responses_round" {
                        packet[0][path] = stub
                    } else {
                        packet[0][path]["native_response"] = stub
                    }
                }
            }
            if field == "callback_request" {
                if let Some(calls) = value["tool_calls"].as_array() {
                    packet[0]["tool_calls"] = Value::Array(
                        calls
                            .iter()
                            .map(|call| {
                                let mut stub = json!({});
                                for key in ["id", "call_id", "tool_call_id", "name", "type"] {
                                    if let Some(v) = call.get(key) {
                                        stub[key] = lossless_json_value(v)[0].clone();
                                    }
                                }
                                if let Some(name) = call.pointer("/function/name") {
                                    stub["function"] = json!({"name":lossless_json_value(name)[0]});
                                }
                                stub
                            })
                            .collect(),
                    );
                }
            }
        }
        Ok(Some(packet))
    }
}
