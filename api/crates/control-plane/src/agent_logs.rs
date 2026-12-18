//! Ingest observations without executing a model or changing credit balances.
use crate::ports::{
    AgentLogsBatch, AgentLogsReceipt, BillingRepository, OrchestrationRuntimeRepository,
};
use anyhow::Result;
use time::OffsetDateTime;
use uuid::Uuid;

mod console_import;
mod deletion;
mod pricing;
pub use console_import::AgentLogsPartialImportError;

/// Each usage event contributes to exactly one outcome, independent of cost changes.
#[derive(Debug, Default, serde::Serialize)]
pub struct AgentLogsRepriceSummary {
    pub records: u64,
    pub usage_events: u64,
    pub changed_events: u64,
    pub rated_events: u64,
    pub unmatched_events: u64,
    pub incomplete_events: u64,
    pub skipped_events: u64,
}

pub struct AgentLogsService<R> {
    repository: R,
}
impl<R: BillingRepository + OrchestrationRuntimeRepository> AgentLogsService<R> {
    pub fn new(repository: R) -> Self {
        Self { repository }
    }
    pub async fn ingest(
        &self,
        application_id: Uuid,
        scope_id: Uuid,
        api_key_id: Uuid,
        batch: AgentLogsBatch,
    ) -> Result<AgentLogsReceipt> {
        self.ingest_batch(application_id, scope_id, Some(api_key_id), batch)
            .await
    }

    /// The optional key describes provenance, never invents an Application credential.
    async fn ingest_batch(
        &self,
        application_id: Uuid,
        scope_id: Uuid,
        api_key_id: Option<Uuid>,
        batch: AgentLogsBatch,
    ) -> Result<AgentLogsReceipt> {
        batch
            .validate()
            .map_err(|_| crate::errors::ControlPlaneError::InvalidInput("agent_logs_batch"))?;
        let at = OffsetDateTime::now_utc();
        let mut costs = Vec::with_capacity(batch.events.len());
        for event in &batch.events {
            costs.push(
                pricing::rate_usage(
                    &self.repository,
                    event.model_id.as_deref(),
                    at,
                    event.usage.as_ref(),
                    event.inherited,
                )
                .await?
                .cost(),
            );
        }
        self.repository
            .ingest_agent_logs(application_id, scope_id, api_key_id, &batch, &costs)
            .await
            .map_err(|error| match error.to_string().as_str() {
                "agent_logs.event_conflict" => {
                    crate::errors::ControlPlaneError::Conflict("agent_logs_event_conflict").into()
                }
                "agent_logs.ingestion_disabled" => {
                    crate::errors::ControlPlaneError::PermissionDenied(
                        "agent_logs_ingestion_disabled",
                    )
                    .into()
                }
                "agent_logs.application_type" => {
                    crate::errors::ControlPlaneError::PermissionDenied(
                        "agent_logs_application_type",
                    )
                    .into()
                }
                _ => error,
            })
    }

    pub async fn reprice_all(
        &self,
        application_id: Uuid,
        scope_id: Uuid,
    ) -> Result<AgentLogsRepriceSummary> {
        self.reprice_all_with_progress(application_id, scope_id, |_| Ok(()))
            .await
    }

    /// Stream committed record receipts without retaining a job-sized result set.
    pub async fn reprice_all_with_progress(
        &self,
        application_id: Uuid,
        scope_id: Uuid,
        mut progress: impl FnMut(&crate::ports::AgentLogsRepriceRecordReceipt) -> Result<()>,
    ) -> Result<AgentLogsRepriceSummary> {
        let at = OffsetDateTime::now_utc();
        let mut summary = AgentLogsRepriceSummary::default();
        let mut cursor = None;
        while let Some(receipt) = self
            .reprice_next_at(application_id, scope_id, cursor, at, &mut summary)
            .await?
        {
            cursor = Some(receipt.record_id);
            progress(&receipt)?;
        }
        Ok(summary)
    }

    /// Trusted maintenance command. Source facts and all non-cost projections remain intact.
    pub async fn reprice_next_record(
        &self,
        application_id: Uuid,
        scope_id: Uuid,
        after: Option<Uuid>,
    ) -> Result<Option<crate::ports::AgentLogsRepriceRecordReceipt>> {
        self.reprice_next_at(
            application_id,
            scope_id,
            after,
            OffsetDateTime::now_utc(),
            &mut AgentLogsRepriceSummary::default(),
        )
        .await
    }

    async fn reprice_next_at(
        &self,
        application_id: Uuid,
        scope_id: Uuid,
        after: Option<Uuid>,
        at: OffsetDateTime,
        summary: &mut AgentLogsRepriceSummary,
    ) -> Result<Option<crate::ports::AgentLogsRepriceRecordReceipt>> {
        let Some(record) = self
            .repository
            .next_agent_log_pricing_record(application_id, scope_id, after)
            .await?
        else {
            return Ok(None);
        };
        let mut costs = Vec::with_capacity(record.events.len());
        for event in &record.events {
            let rating = pricing::rate_usage(
                &self.repository,
                event.model_id.as_deref(),
                at,
                Some(&event.usage),
                event.inherited,
            )
            .await?;
            match &rating {
                pricing::Rating::Rated(_) => summary.rated_events += 1,
                pricing::Rating::Unmatched(_) => summary.unmatched_events += 1,
                pricing::Rating::Incomplete => summary.incomplete_events += 1,
                pricing::Rating::Skipped => summary.skipped_events += 1,
            }
            costs.push((event.event_id.clone(), rating.cost()));
        }
        let changed_events = self
            .repository
            .reprice_agent_log_record(application_id, scope_id, record.record_id, &costs)
            .await?;
        summary.records += 1;
        summary.usage_events += record.events.len() as u64;
        summary.changed_events += changed_events;
        Ok(Some(crate::ports::AgentLogsRepriceRecordReceipt {
            record_id: record.record_id,
            usage_events: record.events.len(),
            changed_events,
        }))
    }
}

impl<R> AgentLogsService<R>
where
    R: crate::ports::ApplicationRepository + OrchestrationRuntimeRepository + Clone,
{
    /// Authorized Console command: remove imported records, preserving the application.
    pub async fn delete(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        scope: crate::ports::AgentLogsDeleteScope,
    ) -> Result<crate::ports::AgentLogsDeleteReceipt> {
        scope.bounds().map_err(|_| {
            crate::errors::ControlPlaneError::InvalidInput("agent_logs_delete_time_range")
        })?;
        scope.ingested_at_before().map_err(|_| {
            crate::errors::ControlPlaneError::InvalidInput("agent_logs_delete_ingested_at_before")
        })?;
        let application = crate::application::ApplicationService::new(self.repository.clone())
            .load_application_for_operation_for_actor(
                actor,
                application_id,
                crate::application::ApplicationOperation::ApplicationsLogsDelete,
            )
            .await?;
        if application.application_type != domain::ApplicationType::AgentLogs {
            return Err(crate::errors::ControlPlaneError::InvalidInput(
                "agent_logs_application_type",
            )
            .into());
        }
        self.repository
            .delete_agent_logs(application_id, application.workspace_id, &scope)
            .await
            .map_err(|error| match error.to_string().as_str() {
                "agent_logs.delete_job_active" => {
                    crate::errors::ControlPlaneError::Conflict("agent_logs_delete_job_active")
                        .into()
                }
                "agent_logs.application_type" => {
                    crate::errors::ControlPlaneError::InvalidInput("agent_logs_application_type")
                        .into()
                }
                _ => error,
            })
    }
}
