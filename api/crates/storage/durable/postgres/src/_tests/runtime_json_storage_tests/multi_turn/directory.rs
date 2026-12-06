use super::*;
use crate::_tests::client_trajectory::{append, section, step};
const AT: &str = "2026-09-22T00:00:00Z";

/// Mirrors the HTTP classifier: each system instruction, tool definition and
/// submitted history item has a directory entry, a body and a timing section.
/// Both arms get identical pre-D2 rows, not 30 schemas hidden in one wire blob.
pub(super) async fn historical(
    store: &PgControlPlaneStore,
    run: Uuid,
    capture: Uuid,
    request: &Value,
) -> Result<Vec<(Uuid, String, Value)>> {
    let mut entries = if request.get("input").is_some() {
        vec![(
            "request",
            "request",
            "overview",
            json!({"model":"agent","previous_response_id":request["previous_response_id"]}),
        )]
    } else {
        vec![
            ("request", "request", "overview", json!({"model":"agent"})),
            (
                "system",
                "Instructions",
                "parameters",
                request["instructions"].clone(),
            ),
        ]
    };
    for tool in request["tools"].as_array().into_iter().flatten() {
        entries.push((
            "tool_definition",
            tool["name"].as_str().unwrap(),
            "schema",
            tool.clone(),
        ));
    }
    for message in request
        .get("input")
        .unwrap_or(&request["messages"])
        .as_array()
        .unwrap()
    {
        entries.push((
            "message",
            message["role"]
                .as_str()
                .or_else(|| message["type"].as_str())
                .unwrap_or("function_call"),
            "parameters",
            message.clone(),
        ));
    }
    let mut expected = Vec::new();
    for (category, name, slot, value) in entries {
        let id = if category == "request" {
            capture
        } else {
            Uuid::now_v7()
        };
        let mut record = step(run, None, capture, id, "submitted", category);
        record.name = name.into();
        record.call_id = None;
        record.preview = name.into();
        record.parameters_preview = None;
        record.result_preview = None;
        record.protocol = if request.get("input").is_some() {
            "openai_responses"
        } else {
            "chat_completions"
        }
        .into();
        record.available_sections = vec![slot.into(), "timing".into(), "raw".into()];
        append(
            store,
            run,
            None,
            capture,
            ClientTrajectoryFact::Step {
                step: Box::new(record),
            },
        )
        .await;
        section(store, run, None, capture, id, slot, value.clone()).await;
        section(
            store,
            run,
            None,
            capture,
            id,
            "timing",
            json!({"observed_at":AT}),
        )
        .await;
        expected.push((id, slot.to_string(), value));
    }
    let bytes = serde_json::to_vec(&json!({"observed_at":AT}))?;
    let mut tx = store.pool().begin().await?;
    sqlx::query("insert into client_trajectory_sections(id,request_id,step_id,flow_run_id,section,event_sequence,body_kind,observed_at,value_digest,value_byte_size) select gen_random_uuid(),request_id,id,flow_run_id,'timing',timing_sequence,'timing',observed_at,$2,$3 from client_trajectory_steps where request_id=$1").bind(capture).bind(Sha256::digest(&bytes).to_vec()).bind(bytes.len() as i64).execute(&mut *tx).await?;
    sqlx::query("update client_trajectory_steps set timing_sequence=null where request_id=$1")
        .bind(capture)
        .execute(&mut *tx)
        .await?;
    tx.commit().await?;
    Ok(expected)
}

pub(super) async fn verify(
    store: &PgControlPlaneStore,
    run: Uuid,
    entries: &[(Uuid, String, Value)],
) -> Result<()> {
    // Section entry IDs must remain useful even after their source rows vanish.
    for (id, slot, value) in entries {
        let page = store
            .client_trajectory_section(run, None, *id, slot, None, 1)
            .await?
            .unwrap();
        assert_eq!(page.items[0].value, *value);
    }
    let first = entries[0].0;
    assert_eq!(
        store
            .client_trajectory_section(run, None, first, "timing", None, 1)
            .await?
            .unwrap()
            .items[0]
            .value,
        json!({"observed_at":AT})
    );
    Ok(())
}
