//! Queue owned serialized bytes, not a JSON tree with unknown spare capacity.
//! Each item owns its byte reservation until dequeue, including receiver teardown.
use super::CompiledTapPredicate;
use serde_json::Value;
use std::sync::Arc;
use tokio::sync::{mpsc, OwnedSemaphorePermit, Semaphore};

struct Item {
    policy: Arc<CompiledTapPredicate>,
    body: Box<[u8]>,
    _reservation: OwnedSemaphorePermit,
}
pub(super) const OVERHEAD: usize = std::mem::size_of::<Item>();
#[derive(Clone)]
pub(super) struct Sender {
    tx: mpsc::UnboundedSender<Item>,
    budget: Arc<Semaphore>,
}
pub(super) struct Receiver(mpsc::UnboundedReceiver<Item>, Option<Item>);

pub(super) fn channel(bytes: usize) -> (Sender, Receiver) {
    let (tx, rx) = mpsc::unbounded_channel();
    (
        Sender {
            tx,
            budget: Arc::new(Semaphore::new(bytes)),
        },
        Receiver(rx, None),
    )
}
impl Sender {
    pub(super) fn is_closed(&self) -> bool {
        self.tx.is_closed()
    }
    pub(super) fn try_send(&self, policy: &Arc<CompiledTapPredicate>, record: Value) -> bool {
        let body = serde_json::to_vec(&record)
            .expect("JSON span")
            .into_boxed_slice();
        let Ok(cost) = u32::try_from(body.len() + OVERHEAD) else {
            return false;
        };
        let Ok(permit) = self.budget.clone().try_acquire_many_owned(cost) else {
            return false;
        };
        self.tx
            .send(Item {
                policy: policy.clone(),
                body,
                _reservation: permit,
            })
            .is_ok()
    }
}
impl Item {
    fn decode(self) -> (Arc<CompiledTapPredicate>, Value) {
        (
            self.policy,
            serde_json::from_slice(&self.body).expect("host-encoded JSON span"),
        )
    }
}
impl Receiver {
    #[cfg(test)]
    pub(super) fn try_recv(
        &mut self,
    ) -> Result<(Arc<CompiledTapPredicate>, Value), mpsc::error::TryRecvError> {
        self.0.try_recv().map(Item::decode)
    }
    pub(super) async fn recv_many(
        &mut self,
        batch: &mut Vec<(Arc<CompiledTapPredicate>, Value)>,
    ) -> usize {
        let first = match self.1.take() {
            Some(item) => item,
            None => {
                let Some(item) = self.0.recv().await else {
                    return 0;
                };
                item
            }
        };
        let mut bytes = first.body.len() + OVERHEAD;
        batch.push(first.decode());
        let flush = tokio::time::Instant::now() + std::time::Duration::from_millis(10);
        while tokio::time::Instant::now() < flush {
            let Ok(Some(item)) = tokio::time::timeout_at(flush, self.0.recv()).await else {
                break;
            };
            bytes += item.body.len() + OVERHEAD;
            if bytes > extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES {
                self.1 = Some(item);
                break;
            }
            batch.push(item.decode());
        }
        batch.len()
    }
}
