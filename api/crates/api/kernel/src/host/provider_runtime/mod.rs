use std::sync::Arc;

use async_trait::async_trait;
use control_plane::{
    capability_plugin_runtime::{
        CapabilityExecutionOutput, CapabilityPluginRuntimePort, ExecuteCapabilityNodeInput,
        ResolveCapabilityOptionsInput, ResolveCapabilityOutputSchemaInput,
        ValidateCapabilityConfigInput,
    },
    data_source::{collect_secret_strings, redact_value},
    errors::ControlPlaneError,
    plugin_lifecycle::reconcile_installation_snapshot,
    plugin_management::ready_current_node_plugin_installation,
    ports::{
        DataSourceCrudRuntimePort, DataSourceRepository, DataSourceRuntimePort,
        NetworkEgressRuntimePort, NetworkEgressSecretMaterial, PluginRepository,
        ProviderLiveEventSenders, ProviderRuntimeExecutionContext, ProviderRuntimeInvocationOutput,
        ProviderRuntimePort,
    },
};
use plugin_framework::{
    data_source_contract::{
        DataSourceConfigInput, DataSourceCreateRecordInput, DataSourceCreateRecordOutput,
        DataSourceDeleteRecordInput, DataSourceDeleteRecordOutput, DataSourceDescribeResourceInput,
        DataSourceExecuteSqlInput, DataSourceGetRecordInput, DataSourceGetRecordOutput,
        DataSourceListRecordsInput, DataSourceListRecordsOutput, DataSourcePreviewReadInput,
        DataSourcePreviewReadOutput, DataSourceResourceDescriptor, DataSourceUpdateRecordInput,
        DataSourceUpdateRecordOutput, NativeSqlExecutionOutput,
    },
    error::PluginFrameworkError,
    provider_contract::{
        ProviderAuthOperation, ProviderAuthResult, ProviderBalanceResult, ProviderCompactResult,
        ProviderCountTokensInput, ProviderCountTokensResult, ProviderFinishReason,
        ProviderInvocationInput, ProviderModelDescriptor, ProviderResetCreditOperation,
        ProviderResetCreditResult, ProviderRuntimeError, ProviderRuntimeErrorKind,
        ProviderStreamEvent, ProviderUsageWindowsResult,
    },
    ForwardProxyLease,
};
#[cfg(any(test, feature = "test-support"))]
use runtime_core::runtime_backend::RuntimeBackendSlot;
use runtime_core::{
    runtime_backend::{
        RuntimeArtifactReference, RuntimeBackend, RuntimeBackendError, RuntimeExecutionPort,
        RuntimeExecutionRequest, RuntimeLegacyManifestEligibility, RuntimeNetworkEgressActivation,
        RuntimePackageActivation, RuntimeRequestId, RuntimeStreamEventSink, RuntimeStreamSinks,
        RuntimeTargetId,
    },
    runtime_engine::DataSourceRuntimeRecordBackend,
};
#[cfg(any(test, feature = "test-support"))]
use runtime_extension_host::RuntimeExtensionHost;
use serde::{de::DeserializeOwned, Serialize};
use serde_json::Value;
use std::collections::HashSet;
use std::path::PathBuf;
use storage_durable_postgres::MainDurableStore;
use tracing::info;
use uuid::Uuid;

use crate::network_egress_client::NetworkEgressHttpClientResolver;
use crate::runtime_activity::{
    current_application_id, ApplicationActivityFinish, ApplicationActivityGuard,
    ApplicationActivityKind, ApplicationRuntimeActivityTracker,
};

mod capability_port;
use capability_port::capability_is_declarative;
mod distribution_registry;
mod model_provider_slot;
mod provider_port;
mod transport_session_lifecycle;

pub use transport_session_lifecycle::{
    TransportConnectionScope, TransportConnectionScopeGuard, TransportTerminationNotice,
};

use distribution_registry::EffectiveProviderDistributionSnapshot;

struct RuntimeEventChannelSink(tokio::sync::mpsc::Sender<ProviderStreamEvent>);

#[async_trait]
impl RuntimeStreamEventSink for RuntimeEventChannelSink {
    async fn emit(&self, event: ProviderStreamEvent) -> Result<(), RuntimeBackendError> {
        self.0
            .send(event)
            .await
            .map_err(|_| RuntimeBackendError::Execution {
                target_id: "provider_event_stream".to_string(),
                message: "provider live event receiver is closed".to_string(),
            })
    }
}

pub use model_provider_slot::{
    ModelProviderBindingProvenance, ModelProviderSlotBinding, ModelProviderSlotResolver,
};

mod plugin_operations;

#[derive(Clone)]
pub struct ApiRuntimeServices {
    plugin_operations: plugin_operations::PluginOperations,
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) workspace_policy_fixture: Option<Arc<dyn control_plane::auth::WorkspacePolicyPort>>,
    managed_composition:
        Option<Arc<dyn crate::extension_bus::managed_activation::ManagedCompositionPort>>,
    runtime_backend: Arc<dyn RuntimeBackend>,
    local_artifact_references: bool,
    orchestration_backend: orchestration_runtime::runtime_backend::OrchestrationRuntimeBackend,
    data_model_template_catalog:
        runtime_core::data_model_template_registry::DataModelTemplateCatalog,
    model_provider_slot_resolver: Option<ModelProviderSlotResolver>,
    provider_input_pipeline:
        Option<Arc<orchestration_runtime::provider_input_pipeline::ProviderInputPipeline>>,
    provider_distribution_snapshot: Arc<tokio::sync::RwLock<EffectiveProviderDistributionSnapshot>>,
    transport_sessions: Arc<transport_session_lifecycle::TransportSessionCoordinator>,
    privacy_masking_kernel: Option<Arc<control_plane::privacy_masking::PrivacyMaskingKernel>>,
    // Declared last: runtime/backend/session fields are dropped before fixture cleanup.
    #[cfg(any(test, feature = "test-support"))]
    fixture_resources: Option<Arc<crate::test_support::TestResources>>,
}

#[derive(Clone)]
pub struct ApiRuntimeArtifactResolver {
    store: MainDurableStore,
    api_node_id: String,
    provider_install_root: PathBuf,
}

impl ApiRuntimeArtifactResolver {
    pub fn new(
        store: MainDurableStore,
        api_node_id: impl Into<String>,
        provider_install_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            store,
            api_node_id: api_node_id.into(),
            provider_install_root: provider_install_root.into(),
        }
    }
}

#[async_trait]
impl runtime_extension_host::RuntimeArtifactResolver for ApiRuntimeArtifactResolver {
    async fn resolve(
        &self,
        artifact: &runtime_core::runtime_backend::RuntimeArtifactReference,
    ) -> Result<PathBuf, RuntimeBackendError> {
        let installation_id = Uuid::parse_str(artifact.as_str()).map_err(|error| {
            RuntimeBackendError::InvalidRequest(format!(
                "runtime artifact reference is not an installation id: {error}"
            ))
        })?;
        let installation = ready_current_node_plugin_installation(
            &self.store,
            &self.api_node_id,
            &self.provider_install_root,
            installation_id,
        )
        .await
        .map_err(|error| RuntimeBackendError::Execution {
            target_id: artifact.as_str().to_string(),
            message: error.to_string(),
        })?;
        installation
            .local_path()
            .map(PathBuf::from)
            .ok_or_else(|| RuntimeBackendError::Execution {
                target_id: artifact.as_str().to_string(),
                message: "runtime artifact has no local materialization".to_string(),
            })
    }
}

#[cfg(any(test, feature = "test-support"))]
struct TestRuntimeArtifactResolver;

#[cfg(any(test, feature = "test-support"))]
#[async_trait]
impl runtime_extension_host::RuntimeArtifactResolver for TestRuntimeArtifactResolver {
    async fn resolve(
        &self,
        artifact: &runtime_core::runtime_backend::RuntimeArtifactReference,
    ) -> Result<PathBuf, RuntimeBackendError> {
        Ok(PathBuf::from(artifact.as_str()))
    }
}

impl ApiRuntimeServices {
    #[doc(hidden)]
    #[cfg(any(test, feature = "test-support"))]
    pub fn with_local_artifact_references_for_test_support(mut self) -> Self {
        self.local_artifact_references = true;
        self.model_provider_slot_resolver = self
            .model_provider_slot_resolver
            .map(|resolver| resolver.with_local_artifact_references_for_test_support());
        self
    }

    pub fn with_managed_composition(
        mut self,
        composition: Arc<dyn crate::extension_bus::managed_activation::ManagedCompositionPort>,
    ) -> Self {
        self.managed_composition = Some(composition);
        self
    }

    pub fn with_privacy_masking_kernel(
        mut self,
        kernel: Arc<control_plane::privacy_masking::PrivacyMaskingKernel>,
    ) -> Self {
        self.privacy_masking_kernel = Some(kernel);
        self
    }

    pub fn privacy_masking_kernel(
        &self,
    ) -> Option<Arc<control_plane::privacy_masking::PrivacyMaskingKernel>> {
        self.privacy_masking_kernel.clone()
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn with_workspace_policy_fixture(
        mut self,
        policy: Arc<dyn control_plane::auth::WorkspacePolicyPort>,
    ) -> Self {
        self.workspace_policy_fixture = Some(policy);
        self
    }

    pub fn managed_composition(
        &self,
    ) -> anyhow::Result<Arc<dyn crate::extension_bus::managed_activation::ManagedCompositionPort>>
    {
        self.managed_composition
            .clone()
            .ok_or_else(|| anyhow::anyhow!("managed contribution composition is not configured"))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn new(
        extension_graph: Arc<plugin_framework::extension_bus::EffectiveExtensionGraph>,
    ) -> anyhow::Result<Self> {
        let runtime_host = Arc::new(RuntimeExtensionHost::new_with_artifact_resolver(
            time::OffsetDateTime::now_utc(),
            Arc::new(TestRuntimeArtifactResolver),
        )?);
        runtime_host.mark_ready()?;
        let mut slot = RuntimeBackendSlot::default();
        slot.bind(runtime_host)?;
        let runtime_backend = slot.backend()?;
        Self::new_with_runtime_backend(runtime_backend, extension_graph)
            .map(Self::with_local_artifact_references_for_test_support)
    }

    pub fn new_with_runtime_backend(
        runtime_backend: Arc<dyn RuntimeBackend>,
        extension_graph: Arc<plugin_framework::extension_bus::EffectiveExtensionGraph>,
    ) -> anyhow::Result<Self> {
        Self::new_with_runtime_backend_and_transport_config(
            runtime_backend,
            extension_graph,
            orchestration_runtime::transport_session::TransportRegistryConfig::default(),
        )
    }

    pub fn new_with_runtime_backend_and_transport_config(
        runtime_backend: Arc<dyn RuntimeBackend>,
        extension_graph: Arc<plugin_framework::extension_bus::EffectiveExtensionGraph>,
        transport_config: orchestration_runtime::transport_session::TransportRegistryConfig,
    ) -> anyhow::Result<Self> {
        let runtime_execution: Arc<dyn RuntimeExecutionPort> = runtime_backend.clone();
        let provider_input_pipeline = Arc::new(
            orchestration_runtime::provider_input_pipeline::ProviderInputPipeline::from_graph(
                Arc::clone(&extension_graph),
                Vec::new(),
            )?,
        );
        let orchestration_backend =
            orchestration_runtime::runtime_backend::OrchestrationRuntimeBackend::new(
                runtime_execution,
            );
        let transport_sessions = Arc::new(
            transport_session_lifecycle::TransportSessionCoordinator::new(
                runtime_backend.clone(),
                transport_config,
            )?,
        );
        Ok(Self {
            #[cfg(any(test, feature = "test-support"))]
            fixture_resources: None,
            #[cfg(any(test, feature = "test-support"))]
            workspace_policy_fixture: None,
            managed_composition: None,
            plugin_operations: Default::default(),
            local_artifact_references: cfg!(test),
            runtime_backend,
            orchestration_backend,
            data_model_template_catalog:
                runtime_core::data_model_template_registry::DataModelTemplateCatalog::core(),
            model_provider_slot_resolver: Some(ModelProviderSlotResolver::new(extension_graph)),
            provider_input_pipeline: Some(provider_input_pipeline),
            provider_distribution_snapshot: Arc::new(tokio::sync::RwLock::new(
                EffectiveProviderDistributionSnapshot::builtins()?,
            )),
            transport_sessions,
            privacy_masking_kernel: None,
        })
    }

    /// Explicit escape hatch for lightweight and legacy test states.
    /// Production boot must use [`Self::new_with_runtime_backend`] with the published graph.
    #[doc(hidden)]
    #[cfg(any(test, feature = "test-support"))]
    pub fn new_without_model_provider_extension_graph_for_tests() -> Self {
        let runtime_host = Arc::new(
            RuntimeExtensionHost::new_with_artifact_resolver(
                time::OffsetDateTime::now_utc(),
                Arc::new(TestRuntimeArtifactResolver),
            )
            .expect("test runtime host must initialize"),
        );
        runtime_host
            .mark_ready()
            .expect("test runtime host must become ready");
        let mut slot = RuntimeBackendSlot::default();
        slot.bind(runtime_host)
            .expect("test runtime backend must bind exactly once");
        let runtime_backend = slot.backend().expect("test runtime backend must exist");
        let runtime_execution: Arc<dyn RuntimeExecutionPort> = runtime_backend.clone();
        let orchestration_backend =
            orchestration_runtime::runtime_backend::OrchestrationRuntimeBackend::new(
                runtime_execution,
            );
        let transport_sessions = Arc::new(
            transport_session_lifecycle::TransportSessionCoordinator::new(
                runtime_backend.clone(),
                orchestration_runtime::transport_session::TransportRegistryConfig::default(),
            )
            .expect("test transport registry must initialize"),
        );
        Self {
            #[cfg(any(test, feature = "test-support"))]
            fixture_resources: None,
            #[cfg(any(test, feature = "test-support"))]
            workspace_policy_fixture: None,
            managed_composition: None,
            plugin_operations: Default::default(),
            local_artifact_references: true,
            runtime_backend,
            orchestration_backend,
            data_model_template_catalog:
                runtime_core::data_model_template_registry::DataModelTemplateCatalog::core(),
            model_provider_slot_resolver: None,
            provider_input_pipeline: None,
            provider_distribution_snapshot: Arc::new(tokio::sync::RwLock::new(
                EffectiveProviderDistributionSnapshot::builtins()
                    .expect("builtin distribution registry must compile"),
            )),
            transport_sessions,
            privacy_masking_kernel: None,
        }
    }

    /// Explicit fixture factory: the ordinary library keeps production UUID artifact references.
    #[cfg(all(feature = "test-support", not(test)))]
    pub fn for_test_support(
        store: MainDurableStore,
        api_node_id: &str,
        provider_install_root: &str,
    ) -> Self {
        let runtime_host = Arc::new(
            runtime_extension_host::RuntimeExtensionHost::new_with_artifact_resolver(
                time::OffsetDateTime::now_utc(),
                Arc::new(ApiRuntimeArtifactResolver::new(
                    store,
                    api_node_id,
                    provider_install_root,
                )),
            )
            .expect("fixture runtime host must initialize"),
        );
        runtime_host
            .mark_ready()
            .expect("fixture runtime host must become ready");
        let mut slot = runtime_core::runtime_backend::RuntimeBackendSlot::default();
        slot.bind(runtime_host)
            .expect("fixture runtime backend must bind exactly once");
        let runtime_backend = slot.backend().expect("fixture runtime backend must exist");
        let runtime_execution: Arc<dyn RuntimeExecutionPort> = runtime_backend.clone();
        let orchestration_backend =
            orchestration_runtime::runtime_backend::OrchestrationRuntimeBackend::new(
                runtime_execution,
            );
        let transport_sessions = Arc::new(
            transport_session_lifecycle::TransportSessionCoordinator::new(
                runtime_backend.clone(),
                orchestration_runtime::transport_session::TransportRegistryConfig::default(),
            )
            .expect("test transport registry must initialize"),
        );
        Self {
            #[cfg(any(test, feature = "test-support"))]
            fixture_resources: None,
            #[cfg(any(test, feature = "test-support"))]
            workspace_policy_fixture: None,
            managed_composition: None,
            plugin_operations: Default::default(),
            local_artifact_references: cfg!(test),
            runtime_backend,
            orchestration_backend,
            data_model_template_catalog:
                runtime_core::data_model_template_registry::DataModelTemplateCatalog::core(),
            model_provider_slot_resolver: None,
            provider_input_pipeline: None,
            provider_distribution_snapshot: Arc::new(tokio::sync::RwLock::new(
                EffectiveProviderDistributionSnapshot::builtins()
                    .expect("builtin distribution registry must compile"),
            )),
            transport_sessions,
            privacy_masking_kernel: None,
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn with_fixture_resources(
        mut self,
        owner: Arc<crate::test_support::TestResources>,
    ) -> Self {
        self.fixture_resources = Some(owner);
        self
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn fixture_resource_owner(&self) -> std::sync::Weak<crate::test_support::TestResources> {
        Arc::downgrade(
            self.fixture_resources
                .as_ref()
                .expect("fixture resources must be attached"),
        )
    }

    pub fn start_transport_session_scheduler(&self) {
        self.transport_sessions.start();
    }

    pub fn subscribe_transport_terminations(
        &self,
    ) -> tokio::sync::broadcast::Receiver<TransportTerminationNotice> {
        self.transport_sessions.subscribe()
    }

    pub fn open_transport_connection_scope(&self) -> Arc<TransportConnectionScope> {
        self.transport_sessions.open_connection_scope()
    }

    pub fn open_http_transport_scope(&self) -> TransportConnectionScopeGuard {
        self.transport_sessions.open_http_connection_scope()
    }

    pub async fn close_transport_connection_scope(&self, scope: &TransportConnectionScope) {
        self.transport_sessions.close_connection_scope(scope).await;
    }

    pub async fn transport_session_snapshot(
        &self,
    ) -> orchestration_runtime::transport_session::SafeRegistrySnapshot {
        self.transport_sessions.safe_snapshot().await
    }

    pub async fn shutdown_transport_sessions(&self, timeout: std::time::Duration) {
        self.transport_sessions.shutdown(timeout).await;
    }

    pub async fn provider_distribution_definitions(
        &self,
    ) -> Vec<plugin_framework::provider_distribution_registry::ProviderDistributionRuleDefinition>
    {
        self.provider_distribution_snapshot
            .read()
            .await
            .definitions()
    }

    pub async fn provider_distribution_fingerprint(&self) -> String {
        self.provider_distribution_snapshot
            .read()
            .await
            .fingerprint()
            .to_string()
    }

    pub async fn validate_provider_distribution_rule(
        &self,
        rule_id: &str,
        contract_version: &str,
        config: &std::collections::BTreeMap<
            String,
            extension_contracts::ProviderDistributionConfigValue,
        >,
    ) -> anyhow::Result<String> {
        self.provider_distribution_snapshot
            .read()
            .await
            .validate(rule_id, contract_version, config)
    }

    async fn activate_provider_distribution_runtime(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
    ) -> anyhow::Result<domain::LoadedRuntimeArtifactIdentity> {
        let package_root = installation.local_path().ok_or_else(|| {
            anyhow::anyhow!("distribution runtime has no local package materialization")
        })?;
        let mut snapshot = self.provider_distribution_snapshot.write().await;
        let next = snapshot.with_runtime_package(
            &installation.plugin_id,
            PathBuf::from(package_root).as_path(),
        )?;
        let identity = self
            .runtime_backend
            .activate_provider_distribution_rule(runtime_package_activation(
                installation,
                self.local_artifact_references,
            )?)
            .await
            .map_err(map_runtime_backend_error)?;
        *snapshot = next;
        Ok(identity)
    }

    async fn deactivate_provider_distribution_runtime(
        &self,
        plugin_id: &str,
    ) -> anyhow::Result<()> {
        let mut snapshot = self.provider_distribution_snapshot.write().await;
        let next = snapshot.without_plugin(plugin_id)?;
        self.runtime_backend
            .deactivate_provider_distribution_rule(plugin_id)
            .await
            .map_err(map_runtime_backend_error)?;
        *snapshot = next;
        Ok(())
    }

    pub fn model_provider_extension_graph(
        &self,
    ) -> Option<&Arc<plugin_framework::extension_bus::EffectiveExtensionGraph>> {
        self.model_provider_slot_resolver
            .as_ref()
            .map(ModelProviderSlotResolver::graph_arc)
    }

    pub fn data_model_template_catalog(
        &self,
    ) -> runtime_core::data_model_template_registry::DataModelTemplateCatalog {
        self.data_model_template_catalog.clone()
    }

    pub fn runtime_backend(&self) -> &Arc<dyn RuntimeBackend> {
        &self.runtime_backend
    }
}

#[derive(Clone)]
pub struct ApiProviderRuntime {
    services: Arc<ApiRuntimeServices>,
    communication_activity: Option<Arc<crate::communication_runtime::CommunicationActivity>>,
    runtime_activity: Option<Arc<ApplicationRuntimeActivityTracker>>,
    network_egress: Option<Arc<NetworkEgressHttpClientResolver>>,
}

impl ApiProviderRuntime {
    pub fn new(services: Arc<ApiRuntimeServices>) -> Self {
        Self {
            services,
            communication_activity: None,
            runtime_activity: None,
            network_egress: None,
        }
    }

    pub fn new_with_activity(
        services: Arc<ApiRuntimeServices>,
        runtime_activity: Arc<ApplicationRuntimeActivityTracker>,
    ) -> Self {
        Self {
            services,
            communication_activity: None,
            runtime_activity: Some(runtime_activity),
            network_egress: None,
        }
    }

    pub fn with_communication_activity(
        mut self,
        activity: Arc<crate::communication_runtime::CommunicationActivity>,
    ) -> Self {
        self.communication_activity = Some(activity);
        self
    }

    pub fn with_network_egress(
        mut self,
        network_egress: Arc<NetworkEgressHttpClientResolver>,
    ) -> Self {
        self.network_egress = Some(network_egress);
        self
    }

    pub async fn get_balance(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        provider_config: Value,
    ) -> anyhow::Result<ProviderBalanceResult> {
        <Self as ProviderRuntimePort>::get_balance(self, installation, provider_config).await
    }

    pub async fn get_usage_windows(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        provider_config: Value,
    ) -> anyhow::Result<ProviderUsageWindowsResult> {
        <Self as ProviderRuntimePort>::get_usage_windows(self, installation, provider_config).await
    }

    pub async fn reset_credit(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        provider_config: Value,
        operation: ProviderResetCreditOperation,
    ) -> anyhow::Result<ProviderResetCreditResult> {
        <Self as ProviderRuntimePort>::reset_credit(self, installation, provider_config, operation)
            .await
    }

    pub async fn acquire_network_egress_http_forward_proxy(
        &self,
        provider_id: Uuid,
        installation: &domain::LocalPluginInstallationRecord,
        secret: NetworkEgressSecretMaterial,
        provider_egress_key: &str,
    ) -> anyhow::Result<ForwardProxyLease> {
        if installation.contract_version != plugin_framework::NETWORK_EGRESS_PROVIDER_CONTRACT {
            return Err(ControlPlaneError::InvalidInput("plugin_installation").into());
        }
        self.ensure_network_egress_loaded(provider_id, installation, secret)
            .await?;
        let lease = self
            .services
            .runtime_backend
            .network_egress_resolve_http_forward_proxy(
                &provider_id.to_string(),
                provider_egress_key,
            )
            .await
            .map_err(map_runtime_backend_error)?;
        info!(
            provider_id = %provider_id,
            installation_id = %installation.id,
            plugin_id = %installation.plugin_id,
            plugin_version = %installation.plugin_version,
            "network egress provider resolved active artifact"
        );
        Ok(lease)
    }

    async fn validate_network_egress_provider_artifact(
        &self,
        provider_id: Uuid,
        installation: &domain::LocalPluginInstallationRecord,
        secret: NetworkEgressSecretMaterial,
    ) -> anyhow::Result<()> {
        if installation.contract_version != plugin_framework::NETWORK_EGRESS_PROVIDER_CONTRACT {
            return Err(ControlPlaneError::InvalidInput("plugin_installation").into());
        }
        self.services
            .runtime_backend
            .network_egress_preflight(runtime_network_egress_activation(
                provider_id,
                installation,
                secret,
                self.services.local_artifact_references,
            )?)
            .await
            .map_err(map_runtime_backend_error)
    }

    pub async fn release_network_egress_http_forward_proxy(
        &self,
        provider_id: Uuid,
        lease_id: &str,
    ) -> anyhow::Result<()> {
        self.services
            .runtime_backend
            .network_egress_release_http_forward_proxy(&provider_id.to_string(), lease_id)
            .await
            .map_err(map_runtime_backend_error)
    }
}

#[derive(Clone)]
pub struct ApiDataSourceRuntimeRecordBackend {
    repository: MainDurableStore,
    runtime: ApiProviderRuntime,
    secret_master_key: String,
    node_id: String,
}

impl ApiDataSourceRuntimeRecordBackend {
    pub fn new(
        repository: MainDurableStore,
        runtime: ApiProviderRuntime,
        secret_master_key: impl Into<String>,
        node_id: impl Into<String>,
    ) -> Self {
        Self {
            repository,
            runtime,
            secret_master_key: secret_master_key.into(),
            node_id: node_id.into(),
        }
    }

    async fn load_target(
        &self,
        workspace_id: Uuid,
        data_source_instance_id: Uuid,
    ) -> anyhow::Result<DataSourceRuntimeTarget> {
        let instance = DataSourceRepository::get_instance(
            &self.repository,
            workspace_id,
            data_source_instance_id,
        )
        .await?
        .ok_or(ControlPlaneError::NotFound("data_source_instance"))?;
        if instance.status != domain::DataSourceInstanceStatus::Ready {
            return Err(ControlPlaneError::Conflict("data_source_instance_not_ready").into());
        }

        let installation = reconcile_installation_snapshot(
            &self.repository,
            &self.node_id,
            instance.installation_id,
        )
        .await?;
        let assigned = PluginRepository::list_assignments(&self.repository, workspace_id)
            .await?
            .into_iter()
            .any(|assignment| assignment.installation_id == installation.id);
        if !assigned {
            return Err(ControlPlaneError::Conflict("plugin_assignment_required").into());
        }
        if installation.desired_state == domain::PluginDesiredState::Disabled
            || installation.availability_status() != domain::PluginAvailabilityStatus::Available
        {
            return Err(ControlPlaneError::PluginUnavailable.into());
        }
        if installation.contract_version != "1flowbase.data_source/v1" {
            return Err(ControlPlaneError::InvalidInput("plugin_installation").into());
        }
        if installation.provider_code != instance.source_code {
            return Err(ControlPlaneError::InvalidInput("source_code").into());
        }
        let secret_json = DataSourceRepository::get_secret_json(
            &self.repository,
            instance.id,
            &self.secret_master_key,
        )
        .await?
        .unwrap_or_else(|| serde_json::json!({}));
        let secret_values = collect_secret_strings(&secret_json);

        Ok(DataSourceRuntimeTarget {
            installation,
            connection: DataSourceConfigInput {
                config_json: instance.config_json,
                secret_json,
            },
            secret_values,
        })
    }
}

struct DataSourceRuntimeTarget {
    installation: domain::LocalPluginInstallationRecord,
    connection: DataSourceConfigInput,
    secret_values: HashSet<String>,
}

#[async_trait]
impl NetworkEgressRuntimePort for ApiProviderRuntime {
    async fn unload_network_egress_provider(&self, provider_id: Uuid) -> anyhow::Result<()> {
        self.services
            .runtime_backend
            .network_egress_deactivate(&provider_id.to_string())
            .await
            .map_err(map_runtime_backend_error)
    }

    async fn preflight_network_egresses(
        &self,
        provider_id: Uuid,
        installation: &domain::LocalPluginInstallationRecord,
        secret: NetworkEgressSecretMaterial,
    ) -> anyhow::Result<()> {
        self.validate_network_egress_provider_artifact(provider_id, installation, secret)
            .await
    }

    async fn sync_network_egresses(
        &self,
        provider_id: Uuid,
        installation: &domain::LocalPluginInstallationRecord,
        secret: NetworkEgressSecretMaterial,
    ) -> anyhow::Result<Vec<plugin_framework::EgressDescriptor>> {
        if installation.contract_version != plugin_framework::NETWORK_EGRESS_PROVIDER_CONTRACT {
            return Err(ControlPlaneError::InvalidInput("plugin_installation").into());
        }
        self.ensure_network_egress_loaded(provider_id, installation, secret)
            .await?;
        self.services
            .runtime_backend
            .network_egress_sync(&provider_id.to_string())
            .await
            .map_err(map_runtime_backend_error)
    }
}

fn trace_provider_operation_boundary(
    binding: &ModelProviderSlotBinding,
    operation: &'static str,
    phase: &'static str,
    status: &'static str,
) {
    let package_sha256 = binding
        .artifact_checksum
        .as_deref()
        .unwrap_or("")
        .trim_start_matches("sha256:");
    info!(
        operation = %operation,
        provider_code = %binding.provider_code,
        installation_id = %binding.installation_id,
        package_sha256 = %package_sha256,
        phase = %phase,
        status = %status,
        "provider runtime operation boundary"
    );
}

fn finish_runtime_activity<T, E>(
    activity: Option<ApplicationActivityGuard>,
    result: &Result<T, E>,
) {
    if let Some(activity) = activity {
        let finish = if result.is_ok() {
            ApplicationActivityFinish::Completed
        } else {
            ApplicationActivityFinish::Failed
        };
        activity.finish(finish);
    }
}

fn redact_data_source_output<T>(output: T, secrets: &HashSet<String>) -> anyhow::Result<T>
where
    T: Serialize + DeserializeOwned,
{
    let value = serde_json::to_value(output)?;
    Ok(serde_json::from_value(redact_value(&value, secrets))?)
}

impl ApiProviderRuntime {
    fn start_runtime_activity(
        &self,
        kind: ApplicationActivityKind,
    ) -> Option<ApplicationActivityGuard> {
        let application_id = current_application_id()?;
        self.runtime_activity
            .as_ref()
            .map(|tracker| tracker.start(application_id, kind))
    }

    fn resolve_model_provider_binding(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
    ) -> anyhow::Result<ModelProviderSlotBinding> {
        match self.services.model_provider_slot_resolver.as_ref() {
            Some(resolver) => resolver.resolve(installation),
            None => ModelProviderSlotBinding::legacy_for_tests(
                installation,
                self.services.local_artifact_references,
            ),
        }
    }

    async fn ensure_provider_loaded(
        &self,
        binding: &ModelProviderSlotBinding,
    ) -> anyhow::Result<domain::LoadedRuntimeArtifactIdentity> {
        let ensure_loaded_started = std::time::Instant::now();
        let result = self
            .services
            .runtime_backend
            .activate_provider(RuntimePackageActivation {
                plugin_id: binding.plugin_id.clone(),
                expected_manifest_fingerprint: binding.manifest_fingerprint.clone(),
                artifact: RuntimeArtifactReference::new(binding.artifact_reference())?,
                source_identity: Some(binding.source_identity.clone()),
                legacy_eligibility: binding
                    .legacy_manifest_eligibility()
                    .map(runtime_legacy_eligibility),
            })
            .await
            .map_err(map_runtime_backend_error);
        tracing::debug!(
            plugin_id = %binding.plugin_id,
            provider_ensure_loaded_ms = ensure_loaded_started.elapsed().as_millis() as u64,
            "provider ensure_loaded finished"
        );
        result
    }

    async fn ensure_capability_loaded(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
    ) -> anyhow::Result<domain::LoadedRuntimeArtifactIdentity> {
        self.services
            .runtime_backend
            .activate_capability(runtime_package_activation(
                installation,
                self.services.local_artifact_references,
            )?)
            .await
            .map_err(map_runtime_backend_error)
    }

    async fn ensure_data_source_loaded(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
    ) -> anyhow::Result<domain::LoadedRuntimeArtifactIdentity> {
        let loaded = self
            .services
            .runtime_backend
            .activate_data_source(runtime_package_activation(
                installation,
                self.services.local_artifact_references,
            )?)
            .await
            .map_err(map_runtime_backend_error)?;
        self.services
            .data_model_template_catalog
            .replace_provider(
                installation.plugin_id.clone(),
                &installation.provider_code,
                loaded.templates,
            )
            .map_err(|error| {
                ControlPlaneError::Conflict(match error {
                    runtime_core::data_model_template_registry::DataModelTemplateRegistryError::DuplicateIdentity(_) => "data_model_template_duplicate_identity",
                    _ => "data_model_template_unavailable",
                })
            })?;
        Ok(loaded.identity)
    }

    async fn ensure_network_egress_loaded(
        &self,
        provider_id: Uuid,
        installation: &domain::LocalPluginInstallationRecord,
        secret: NetworkEgressSecretMaterial,
    ) -> anyhow::Result<()> {
        self.services
            .runtime_backend
            .network_egress_activate(runtime_network_egress_activation(
                provider_id,
                installation,
                secret,
                self.services.local_artifact_references,
            )?)
            .await
            .map(|_| ())
            .map_err(map_runtime_backend_error)
    }
}

fn data_source_capability_codes(
    capabilities: &plugin_framework::DataSourceCrudCapabilities,
) -> Vec<String> {
    let mut codes = Vec::new();
    if capabilities.supports_list {
        codes.push("list_records".to_owned());
    }
    if capabilities.supports_get {
        codes.push("get_record".to_owned());
    }
    if capabilities.supports_list && capabilities.supports_get {
        codes.push(
            runtime_core::general_data_model_template::GENERAL_RECORDS_READ_CAPABILITY.to_owned(),
        );
    }
    if capabilities.supports_create {
        codes.push("create_record".to_owned());
    }
    if capabilities.supports_update {
        codes.push("update_record".to_owned());
    }
    if capabilities.supports_delete {
        codes.push("delete_record".to_owned());
    }
    codes
}

fn legacy_manifest_eligibility(
    installation: &domain::LocalPluginInstallationRecord,
) -> anyhow::Result<Option<plugin_framework::LegacyInstalledManifestEligibility>> {
    let Some(compatibility) = installation.legacy_manifest_compatibility.as_deref() else {
        return Ok(None);
    };
    if compatibility != "missing_publisher_namespace_v1" {
        return Err(
            ControlPlaneError::Conflict("plugin_manifest_compatibility_unsupported").into(),
        );
    }
    let fingerprint =
        installation
            .artifact
            .manifest_fingerprint
            .clone()
            .ok_or(ControlPlaneError::Conflict(
                "plugin_manifest_fingerprint_missing",
            ))?;
    Ok(Some(plugin_framework::LegacyInstalledManifestEligibility {
        expected_publisher_namespace: installation.organization.clone(),
        expected_versioned_plugin_id: installation.plugin_id.clone(),
        expected_raw_manifest_fingerprint: fingerprint,
    }))
}

fn runtime_legacy_eligibility(
    eligibility: &plugin_framework::LegacyInstalledManifestEligibility,
) -> RuntimeLegacyManifestEligibility {
    RuntimeLegacyManifestEligibility {
        expected_publisher_namespace: eligibility.expected_publisher_namespace.clone(),
        expected_versioned_plugin_id: eligibility.expected_versioned_plugin_id.clone(),
        expected_raw_manifest_fingerprint: eligibility.expected_raw_manifest_fingerprint.clone(),
    }
}

fn runtime_artifact_reference(
    installation: &domain::LocalPluginInstallationRecord,
    local_artifact_references: bool,
) -> anyhow::Result<RuntimeArtifactReference> {
    if domain::has_local_artifact_warning(installation.artifact.last_error.as_deref()) {
        return Err(ControlPlaneError::PluginUnavailable.into());
    }
    if local_artifact_references {
        RuntimeArtifactReference::new(
            installation
                .local_path()
                .ok_or(ControlPlaneError::Conflict("plugin_artifact_path_missing"))?,
        )
        .map_err(Into::into)
    } else {
        RuntimeArtifactReference::new(installation.id.to_string()).map_err(Into::into)
    }
}

fn runtime_artifact_source_identity(
    installation: &domain::LocalPluginInstallationRecord,
) -> String {
    let artifact = &installation.artifact;
    format!(
        "{}:{:?}:{:?}:{:?}:{}",
        installation.id,
        artifact.local_version,
        artifact.local_checksum,
        artifact.manifest_fingerprint,
        installation.updated_at.unix_timestamp_nanos()
    )
}

fn runtime_package_activation(
    installation: &domain::LocalPluginInstallationRecord,
    local_artifact_references: bool,
) -> anyhow::Result<RuntimePackageActivation> {
    Ok(RuntimePackageActivation {
        plugin_id: installation.plugin_id.clone(),
        artifact: runtime_artifact_reference(installation, local_artifact_references)?,
        source_identity: Some(runtime_artifact_source_identity(installation)),
        expected_manifest_fingerprint: installation.artifact.manifest_fingerprint.clone(),
        legacy_eligibility: legacy_manifest_eligibility(installation)?
            .as_ref()
            .map(runtime_legacy_eligibility),
    })
}

fn runtime_network_egress_activation(
    provider_id: Uuid,
    installation: &domain::LocalPluginInstallationRecord,
    secret: NetworkEgressSecretMaterial,
    local_artifact_references: bool,
) -> anyhow::Result<RuntimeNetworkEgressActivation> {
    Ok(RuntimeNetworkEgressActivation {
        runtime_id: provider_id.to_string(),
        plugin_id: installation.plugin_id.clone(),
        artifact: runtime_artifact_reference(installation, local_artifact_references)?,
        source_identity: runtime_artifact_source_identity(installation),
        expected_manifest_fingerprint: installation.artifact.manifest_fingerprint.clone(),
        secret_json: secret.secret_json,
    })
}

fn runtime_execution_request(
    binding: &ModelProviderSlotBinding,
    input: ProviderInvocationInput,
    principal: Option<runtime_core::runtime_backend::RuntimeExecutionPrincipal>,
) -> anyhow::Result<RuntimeExecutionRequest> {
    Ok(RuntimeExecutionRequest {
        request_id: RuntimeRequestId::new(Uuid::now_v7().to_string())?,
        target: RuntimeTargetId::new(binding.plugin_id.clone())?,
        input,
        principal,
    })
}

/// Runtime implementations must not turn an error event or error delimiter into
/// a successful call. Stdio already enforces this; this is the port boundary for
/// other Runtime Backends and retains the first canonical provider diagnostic.
fn validate_provider_invocation_output(
    output: ProviderRuntimeInvocationOutput,
) -> anyhow::Result<ProviderRuntimeInvocationOutput> {
    if let Some(error) = output.events.iter().find_map(|event| match event {
        ProviderStreamEvent::Error { error } => Some(error.clone()),
        _ => None,
    }) {
        return Err(PluginFrameworkError::runtime(error).into());
    }
    if output.result.finish_reason == Some(ProviderFinishReason::Error)
        || output.events.iter().any(|event| {
            matches!(
                event,
                ProviderStreamEvent::Finish {
                    reason: ProviderFinishReason::Error
                }
            )
        })
    {
        return Err(PluginFrameworkError::runtime(ProviderRuntimeError::new(
            ProviderRuntimeErrorKind::ProviderInvalidResponse,
            "provider invocation failed without an error diagnostic",
        ))
        .into());
    }
    Ok(output)
}

fn preserve_provider_invocation_outcome(
    invocation: anyhow::Result<ProviderRuntimeInvocationOutput>,
    completion: anyhow::Result<()>,
) -> anyhow::Result<ProviderRuntimeInvocationOutput> {
    match (invocation, completion) {
        (Err(primary), secondary) => {
            if secondary.is_err() {
                // Secondary lifecycle diagnostics contain no provider payload.
                tracing::warn!(
                    "provider invocation retained primary error after secondary cleanup failure"
                );
            }
            Err(primary)
        }
        (Ok(_), Err(error)) => Err(error),
        (Ok(output), Ok(())) => Ok(output),
    }
}

#[cfg(test)]
#[path = "_tests/invocation_outcome.rs"]
mod invocation_outcome_tests;

fn map_runtime_backend_error(error: RuntimeBackendError) -> anyhow::Error {
    match error {
        RuntimeBackendError::Contract(error) => map_provider_framework_error(*error),
        RuntimeBackendError::CountTokens(error) => anyhow::Error::new(*error),
        RuntimeBackendError::Compact(error) => anyhow::Error::new(*error),
        RuntimeBackendError::InvalidRequest(_) => {
            ControlPlaneError::InvalidInput("provider_runtime").into()
        }
        RuntimeBackendError::DuplicateRequest(_)
        | RuntimeBackendError::DuplicateBackend
        | RuntimeBackendError::MissingBackend
        | RuntimeBackendError::Unavailable(_)
        | RuntimeBackendError::Cancelled(_)
        | RuntimeBackendError::UnsupportedOperation(_)
        | RuntimeBackendError::Execution { .. } => {
            ControlPlaneError::UpstreamUnavailable("provider_runtime").into()
        }
    }
}

fn map_data_source_runtime_error(error: RuntimeBackendError) -> anyhow::Error {
    match error {
        RuntimeBackendError::Contract(error) => map_framework_error(*error, "data_source_runtime"),
        RuntimeBackendError::InvalidRequest(_) => {
            ControlPlaneError::InvalidInput("data_source_runtime").into()
        }
        RuntimeBackendError::CountTokens(_)
        | RuntimeBackendError::Compact(_)
        | RuntimeBackendError::DuplicateRequest(_)
        | RuntimeBackendError::DuplicateBackend
        | RuntimeBackendError::MissingBackend
        | RuntimeBackendError::Unavailable(_)
        | RuntimeBackendError::Cancelled(_)
        | RuntimeBackendError::UnsupportedOperation(_)
        | RuntimeBackendError::Execution { .. } => {
            ControlPlaneError::UpstreamUnavailable("data_source_runtime").into()
        }
    }
}

fn map_provider_framework_error(error: PluginFrameworkError) -> anyhow::Error {
    match error {
        preserved_error @ (PluginFrameworkError::RuntimeContract { .. }
        | PluginFrameworkError::InvalidProviderContract { .. }) => preserved_error.into(),
        other => map_framework_error(other, "provider_runtime"),
    }
}

fn map_framework_error(error: PluginFrameworkError, service_name: &'static str) -> anyhow::Error {
    match error {
        PluginFrameworkError::InvalidAssignment { .. }
        | PluginFrameworkError::InvalidProviderPackage { .. }
        | PluginFrameworkError::InvalidProviderContract { .. }
        | PluginFrameworkError::PackageRuntimeTargetMismatch { .. }
        | PluginFrameworkError::Serialization { .. } => {
            ControlPlaneError::InvalidInput(service_name).into()
        }
        PluginFrameworkError::Io { .. } | PluginFrameworkError::RuntimeContract { .. } => {
            ControlPlaneError::UpstreamUnavailable(service_name).into()
        }
    }
}

mod data_source_ports;
pub mod http_delivery;
