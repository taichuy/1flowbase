//! Durable, coalesced trace projection updates. Log reads never run this work.
use crate::{
    app_state::ApiState,
    routes::application_runtime::enrich_application_run_trace_projection_source_visible_internal_llm_route_traces,
};
use control_plane::{
    orchestration_runtime::trace_projection::{
        build_application_run_trace_projection_from_source,
        APPLICATION_RUN_TRACE_PROJECTION_VERSION,
    },
    ports::{OrchestrationRuntimeRepository, UpsertApplicationRunTraceProjectionStatusInput},
    system_recovery::SystemWriteOwner,
};
use std::{sync::Arc, time::Duration};

pub fn spawn_trace_projection_worker(
    store: storage_durable_postgres::MainDurableStore,
    maintenance: Arc<control_plane::system_recovery::SystemMaintenance>,
) {
    tokio::spawn(async move {
        let shutdown = crate::shutdown_signal();
        tokio::pin!(shutdown);
        loop {
            tokio::select! {
                _=&mut shutdown => return,
                _=tokio::time::sleep(Duration::from_millis(250)) => {}
            }
            if let Ok(_permit) =
                maintenance.try_enter_write(SystemWriteOwner::TraceProjectionPersistence)
            {
                if let Err(error) = store.settle_next_application_log_projection().await {
                    tracing::warn!(%error, "conversation projection settlement failed; will retry");
                }
            }
            if let Err(error) = refresh_next(&store, &maintenance).await {
                tracing::warn!(%error, "trace projection refresh failed; durable queue will retry");
            }
        }
    });
}

pub(crate) async fn refresh_next_trace_projection(state: &ApiState) -> anyhow::Result<bool> {
    refresh_next(&state.store, &state.system_maintenance).await
}

async fn refresh_next(
    store: &storage_durable_postgres::MainDurableStore,
    maintenance: &Arc<control_plane::system_recovery::SystemMaintenance>,
) -> anyhow::Result<bool> {
    let Ok(_permit) = maintenance.try_enter_write(SystemWriteOwner::TraceProjectionPersistence)
    else {
        return Ok(false);
    };
    let Some(job) = store.claim_application_run_trace_refresh().await? else {
        return Ok(false);
    };
    let result = rebuild_trace_projection(store, job.application_id, job.flow_run_id).await;
    if let Err(error) = &result {
        let now = time::OffsetDateTime::now_utc();
        store
            .upsert_application_run_trace_projection_status(
                &UpsertApplicationRunTraceProjectionStatusInput {
                    flow_run_id: job.flow_run_id,
                    projection_version: APPLICATION_RUN_TRACE_PROJECTION_VERSION,
                    status: domain::ApplicationRunTraceProjectionStatus::Failed,
                    source_watermark: String::new(),
                    attempt_count: 1,
                    last_attempt_at: Some(now),
                    last_success_at: None,
                    diagnostic: Some(domain::ApplicationRunTraceProjectionDiagnostic {
                        last_error_code: Some("trace_projection_refresh_failed".into()),
                        last_error_stage: Some("projection_worker".into()),
                        last_error_source_kind: None,
                        last_error_source_locator: None,
                        last_error_message: Some(error.to_string()),
                        last_error_ref: None,
                        retriable: true,
                    }),
                },
            )
            .await?;
    }
    store
        .finish_application_run_trace_refresh(&job, result.is_ok())
        .await?;
    result?;
    Ok(true)
}

/// Explicit writer-side materialization, shared by the queue and archive restore.
/// Query handlers only inspect the persisted status and never call this function.
pub(crate) async fn rebuild_trace_projection(
    store: &storage_durable_postgres::MainDurableStore,
    application_id: uuid::Uuid,
    flow_run_id: uuid::Uuid,
) -> anyhow::Result<()> {
    let projection = {
        let source = store
            .get_application_run_trace_projection_source(application_id, flow_run_id)
            .await?
            .ok_or_else(|| anyhow::anyhow!("trace projection source disappeared"))?;
        let source = {
            let events = store.list_trace_enrichment_events(flow_run_id).await?;
            enrich_application_run_trace_projection_source_visible_internal_llm_route_traces(
                source, &events,
            )
        };
        build_application_run_trace_projection_from_source(&source)?
    };
    // Only the owned projection crosses the persistence await, not its source/events.
    store
        .replace_application_run_trace_projection(&projection)
        .await?;
    Ok(())
}
