pub use domain::{LoadedRuntimeArtifactIdentity, RuntimeArtifactMarkerIdentity};

use std::{collections::BTreeSet, fmt, sync::Arc};

use async_trait::async_trait;
use extension_contracts::provider_contract::{
    ProviderAuthOperation, ProviderAuthResult, ProviderBalanceResult, ProviderCompactError,
    ProviderCompactResult, ProviderCountTokensError, ProviderCountTokensInput,
    ProviderCountTokensResult, ProviderInvocationInput, ProviderInvocationResult,
    ProviderModelDescriptor, ProviderResetCreditOperation, ProviderResetCreditResult,
    ProviderStreamEvent, ProviderTransportClosureEvidence, ProviderTransportSessionCommand,
    ProviderTransportSessionReceipt, ProviderUsageWindowsResult,
};
use extension_contracts::{
    DataModelTemplateDescriptor, DataSourceCatalogEntry, DataSourceConfigInput,
    DataSourceCreateRecordInput, DataSourceCreateRecordOutput, DataSourceDeleteRecordInput,
    DataSourceDeleteRecordOutput, DataSourceDescribeResourceInput,
    DataSourceExecuteModelOperationInput, DataSourceExecuteSqlInput, DataSourceGetRecordInput,
    DataSourceGetRecordOutput, DataSourceImportSnapshotInput, DataSourceImportSnapshotOutput,
    DataSourceListRecordsInput, DataSourceListRecordsOutput, DataSourcePreviewReadInput,
    DataSourcePreviewReadOutput, DataSourceResourceDescriptor, DataSourceUpdateRecordInput,
    DataSourceUpdateRecordOutput, EgressDescriptor, ForwardProxyLease, NativeSqlExecutionOutput,
    ProviderDistributionInvocation, ProviderDistributionSelectionReceipt,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuntimeRequestId(String);

impl RuntimeRequestId {
    pub fn new(value: impl Into<String>) -> Result<Self, RuntimeBackendError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(RuntimeBackendError::InvalidRequest(
                "runtime request_id must be non-empty".to_string(),
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RuntimeRequestId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct RuntimeTargetId(String);

impl RuntimeTargetId {
    pub fn new(value: impl Into<String>) -> Result<Self, RuntimeBackendError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(RuntimeBackendError::InvalidRequest(
                "runtime target_id must be non-empty".to_string(),
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone)]
pub struct RuntimeExecutionPrincipal {
    pub authentication_exchange:
        Option<std::sync::Arc<dyn extension_contracts::AuthenticationExchangePort>>,
    /// Host-only record authorization, independent of resource-import replay guards.
    pub record_permissions: Option<extension_contracts::PluginDataRecordPermissionContext>,
    /// Host-only caller delegation; never serialized to a worker.
    pub caller: Option<RuntimeCallerContext>,
    pub workspace_id: String,
    pub actor_id: Option<String>,
    pub deadline_unix_ms: i64,
}

#[derive(Debug, Clone)]
pub struct RuntimeExecutionRequest {
    pub request_id: RuntimeRequestId,
    pub target: RuntimeTargetId,
    pub input: ProviderInvocationInput,
    pub principal: Option<RuntimeExecutionPrincipal>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeExecutionOutcome {
    pub events: Vec<ProviderStreamEvent>,
    pub result: ProviderInvocationResult,
}

#[derive(Debug, Clone)]
pub struct RuntimeProviderDistributionRequest {
    pub request_id: RuntimeRequestId,
    pub target: RuntimeTargetId,
    pub invocation: ProviderDistributionInvocation,
    pub principal: RuntimeExecutionPrincipal,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RuntimeBackendLifecycle {
    Starting,
    Ready,
    Draining,
    Stopped,
    Failed,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeRegistrySnapshot {
    pub providers: usize,
    pub data_sources: usize,
    pub capabilities: usize,
    pub network_egress_providers: usize,
}

/// Read-only startup observations. A successful query does not guarantee permission
/// to set a limit, install a filter, or create a ruleset.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub struct OsIsolationCapabilities {
    pub pdeathsig: bool,
    pub rlimit_as: bool,
    pub rlimit_nofile: bool,
    pub rlimit_core: bool,
    pub no_new_privs: bool,
    pub landlock_abi: Option<u32>,
    /// A filter was observed on the probing thread, not installed by this host.
    pub seccomp_filter: bool,
}

/// Baseline required for successful worker launches, not a filesystem or network sandbox.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum OsIsolationMode {
    #[default]
    PortableEnvOnly,
    /// Requires both no_new_privs and a zero soft/hard RLIMIT_CORE before exec.
    ProcessHardened,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuntimeBackendSnapshot {
    pub backend_kind: String,
    #[serde(default)]
    pub os_isolation_mode: OsIsolationMode,
    #[serde(default)]
    pub os_isolation_capabilities: OsIsolationCapabilities,
    pub lifecycle: RuntimeBackendLifecycle,
    pub registries: RuntimeRegistrySnapshot,
    pub active_request_ids: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RuntimeCancelOutcome {
    Cancelled,
    NotFound,
}

#[derive(Debug, Error)]
pub enum RuntimeBackendError {
    #[error("invalid runtime request: {0}")]
    InvalidRequest(String),
    #[error("runtime backend slot already has a contribution")]
    DuplicateBackend,
    #[error("runtime backend slot has no contribution")]
    MissingBackend,
    #[error("runtime backend is not accepting execution in state {0:?}")]
    Unavailable(RuntimeBackendLifecycle),
    #[error("runtime request {0} is already active")]
    DuplicateRequest(RuntimeRequestId),
    #[error("runtime request {0} was cancelled")]
    Cancelled(RuntimeRequestId),
    #[error("runtime backend does not implement operation {0}")]
    UnsupportedOperation(&'static str),
    #[error(transparent)]
    Contract(Box<extension_contracts::error::ExtensionContractError>),
    #[error(transparent)]
    CountTokens(Box<ProviderCountTokensError>),
    #[error(transparent)]
    Compact(Box<ProviderCompactError>),
    #[error("runtime target {target_id} failed: {message}")]
    Execution { target_id: String, message: String },
}

impl From<extension_contracts::error::ExtensionContractError> for RuntimeBackendError {
    fn from(error: extension_contracts::error::ExtensionContractError) -> Self {
        Self::Contract(Box::new(error))
    }
}

impl From<ProviderCountTokensError> for RuntimeBackendError {
    fn from(error: ProviderCountTokensError) -> Self {
        Self::CountTokens(Box::new(error))
    }
}

impl From<ProviderCompactError> for RuntimeBackendError {
    fn from(error: ProviderCompactError) -> Self {
        Self::Compact(Box::new(error))
    }
}

#[async_trait]
pub trait RuntimeStreamEventSink: Send + Sync {
    async fn emit(&self, event: ProviderStreamEvent) -> Result<(), RuntimeBackendError>;
}

/// Nonblocking observation admission. Implementations must bound queued bytes and items;
/// rejection is capture evidence, never a provider invocation failure.
pub trait RuntimeProtocolObservationSink: Send + Sync + std::fmt::Debug {
    fn observe(&self, event: ProviderStreamEvent);
}

#[derive(Clone, Default)]
pub struct RuntimeStreamSinks {
    pub protocol_observation: Option<Arc<dyn RuntimeProtocolObservationSink>>,
    pub required: Option<Arc<dyn RuntimeStreamEventSink>>,
    pub diagnostic: Option<Arc<dyn RuntimeStreamEventSink>>,
}

#[async_trait]
pub trait RuntimeExecutionPort: Send + Sync {
    async fn activate_provider_distribution_rule(
        &self,
        request: RuntimePackageActivation,
    ) -> Result<LoadedRuntimeArtifactIdentity, RuntimeBackendError>;

    async fn deactivate_provider_distribution_rule(
        &self,
        plugin_id: &str,
    ) -> Result<(), RuntimeBackendError>;

    async fn select_provider_distribution(
        &self,
        request: RuntimeProviderDistributionRequest,
    ) -> Result<ProviderDistributionSelectionReceipt, RuntimeBackendError>;

    async fn execute(
        &self,
        request: RuntimeExecutionRequest,
    ) -> Result<RuntimeExecutionOutcome, RuntimeBackendError>;

    async fn execute_stream(
        &self,
        request: RuntimeExecutionRequest,
        sinks: RuntimeStreamSinks,
    ) -> Result<RuntimeExecutionOutcome, RuntimeBackendError>;

    /// Explicit business cancellation, separate from dropping an execution waiter.
    /// Cancelled confirms the request's execution/carrier ownership has joined. A backend
    /// unable to confirm bounded cleanup returns an error, retaining the active owner;
    /// it must not report success by only aborting an outer future or killing other calls.
    async fn cancel(
        &self,
        request_id: &RuntimeRequestId,
    ) -> Result<RuntimeCancelOutcome, RuntimeBackendError>;
}

#[async_trait]
pub trait RuntimeObservationPort: Send + Sync {
    async fn snapshot(&self) -> Result<RuntimeBackendSnapshot, RuntimeBackendError>;
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RuntimeLegacyManifestEligibility {
    pub expected_publisher_namespace: String,
    pub expected_versioned_plugin_id: String,
    pub expected_raw_manifest_fingerprint: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct RuntimeArtifactReference(String);

impl RuntimeArtifactReference {
    pub fn new(value: impl Into<String>) -> Result<Self, RuntimeBackendError> {
        let value = value.into();
        if value.trim().is_empty() {
            return Err(RuntimeBackendError::InvalidRequest(
                "runtime artifact reference must be non-empty".to_string(),
            ));
        }
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

/// Trusted installation/activation input. The composition owner supplies current authority;
/// the Runtime Host binds this identity to verified artifact bytes and a concrete generation.
#[derive(Debug, Clone)]
pub struct RuntimeManagedActivation {
    pub plugin_id: String,
    pub artifact: RuntimeArtifactReference,
    pub identity: extension_contracts::extension_bus::ManagedExecutionIdentity,
}

/// Execution whose generation admission has already completed. Dropping cancels its scope lease.
pub type AdmittedManagedExecution = std::pin::Pin<
    Box<dyn std::future::Future<Output = Result<Value, RuntimeBackendError>> + Send + 'static>,
>;

/// An already-admitted typed Hook execution. Dropping cancels the worker and its mount lease.
pub type AdmittedManagedHook = std::pin::Pin<
    Box<
        dyn std::future::Future<
                Output = Result<extension_contracts::ManagedHookOutcome, RuntimeBackendError>,
            > + Send
            + 'static,
    >,
>;

/// Trusted invocation input. Runtime Host supplies the worker correlation and bound identity.
#[derive(Debug, Clone)]
pub struct RuntimeManagedHookRequest {
    pub handle: extension_contracts::extension_bus::ManagedExecutionHandle,
    pub principal: RuntimeExecutionPrincipal,
    pub invocation: extension_contracts::ManagedHookInvocation,
    pub input: RuntimeManagedHookInput,
}

/// Existing versioned Create peers remain a regression consumer; new canonical registrations
/// select an explicit interface protocol. No variant lets a worker supply trusted host identity.
#[derive(Debug, Clone)]
pub enum RuntimeManagedHookInput {
    LegacyCreate(extension_contracts::ManagedCreateHookInput),
    Interface {
        interface_id: String,
        interface_version: String,
        input: extension_contracts::ManagedInterfaceInput,
    },
    InterfaceReference {
        interface_id: String,
        interface_version: String,
        input: extension_contracts::ManagedInterfaceReferenceInput,
    },
}

impl From<extension_contracts::ManagedCreateHookInput> for RuntimeManagedHookInput {
    fn from(input: extension_contracts::ManagedCreateHookInput) -> Self {
        Self::LegacyCreate(input)
    }
}

pub type AdmittedManagedEvent = std::pin::Pin<
    Box<
        dyn std::future::Future<
                Output = Result<extension_contracts::ManagedEventOutcome, RuntimeBackendError>,
            > + Send
            + 'static,
    >,
>;

/// Host-bound subscriber service identity. No original actor is delegated to this request.
#[derive(Debug, Clone)]
pub struct RuntimeManagedEventRequest {
    pub handle: extension_contracts::extension_bus::ManagedExecutionHandle,
    pub graph_fingerprint: String,
    pub authority_revision: i64,
    pub deadline_unix_ms: i64,
    pub delivery: extension_contracts::ManagedEventDelivery,
}

/// Host-only request. Neither the handle nor principal is taken from worker JSON.
#[derive(Debug, Clone)]
pub struct RuntimeManagedCapabilityRequest {
    pub handle: extension_contracts::extension_bus::ManagedExecutionHandle,
    pub principal: RuntimeExecutionPrincipal,
    pub config_payload: Value,
    pub input_payload: Value,
    pub duplex: Option<RuntimeManagedDuplex>,
}

/// Host-owned channels attached to one admitted call; no browser or worker identity is accepted.
#[derive(Debug, Clone)]
pub struct RuntimeManagedDuplex {
    pub input: Arc<tokio::sync::Mutex<tokio::sync::mpsc::Receiver<Value>>>,
    pub events: tokio::sync::mpsc::Sender<RuntimeManagedDuplexEvent>,
}

/// Transport byte credit follows consumption; this is not a business commit or Kernel ACK.
#[derive(Debug)]
pub struct RuntimeManagedDuplexEvent {
    pub event: Value,
    pub consumed: tokio::sync::oneshot::Sender<()>,
}

#[derive(Debug, Clone)]
pub struct RuntimePackageActivation {
    pub expected_manifest_fingerprint: Option<String>,
    pub plugin_id: String,
    pub artifact: RuntimeArtifactReference,
    pub source_identity: Option<String>,
    pub legacy_eligibility: Option<RuntimeLegacyManifestEligibility>,
}

#[derive(Debug, Clone)]
pub struct RuntimeNetworkEgressActivation {
    pub expected_manifest_fingerprint: Option<String>,
    pub runtime_id: String,
    pub plugin_id: String,
    pub artifact: RuntimeArtifactReference,
    pub source_identity: String,
    pub secret_json: Value,
}

#[derive(Debug, Clone)]
pub struct LoadedDataSourceActivation {
    pub identity: LoadedRuntimeArtifactIdentity,
    pub templates: Vec<DataModelTemplateDescriptor>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct RuntimeCapabilityExecutionOutcome {
    pub output_payload: Value,
    pub granted_credit_permissions: BTreeSet<String>,
}

#[async_trait]
/// Provider operations are mandatory for every Runtime Backend.
///
/// ```compile_fail
/// use runtime_core::runtime_backend::ProviderRuntimePort;
/// struct IncompleteProviderBackend;
/// impl ProviderRuntimePort for IncompleteProviderBackend {}
/// ```
pub trait ProviderRuntimePort: Send + Sync {
    async fn activate_provider(
        &self,
        request: RuntimePackageActivation,
    ) -> Result<LoadedRuntimeArtifactIdentity, RuntimeBackendError>;
    async fn deactivate_provider(&self, plugin_id: &str) -> Result<(), RuntimeBackendError>;

    async fn reconcile_provider_worker_demand(
        &self,
        plugin_id: &str,
        revision: u64,
        selectable: Option<bool>,
    ) -> Result<(), RuntimeBackendError>;

    /// Read-only proof for the exact physical transport owned by an exited worker.
    /// This never starts a worker or sends control traffic to a live process.
    async fn provider_transport_worker_exit_evidence(
        &self,
        target_id: &str,
        logical_session_id: &str,
        generation: u64,
    ) -> Result<Option<ProviderTransportClosureEvidence>, RuntimeBackendError>;

    async fn provider_validate(
        &self,
        target_id: &str,
        provider_config: Value,
    ) -> Result<Value, RuntimeBackendError>;

    async fn provider_authenticate(
        &self,
        target_id: &str,
        provider_config: Value,
        operation: ProviderAuthOperation,
    ) -> Result<ProviderAuthResult, RuntimeBackendError>;

    async fn provider_list_models(
        &self,
        target_id: &str,
        provider_config: Value,
    ) -> Result<Vec<ProviderModelDescriptor>, RuntimeBackendError>;

    async fn provider_get_balance(
        &self,
        target_id: &str,
        provider_config: Value,
    ) -> Result<ProviderBalanceResult, RuntimeBackendError>;

    async fn provider_get_usage_windows(
        &self,
        target_id: &str,
        provider_config: Value,
    ) -> Result<ProviderUsageWindowsResult, RuntimeBackendError>;

    async fn provider_reset_credit(
        &self,
        target_id: &str,
        provider_config: Value,
        operation: ProviderResetCreditOperation,
    ) -> Result<ProviderResetCreditResult, RuntimeBackendError>;

    async fn provider_count_tokens(
        &self,
        target_id: &str,
        input: ProviderCountTokensInput,
    ) -> Result<ProviderCountTokensResult, RuntimeBackendError>;

    async fn provider_compact(
        &self,
        target_id: &str,
        input: ProviderInvocationInput,
    ) -> Result<ProviderCompactResult, RuntimeBackendError>;

    async fn provider_transport_session(
        &self,
        target_id: &str,
        command: ProviderTransportSessionCommand,
    ) -> Result<ProviderTransportSessionReceipt, RuntimeBackendError>;
}

#[async_trait]
/// Data Source operations are mandatory for every Runtime Backend.
///
/// ```compile_fail
/// use runtime_core::runtime_backend::DataSourceRuntimePort;
/// struct IncompleteDataSourceBackend;
/// impl DataSourceRuntimePort for IncompleteDataSourceBackend {}
/// ```
pub trait DataSourceRuntimePort: Send + Sync {
    async fn activate_data_source(
        &self,
        request: RuntimePackageActivation,
    ) -> Result<LoadedDataSourceActivation, RuntimeBackendError>;
    async fn deactivate_data_source(&self, plugin_id: &str) -> Result<(), RuntimeBackendError>;
    async fn data_source_validate(
        &self,
        target_id: &str,
        input: DataSourceConfigInput,
    ) -> Result<Value, RuntimeBackendError>;

    async fn data_source_test_connection(
        &self,
        target_id: &str,
        input: DataSourceConfigInput,
    ) -> Result<Value, RuntimeBackendError>;

    async fn data_source_discover_catalog(
        &self,
        target_id: &str,
        input: DataSourceConfigInput,
    ) -> Result<Vec<DataSourceCatalogEntry>, RuntimeBackendError>;

    async fn data_source_describe_resource(
        &self,
        target_id: &str,
        input: DataSourceDescribeResourceInput,
    ) -> Result<DataSourceResourceDescriptor, RuntimeBackendError>;

    async fn data_source_preview_read(
        &self,
        target_id: &str,
        input: DataSourcePreviewReadInput,
    ) -> Result<DataSourcePreviewReadOutput, RuntimeBackendError>;

    async fn data_source_import_snapshot(
        &self,
        target_id: &str,
        input: DataSourceImportSnapshotInput,
    ) -> Result<DataSourceImportSnapshotOutput, RuntimeBackendError>;

    async fn data_source_list_records(
        &self,
        target_id: &str,
        input: DataSourceListRecordsInput,
    ) -> Result<DataSourceListRecordsOutput, RuntimeBackendError>;

    async fn data_source_get_record(
        &self,
        target_id: &str,
        input: DataSourceGetRecordInput,
    ) -> Result<DataSourceGetRecordOutput, RuntimeBackendError>;

    async fn data_source_create_record(
        &self,
        target_id: &str,
        input: DataSourceCreateRecordInput,
    ) -> Result<DataSourceCreateRecordOutput, RuntimeBackendError>;

    async fn data_source_update_record(
        &self,
        target_id: &str,
        input: DataSourceUpdateRecordInput,
    ) -> Result<DataSourceUpdateRecordOutput, RuntimeBackendError>;

    async fn data_source_delete_record(
        &self,
        target_id: &str,
        input: DataSourceDeleteRecordInput,
    ) -> Result<DataSourceDeleteRecordOutput, RuntimeBackendError>;

    async fn data_source_execute_sql(
        &self,
        target_id: &str,
        input: DataSourceExecuteSqlInput,
    ) -> Result<NativeSqlExecutionOutput, RuntimeBackendError>;

    async fn data_source_execute_model_operation(
        &self,
        target_id: &str,
        input: DataSourceExecuteModelOperationInput,
    ) -> Result<Value, RuntimeBackendError>;
}

/// Closes exact runtime generations until dropped. Dropping after timeout/cancellation reopens
/// only still-mounted scopes; disposal cannot be undone. No durable authority is implied.
pub trait RuntimeManagedDrain: Send + Sync {
    fn wait_drained(
        &self,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<(), RuntimeBackendError>> + Send + '_>,
    >;
}

#[async_trait]
/// Capability operations are mandatory for every Runtime Backend.
///
/// ```compile_fail
/// use runtime_core::runtime_backend::CapabilityRuntimePort;
/// struct IncompleteCapabilityBackend;
/// impl CapabilityRuntimePort for IncompleteCapabilityBackend {}
/// ```
pub trait CapabilityRuntimePort: Send + Sync {
    async fn drain_managed_contributions(
        &self,
        handles: &[extension_contracts::ManagedExecutionHandle],
    ) -> Result<Box<dyn RuntimeManagedDrain>, RuntimeBackendError>;
    /// Bind a trusted installation identity to an exact contribution. This does not grant permission.
    async fn activate_managed_contribution(
        &self,
        request: RuntimeManagedActivation,
    ) -> Result<extension_contracts::extension_bus::ManagedExecutionHandle, RuntimeBackendError>;
    /// One package admission. Append every mounted handle in order, even when a
    /// later mount fails: only the composition owner knows which handles to retire.
    async fn activate_managed_package(
        &self,
        requests: Vec<RuntimeManagedActivation>,
        mounted: &mut Vec<extension_contracts::ManagedExecutionHandle>,
    ) -> Result<(), RuntimeBackendError> {
        for request in requests {
            mounted.push(self.activate_managed_contribution(request).await?);
        }
        Ok(())
    }
    async fn deactivate_managed_contribution(
        &self,
        handle: &extension_contracts::extension_bus::ManagedExecutionHandle,
    ) -> Result<(), RuntimeBackendError>;
    /// Fence old admissions and await every actor worker exit for this handle's shared pool.
    /// Contributions remain mounted; calls admitted after return use fresh workers.
    async fn reset_managed_service_workers(
        &self,
        handle: &extension_contracts::ManagedExecutionHandle,
    ) -> Result<(), RuntimeBackendError>;
    /// Returns only after validating the handle/deadline and acquiring its execution scope lease.
    /// The caller holds its current authority lease until this returns, then releases it before
    /// awaiting the worker. This must not merely wrap a not-yet-admitted async call.
    async fn admit_managed_capability_execute(
        &self,
        request: RuntimeManagedCapabilityRequest,
    ) -> Result<AdmittedManagedExecution, RuntimeBackendError>;
    /// Holds current contribution authority until the exact Hook binding obtains its scope lease.
    async fn admit_managed_event(
        &self,
        request: RuntimeManagedEventRequest,
    ) -> Result<AdmittedManagedEvent, RuntimeBackendError>;

    async fn admit_managed_hook(
        &self,
        request: RuntimeManagedHookRequest,
    ) -> Result<AdmittedManagedHook, RuntimeBackendError>;
    /// The composition owner must admit each call against current contribution authority.
    /// Worker output is an opaque result and never grants credit or other host permissions.
    async fn managed_capability_execute(
        &self,
        request: RuntimeManagedCapabilityRequest,
    ) -> Result<Value, RuntimeBackendError>;

    async fn activate_capability(
        &self,
        request: RuntimePackageActivation,
    ) -> Result<LoadedRuntimeArtifactIdentity, RuntimeBackendError>;
    async fn deactivate_capability(&self, plugin_id: &str) -> Result<(), RuntimeBackendError>;
    async fn capability_validate(
        &self,
        target_id: &str,
        contribution_code: &str,
        config_payload: Value,
    ) -> Result<Value, RuntimeBackendError>;

    async fn capability_resolve_dynamic_options(
        &self,
        target_id: &str,
        contribution_code: &str,
        config_payload: Value,
    ) -> Result<Value, RuntimeBackendError>;

    async fn capability_resolve_output_schema(
        &self,
        target_id: &str,
        contribution_code: &str,
        config_payload: Value,
    ) -> Result<Value, RuntimeBackendError>;

    async fn capability_execute(
        &self,
        target_id: &str,
        contribution_code: &str,
        config_payload: Value,
        input_payload: Value,
    ) -> Result<RuntimeCapabilityExecutionOutcome, RuntimeBackendError>;
}

#[async_trait]
/// Network Egress operations are mandatory for every Runtime Backend.
///
/// ```compile_fail
/// use runtime_core::runtime_backend::NetworkEgressRuntimePort;
/// struct IncompleteNetworkEgressBackend;
/// impl NetworkEgressRuntimePort for IncompleteNetworkEgressBackend {}
/// ```
pub trait NetworkEgressRuntimePort: Send + Sync {
    async fn network_egress_preflight(
        &self,
        request: RuntimeNetworkEgressActivation,
    ) -> Result<(), RuntimeBackendError>;

    async fn network_egress_activate(
        &self,
        request: RuntimeNetworkEgressActivation,
    ) -> Result<LoadedRuntimeArtifactIdentity, RuntimeBackendError>;

    async fn network_egress_sync(
        &self,
        runtime_id: &str,
    ) -> Result<Vec<EgressDescriptor>, RuntimeBackendError>;

    async fn network_egress_resolve_http_forward_proxy(
        &self,
        runtime_id: &str,
        egress_key: &str,
    ) -> Result<ForwardProxyLease, RuntimeBackendError>;

    async fn network_egress_release_http_forward_proxy(
        &self,
        runtime_id: &str,
        lease_id: &str,
    ) -> Result<(), RuntimeBackendError>;

    async fn network_egress_deactivate(&self, runtime_id: &str) -> Result<(), RuntimeBackendError>;
}

pub trait RuntimeBackend:
    RuntimeExecutionPort
    + RuntimeObservationPort
    + ProviderRuntimePort
    + DataSourceRuntimePort
    + CapabilityRuntimePort
    + NetworkEgressRuntimePort
{
}

impl<T> RuntimeBackend for T where
    T: RuntimeExecutionPort
        + RuntimeObservationPort
        + ProviderRuntimePort
        + DataSourceRuntimePort
        + CapabilityRuntimePort
        + NetworkEgressRuntimePort
{
}

#[derive(Default)]
pub struct RuntimeBackendSlot {
    backend: Option<Arc<dyn RuntimeBackend>>,
}

impl RuntimeBackendSlot {
    pub fn bind(&mut self, backend: Arc<dyn RuntimeBackend>) -> Result<(), RuntimeBackendError> {
        if self.backend.is_some() {
            return Err(RuntimeBackendError::DuplicateBackend);
        }
        self.backend = Some(backend);
        Ok(())
    }

    pub fn backend(&self) -> Result<Arc<dyn RuntimeBackend>, RuntimeBackendError> {
        self.backend
            .as_ref()
            .cloned()
            .ok_or(RuntimeBackendError::MissingBackend)
    }
}

/// Host-only opaque session handle. Never implements serialization or reveals its Debug value.
#[derive(Clone)]
pub struct RuntimeSessionIdentity(String);
impl RuntimeSessionIdentity {
    pub fn new(identity: String) -> Self {
        Self(identity)
    }
    pub fn expose_to_trusted_handler(&self) -> &str {
        &self.0
    }
}
impl std::fmt::Debug for RuntimeSessionIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("RuntimeSessionIdentity([REDACTED])")
    }
}

/// Real caller retained separately from PluginData's system execution workspace.
#[derive(Debug, Clone)]
pub struct RuntimeCallerContext {
    pub actor: domain::ActorContext,
    pub session_version: i64,
    /// Host-only session handle; never serialized to a worker.
    pub session_identity: Option<RuntimeSessionIdentity>,
    pub interface_id: String,
    /// None for direct Console calls; Some(empty) deliberately grants no MCP instance.
    pub selected_mcp_instance_ids: Option<Vec<String>>,
}
#[derive(Debug, Clone)]
pub struct FileImportBinding {
    pub subject: extension_contracts::ManagedContributionSubject,
    pub publisher_namespace: String,
    pub plugin_code: String,
    pub plugin_version: String,
    pub caller: RuntimeCallerContext,
    pub deadline_unix_ms: i64,
}
pub type FileImportFuture<'a> = std::pin::Pin<
    Box<
        dyn std::future::Future<
                Output = Result<
                    extension_contracts::FileImportResponse,
                    extension_contracts::FileImportError,
                >,
            > + Send
            + 'a,
    >,
>;
/// Host Service, outside RuntimeBackend's six execution ports. Worker JSON carries no binding.
pub trait FileImportPort: Send + Sync {
    fn execute<'a>(
        &'a self,
        binding: &'a FileImportBinding,
        request: &'a extension_contracts::FileImportRequest,
    ) -> FileImportFuture<'a>;
}

/// File reads retain the same Host-only admitted identity, with an independent permission.
pub type FileReadBinding = FileImportBinding;
pub struct FileReadSource {
    pub metadata: extension_contracts::FileReadMetadata,
    pub reader: std::pin::Pin<Box<dyn tokio::io::AsyncRead + Send + Unpin>>,
}
pub type FileReadFuture<'a, T> = std::pin::Pin<
    Box<
        dyn std::future::Future<Output = Result<T, extension_contracts::FileReadError>> + Send + 'a,
    >,
>;
/// Host Service outside the six execution ports. Revalidate on every frame.
pub trait FileReadPort: Send + Sync {
    fn authorize<'a>(&'a self, binding: &'a FileReadBinding) -> FileReadFuture<'a, ()>;
    fn open<'a>(
        &'a self,
        binding: &'a FileReadBinding,
        file_table_id: &'a str,
        record_id: &'a str,
    ) -> FileReadFuture<'a, FileReadSource>;
}

/// Host-only services reuse the admitted caller and installed contribution identity.
pub type ApplicationLogsBinding = FileImportBinding;
/// A public authentication exchange has an installed service authority, without a user actor.
/// Only Host admission can construct this binding; it is never serialized to a worker.
#[derive(Debug, Clone)]
pub struct HttpEgressBinding {
    pub subject: extension_contracts::ManagedContributionSubject,
    pub publisher_namespace: String,
    pub plugin_code: String,
    pub plugin_version: String,
    pub caller: Option<RuntimeCallerContext>,
    pub deadline_unix_ms: i64,
}
pub type HostServiceFuture<'a, T> = std::pin::Pin<
    Box<
        dyn std::future::Future<Output = Result<T, extension_contracts::HostServiceError>>
            + Send
            + 'a,
    >,
>;
pub trait ApplicationLogsPort: Send + Sync {
    fn execute<'a>(
        &'a self,
        binding: &'a ApplicationLogsBinding,
        request: &'a extension_contracts::ApplicationLogsRequest,
    ) -> HostServiceFuture<'a, extension_contracts::ApplicationLogsResponse>;
}
pub trait HttpEgressPort: Send + Sync {
    fn execute<'a>(
        &'a self,
        binding: &'a HttpEgressBinding,
        request: &'a extension_contracts::HttpEgressRequest,
    ) -> HostServiceFuture<'a, extension_contracts::HttpEgressResponse>;
}
