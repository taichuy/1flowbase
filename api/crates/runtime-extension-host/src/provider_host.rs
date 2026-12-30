use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, Mutex as StdMutex,
    },
};

pub(crate) const RUNTIME_PROVIDER_STAGE_TIMING_METADATA_KEY: &str =
    "1flowbase_runtime_provider_stages";

use extension_contracts::{
    PluginDataBinding, PluginDataPermission, PluginDataPort, PluginStorageBinding,
    RUNTIME_HOST_CALL_CAPABILITY_V1,
};
use extension_package_runtime::{
    error::{FrameworkResult, PluginFrameworkError},
    manifest_v1::PluginExecutionMode,
    provider_contract::{
        ModelDiscoveryMode, ProviderAuthOperation, ProviderAuthResult, ProviderAuthRuntimeInput,
        ProviderBalanceResult, ProviderCompactError, ProviderCompactResult,
        ProviderCountTokensError, ProviderCountTokensFallbackReason, ProviderCountTokensInput,
        ProviderCountTokensResult, ProviderGenerateTranslationReceipt,
        ProviderInvocationCapability, ProviderInvocationInput, ProviderInvocationResult,
        ProviderModelDescriptor, ProviderOperationalCapability, ProviderPhysicalTransportState,
        ProviderResetCreditOperation, ProviderResetCreditResult, ProviderResetCreditRuntimeInput,
        ProviderRuntimeError, ProviderRuntimeErrorKind, ProviderStdioMethod, ProviderStdioRequest,
        ProviderStreamEvent, ProviderTransportClosureEvidence, ProviderTransportClosureSource,
        ProviderTransportNoAckReason, ProviderTransportSessionAction,
        ProviderTransportSessionCloseReason, ProviderTransportSessionCommand,
        ProviderTransportSessionIdentity, ProviderTransportSessionReceipt,
        ProviderUsageWindowsResult, ProviderWireOperation, CURRENT_PROVIDER_CONTRACT,
    },
    provider_count_tokens_estimator::estimate_provider_count_tokens,
    PluginRuntimeLimits,
};
use serde::Serialize;
use serde_json::Value;
#[cfg(test)]
use time::format_description::well_known::Rfc3339;
use time::OffsetDateTime;
use tokio::sync::{Mutex, OwnedSemaphorePermit, Semaphore};

#[cfg(test)]
use extension_package_runtime::provider_contract::ProviderCountTokensMethod;

use crate::package_loader::{
    cached_identity_matches, verify_package_activation, LoadedProviderPackage, PackageLoader,
};
use crate::stdio_runtime::{
    call_executable, call_executable_streaming, ProviderCallCancellation, ProviderHostCallContext,
    ProviderWorkerCleanupReason, ProviderWorkerCleanupReceipt, ProviderWorkerLifecycleState,
    StreamingCallContext, DEFAULT_PROVIDER_INVOCATION_TIMEOUT_MS,
};
use runtime_core::runtime_backend::LoadedRuntimeArtifactIdentity;

use self::supervisor::ProviderWorkerSupervisor;
#[cfg(test)]
pub use self::supervisor::ProviderWorkerSupervisorSnapshot;

type ProviderWorkerHandle = Arc<ProviderWorkerSupervisor>;
type ProviderWorkerRegistry = Arc<StdMutex<ProviderWorkerRegistryState>>;
type ProviderLiveEvents = Option<tokio::sync::mpsc::Sender<ProviderStreamEvent>>;

const PROVIDER_WORKER_QUIESCE_DEADLINE: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Debug, Default)]
struct ProviderWorkerRegistryState {
    workers: HashMap<String, ProviderWorkerHandle>,
    session_workers: crate::scoped_lease_pool::ScopedLeasePool<
        (String, String),
        session_workers::LogicalSessionWorker,
    >,
    session_capacity: SessionWorkerCapacity,
    shared_capacity: session_workers::SharedWorkerCapacity,
    epochs: HashMap<String, u64>,
    next_generation: HashMap<String, u64>,
    cleanup_receipts: HashMap<String, ProviderWorkerCleanupReceipt>,
    transport_bindings: HashMap<(String, String, u64), TransportWorkerBinding>,
    idle: idle_workers::IdleWorkerPolicy,
}

#[derive(Debug, Clone)]
struct TransportWorkerBinding {
    identity: ProviderTransportSessionIdentity,
    worker: ProviderWorkerHandle,
    expires_at: std::time::Instant,
    released_receipt: Option<ProviderTransportSessionReceipt>,
}

#[derive(Debug, Clone, Serialize)]
pub struct LoadedProviderSummary {
    pub plugin_id: String,
    pub provider_code: String,
    pub plugin_version: String,
    pub protocol: String,
    pub model_discovery_mode: ModelDiscoveryMode,
    #[serde(skip)]
    pub identity: LoadedRuntimeArtifactIdentity,
}

impl LoadedProviderSummary {
    fn from_loaded(loaded: &LoadedProviderPackage) -> Self {
        Self {
            plugin_id: loaded.package.identifier(),
            provider_code: loaded.package.provider.provider_code.clone(),
            plugin_version: loaded.package.manifest.version.clone(),
            protocol: loaded.package.provider.protocol.clone(),
            model_discovery_mode: loaded.package.provider.model_discovery_mode,
            identity: loaded.identity.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct LoadedProviderSource {
    package_root: PathBuf,
    source_identity: Option<String>,
}

impl LoadedProviderSource {
    fn resolve(package_root: &str, source_identity: Option<&str>) -> FrameworkResult<Self> {
        let package_root = fs::canonicalize(package_root).map_err(|error| {
            PluginFrameworkError::invalid_provider_package(format!(
                "cannot resolve package root: {error}"
            ))
        })?;
        Ok(Self {
            package_root,
            source_identity: source_identity.map(ToOwned::to_owned),
        })
    }

    fn can_skip_reload(&self, requested: &Self) -> bool {
        self.source_identity.is_some() && self == requested
    }
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderValidationOutput {
    pub output: Value,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderModelsOutput {
    pub models: Vec<ProviderModelDescriptor>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderBalanceOutput {
    pub balance: ProviderBalanceResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderUsageWindowsOutput {
    pub usage: ProviderUsageWindowsResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderResetCreditOutput {
    pub result: ProviderResetCreditResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderAuthOutput {
    pub result: ProviderAuthResult,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProviderCountTokensOutput {
    pub result: ProviderCountTokensResult,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct ProviderCompactOutput {
    pub result: ProviderCompactResult,
}

#[derive(Debug, Clone, Serialize)]
pub struct ProviderInvokeStreamOutput {
    pub events: Vec<ProviderStreamEvent>,
    pub result: ProviderInvocationResult,
}

#[cfg(test)]
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProviderActiveStreamsOutput {
    pub streams: Vec<ProviderActiveStreamSnapshot>,
}

#[cfg(test)]
#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
pub struct ProviderActiveStreamSnapshot {
    pub invocation_id: String,
    pub plugin_id: String,
    pub provider_instance_id: String,
    pub provider_code: String,
    pub protocol: String,
    pub model: String,
    pub transport: String,
    pub status: String,
    pub started_at: String,
    pub last_event_at: String,
    pub duration_ms: u64,
}

#[derive(Debug, Clone)]
struct ActiveProviderStreamRecord {
    #[cfg(test)]
    invocation_id: String,
    #[cfg(test)]
    plugin_id: String,
    #[cfg(test)]
    provider_instance_id: String,
    #[cfg(test)]
    provider_code: String,
    #[cfg(test)]
    protocol: String,
    #[cfg(test)]
    model: String,
    #[cfg(test)]
    transport: String,
    #[cfg(test)]
    status: String,
    #[cfg(test)]
    started_at: OffsetDateTime,
    last_event_at: OffsetDateTime,
}

struct ActiveProviderStreamLease {
    streams: Arc<Mutex<HashMap<String, ActiveProviderStreamRecord>>>,
    invocation_id: String,
}
impl Drop for ActiveProviderStreamLease {
    fn drop(&mut self) {
        let streams = self.streams.clone();
        let invocation_id = self.invocation_id.clone();
        if let Ok(runtime) = tokio::runtime::Handle::try_current() {
            runtime.spawn(async move {
                streams.lock().await.remove(&invocation_id);
            });
        }
    }
}

impl ActiveProviderStreamRecord {
    fn new(_invocation_id: String, _plugin_id: &str, _input: &ProviderInvocationInput) -> Self {
        let now = OffsetDateTime::now_utc();
        Self {
            #[cfg(test)]
            invocation_id: _invocation_id,
            #[cfg(test)]
            plugin_id: _plugin_id.to_string(),
            #[cfg(test)]
            provider_instance_id: _input.provider_instance_id.clone(),
            #[cfg(test)]
            provider_code: _input.provider_code.clone(),
            #[cfg(test)]
            protocol: _input.protocol.clone(),
            #[cfg(test)]
            model: _input.model.clone(),
            #[cfg(test)]
            transport: provider_stream_transport(_input),
            #[cfg(test)]
            status: "running".to_string(),
            #[cfg(test)]
            started_at: now,
            last_event_at: now,
        }
    }

    #[cfg(test)]
    fn snapshot(&self, now: OffsetDateTime) -> ProviderActiveStreamSnapshot {
        ProviderActiveStreamSnapshot {
            invocation_id: self.invocation_id.clone(),
            plugin_id: self.plugin_id.clone(),
            provider_instance_id: self.provider_instance_id.clone(),
            provider_code: self.provider_code.clone(),
            protocol: self.protocol.clone(),
            model: self.model.clone(),
            transport: self.transport.clone(),
            status: self.status.clone(),
            started_at: format_timestamp(self.started_at),
            last_event_at: format_timestamp(self.last_event_at),
            duration_ms: elapsed_milliseconds(self.started_at, now),
        }
    }
}

#[derive(Debug)]
struct ActiveProviderInvocationLease {
    provider_pool_key: String,
    _permit: OwnedSemaphorePermit,
}

struct PreparedProviderStreamInvocation {
    package_epoch: u64,
    loaded: LoadedProviderPackage,
    provider_workers: ProviderWorkerRegistry,
    active_streams: Arc<Mutex<HashMap<String, ActiveProviderStreamRecord>>>,
    active_invocation_leases: Arc<Mutex<HashMap<String, std::sync::Weak<Semaphore>>>>,
    invocation_id: String,
    plugin_id: String,
    input: ProviderInvocationInput,
    required_live_events: ProviderLiveEvents,
    diagnostic_live_events: ProviderLiveEvents,
    protocol_observation:
        Option<Arc<dyn runtime_core::runtime_backend::RuntimeProtocolObservationSink>>,
    host_calls: Option<ProviderHostCallContext>,
    execution_deadline: Option<tokio::time::Instant>,
    cancellation: Option<ProviderCallCancellation>,
}

impl Drop for ActiveProviderInvocationLease {
    fn drop(&mut self) {
        tracing::debug!(
            provider_pool_key = %self.provider_pool_key,
            "active provider invocation lease released"
        );
    }
}

#[derive(Debug)]
pub struct ProviderHost {
    loaded_packages: HashMap<String, LoadedProviderPackage>,
    loaded_sources: HashMap<String, LoadedProviderSource>,
    legacy_manifest_eligibilities:
        HashMap<String, extension_package_runtime::LegacyInstalledManifestEligibility>,
    provider_workers: ProviderWorkerRegistry,
    active_streams: Arc<Mutex<HashMap<String, ActiveProviderStreamRecord>>>,
    active_invocation_leases: Arc<Mutex<HashMap<String, std::sync::Weak<Semaphore>>>>,
    next_invocation_sequence: AtomicU64,
}

impl Default for ProviderHost {
    fn default() -> Self {
        Self {
            loaded_packages: HashMap::new(),
            loaded_sources: HashMap::new(),
            legacy_manifest_eligibilities: HashMap::new(),
            provider_workers: Arc::new(StdMutex::new(ProviderWorkerRegistryState::default())),
            active_streams: Arc::new(Mutex::new(HashMap::new())),
            active_invocation_leases: Arc::new(Mutex::new(HashMap::new())),
            next_invocation_sequence: AtomicU64::new(1),
        }
    }
}

impl ProviderHost {
    pub fn loaded_count(&self) -> usize {
        self.loaded_packages.len()
    }

    pub async fn stop_all(&mut self) -> FrameworkResult<()> {
        self.quiesce_all_provider_workers().await?;
        self.loaded_packages.clear();
        self.loaded_sources.clear();
        self.legacy_manifest_eligibilities.clear();
        Ok(())
    }

    #[cfg(test)]
    pub fn load(&mut self, package_root: &str) -> FrameworkResult<LoadedProviderSummary> {
        self.load_with_source_identity(package_root, None)
    }

    #[cfg(test)]
    fn load_with_source_identity(
        &mut self,
        package_root: &str,
        source_identity: Option<&str>,
    ) -> FrameworkResult<LoadedProviderSummary> {
        let source = LoadedProviderSource::resolve(package_root, source_identity)?;
        self.load_source(source, None, None, None)
    }

    fn load_source(
        &mut self,
        source: LoadedProviderSource,
        expected_plugin_id: Option<&str>,
        expected_fingerprint: Option<&str>,
        legacy_eligibility: Option<&extension_package_runtime::LegacyInstalledManifestEligibility>,
    ) -> FrameworkResult<LoadedProviderSummary> {
        let loaded = match legacy_eligibility {
            Some(eligibility) => {
                PackageLoader::load_legacy_installed(&source.package_root, eligibility)?
            }
            None => PackageLoader::load(&source.package_root)?,
        };
        let summary = LoadedProviderSummary::from_loaded(&loaded);
        verify_package_activation(
            &summary.plugin_id,
            expected_plugin_id.unwrap_or(&summary.plugin_id),
            &summary.identity,
            expected_fingerprint,
        )?;
        self.retire_provider_worker_in_background(&summary.plugin_id)?;
        self.loaded_packages
            .insert(summary.plugin_id.clone(), loaded);
        self.loaded_sources
            .insert(summary.plugin_id.clone(), source);
        match legacy_eligibility {
            Some(eligibility) => {
                self.legacy_manifest_eligibilities
                    .insert(summary.plugin_id.clone(), eligibility.clone());
            }
            None => {
                self.legacy_manifest_eligibilities
                    .remove(&summary.plugin_id);
            }
        }
        Ok(summary)
    }

    #[cfg(test)]
    pub fn is_loaded(&self, plugin_id: &str) -> bool {
        self.loaded_packages.contains_key(plugin_id)
    }

    pub fn load_if_needed(
        &mut self,
        plugin_id: &str,
        package_root: &str,
        source_identity: Option<&str>,
        expected_fingerprint: Option<&str>,
        legacy_eligibility: Option<&extension_package_runtime::LegacyInstalledManifestEligibility>,
    ) -> FrameworkResult<LoadedRuntimeArtifactIdentity> {
        let requested = LoadedProviderSource::resolve(package_root, source_identity)?;
        if let (Some(source), Some(package)) = (
            self.loaded_sources.get(plugin_id),
            self.loaded_packages.get(plugin_id),
        ) {
            if source.can_skip_reload(&requested)
                && cached_identity_matches(
                    &requested.package_root,
                    &package.identity,
                    expected_fingerprint,
                )?
            {
                return Ok(package.identity.clone());
            }
        }
        self.load_source(
            requested,
            Some(plugin_id),
            expected_fingerprint,
            legacy_eligibility,
        )
        .map(|summary| summary.identity)
    }

    #[cfg(test)]
    pub async fn reload(&mut self, plugin_id: &str) -> FrameworkResult<LoadedProviderSummary> {
        let source = match self.loaded_sources.get(plugin_id).cloned() {
            Some(source) => source,
            None => {
                let package_root = self
                    .loaded_packages
                    .get(plugin_id)
                    .ok_or_else(|| {
                        PluginFrameworkError::invalid_provider_package(format!(
                            "provider package is not loaded: {plugin_id}"
                        ))
                    })?
                    .package_root
                    .clone();
                LoadedProviderSource {
                    package_root,
                    source_identity: None,
                }
            }
        };
        if !self.loaded_packages.contains_key(plugin_id) {
            return Err(PluginFrameworkError::invalid_provider_package(format!(
                "provider package is not loaded: {plugin_id}"
            )));
        }
        let legacy_eligibility = self.legacy_manifest_eligibilities.get(plugin_id).cloned();
        self.quiesce_provider_worker(plugin_id).await?;
        self.load_source(source, Some(plugin_id), None, legacy_eligibility.as_ref())
    }

    pub async fn unload(&mut self, plugin_id: &str) -> FrameworkResult<()> {
        self.quiesce_provider_worker(plugin_id).await?;
        self.loaded_packages.remove(plugin_id);
        self.loaded_sources.remove(plugin_id);
        self.legacy_manifest_eligibilities.remove(plugin_id);
        Ok(())
    }

    #[cfg(test)]
    pub async fn invoke_stream(
        &self,
        plugin_id: &str,
        input: ProviderInvocationInput,
    ) -> FrameworkResult<ProviderInvokeStreamOutput> {
        self.invoke_stream_operation(plugin_id, input)?.await
    }

    pub fn transport_session_operation(
        &self,
        plugin_id: &str,
        command: ProviderTransportSessionCommand,
    ) -> FrameworkResult<
        impl std::future::Future<Output = FrameworkResult<ProviderTransportSessionReceipt>>
            + Send
            + 'static,
    > {
        command
            .validate()
            .map_err(PluginFrameworkError::invalid_provider_contract)?;
        let loaded = self.loaded_package(plugin_id)?.clone();
        let provider_workers = Arc::clone(&self.provider_workers);
        Ok(async move {
            if loaded.package.manifest.execution_mode != PluginExecutionMode::StatefulProviderWorker
            {
                return Err(PluginFrameworkError::runtime(ProviderRuntimeError::new(
                    ProviderRuntimeErrorKind::ProviderTransportUnavailable,
                    "physical transport sessions require a stateful provider worker",
                )));
            }
            call_bound_transport_session(
                &provider_workers,
                &loaded.package.identifier(),
                command,
                &loaded.package.manifest.runtime.limits,
            )
            .await
        })
    }

    #[cfg(test)]
    pub fn invoke_stream_operation(
        &self,
        plugin_id: &str,
        input: ProviderInvocationInput,
    ) -> FrameworkResult<
        impl std::future::Future<Output = FrameworkResult<ProviderInvokeStreamOutput>> + Send + 'static,
    > {
        self.invoke_stream_with_live_events_operation(plugin_id, input, None, None)
    }

    #[cfg(test)]
    pub async fn invoke_stream_with_live_events(
        &self,
        plugin_id: &str,
        input: ProviderInvocationInput,
        required_live_events: ProviderLiveEvents,
        diagnostic_live_events: ProviderLiveEvents,
    ) -> FrameworkResult<ProviderInvokeStreamOutput> {
        self.invoke_stream_with_live_events_operation(
            plugin_id,
            input,
            required_live_events,
            diagnostic_live_events,
        )?
        .await
    }

    #[cfg(test)]
    pub fn invoke_stream_with_live_events_operation(
        &self,
        plugin_id: &str,
        input: ProviderInvocationInput,
        required_live_events: ProviderLiveEvents,
        diagnostic_live_events: ProviderLiveEvents,
    ) -> FrameworkResult<
        impl std::future::Future<Output = FrameworkResult<ProviderInvokeStreamOutput>> + Send + 'static,
    > {
        self.invoke_stream_with_host_calls_operation(
            plugin_id,
            input,
            required_live_events,
            diagnostic_live_events,
            None,
            (None, None, None),
        )
    }

    pub(crate) fn invoke_stream_with_host_calls_operation(
        &self,
        plugin_id: &str,
        input: ProviderInvocationInput,
        required_live_events: ProviderLiveEvents,
        diagnostic_live_events: ProviderLiveEvents,
        protocol_observation: Option<
            Arc<dyn runtime_core::runtime_backend::RuntimeProtocolObservationSink>,
        >,
        host_call_inputs: (
            Option<runtime_core::runtime_backend::RuntimeExecutionPrincipal>,
            Option<Arc<dyn PluginDataPort>>,
            Option<ProviderCallCancellation>,
        ),
    ) -> FrameworkResult<
        impl std::future::Future<Output = FrameworkResult<ProviderInvokeStreamOutput>> + Send + 'static,
    > {
        let loaded = self.loaded_package(plugin_id)?.clone();
        let (principal, plugin_data, cancellation) = host_call_inputs;
        let execution_deadline = principal.as_ref().and_then(|principal| {
            let now_ms =
                i64::try_from(OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
                    .unwrap_or(i64::MAX);
            let remaining_ms = principal.deadline_unix_ms.saturating_sub(now_ms).max(0) as u64;
            tokio::time::Instant::now().checked_add(std::time::Duration::from_millis(remaining_ms))
        });
        let host_calls = match (principal, plugin_data) {
            (Some(principal), Some(plugin_data)) => {
                build_host_call_context(&loaded, &input, principal, plugin_data)?
            }
            _ => None,
        };
        let provider_workers = Arc::clone(&self.provider_workers);
        let package_epoch = session_workers::epoch(&provider_workers, plugin_id)?;
        let active_streams = Arc::clone(&self.active_streams);
        let active_invocation_leases = Arc::clone(&self.active_invocation_leases);
        let sequence = self
            .next_invocation_sequence
            .fetch_add(1, Ordering::Relaxed);
        let invocation_id = format!("{plugin_id}:{sequence}");
        let plugin_id = plugin_id.to_string();
        Ok(async move {
            Self::invoke_stream_prepared(PreparedProviderStreamInvocation {
                package_epoch,
                loaded,
                provider_workers,
                active_streams,
                active_invocation_leases,
                invocation_id,
                plugin_id,
                input,
                required_live_events,
                diagnostic_live_events,
                protocol_observation,
                host_calls,
                execution_deadline,
                cancellation,
            })
            .await
        })
    }

    #[cfg(test)]
    pub async fn active_stream_snapshot(&self) -> ProviderActiveStreamsOutput {
        let now = OffsetDateTime::now_utc();
        let mut streams = self
            .active_streams
            .lock()
            .await
            .values()
            .map(|record| record.snapshot(now))
            .collect::<Vec<_>>();
        streams.sort_by(|left, right| left.started_at.cmp(&right.started_at));
        ProviderActiveStreamsOutput { streams }
    }

    #[cfg(test)]
    pub fn provider_worker_snapshot(
        &self,
        plugin_id: &str,
    ) -> FrameworkResult<Option<ProviderWorkerSupervisorSnapshot>> {
        provider_worker_supervisor_snapshot(&self.provider_workers, plugin_id)
    }

    #[cfg(test)]
    pub fn provider_worker_cleanup_receipt(
        &self,
        plugin_id: &str,
    ) -> FrameworkResult<Option<ProviderWorkerCleanupReceipt>> {
        provider_worker_cleanup_receipt(&self.provider_workers, plugin_id)
    }

    async fn register_active_stream(
        active_streams: &Arc<Mutex<HashMap<String, ActiveProviderStreamRecord>>>,
        invocation_id: String,
        plugin_id: &str,
        input: &ProviderInvocationInput,
    ) {
        let record = ActiveProviderStreamRecord::new(invocation_id.clone(), plugin_id, input);
        active_streams.lock().await.insert(invocation_id, record);
    }

    fn loaded_package(&self, plugin_id: &str) -> FrameworkResult<&LoadedProviderPackage> {
        self.loaded_packages.get(plugin_id).ok_or_else(|| {
            PluginFrameworkError::invalid_provider_package(format!(
                "provider package is not loaded: {plugin_id}"
            ))
        })
    }

    async fn call_runtime_loaded(
        loaded: LoadedProviderPackage,
        provider_workers: ProviderWorkerRegistry,
        method: ProviderStdioMethod,
        input: Value,
    ) -> FrameworkResult<Value> {
        let request = ProviderStdioRequest { method, input };
        match loaded.package.manifest.execution_mode {
            PluginExecutionMode::ProcessPerCall => {
                call_executable(
                    &loaded.runtime_executable,
                    &request,
                    &loaded.package.manifest.runtime.limits,
                )
                .await
            }
            PluginExecutionMode::StatefulProviderWorker => {
                let plugin_id = loaded.package.identifier();
                let admission_deadline = tokio::time::Instant::now()
                    + std::time::Duration::from_millis(
                        loaded
                            .package
                            .manifest
                            .runtime
                            .limits
                            .timeout_ms
                            .unwrap_or(DEFAULT_PROVIDER_INVOCATION_TIMEOUT_MS),
                    );
                let reserved = operations::provider_worker_handle_wait(
                    &provider_workers,
                    plugin_id,
                    &loaded,
                    admission_deadline,
                    None,
                )
                .await?;
                let worker = reserved.worker.clone();
                if worker.is_multiplex() {
                    let deadline = tokio::time::Instant::now()
                        + std::time::Duration::from_millis(
                            loaded
                                .package
                                .manifest
                                .runtime
                                .limits
                                .timeout_ms
                                .unwrap_or(DEFAULT_PROVIDER_INVOCATION_TIMEOUT_MS),
                        );
                    let permit = session_workers::acquire_shared_invocation(
                        &provider_workers,
                        &worker,
                        &request,
                        deadline,
                    )
                    .await?;
                    return worker
                        .call_admitted(&request, Box::new((permit, reserved)))
                        .await;
                }
                worker.call_admitted(&request, Box::new(reserved)).await
            }
            _ => Err(PluginFrameworkError::invalid_provider_package(
                "model provider package declares unsupported execution_mode",
            )),
        }
    }

    async fn invoke_stream_prepared(
        invocation: PreparedProviderStreamInvocation,
    ) -> FrameworkResult<ProviderInvokeStreamOutput> {
        let PreparedProviderStreamInvocation {
            package_epoch,
            loaded,
            provider_workers,
            active_streams,
            active_invocation_leases,
            invocation_id,
            plugin_id,
            mut input,
            required_live_events,
            diagnostic_live_events,
            protocol_observation,
            host_calls,
            execution_deadline,
            cancellation,
        } = invocation;

        let queue_started = std::time::Instant::now();
        let invocation_limits = limit_provider_invocation_to_deadline(
            provider_invocation_limits(&loaded.package.manifest.runtime.limits, &input),
            execution_deadline,
            tokio::time::Instant::now(),
        );
        let deadline = tokio::time::Instant::now()
            + std::time::Duration::from_millis(
                invocation_limits
                    .timeout_ms
                    .unwrap_or(DEFAULT_PROVIDER_INVOCATION_TIMEOUT_MS),
            );
        let (lease, selected_worker) =
            ProviderCallCancellation::run(cancellation.as_ref(), async {
                let lease = tokio::time::timeout_at(
                    deadline,
                    Self::acquire_active_invocation_lease(
                        &active_invocation_leases,
                        &plugin_id,
                        &input,
                        loaded.package.manifest.runtime.protocol
                            == extension_contracts::STDIO_JSON_MULTIPLEX_V1,
                    ),
                )
                .await
                .map_err(|_| session_workers::admission_timeout())??;
                let selected_worker = if loaded.package.manifest.execution_mode
                    == PluginExecutionMode::StatefulProviderWorker
                {
                    Some(
                        session_workers::select_worker(
                            &provider_workers,
                            &plugin_id,
                            &loaded,
                            &mut input,
                            deadline,
                            package_epoch,
                        )
                        .await?,
                    )
                } else {
                    None
                };
                Ok((lease, selected_worker))
            })
            .await?;
        let queue_ms = bounded_stage_millis(queue_started.elapsed());
        let mapping_started = std::time::Instant::now();
        let prepared_wire = current_provider_wire_input(&loaded, &input)?;
        let mapping_ms = bounded_stage_millis(mapping_started.elapsed());
        tracing::info!(
            wire_audit = ?input.wire_audit(),
            "provider generate wire prepared"
        );
        Self::register_active_stream(&active_streams, invocation_id.clone(), &plugin_id, &input)
            .await;
        let active_stream_lease = ActiveProviderStreamLease {
            streams: active_streams.clone(),
            invocation_id: invocation_id.clone(),
        };
        let event_observer = Some(Self::active_stream_event_observer(
            Arc::clone(&active_streams),
            invocation_id.clone(),
        ));
        let request = ProviderStdioRequest {
            method: ProviderStdioMethod::Invoke,
            input: prepared_wire.wire_value,
        };
        let invocation_limits = limit_provider_invocation_to_deadline(
            provider_invocation_limits(&loaded.package.manifest.runtime.limits, &input),
            execution_deadline,
            tokio::time::Instant::now(),
        );
        let output = match loaded.package.manifest.execution_mode {
            PluginExecutionMode::ProcessPerCall => {
                if host_calls.is_some() {
                    Err(PluginFrameworkError::invalid_provider_package(
                        "runtime_host_call/v1 requires a stateful provider worker",
                    ))
                } else {
                    call_executable_streaming(
                        &loaded.runtime_executable,
                        &request,
                        &invocation_limits,
                        StreamingCallContext {
                            required_live_events,
                            diagnostic_live_events,
                            protocol_observation,
                            event_observer,
                            host_calls: None,
                        },
                        cancellation.clone(),
                    )
                    .await
                }
            }
            PluginExecutionMode::StatefulProviderWorker => {
                let reserved = selected_worker.expect("stateful invocation selected its worker");
                let worker = reserved.worker.clone();
                let context = StreamingCallContext {
                    required_live_events,
                    diagnostic_live_events,
                    protocol_observation,
                    event_observer,
                    host_calls,
                };
                if worker.is_multiplex() {
                    match ProviderCallCancellation::run(
                        cancellation.as_ref(),
                        session_workers::acquire_shared_invocation(
                            &provider_workers,
                            &worker,
                            &request,
                            deadline,
                        ),
                    )
                    .await
                    {
                        Ok(permit) => {
                            worker
                                .call_streaming_cancellable(
                                    &request,
                                    &invocation_limits,
                                    context,
                                    Box::new((permit, reserved, lease, active_stream_lease)),
                                    cancellation.clone(),
                                )
                                .await
                        }
                        Err(error) => Err(error),
                    }
                } else {
                    worker
                        .call_streaming_cancellable(
                            &request,
                            &invocation_limits,
                            context,
                            Box::new((reserved, lease, active_stream_lease)),
                            cancellation.clone(),
                        )
                        .await
                }
            }
            _ => Err(PluginFrameworkError::invalid_provider_package(
                "model provider package declares unsupported execution_mode",
            )),
        };
        Self::remove_active_stream(&active_streams, &invocation_id).await;
        if let Err(error) = &output {
            // Physical release is independent of the primary provider failure. Invalid
            // optional evidence must neither replace that failure nor authorize closure.
            if let Err(evidence_error) =
                cache_failed_transport_closure(&provider_workers, &plugin_id, &input, error)
            {
                tracing::warn!(%evidence_error, "provider failure closure evidence rejected");
            }
        }
        if let Err(error) =
            operations::reclaim_confirmed_exit(&provider_workers, &plugin_id, &input)
        {
            tracing::warn!(%error, "confirmed worker cleanup could not be retired");
        }
        let output = output?;
        let mut result = output.result;
        operations::cache_result_transport_closure(
            &provider_workers,
            &plugin_id,
            &input,
            &result.provider_metadata,
        );
        prepared_wire
            .translation_receipt
            .attach_to_provider_metadata(&mut result.provider_metadata)?;
        attach_runtime_stage_timing(&mut result.provider_metadata, mapping_ms, queue_ms)?;
        Ok(ProviderInvokeStreamOutput {
            events: output.events,
            result,
        })
    }
}

fn bounded_stage_millis(duration: std::time::Duration) -> u64 {
    u64::try_from(duration.as_millis())
        .unwrap_or(u64::MAX)
        .min(24 * 60 * 60 * 1_000)
}

pub(crate) fn attach_runtime_stage_timing(
    metadata: &mut Value,
    mapping_ms: u64,
    queue_ms: u64,
) -> FrameworkResult<()> {
    if metadata.is_null() {
        *metadata = serde_json::json!({});
    }
    let object = metadata.as_object_mut().ok_or_else(|| {
        PluginFrameworkError::invalid_provider_contract(
            "provider_metadata must be an object for runtime stage timing",
        )
    })?;
    object.insert(
        RUNTIME_PROVIDER_STAGE_TIMING_METADATA_KEY.to_string(),
        serde_json::json!({
            "schema_version": 1,
            "mapping_ms": mapping_ms,
            "queue_ms": queue_ms,
        }),
    );
    Ok(())
}

struct PreparedProviderGenerateWire {
    wire_value: Value,
    translation_receipt: ProviderGenerateTranslationReceipt,
}

fn current_provider_wire_input(
    loaded: &LoadedProviderPackage,
    input: &ProviderInvocationInput,
) -> FrameworkResult<PreparedProviderGenerateWire> {
    if loaded.package.manifest.contract_version != CURRENT_PROVIDER_CONTRACT {
        return Err(PluginFrameworkError::invalid_provider_contract(format!(
            "unsupported provider package contract: expected {CURRENT_PROVIDER_CONTRACT}, found {}",
            loaded.package.manifest.contract_version
        )));
    }

    if input.operation != ProviderWireOperation::Generate {
        return Err(PluginFrameworkError::invalid_provider_contract(
            "provider stream invocation must declare operation=generate",
        ));
    }

    let (mut wire_value, translation_receipt) = input
        .to_current_provider_generate_wire_value(&loaded.package.manifest.runtime.capabilities)?;
    project_installed_intent(
        &mut wire_value,
        &loaded.package.provider.provider_code,
        &loaded.package.manifest.runtime.capabilities,
        loaded.package.provider.parameter_form.as_ref(),
    );
    Ok(PreparedProviderGenerateWire {
        wire_value,
        translation_receipt,
    })
}

// provider/v2 predates both intents. Negotiate independently at the outbound
// boundary; never mutate the neutral invocation, fallback candidate or replay.
fn project_installed_intent(
    wire: &mut Value,
    provider: &str,
    capabilities: &[String],
    form: Option<&extension_contracts::provider_contract::PluginFormSchema>,
) {
    let Some(p) = wire
        .get_mut("model_parameters")
        .and_then(Value::as_object_mut)
    else {
        return;
    };
    let supports = |key: &str| {
        capabilities
            .iter()
            .any(|c| c == key || c == "model_intent.v1")
    };
    if !supports("transport_preference") {
        if let Some(pref) = p.get("transport_preference").cloned() {
            p.insert(
                "use_responses_websocket".into(),
                Value::Bool(pref == "force_websocket"),
            );
            p.insert("responses_transport_policy".into(), pref);
        }
    }
    if supports("reasoning_intent") || supports("reasoning") {
        return;
    }
    let Some(r) = p.get("reasoning").and_then(Value::as_object) else {
        return;
    };
    let enabled = r.get("mode").and_then(Value::as_str) != Some("disabled");
    let effort = r.get("effort").cloned();
    match provider {
        // Earlier Responses accepts the nested owner OR the scalar, never both.
        "openai" => {
            p.get_mut("reasoning")
                .and_then(Value::as_object_mut)
                .unwrap()
                .remove("budget_tokens");
        }
        "gemini" => {
            if let Some(budget) = if enabled {
                r.get("budget_tokens").cloned()
            } else {
                Some(0.into())
            } {
                p.entry("thinking_budget").or_insert(budget);
            }
        }
        "aliyun_bailian" | "bailian" => {
            if *p.entry("enable_thinking").or_insert(enabled.into()) == true && enabled {
                if let Some(e) = effort {
                    p.entry("reasoning_effort").or_insert(e);
                }
            }
        }
        "deepseek" => {
            let mode = r.get("mode").cloned();
            if let Some(mode) = mode.filter(|v| v == "disabled" || v == "enabled") {
                p.entry("thinking_type").or_insert(mode);
            }
            if let Some(e) = effort {
                p.entry("reasoning_effort").or_insert(e);
            }
        }
        // A legacy form is evidence for a scalar field, not a general license to
        // send two owners or discard a budget / adaptive mode on richer intents.
        _ => {
            let Some(form) = form.filter(|form| !form.fields.iter().any(|f| f.key == "reasoning"))
            else {
                return;
            };
            let Some(field) = form.fields.iter().find(|f| f.key == "reasoning_effort") else {
                return;
            };
            let scalar =
                if r.len() == 1 && !enabled && field.options.iter().any(|o| o.value == "none") {
                    Some(Value::String("none".into()))
                } else {
                    effort.filter(|_| r.len() == 1)
                };
            if let Some(scalar) = scalar {
                p.remove("reasoning");
                p.entry("reasoning_effort").or_insert(scalar);
            }
        }
    }
}

fn build_host_call_context(
    loaded: &LoadedProviderPackage,
    input: &ProviderInvocationInput,
    principal: runtime_core::runtime_backend::RuntimeExecutionPrincipal,
    plugin_data: Arc<dyn PluginDataPort>,
) -> FrameworkResult<Option<ProviderHostCallContext>> {
    let manifest = &loaded.package.manifest;
    if !manifest
        .runtime
        .capabilities
        .iter()
        .any(|capability| capability == RUNTIME_HOST_CALL_CAPABILITY_V1)
    {
        return Ok(None);
    }
    if manifest.permissions.storage != "host_managed" {
        return Err(PluginFrameworkError::invalid_provider_package(
            "runtime_host_call/v1 requires permissions.storage=host_managed",
        ));
    }
    if manifest.data_models.len() != 1
        || manifest.data_models[0].storage_binding != PluginStorageBinding::Main
    {
        return Err(PluginFrameworkError::invalid_provider_package(
            "runtime_host_call/v1 requires one main plugin data model binding",
        ));
    }
    Ok(Some(ProviderHostCallContext {
        authentication_exchange: None,
        binding: PluginDataBinding {
            record_permissions: None,
            managed_subject: None,
            publisher_namespace: manifest.publisher_namespace.clone(),
            plugin_code: manifest.plugin_code()?.to_string(),
            plugin_version: manifest.version.clone(),
            storage_binding: "main".to_string(),
            workspace_id: principal.workspace_id,
            actor_id: principal.actor_id,
            provider_instance_id: input.provider_instance_id.clone(),
            permissions: BTreeSet::from([PluginDataPermission::Read, PluginDataPermission::Write]),
            deadline_unix_ms: principal.deadline_unix_ms,
        },
        plugin_data,
        file_read: None,
        application_logs: None,
        http_egress: None,
        file_import: None,
        plugin_credentials: None,
        execution_gate: None,
        protocol_tap: None,
        workspace_governance: None,
        privacy_masking: None,
        plugin_ephemeral: None,
    }))
}

// Provider errors intentionally preserve complete typed upstream diagnostics.
#[allow(clippy::result_large_err)]
fn current_provider_compact_wire_input(
    loaded: &LoadedProviderPackage,
    input: &ProviderInvocationInput,
) -> Result<Value, ProviderCompactError> {
    if loaded.package.manifest.contract_version != CURRENT_PROVIDER_CONTRACT {
        return Err(ProviderCompactError::InvalidContract {
            message: format!(
                "unsupported provider package contract: expected {CURRENT_PROVIDER_CONTRACT}, found {}",
                loaded.package.manifest.contract_version
            ),
        });
    }

    input.to_current_provider_compact_wire_value(&loaded.package.manifest.runtime.capabilities)
}

// Provider errors intentionally preserve complete typed upstream diagnostics.
#[allow(clippy::result_large_err)]
fn current_provider_count_tokens_wire_input(
    loaded: &LoadedProviderPackage,
    input: &ProviderCountTokensInput,
) -> Result<Value, ProviderCountTokensError> {
    if loaded.package.manifest.contract_version != CURRENT_PROVIDER_CONTRACT {
        return Err(ProviderCountTokensError::InvalidContract {
            message: format!(
                "unsupported provider package contract: expected {CURRENT_PROVIDER_CONTRACT}, found {}",
                loaded.package.manifest.contract_version
            ),
        });
    }

    input.to_current_provider_wire_value(&loaded.package.manifest.runtime.capabilities)
}

fn compact_framework_error(error: PluginFrameworkError) -> ProviderCompactError {
    match error {
        PluginFrameworkError::RuntimeContract { error } => {
            ProviderCompactError::Runtime { error: *error }
        }
        PluginFrameworkError::Serialization { message, .. } => ProviderCompactError::Runtime {
            error: ProviderRuntimeError::new(
                ProviderRuntimeErrorKind::ProviderInvalidResponse,
                format!("provider Compact response is malformed: {message}"),
            ),
        },
        PluginFrameworkError::Io { message, .. } => ProviderCompactError::Runtime {
            error: ProviderRuntimeError::new(
                ProviderRuntimeErrorKind::EndpointUnreachable,
                format!("provider Compact runtime is unavailable: {message}"),
            ),
        },
        other => ProviderCompactError::InvalidContract {
            message: other.to_string(),
        },
    }
}

mod operations;
mod session_workers;
use session_workers::SessionWorkerCapacity;
mod idle_workers;
mod supervisor;

use operations::{
    cache_failed_transport_closure, call_bound_transport_session, generic_count_tokens_fallback,
    limit_provider_invocation_to_deadline, merge_models, normalize_balance, normalize_models,
    normalize_reset_credit_result, normalize_usage_windows, provider_invocation_limits,
    provider_pool_key, record_provider_worker_cleanup, reset_credit_result_matches_operation,
};

#[cfg(test)]
use operations::{
    elapsed_milliseconds, format_timestamp, lock_provider_worker_registry,
    provider_stream_transport, provider_worker_cleanup_receipt, provider_worker_handle,
    provider_worker_supervisor_snapshot,
};

#[cfg(test)]
#[path = "_tests/provider_host.rs"]
mod tests;

mod prompt_operations;

#[path = "provider_host/provider_operations.rs"]
mod provider_operations;
