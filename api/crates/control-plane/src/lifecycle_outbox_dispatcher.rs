mod observation;
pub use observation::{lifecycle_source_id, LifecycleSourceObserver};
use std::{sync::Arc, time::Duration as StdDuration};

use anyhow::Result;
use async_trait::async_trait;
use control_plane_contracts::ports::{
    CommunicationCommandTermination, LifecycleClaimLost, LifecycleDeliveryBlocked,
    LifecycleDeliveryPauseReason, LifecycleOutboxRecord, LifecycleOutboxRepository,
};
use extension_contracts::{
    CompletionOutcome, CompletionTerminal, LifecycleContract, LifecycleOperationId,
};
use serde::{Deserialize, Serialize};
use time::{Duration, OffsetDateTime};
use uuid::Uuid;

/// Delay after an empty durable scan. Smaller test/configured intervals scale the ceiling too.
/// Local single-consumer wakeups use retained Notify permits; the timer reconciles remote writes.
pub struct IdleBackoff {
    base: StdDuration,
    current: StdDuration,
    ceiling: StdDuration,
}
impl IdleBackoff {
    pub fn new(base: StdDuration) -> Self {
        Self {
            base,
            current: base,
            ceiling: base.saturating_mul(25).min(StdDuration::from_secs(5)),
        }
    }
    pub fn reset(&mut self) {
        self.current = self.base;
    }
    pub fn next_idle(&mut self) -> StdDuration {
        let delay = self.current;
        self.current = delay.saturating_mul(2).min(self.ceiling);
        delay
    }
    /// Do not insert a timer between successfully claimed batches.
    pub async fn after_poll(&mut self, worked: bool) {
        if worked {
            self.reset()
        } else {
            tokio::time::sleep(self.next_idle()).await
        }
    }
    pub async fn wait(&mut self, wake: &tokio::sync::Notify) {
        tokio::select! { _=wake.notified()=>self.reset(), _=tokio::time::sleep(self.next_idle())=>{} }
    }
}
#[cfg(test)]
#[path = "_tests/lifecycle_outbox_backoff.rs"]
mod backoff_tests;

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LifecycleFactDeliveryCompletion {
    pub event_id: Uuid,
    pub attempt_count: i32,
    pub claim_id: Uuid,
}

impl LifecycleContract for LifecycleFactDeliveryCompletion {
    const CONTRACT_ID: &'static str = "lifecycle-fact-delivery";
    const CONTRACT_VERSION: &'static str = "1";
}

#[async_trait]
pub trait LifecycleFactDeliveryPort: Send + Sync {
    async fn deliver(&self, fact: &LifecycleOutboxRecord) -> Result<()>;
    /// Registered command consumers must commit their Host failure receipt before transport ACK.
    /// Other lifecycle contracts never invoke this command-specific terminal owner.
    async fn terminate_command(
        &self,
        _fact: &LifecycleOutboxRecord,
        _termination: CommunicationCommandTermination,
    ) -> Result<()> {
        anyhow::bail!("communication command terminal owner unavailable")
    }
}

pub trait LifecycleDeliveryCompletionPort: Send + Sync {
    fn complete(&self, outcome: CompletionOutcome<LifecycleFactDeliveryCompletion>);
}

#[derive(Clone)]
pub struct LifecycleOutboxDispatcher<R> {
    repository: R,
    observer: Option<Arc<dyn control_plane_contracts::ports::LifecycleFactObserver>>,
    delivery: Arc<dyn LifecycleFactDeliveryPort>,
    completion: Arc<dyn LifecycleDeliveryCompletionPort>,
    worker_id: Uuid,
    claim_limit: u32,
    claim_lease: Duration,
    delivery_deadline: StdDuration,
    poll_interval: StdDuration,
    batch: Arc<tokio::sync::Mutex<()>>,
    closed: Arc<std::sync::Mutex<bool>>,
}

impl<R> LifecycleOutboxDispatcher<R>
where
    R: LifecycleOutboxRepository + Clone + Send + Sync + 'static,
{
    pub fn new(
        repository: R,
        delivery: Arc<dyn LifecycleFactDeliveryPort>,
        completion: Arc<dyn LifecycleDeliveryCompletionPort>,
    ) -> Self {
        Self {
            repository,
            observer: None,
            delivery,
            completion,
            worker_id: Uuid::now_v7(),
            claim_limit: 32,
            claim_lease: Duration::seconds(30),
            delivery_deadline: StdDuration::from_secs(10),
            poll_interval: StdDuration::from_millis(500),
            batch: Arc::new(tokio::sync::Mutex::new(())),
            closed: Arc::new(std::sync::Mutex::new(false)),
        }
    }

    pub fn with_lifecycle_observer(
        mut self,
        observer: Arc<dyn control_plane_contracts::ports::LifecycleFactObserver>,
    ) -> Self {
        self.observer = Some(observer);
        self
    }

    pub async fn run_once(&self) -> Result<usize> {
        let _batch = self
            .batch
            .try_lock()
            .map_err(|_| anyhow::anyhow!("lifecycle dispatcher batch already active"))?;
        // This check reserves the one active batch before any asynchronous repository work.
        if *self.closed.lock().unwrap_or_else(|e| e.into_inner()) {
            return Ok(0);
        }
        let facts = self
            .repository
            .claim_lifecycle_facts(self.worker_id, self.claim_limit, self.claim_lease)
            .await?;
        if facts.len() > self.claim_limit as usize {
            anyhow::bail!("lifecycle repository exceeded claim batch capacity");
        }
        let count = facts.len();
        // Start the bounded claimed batch together; no queued claim expires behind slow siblings.
        let mut attempts = tokio::task::JoinSet::new();
        for fact in facts {
            // The original repository has committed this queue claim; observation precedes
            // any handler result, deadline/fence decision, retry or terminal ACK.
            if let Some(observer) = &self.observer {
                observer.consumed(&fact, &self.worker_id.to_string());
            }
            let dispatcher = self.clone();
            attempts.spawn(async move { dispatcher.dispatch_claim(fact).await });
        }
        let mut failure = None;
        while let Some(result) = attempts.join_next().await {
            match result {
                Ok(Ok(())) => {}
                Ok(Err(error)) => {
                    failure.get_or_insert(error);
                }
                Err(error) => {
                    failure.get_or_insert(anyhow::Error::from(error));
                }
            }
        }
        if let Some(error) = failure {
            return Err(error);
        }
        Ok(count)
    }

    async fn dispatch_claim(&self, fact: LifecycleOutboxRecord) -> Result<()> {
        let claim_id = fact.claim_id.ok_or(LifecycleClaimLost)?;
        let remaining =
            fact.claim_expires_at.ok_or(LifecycleClaimLost)? - OffsetDateTime::now_utc();
        let remaining = StdDuration::try_from(remaining).map_err(|_| LifecycleClaimLost)?;
        if remaining.is_zero() {
            return Ok(());
        }
        let command = fact.contract_id == extension_contracts::COMMUNICATION_COMMAND_POINT;
        // A reclaimed command may have run before its process/ACK was lost. Its durable result
        // wins when present; otherwise terminate as unknown without invoking the worker again.
        let (terminal, error) = if command && fact.attempt_count > 1 {
            (
                CompletionTerminal::Failed,
                Some(anyhow::anyhow!("previous command delivery outcome unknown")),
            )
        } else {
            match tokio::time::timeout(
                self.delivery_deadline.min(remaining),
                control_plane_contracts::ports::with_lifecycle_workflow_ancestors(
                    fact.observation_context
                        .as_ref()
                        .map(|context| context.workflow_ancestor_ids.clone())
                        .unwrap_or_default(),
                    self.delivery.deliver(&fact),
                ),
            )
            .await
            {
                Ok(Ok(())) => (CompletionTerminal::Succeeded, None),
                Ok(Err(error)) => (CompletionTerminal::Failed, Some(error)),
                Err(_) => (
                    CompletionTerminal::TimedOut,
                    Some(anyhow::anyhow!(
                        "lifecycle subscriber delivery deadline elapsed"
                    )),
                ),
            }
        };
        let update = if let Some(error) = error {
            let blocked = error
                .downcast_ref::<LifecycleDeliveryBlocked>()
                .map(|e| e.0)
                .or_else(|| {
                    (fact.attempt_count >= 5)
                        .then_some(LifecycleDeliveryPauseReason::RetryBudgetExhausted)
                });
            if command {
                let termination = blocked
                    .map(CommunicationCommandTermination::Unavailable)
                    .unwrap_or(CommunicationCommandTermination::OutcomeUnknown);
                match self.delivery.terminate_command(&fact, termination).await {
                    Ok(()) => {
                        self.repository
                            .mark_lifecycle_fact_delivered(
                                fact.event_id,
                                &fact.subscriber_id,
                                self.worker_id,
                                claim_id,
                            )
                            .await
                    }
                    // Leave the claim recoverable if the receipt transaction failed. On reclaim
                    // the command is terminalized before any possible worker admission.
                    Err(error) => Err(error),
                }
            } else if let Some(reason) = blocked {
                self.repository
                    .pause_lifecycle_fact(
                        fact.event_id,
                        &fact.subscriber_id,
                        self.worker_id,
                        claim_id,
                        reason,
                    )
                    .await
            } else {
                // Persist bounded diagnostic text; a large worker error must not strand a claim.
                let message = error.to_string();
                let message = if message.is_empty() {
                    "lifecycle subscriber failed".to_string()
                } else {
                    message
                };
                let mut end = message.len().min(4096);
                while !message.is_char_boundary(end) {
                    end -= 1;
                }
                self.repository
                    .retry_lifecycle_fact(
                        fact.event_id,
                        &fact.subscriber_id,
                        self.worker_id,
                        claim_id,
                        OffsetDateTime::now_utc()
                            + Duration::seconds(i64::from(fact.attempt_count.clamp(1, 60))),
                        &message[..end],
                    )
                    .await
            }
        } else {
            self.repository
                .mark_lifecycle_fact_delivered(
                    fact.event_id,
                    &fact.subscriber_id,
                    self.worker_id,
                    claim_id,
                )
                .await
        };
        if let Err(error) = update {
            if error.downcast_ref::<LifecycleClaimLost>().is_none() {
                return Err(error);
            }
            // Completion describes this attempt only; losing a fence never mutates the new claim.
            tracing::info!(event_id = %fact.event_id, %claim_id, "lifecycle attempt lost its claim fence");
        }
        self.completion.complete(CompletionOutcome::new(
            LifecycleOperationId::new(format!("{}:{claim_id}", fact.event_id))?,
            terminal,
            (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64,
            LifecycleFactDeliveryCompletion {
                event_id: fact.event_id,
                attempt_count: fact.attempt_count,
                claim_id,
            },
        ));
        Ok(())
    }

    pub fn spawn(self) -> LifecycleOutboxWorker {
        let (stop, receiver) = tokio::sync::watch::channel(false);
        let closed = self.closed.clone();
        let task = tokio::spawn(self.run_until_closed(receiver));
        LifecycleOutboxWorker {
            stop,
            closed,
            task: tokio::sync::Mutex::new(Some(task)),
        }
    }

    async fn run_until_closed(self, mut stop: tokio::sync::watch::Receiver<bool>) {
        let mut backoff = IdleBackoff::new(self.poll_interval);
        loop {
            if *stop.borrow() {
                break;
            }
            // Never select cancellation against a claimed batch: it finishes its durable updates.
            match self.run_once().await {
                Ok(0) => {}
                Ok(_) => {
                    backoff.reset();
                    continue;
                }
                Err(error) => {
                    backoff.reset();
                    tracing::error!(%error, worker_id = %self.worker_id, "lifecycle outbox dispatch failed");
                }
            }
            tokio::select! {
                _ = stop.changed() => { if *stop.borrow() { break; } }
                _ = tokio::time::sleep(backoff.next_idle()) => {}
            }
        }
    }
}

pub struct LifecycleOutboxWorker {
    stop: tokio::sync::watch::Sender<bool>,
    closed: Arc<std::sync::Mutex<bool>>,
    task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}
impl LifecycleOutboxWorker {
    pub fn close(&self) {
        *self.closed.lock().unwrap_or_else(|e| e.into_inner()) = true;
        self.stop.send_replace(true);
    }
    pub async fn wait(&self, budget: StdDuration) -> Result<()> {
        let mut slot = self.task.lock().await;
        if let Some(task) = slot.as_mut() {
            tokio::time::timeout(budget, task).await.map_err(|_| {
                anyhow::anyhow!("lifecycle dispatcher batch unfinished; durable backlog preserved")
            })??;
            *slot = None;
        }
        Ok(())
    }
}
impl Drop for LifecycleOutboxWorker {
    fn drop(&mut self) {
        self.close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use control_plane_contracts::ports::{LifecycleOutboxStatus, RecordLifecycleFactInput};
    use std::sync::Mutex;

    #[derive(Clone)]
    pub(super) struct MemoryRepository {
        pub(super) record: LifecycleOutboxRecord,
        pub(super) completed: Arc<Mutex<Option<LifecycleOutboxStatus>>>,
    }

    #[async_trait]
    impl LifecycleOutboxRepository for MemoryRepository {
        async fn pause_lifecycle_fact(
            &self,
            _event_id: Uuid,
            _subscriber_id: &str,
            _worker_id: Uuid,
            _claim_id: Uuid,
            reason: LifecycleDeliveryPauseReason,
        ) -> Result<LifecycleOutboxRecord> {
            *self.completed.lock().unwrap() = Some(LifecycleOutboxStatus::Paused);
            let mut record = self.record.clone();
            record.status = LifecycleOutboxStatus::Paused;
            record.pause_reason = Some(reason);
            Ok(record)
        }

        async fn record_lifecycle_fact(
            &self,
            _input: &RecordLifecycleFactInput,
        ) -> Result<LifecycleOutboxRecord> {
            anyhow::bail!("unused")
        }

        async fn claim_lifecycle_facts(
            &self,
            worker_id: Uuid,
            _limit: u32,
            _claim_lease: Duration,
        ) -> Result<Vec<LifecycleOutboxRecord>> {
            let mut record = self.record.clone();
            record.claimed_by = Some(worker_id);
            Ok(vec![record])
        }

        async fn mark_lifecycle_fact_delivered(
            &self,
            _event_id: Uuid,
            _subscriber_id: &str,
            _worker_id: Uuid,
            _claim_id: Uuid,
        ) -> Result<LifecycleOutboxRecord> {
            *self.completed.lock().unwrap() = Some(LifecycleOutboxStatus::Delivered);
            Ok(self.record.clone())
        }

        async fn retry_lifecycle_fact(
            &self,
            _event_id: Uuid,
            _subscriber_id: &str,
            _worker_id: Uuid,
            _claim_id: Uuid,
            _available_at: OffsetDateTime,
            _error: &str,
        ) -> Result<LifecycleOutboxRecord> {
            *self.completed.lock().unwrap() = Some(LifecycleOutboxStatus::Pending);
            Ok(self.record.clone())
        }
    }

    struct Delivery(bool);

    #[async_trait]
    impl LifecycleFactDeliveryPort for Delivery {
        async fn deliver(&self, _fact: &LifecycleOutboxRecord) -> Result<()> {
            if self.0 {
                Ok(())
            } else {
                anyhow::bail!("subscriber unavailable")
            }
        }
    }

    #[derive(Default)]
    struct Completion(Arc<Mutex<Vec<CompletionTerminal>>>);

    impl LifecycleDeliveryCompletionPort for Completion {
        fn complete(&self, outcome: CompletionOutcome<LifecycleFactDeliveryCompletion>) {
            self.0.lock().unwrap().push(outcome.terminal());
        }
    }

    pub(super) fn repository() -> MemoryRepository {
        MemoryRepository {
            record: LifecycleOutboxRecord {
                observation_context: None,
                event_id: Uuid::now_v7(),
                transaction_id: Uuid::now_v7(),
                contract_id: "model_definition.committed".to_string(),
                contract_version: "1".to_string(),
                canonical_payload: b"{}".to_vec(),
                occurred_at: OffsetDateTime::now_utc(),
                graph_fingerprint: "graph-v1".to_string(),
                subscriber_id: "subscriber-a".to_string(),
                handler_id: "handler-a".to_string(),
                handler_version: "v1".to_string(),
                status: LifecycleOutboxStatus::Claimed,
                attempt_count: 1,
                available_at: OffsetDateTime::now_utc(),
                claimed_by: None,
                claimed_at: Some(OffsetDateTime::now_utc()),
                claim_id: Some(Uuid::now_v7()),
                claim_expires_at: Some(OffsetDateTime::now_utc() + Duration::seconds(30)),
                pause_reason: None,
                paused_at: None,
                delivered_at: None,
            },
            completed: Arc::new(Mutex::new(None)),
        }
    }

    #[tokio::test]
    async fn successful_delivery_is_acked_and_completed() {
        let repository = repository();
        let completion = Arc::new(Completion::default());
        let dispatcher = LifecycleOutboxDispatcher::new(
            repository.clone(),
            Arc::new(Delivery(true)),
            completion.clone(),
        );
        assert_eq!(dispatcher.run_once().await.unwrap(), 1);
        assert_eq!(
            *repository.completed.lock().unwrap(),
            Some(LifecycleOutboxStatus::Delivered)
        );
        assert_eq!(
            completion.0.lock().unwrap().as_slice(),
            &[CompletionTerminal::Succeeded]
        );
    }

    #[tokio::test]
    async fn failed_delivery_is_requeued_and_completed_as_failed() {
        let repository = repository();
        let completion = Arc::new(Completion::default());
        let dispatcher = LifecycleOutboxDispatcher::new(
            repository.clone(),
            Arc::new(Delivery(false)),
            completion.clone(),
        );
        assert_eq!(dispatcher.run_once().await.unwrap(), 1);
        assert_eq!(
            *repository.completed.lock().unwrap(),
            Some(LifecycleOutboxStatus::Pending)
        );
        assert_eq!(
            completion.0.lock().unwrap().as_slice(),
            &[CompletionTerminal::Failed]
        );
    }

    #[derive(Clone)]
    struct BatchRepository {
        records: Vec<LifecycleOutboxRecord>,
        delivered: Arc<Mutex<Vec<String>>>,
        retried: Arc<Mutex<Vec<String>>>,
    }

    #[async_trait]
    impl LifecycleOutboxRepository for BatchRepository {
        async fn pause_lifecycle_fact(
            &self,
            _event_id: Uuid,
            _subscriber_id: &str,
            _worker_id: Uuid,
            _claim_id: Uuid,
            _reason: LifecycleDeliveryPauseReason,
        ) -> Result<LifecycleOutboxRecord> {
            anyhow::bail!("pause unused in this fixture")
        }

        async fn record_lifecycle_fact(
            &self,
            _input: &RecordLifecycleFactInput,
        ) -> Result<LifecycleOutboxRecord> {
            anyhow::bail!("unused")
        }

        async fn claim_lifecycle_facts(
            &self,
            worker_id: Uuid,
            _limit: u32,
            _claim_lease: Duration,
        ) -> Result<Vec<LifecycleOutboxRecord>> {
            Ok(self
                .records
                .iter()
                .cloned()
                .map(|mut record| {
                    record.claimed_by = Some(worker_id);
                    record
                })
                .collect())
        }

        async fn mark_lifecycle_fact_delivered(
            &self,
            _event_id: Uuid,
            subscriber_id: &str,
            _worker_id: Uuid,
            _claim_id: Uuid,
        ) -> Result<LifecycleOutboxRecord> {
            self.delivered
                .lock()
                .unwrap()
                .push(subscriber_id.to_string());
            Ok(self.records[0].clone())
        }

        async fn retry_lifecycle_fact(
            &self,
            _event_id: Uuid,
            subscriber_id: &str,
            _worker_id: Uuid,
            _claim_id: Uuid,
            _available_at: OffsetDateTime,
            _error: &str,
        ) -> Result<LifecycleOutboxRecord> {
            self.retried.lock().unwrap().push(subscriber_id.to_string());
            Ok(self.records[0].clone())
        }
    }

    struct HangingFirstDelivery;

    #[async_trait]
    impl LifecycleFactDeliveryPort for HangingFirstDelivery {
        async fn deliver(&self, fact: &LifecycleOutboxRecord) -> Result<()> {
            if fact.subscriber_id == "subscriber-hung" {
                std::future::pending::<()>().await;
            }
            Ok(())
        }
    }

    #[tokio::test]
    async fn hung_subscriber_times_out_and_does_not_block_later_delivery() {
        let mut hung = repository().record;
        hung.subscriber_id = "subscriber-hung".to_string();
        let mut healthy = repository().record;
        healthy.subscriber_id = "subscriber-healthy".to_string();
        let repository = BatchRepository {
            records: vec![hung, healthy],
            delivered: Arc::new(Mutex::new(Vec::new())),
            retried: Arc::new(Mutex::new(Vec::new())),
        };
        let completion = Arc::new(Completion::default());
        let mut dispatcher = LifecycleOutboxDispatcher::new(
            repository.clone(),
            Arc::new(HangingFirstDelivery),
            completion.clone(),
        );
        dispatcher.delivery_deadline = StdDuration::from_millis(10);

        assert_eq!(dispatcher.run_once().await.unwrap(), 2);
        assert_eq!(
            repository.retried.lock().unwrap().as_slice(),
            ["subscriber-hung"]
        );
        assert_eq!(
            repository.delivered.lock().unwrap().as_slice(),
            ["subscriber-healthy"]
        );
        let completions = completion.0.lock().unwrap();
        assert_eq!(completions.len(), 2);
        assert!(completions.contains(&CompletionTerminal::TimedOut));
        assert!(completions.contains(&CompletionTerminal::Succeeded));
    }
    struct BlockedDelivery;
    #[async_trait]
    impl LifecycleFactDeliveryPort for BlockedDelivery {
        async fn deliver(&self, _fact: &LifecycleOutboxRecord) -> Result<()> {
            Err(
                LifecycleDeliveryBlocked(LifecycleDeliveryPauseReason::FrozenGraphUnavailable)
                    .into(),
            )
        }
    }
    #[tokio::test]
    async fn root_2007_ac_007_dispatcher_pauses_unavailable_and_exhausted_attempts() {
        for unavailable in [true, false] {
            let mut repository = repository();
            repository.record.attempt_count = if unavailable { 1 } else { 5 };
            let delivery: Arc<dyn LifecycleFactDeliveryPort> = if unavailable {
                Arc::new(BlockedDelivery)
            } else {
                Arc::new(Delivery(false))
            };
            let dispatcher = LifecycleOutboxDispatcher::new(
                repository.clone(),
                delivery,
                Arc::new(Completion::default()),
            );
            assert_eq!(dispatcher.run_once().await.unwrap(), 1);
            assert_eq!(
                *repository.completed.lock().unwrap(),
                Some(LifecycleOutboxStatus::Paused)
            );
        }
    }

    struct CommandTerminalDelivery {
        calls: std::sync::atomic::AtomicUsize,
        completed: Arc<Mutex<Option<CommunicationCommandTermination>>>,
        fail_commit: bool,
    }
    #[async_trait]
    impl LifecycleFactDeliveryPort for CommandTerminalDelivery {
        async fn deliver(&self, _fact: &LifecycleOutboxRecord) -> Result<()> {
            self.calls.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Err(LifecycleDeliveryBlocked(LifecycleDeliveryPauseReason::AuthorityRevoked).into())
        }
        async fn terminate_command(
            &self,
            _fact: &LifecycleOutboxRecord,
            reason: CommunicationCommandTermination,
        ) -> Result<()> {
            if self.fail_commit {
                anyhow::bail!("receipt storage unavailable");
            }
            *self.completed.lock().unwrap() = Some(reason);
            Ok(())
        }
    }

    #[tokio::test]
    async fn communication_command_dispatcher_requires_terminal_receipt_before_ack_and_never_replays(
    ) {
        for (attempt, fail_commit) in [(1, false), (1, true), (2, false), (5, false)] {
            let mut repository = repository();
            repository.record.contract_id = extension_contracts::COMMUNICATION_COMMAND_POINT.into();
            repository.record.contract_version = "1".into();
            repository.record.attempt_count = attempt;
            let delivery = Arc::new(CommandTerminalDelivery {
                calls: Default::default(),
                completed: Default::default(),
                fail_commit,
            });
            let dispatcher = LifecycleOutboxDispatcher::new(
                repository.clone(),
                delivery.clone(),
                Arc::new(Completion::default()),
            );
            assert_eq!(dispatcher.run_once().await.is_err(), fail_commit);
            assert_eq!(
                delivery.calls.load(std::sync::atomic::Ordering::SeqCst),
                if attempt == 1 { 1 } else { 0 }
            );
            if fail_commit {
                assert!(
                    repository.completed.lock().unwrap().is_none(),
                    "never park the outbox before its barrier receipt commits"
                );
            } else {
                assert_eq!(
                    *repository.completed.lock().unwrap(),
                    Some(LifecycleOutboxStatus::Delivered)
                );
                let terminal = delivery.completed.lock().unwrap();
                match (attempt, terminal.as_ref().unwrap()) {
                    (
                        1,
                        CommunicationCommandTermination::Unavailable(
                            LifecycleDeliveryPauseReason::AuthorityRevoked,
                        ),
                    )
                    | (2, CommunicationCommandTermination::OutcomeUnknown)
                    | (
                        5,
                        CommunicationCommandTermination::Unavailable(
                            LifecycleDeliveryPauseReason::RetryBudgetExhausted,
                        ),
                    ) => {}
                    other => panic!("unexpected command terminal decision: {other:?}"),
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "_tests/lifecycle_outbox_budgets.rs"]
mod budget_tests;

#[cfg(test)]
#[path = "_tests/lifecycle_source_observation.rs"]
mod source_observation_tests;
