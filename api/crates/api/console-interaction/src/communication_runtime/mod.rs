//! Host lifecycle for durable communication receive and execution. Provider credentials stay here.
use std::{collections::HashMap, sync::Arc, time::Duration};

use anyhow::{ensure, Context, Result};
use control_plane::lifecycle_outbox_dispatcher::IdleBackoff;
use control_plane::ports::{NotificationRepository, WorkspaceRepository};
use domain::{
    ActorContext, CommunicationBindingRecord, NotificationInstanceRecord,
    NotificationInstanceStatus, UserStatus,
};
use extension_contracts::{
    NotificationAuthorizationStatus, NotificationRuntimeInput, NotificationTypeDescriptor,
};
use serde_json::Value;
use tokio::{sync::watch, task::JoinSet};
use uuid::Uuid;

use crate::{app_state::ApiState, notification_runtime::ManagedNotificationProvider};

test_support_item! { , []
mod activity;
}
mod provider_activity;
pub use commands::event_replies::sender_for_event as event_notification_sender;
pub use provider_activity::scope_event_activity;
mod attachments;
pub use activity::CommunicationActivity;
pub(crate) mod command_capabilities;
test_support_item! { , []
mod commands;
}
mod execution;
mod turn_inputs;
test_support_item! { , []
mod turns;
}
pub use execution::validate_binding;
test_support_item! { , []
mod receive;
}
test_support_item! { , []
mod request;
}
pub(crate) mod scoped_tools;

test_support_item! { , []
const LEASE_SECONDS: u32 = 120;
}
// Each durable consumer has its own retained permit; competing lanes must not steal wakeups.
#[derive(Default)]
struct ChannelWakes {
    admission: tokio::sync::Notify,
    effects: tokio::sync::Notify,
    delivery: tokio::sync::Notify,
    turns: tokio::sync::Notify,
    execution: Arc<tokio::sync::Notify>,
}
impl ChannelWakes {
    fn inputs_committed(&self) {
        self.admission.notify_one();
        self.turns.notify_one();
        self.execution.notify_one();
    }
}

fn scan_delay(backoff: &mut IdleBackoff, changed: bool) -> Duration {
    if changed {
        backoff.reset();
    }
    backoff.next_idle()
}

#[cfg(test)]
#[path = "_tests/polling.rs"]
mod polling_tests;

const RETRY_DELAY: Duration = Duration::from_secs(2);

use api_host_kernel::resource_import_ports::CurrentGenerationSource;
type Source = Arc<dyn CurrentGenerationSource>;

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub struct FixedGeneration(pub api_host_kernel::generation_dispatch::GenerationLease);
#[cfg(any(test, feature = "test-support"))]
impl CurrentGenerationSource for FixedGeneration {
    fn current_generation(&self) -> Option<api_host_kernel::generation_dispatch::GenerationLease> {
        Some(api_host_kernel::generation_dispatch::GenerationLease {
            state: self.0.state.clone(),
            owner: self.0.owner.clone(),
        })
    }
}
#[cfg(any(test, feature = "test-support"))]
fn fixed_source(state: Arc<ApiState>) -> Source {
    let owner = crate::generation_dispatch::GenerationDispatch::acquire(&state)
        .expect("fixture must publish its generation");
    Arc::new(FixedGeneration(
        api_host_kernel::generation_dispatch::GenerationLease { state, owner },
    ))
}
pub struct CommunicationWorker {
    stop: watch::Sender<bool>,
    task: tokio::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
}
impl CommunicationWorker {
    #[cfg(any(test, feature = "test-support"))]
    pub fn spawn(
        state: Arc<ApiState>,
        owner: Arc<crate::generation_dispatch::GenerationDispatch>,
    ) -> Self {
        Self::spawn_current(Arc::new(FixedGeneration(
            api_host_kernel::generation_dispatch::GenerationLease { state, owner },
        )))
    }
    pub fn spawn_current(source: Source) -> Self {
        let (stop, signal) = watch::channel(false);
        Self {
            stop,
            task: tokio::sync::Mutex::new(Some(tokio::spawn(supervise(source, signal)))),
        }
    }

    pub async fn stop(&self) {
        let _ = self.stop.send(true);
        if let Some(task) = self.task.lock().await.take() {
            let _ = task.await;
        }
    }
}

async fn supervise(source: Source, mut stop: watch::Receiver<bool>) {
    let mut workers = HashMap::<(Uuid, Uuid), watch::Sender<bool>>::new();
    let mut tasks = JoinSet::new();
    let mut backoff = IdleBackoff::new(RETRY_DELAY);
    let mut changed = false;
    loop {
        tokio::select! {
            _ = stop.changed() => break,
            _ = tokio::time::sleep(scan_delay(&mut backoff, changed)) => {
                let Some(lease) = source.current_generation() else { break };
                let bindings = lease.notification_service.enabled_bound_channels().await;
                drop(lease);
                changed = false;
                if let Ok(bindings) = bindings {
                    workers.retain(|key, signal| {
                        let active = !signal.is_closed() && bindings.iter().any(|b| (b.workspace_id,b.instance_id)==*key);
                        if !active { changed = true; let _ = signal.send(true); }
                        active
                    });
                    for binding in bindings {
                        let key = (binding.workspace_id, binding.instance_id);
                        if workers.contains_key(&key) { continue; }
                        let (signal, receiver) = watch::channel(false);
                        changed = true;
                        workers.insert(key, signal);
                        let source = source.clone();
                        tasks.spawn(async move {
                            let wakes=ChannelWakes::default();
                            tokio::join!(
                                receive::run_current(source.clone(), key, receiver.clone(), &wakes),
                                commands::run_current(source.clone(), key, receiver.clone(), &wakes),
                                turns::run_current(source.clone(), key, receiver.clone(), &wakes),
                                execution::run_current(source, key, receiver, wakes.execution.clone()),
                            );
                            key
                        });
                    }
                }
            }
            Some(result) = tasks.join_next(), if !tasks.is_empty() => {
                changed = true;
                if let Ok(key) = result {
                    if workers.get(&key).is_some_and(|sender| sender.is_closed()) { workers.remove(&key); }
                }
            }
        }
    }
    for signal in workers.values() {
        let _ = signal.send(true);
    }
    // Each child stops at its select boundary. RunStarted/SendStarted durable reservations
    // make interrupted external work non-replayable on restart.
    while tasks.join_next().await.is_some() {}
}

test_support_item! { , []
async fn active_binding(state: &ApiState, key: (Uuid, Uuid)) -> Result<CommunicationBindingRecord> {
    state
        .notification_service
        .enabled_bound_channels()
        .await?
        .into_iter()
        .find(|b| (b.workspace_id, b.instance_id) == key)
        .context("channel_disabled")
}
}

async fn actor(state: &ApiState, binding: &CommunicationBindingRecord) -> Result<ActorContext> {
    actor_for_binding(&state.store, binding).await
}

test_support_item! { pub(crate), []
async fn actor_for_binding(
    store: &storage_durable_postgres::MainDurableStore,
    binding: &CommunicationBindingRecord,
) -> Result<ActorContext> {
    binding_actor(store,binding.actor_user_id,binding.workspace_id).await
}
}

// Resolve the live authority in the bound workspace, not the user's default workspace.
trait BindingAuthority {
    async fn status(&self, user: Uuid) -> Result<Option<UserStatus>>;
    async fn tenant(&self, user: Uuid, workspace: Uuid) -> Result<Option<Uuid>>;
    async fn roles(&self, user: Uuid, tenant: Uuid, workspace: Uuid) -> Result<ActorContext>;
}
impl BindingAuthority for storage_durable_postgres::MainDurableStore {
    async fn status(&self, user: Uuid) -> Result<Option<UserStatus>> {
        Ok(self.find_user_by_id(user).await?.map(|u| u.status))
    }
    async fn tenant(&self, user: Uuid, workspace: Uuid) -> Result<Option<Uuid>> {
        Ok(self
            .get_accessible_workspace(user, workspace)
            .await?
            .map(|w| w.tenant_id))
    }
    async fn roles(&self, user: Uuid, tenant: Uuid, workspace: Uuid) -> Result<ActorContext> {
        self.load_actor_context(user, tenant, workspace, None).await
    }
}
async fn binding_actor(
    store: &impl BindingAuthority,
    user: Uuid,
    workspace: Uuid,
) -> Result<ActorContext> {
    ensure!(
        store.status(user).await?.context("actor_missing")? == UserStatus::Active,
        "actor_disabled"
    );
    let tenant = store
        .tenant(user, workspace)
        .await?
        .context("workspace_access_denied")?;
    store.roles(user, tenant, workspace).await
}

struct ProviderContext {
    actor: ActorContext,
    instance: NotificationInstanceRecord,
    descriptor: NotificationTypeDescriptor,
    config: Value,
    authorization: control_plane::ports::NotificationAuthorizationSnapshot,
    provider: ManagedNotificationProvider,
}
impl ProviderContext {
    async fn load(state: &ApiState, binding: &CommunicationBindingRecord) -> Result<Self> {
        let actor = actor(state, binding).await?;
        let instance = state
            .store
            .get_notification_instance(binding.workspace_id, binding.instance_id)
            .await?
            .context("channel_missing")?;
        ensure!(
            instance.status == NotificationInstanceStatus::Enabled,
            "channel_disabled"
        );
        let entry = state
            .notification_service
            .type_entry(&actor, &instance.type_code, instance.installation_id)
            .await
            .map_err(|error| {
                match error.downcast_ref::<control_plane::errors::ControlPlaneError>() {
                    Some(control_plane::errors::ControlPlaneError::Conflict(
                        "type_unavailable",
                    )) => anyhow::anyhow!("channel_type_unavailable"),
                    _ => error,
                }
            })?;
        ensure!(
            entry.available && entry.descriptor.receive.is_some(),
            "receive_unavailable"
        );
        let mut config = instance
            .config_json
            .as_object()
            .cloned()
            .context("channel_config_invalid")?;
        let secret = state
            .store
            .resolve_notification_secret_config(
                binding.workspace_id,
                binding.instance_id,
                &state.provider_secret_master_key,
            )
            .await?;
        config.extend(
            secret
                .as_object()
                .cloned()
                .context("channel_config_invalid")?,
        );
        let config = Value::Object(config);
        entry.descriptor.validate_config(&config)?;
        let authorization = state
            .store
            .resolve_notification_authorization(
                binding.workspace_id,
                binding.instance_id,
                &state.provider_secret_master_key,
            )
            .await?;
        ensure!(
            authorization.installation_id == instance.installation_id,
            "notification_authorization_stale"
        );
        if entry.descriptor.authorization.is_some() {
            ensure!(
                authorization
                    .authorization
                    .as_ref()
                    .is_some_and(|v| v.status == NotificationAuthorizationStatus::Authorized),
                "authorization_required"
            );
        }
        Ok(Self {
            actor,
            instance,
            descriptor: entry.descriptor,
            config,
            authorization,
            provider: ManagedNotificationProvider::new(
                state.provider_runtime.managed_composition()?,
            ),
        })
    }
    async fn invoke(
        &self,
        input: NotificationRuntimeInput,
    ) -> Result<extension_contracts::NotificationRuntimeResult> {
        self.provider
            .execute_receive(
                &self.actor,
                self.instance
                    .installation_id
                    .context("installation_missing")?,
                &self.descriptor,
                self.config.clone(),
                input,
            )
            .await
    }
    fn input(
        &self,
        operation: extension_contracts::NotificationOperation,
    ) -> NotificationRuntimeInput {
        NotificationRuntimeInput {
            delivery_window: self
                .authorization
                .authorization
                .as_ref()
                .and_then(|v| v.delivery_window.clone()),
            operation,
            managed_secrets: self.authorization.managed_secrets.clone(),
        }
    }
}

#[cfg(test)]
#[path = "_tests/request.rs"]
mod request_tests;

#[cfg(any(test, feature = "test-support"))]
#[path = "_tests/support/worker.rs"]
mod test_support_worker;
