//! One bounded ingress and one long-lived consumer per generation. Managed composition
//! owns the multiplexed worker, its lifecycle and all plugin data callbacks.
use super::*;
use anyhow::{ensure, Context, Result};
use domain::SYSTEM_SCOPE_ID as SYSTEM;
use extension_contracts::protocol_tap::{ProtocolTapIngestBatch, TELEMETRY_INGEST_BATCH};
use std::{collections::BTreeMap, sync::Weak};
use uuid::Uuid;

fn project(mut span: Value, payload: bool) -> Value {
    if !payload && span["capture_mode"] == "debug" {
        let fields = span.as_object_mut().expect("host span");
        fields.remove("request_payload");
        fields.remove("response_payload");
        span["capture_metadata"] = serde_json::json!({});
        span["capture_mode"] = "basic".into();
    }
    span
}
async fn deliver(
    host: &ApiState,
    id: Uuid,
    epoch: u64,
    batch: ProtocolTapIngestBatch,
) -> Result<()> {
    // Cache can reject stale work early, never authorize it. A notification may
    // still be in flight, so check the durable fence immediately before dispatch.
    if let Some(epochs) = host
        .infrastructure
        .ephemeral_kv_store()
        .get_json(service::CACHE)
        .await?
    {
        ensure!(
            epochs[id.to_string()].as_u64() == Some(epoch),
            "stale tap epoch"
        );
    }
    let composition = host.provider_runtime.managed_composition()?;
    let snapshot = match host
        .extension_boot_snapshot
        .as_ref()
        .filter(|b| b.has_pinned_managed_snapshots())
    {
        Some(boot) => boot.managed_snapshot(SYSTEM),
        None => composition.snapshot(SYSTEM).await,
    }
    .context("managed service inactive")?;
    let installation = &snapshot
        .bindings
        .values()
        .find(|b| b.installation.id == id)
        .context("tap owner inactive")?
        .installation;
    let manifest: plugin_framework::ManagedManifest =
        serde_json::from_value(installation.metadata_json["managed"].clone())?;
    let op = manifest
        .execution_bindings
        .iter()
        .find(|b| b.handler == TELEMETRY_INGEST_BATCH)
        .context("tap receiver missing")?;
    let binding = snapshot
        .bindings
        .get(&op.contribution_id)
        .context("inactive tap receiver")?;
    ensure!(binding.installation.id == id, "tap owner mismatch");
    let current = sqlx::query_scalar::<_, i64>(
        "select policy_epoch from protocol_tap_subscriptions where installation_id=$1",
    )
    .bind(id)
    .fetch_optional(host.store.pool())
    .await?;
    ensure!(current == Some(epoch.try_into()?), "tap policy changed");
    let principal = runtime_core::runtime_backend::RuntimeExecutionPrincipal {
        authentication_exchange: None,
        record_permissions: None,
        caller: None,
        workspace_id: SYSTEM.to_string(),
        actor_id: None,
        deadline_unix_ms: ((time::OffsetDateTime::now_utc() + time::Duration::seconds(10))
            .unix_timestamp_nanos()
            / 1_000_000) as i64,
    };
    let result = composition
        .execute_snapshot(
            snapshot,
            SYSTEM,
            &op.contribution_id,
            principal,
            serde_json::json!({}),
            serde_json::to_value(batch)?,
        )
        .await?;
    ensure!(result["success"] == true, "worker rejected telemetry batch");
    Ok(())
}
pub(super) async fn run(state: Weak<ApiState>, shared: Arc<Shared>, mut rx: queue::Receiver) {
    let mut batch = Vec::new();
    while rx.recv_many(&mut batch).await > 0 {
        let Some(host) = state.upgrade() else { break };
        let active = shared
            .current
            .read()
            .expect("tap predicate poisoned")
            .clone();
        let mut batches: BTreeMap<Uuid, Vec<Value>> = BTreeMap::new();
        // Resolve each application snapshot once per microbatch, off ingress.
        let ids: std::collections::BTreeSet<_> = batch
            .iter()
            .filter_map(|(_, r)| Uuid::parse_str(r["application_id"].as_str()?).ok())
            .collect();
        let mut names = BTreeMap::new();
        if !ids.is_empty() {
            let ids: Vec<_> = ids.into_iter().collect();
            if let Ok(Ok(rows)) = tokio::time::timeout(
                Duration::from_secs(1),
                host.store.request_source_names(&ids),
            )
            .await
            {
                names.extend(rows.into_iter().map(|(id, name)| (id.to_string(), name)));
            }
        }
        for (p, mut span) in batch.drain(..) {
            if let Some(name) = span["application_id"].as_str().and_then(|s| names.get(s)) {
                span["source_name"] = name.clone().into();
            }
            let target = span["route_template"]
                .as_str()
                .and_then(|path| {
                    shared.targets.get(&canonical(&format!(
                        "{} {}",
                        span["method"].as_str()?,
                        path
                    )))
                })
                .copied();
            for (id, payload) in p.recipients(&span, target) {
                if active.epochs.get(&id) != p.epochs.get(&id) {
                    shared.lost.fetch_add(1, Ordering::Relaxed);
                    continue;
                }
                batches
                    .entry(id)
                    .or_default()
                    .push(project(span.clone(), payload));
            }
        }
        let mut pending = tokio::task::JoinSet::new();
        for (id, spans) in batches {
            let dropped_total = shared.lost.load(Ordering::Relaxed);
            let host = host.clone();
            let epoch = active.epochs[&id];
            let shared = shared.clone();
            pending.spawn(async move {
                let n = spans.len() as u64;
                let result = tokio::time::timeout(
                    Duration::from_secs(10),
                    deliver(
                        &host,
                        id,
                        epoch,
                        ProtocolTapIngestBatch {
                            spans,
                            dropped_total,
                        },
                    ),
                )
                .await;
                if !matches!(result, Ok(Ok(()))) {
                    shared.lost.fetch_add(n, Ordering::Relaxed);
                    tracing::warn!(%id,?result,"tap delivery failed");
                }
            });
        }
        while let Some(result) = pending.join_next().await {
            if let Err(error) = result {
                tracing::warn!(%error,"tap delivery task failed");
            }
        }
    }
    shared.publish(Default::default());
}
