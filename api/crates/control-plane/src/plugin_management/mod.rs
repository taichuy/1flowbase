mod dependencies;
#[path = "../scope_solver/mod.rs"]
pub mod scope_solver;
mod shared_resources;
pub use shared_resources::*;
mod authentication_egress;
mod managed_activation;
pub use authentication_egress::authorize_authentication_egress;
pub use managed_activation::*;
mod managed_data;
pub use managed_data::ManagedPluginDataService;
#[path = "managed_execution/gate.rs"]
mod managed_execution_gate;
pub use managed_execution_gate::ManagedPluginExecutionGateAuthority;
mod managed_ephemeral;
pub use managed_ephemeral::ManagedPluginEphemeralService;
mod managed_credential;
pub use managed_credential::ManagedPluginCredentialService;
mod managed_execution;
pub use managed_execution::*;
mod artifact_instance;
#[path = "backup/backup_export.rs"]
mod backup_export;
#[path = "backup/backup_restore.rs"]
mod backup_restore;
#[path = "catalog/catalog.rs"]
mod catalog;
#[path = "catalog/catalog_projection.rs"]
mod catalog_projection;
mod extension_installation;
mod family;
mod filesystem;
mod install;
mod managed_installation;
mod package_router;

#[cfg(test)]
pub(crate) use filesystem::fail_staged_artifact_removal_for;

#[cfg(test)]
mod _tests;

#[cfg(test)]
#[path = "_tests/managed_ephemeral_tests.rs"]
mod managed_ephemeral_tests;

use std::{
    cmp::Ordering,
    collections::{BTreeMap, HashMap, HashSet},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use access_control::ensure_permission;
use anyhow::{Context, Result};
use plugin_framework::{
    compute_manifest_fingerprint, intake_package_bytes, parse_plugin_manifest,
    provider_contract::CURRENT_PROVIDER_CONTRACT, provider_package::ProviderPackage,
    PackageIntakePolicy, PackageIntakeResult, PluginConsumptionKind, PluginExecutionMode,
    PluginManifestV1,
};
use semver::Version;
use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    audit::audit_log,
    errors::ControlPlaneError,
    host_extension::{
        ensure_root_actor, ensure_uploaded_host_extensions_enabled, is_host_extension_installation,
        is_model_provider_installation, plugin_code_from_plugin_id,
    },
    i18n::{
        merge_i18n_catalog, plugin_namespace, trim_json_bundles, I18nCatalog, RequestedLocales,
    },
    plugin_lifecycle::derive_availability_status,
    ports::{
        AuthRepository, CacheStore, CommitPluginFamilyUninstallInput,
        CommitPluginInstallationInput, CreatePluginArtifactCleanupInput,
        CreatePluginAssignmentInput, CreatePluginTaskInput, FrontendBlockCatalogRegistryInput,
        FrontendBlockCatalogRepository, JsDependencyRegistryInput, JsDependencyRepository,
        ModelProviderRepository, NodeContributionRegistryInput, NodeContributionRepository,
        OfficialPluginArtifact, OfficialPluginSourceEntry, OfficialPluginSourcePort,
        PluginRepository, ProviderRuntimePort, RecordPluginArtifactCleanupFailureInput,
        ReplaceInstallationFrontendBlocksInput, ReplaceInstallationJsDependenciesInput,
        ReplaceInstallationNodeContributionsInput, RoleConsolePolicyReader,
        UpdatePluginDesiredStateInput, UpdatePluginTaskStatusInput,
        UpsertPluginArtifactInstanceInput, UpsertPluginInstallationInput,
        UpsertPluginPackageCatalogProjectionInput,
    },
    state_transition::ensure_plugin_task_transition,
};

pub use artifact_instance::*;
pub use backup_export::*;
pub use backup_restore::*;
pub use catalog::*;
pub use catalog_projection::*;
pub use extension_installation::*;
pub use family::*;
pub use install::*;
pub use package_router::{catalog_plugin_type, route_plugin_package, RoutedPluginPackageKind};

#[cfg(test)]
tokio::task_local! {
    static TEST_SYSTEM_SERVICE_NOW_MS: std::cell::Cell<i64>;
}

fn system_service_now_ms() -> i128 {
    #[cfg(test)]
    if let Ok(now) = TEST_SYSTEM_SERVICE_NOW_MS.try_with(std::cell::Cell::get) {
        return i128::from(now);
    }
    OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000
}

struct SystemServiceCallback<'a> {
    installation_id: &'a str,
    scope_id: &'a str,
    contribution_id: &'a str,
    publisher_namespace: &'a str,
    plugin_code: &'a str,
    plugin_version: &'a str,
    deadline_unix_ms: i64,
    permission: &'a str,
}

/// Prepare the storage call from live authority facts, then keep the lease through its await.
/// Preparation failures drop the lease; once storage has run, release failure takes precedence.
async fn execute_with_leased_system_service_authority<T, E, F>(
    authority: &dyn control_plane_contracts::ports::PluginContributionAuthorityRepository,
    binding: SystemServiceCallback<'_>,
    denied: fn() -> E,
    deadline_exceeded: fn() -> E,
    prepare: impl FnOnce(
        Uuid,
        &domain::PluginInstallationRecord,
        &BTreeMap<Uuid, domain::PluginInstallationRecord>,
    ) -> Result<F, E>,
) -> Result<T, E>
where
    F: std::future::Future<Output = Result<T, E>>,
{
    use plugin_framework::extension_bus::{
        ContributionId, ManagedContributionSubject, ManagedInstallationId, ManagedWorkspaceId,
    };

    let installation_id = Uuid::parse_str(binding.installation_id).map_err(|_| denied())?;
    let scope_id = Uuid::parse_str(binding.scope_id).map_err(|_| denied())?;
    if scope_id != domain::SYSTEM_SCOPE_ID {
        return Err(denied());
    }
    let remaining_ms = i128::from(binding.deadline_unix_ms) - system_service_now_ms();
    if remaining_ms <= 0 {
        return Err(denied());
    }
    let subject = ManagedContributionSubject::new(
        ManagedInstallationId::new(binding.installation_id).map_err(|_| denied())?,
        ManagedWorkspaceId::new(binding.scope_id).map_err(|_| denied())?,
        ContributionId::new(binding.contribution_id).map_err(|_| denied())?,
    );
    let mut expired_lease = None;
    let result = tokio::time::timeout(
        std::time::Duration::from_millis(remaining_ms as u64),
        async {
            let lease = authority
                .lock_managed_callback_authority(&subject)
                .await
                .map_err(|_| denied())?;
            let installation = lease.installation(installation_id).ok_or_else(denied)?;
            if installation.desired_state != domain::PluginDesiredState::ActiveRequested
                || installation.organization != binding.publisher_namespace
                || installation.provider_code != binding.plugin_code
                || installation.plugin_version != binding.plugin_version
                || domain::managed_installation_scope(installation, domain::DEFAULT_SCOPE_ID)
                    != scope_id
            {
                return Err(denied());
            }
            let managed: plugin_framework::ManagedManifest =
                serde_json::from_value(installation.metadata_json["managed"].clone())
                    .map_err(|_| denied())?;
            let contribution = managed
                .module
                .contributions
                .iter()
                .find(|c| c.contribution_id.as_str() == binding.contribution_id)
                .ok_or_else(denied)?;
            let allowed = match contribution.point_id.as_str() {
                plugin_framework::MANAGED_SERVICE_POINT => {
                    installation
                        .metadata_json
                        .pointer("/managed_service_permissions/secrets")
                        .and_then(serde_json::Value::as_str)
                        == Some("host_managed")
                }
                extension_contracts::AUTHENTICATION_POINT => {
                    binding.permission == "ephemeral.manage"
                }
                _ => false,
            };
            if !allowed
                || !contribution
                    .required_permissions
                    .iter()
                    .any(|p| p.as_str() == binding.permission)
            {
                return Err(denied());
            }
            HostContributionGrantPolicy::root_composition()
                .effective_permissions(installation, scope_id, contribution, lease.snapshot())
                .map_err(|_| denied())?;
            // The timeout can poll a ready lease before noticing its timer expired.
            // Recheck the wall clock immediately before preparing any storage call.
            if i128::from(binding.deadline_unix_ms) <= system_service_now_ms() {
                expired_lease = Some(lease);
                return Err(deadline_exceeded());
            }
            let result = prepare(installation_id, installation, lease.installations())?.await;
            lease.release().await.map_err(|_| denied())?;
            result
        },
    )
    .await
    .map_err(|_| deadline_exceeded())?;
    // A rejected callback has no storage work left to time out. Finish transferring
    // the late lease back to its owner even if the callback timer has already elapsed.
    if let Some(lease) = expired_lease {
        if lease.release().await.is_err() {
            tracing::warn!("failed to release expired managed service callback authority lease");
        }
    }
    result
}

pub struct PluginManagementService<R, H> {
    repository: R,
    runtime: H,
    managed_activation: Option<Arc<dyn ManagedPluginActivationPort>>,
    official_source: Arc<dyn OfficialPluginSourcePort>,
    install_root: PathBuf,
    node_id: String,
    host_version: String,
    allow_uploaded_host_extensions: bool,
    use_case: PluginManagementUseCase,
    model_routing_cache_store: Option<Arc<dyn CacheStore>>,
}

#[derive(Clone)]
enum PluginManagementUseCase {
    BusinessActions,
    PluginConsoleOperation {
        policy_reader: Arc<dyn RoleConsolePolicyReader>,
        group: domain::ConsolePolicyGroup,
        operation_id: domain::ConsoleOperationId,
    },
    ModelProviderConsoleOperation {
        policy_reader: Arc<dyn RoleConsolePolicyReader>,
        group: domain::ConsolePolicyGroup,
        operation_id: domain::ConsoleOperationId,
    },
    NetworkEgressProviderConsoleOperation {
        policy_reader: Arc<dyn RoleConsolePolicyReader>,
        group: domain::ConsolePolicyGroup,
        operation_id: domain::ConsoleOperationId,
    },
}

pub const PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM: &str = "below_minimum_host_version";
pub const PLUGIN_RISK_CHECKSUM_MISMATCH: &str = "checksum_mismatch";
pub const PLUGIN_RISK_SIGNATURE_MISSING: &str = "signature_missing";
pub const PLUGIN_RISK_SIGNATURE_INVALID: &str = "signature_invalid";
pub const PLUGIN_RISK_SIGNING_KEY_UNKNOWN: &str = "signing_key_unknown";
const PLUGIN_HOST_COMPATIBILITY_COMPATIBLE: &str = "compatible";
const PLUGIN_HOST_VERSION_BELOW_MINIMUM_CONFLICT: &str = "plugin_host_version_below_minimum";
const PLUGIN_COMPATIBILITY_OVERRIDE_INVALID: &str = "plugin_compatibility_override";

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct PluginCompatibilityOverride {
    pub reason: String,
    pub acknowledged_current_host_version: String,
    pub acknowledged_minimum_host_version: String,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PluginRiskOverride {
    pub reason: String,
    pub acknowledged_warnings: Vec<String>,
}

pub(super) fn validate_plugin_risk_override(
    warnings: &[String],
    risk_override: Option<&PluginRiskOverride>,
) -> Result<Option<serde_json::Value>> {
    if warnings.is_empty() {
        return Ok(None);
    }
    let Some(risk_override) = risk_override else {
        return Err(ControlPlaneError::Conflict("plugin_risk_confirmation_required").into());
    };
    let mut expected = warnings.to_vec();
    expected.sort();
    expected.dedup();
    let mut acknowledged = risk_override.acknowledged_warnings.clone();
    acknowledged.sort();
    acknowledged.dedup();
    if risk_override.reason.trim().is_empty() || acknowledged != expected {
        return Err(ControlPlaneError::InvalidInput("plugin_risk_override").into());
    }
    Ok(Some(json!({
        "reason": risk_override.reason,
        "acknowledged_warnings": expected,
    })))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OfficialPluginHostCompatibility {
    pub minimum_host_version: String,
    pub current_host_version: String,
    pub status: String,
    pub warning_reason: Option<String>,
}

impl<R, H> PluginManagementService<R, H> {
    pub fn new(
        repository: R,
        runtime: H,
        official_source: Arc<dyn OfficialPluginSourcePort>,
        install_root: impl Into<PathBuf>,
    ) -> Self {
        Self {
            repository,
            runtime,
            managed_activation: None,
            official_source,
            install_root: install_root.into(),
            node_id: String::new(),
            host_version: current_plugin_host_version(),
            allow_uploaded_host_extensions: true,
            use_case: PluginManagementUseCase::BusinessActions,
            model_routing_cache_store: None,
        }
        .with_default_node_id()
    }

    /// Configure the common managed-plugin preparation using the same repository and artifact root.
    pub fn with_managed_activation(self) -> Self
    where
        R: crate::ports::PluginContributionAuthorityRepository
            + RoleConsolePolicyReader
            + PluginRepository
            + crate::ports::ManagedSchemaRepository
            + crate::ports::McpManagementRepository
            + crate::ports::ModelDefinitionRepository
            + Clone
            + 'static,
    {
        let preparation = Arc::new(ManagedPluginActivationService::new(
            self.repository.clone(),
            self.node_id.clone(),
            self.install_root.clone(),
        ));
        self.with_managed_activation_preparation(preparation)
    }

    pub(crate) fn with_managed_activation_preparation(
        mut self,
        preparation: Arc<dyn ManagedPluginActivationPort>,
    ) -> Self {
        self.managed_activation = Some(preparation);
        self
    }

    async fn prepare_managed_activation(
        &self,
        actor: &domain::ActorContext,
        installation: &domain::PluginInstallationRecord,
    ) -> Result<()> {
        if installation.contract_version != "1flowbase.extension-bus/v1" {
            return Ok(());
        }
        self.managed_activation
            .as_ref()
            .ok_or(ControlPlaneError::UpstreamUnavailable(
                "managed_activation_not_configured",
            ))?
            .prepare(actor, installation.id)
            .await
    }

    pub fn with_allow_uploaded_host_extensions(mut self, allow: bool) -> Self {
        self.allow_uploaded_host_extensions = allow;
        self
    }

    pub fn with_model_routing_cache_store(mut self, cache_store: Arc<dyn CacheStore>) -> Self {
        self.model_routing_cache_store = Some(cache_store);
        self
    }

    async fn invalidate_model_routing_catalog(&self, workspace_id: Uuid) {
        if let Some(cache_store) = self.model_routing_cache_store.as_deref() {
            crate::orchestration_runtime::compile_context::invalidate_model_provider_routing_catalog(
                cache_store,
                workspace_id,
            )
            .await;
        }
    }

    fn with_default_node_id(mut self) -> Self {
        if self.node_id.is_empty() {
            self.node_id = format!("local:{}", self.install_root.display());
        }
        self
    }

    pub fn with_node_id(mut self, node_id: impl Into<String>) -> Self {
        let node_id = node_id.into();
        let node_id = node_id.trim();
        if !node_id.is_empty() {
            self.node_id = node_id.to_string();
        }
        self
    }

    pub fn for_plugin_console_operation(
        mut self,
        group: domain::ConsolePolicyGroup,
        operation_id: &'static str,
    ) -> Self
    where
        R: RoleConsolePolicyReader + Clone + 'static,
    {
        self.use_case = PluginManagementUseCase::PluginConsoleOperation {
            policy_reader: Arc::new(self.repository.clone()),
            group,
            operation_id: domain::ConsoleOperationId::try_from(operation_id)
                .expect("compiled plugin operation id must be valid"),
        };
        self
    }

    pub fn for_model_provider_console_operation(mut self, operation_id: &'static str) -> Self
    where
        R: RoleConsolePolicyReader + Clone + 'static,
    {
        self.use_case = PluginManagementUseCase::ModelProviderConsoleOperation {
            policy_reader: Arc::new(self.repository.clone()),
            group: domain::ConsolePolicyGroup::settings_feature("system.model-providers")
                .expect("compiled model-provider settings group must be valid"),
            operation_id: domain::ConsoleOperationId::try_from(operation_id)
                .expect("compiled model-provider plugin operation id must be valid"),
        };
        self
    }

    /// The Network Center owns proxy-parser installation.  It deliberately does not reuse the
    /// model-provider use case because an egress extension is selected when creating a proxy,
    /// rather than assigned to a workspace as a model provider.
    pub fn for_network_egress_provider_console_operation(
        mut self,
        operation_id: &'static str,
    ) -> Self
    where
        R: RoleConsolePolicyReader + Clone + 'static,
    {
        self.use_case = PluginManagementUseCase::NetworkEgressProviderConsoleOperation {
            policy_reader: Arc::new(self.repository.clone()),
            group: domain::ConsolePolicyGroup::settings_feature("system.network-center")
                .expect("compiled network-center settings group must be valid"),
            operation_id: domain::ConsoleOperationId::try_from(operation_id)
                .expect("compiled network-egress plugin operation id must be valid"),
        };
        self
    }

    pub fn for_extension_center_console_operation(mut self, operation_id: &'static str) -> Self
    where
        R: RoleConsolePolicyReader + Clone + 'static,
    {
        self.use_case = PluginManagementUseCase::PluginConsoleOperation {
            policy_reader: Arc::new(self.repository.clone()),
            group: domain::ConsolePolicyGroup::settings_feature("system.extension-center")
                .expect("compiled extension-center settings group must be valid"),
            operation_id: domain::ConsoleOperationId::try_from(operation_id)
                .expect("compiled extension-center operation id must be valid"),
        };
        self
    }

    async fn ensure_use_case_permission(
        &self,
        actor: &domain::ActorContext,
        business_permission: &str,
    ) -> Result<()> {
        match &self.use_case {
            PluginManagementUseCase::BusinessActions => {
                ensure_permission(actor, business_permission)
                    .map_err(ControlPlaneError::PermissionDenied)?;
                Ok(())
            }
            PluginManagementUseCase::PluginConsoleOperation {
                policy_reader,
                group,
                operation_id,
            }
            | PluginManagementUseCase::ModelProviderConsoleOperation {
                policy_reader,
                group,
                operation_id,
            }
            | PluginManagementUseCase::NetworkEgressProviderConsoleOperation {
                policy_reader,
                group,
                operation_id,
            } => {
                if actor.is_root {
                    return Ok(());
                }
                let policies = policy_reader
                    .load_role_console_policies_for_user(actor)
                    .await?;
                if domain::effective_console_simple_operation(&policies, group, operation_id) {
                    Ok(())
                } else {
                    Err(ControlPlaneError::PermissionDenied("permission_denied").into())
                }
            }
        }
    }

    fn is_model_provider_console_operation(&self) -> bool {
        matches!(
            &self.use_case,
            PluginManagementUseCase::ModelProviderConsoleOperation { .. }
        )
    }

    fn is_network_egress_provider_console_operation(&self) -> bool {
        matches!(
            &self.use_case,
            PluginManagementUseCase::NetworkEgressProviderConsoleOperation { .. }
        )
    }

    fn ensure_model_provider_target(
        &self,
        installation: &domain::PluginInstallationRecord,
    ) -> Result<()> {
        if self.is_model_provider_console_operation()
            && !is_model_provider_installation(installation)
        {
            return Err(
                ControlPlaneError::PermissionDenied("model_provider_plugin_required").into(),
            );
        }
        Ok(())
    }

    fn ensure_model_provider_package_kind(&self, kind: RoutedPluginPackageKind) -> Result<()> {
        if self.is_model_provider_console_operation()
            && kind != RoutedPluginPackageKind::ModelProviderRuntime
        {
            return Err(
                ControlPlaneError::PermissionDenied("model_provider_plugin_required").into(),
            );
        }
        Ok(())
    }

    fn ensure_network_egress_provider_package_kind(
        &self,
        kind: RoutedPluginPackageKind,
    ) -> Result<()> {
        if self.is_network_egress_provider_console_operation()
            && kind != RoutedPluginPackageKind::NetworkEgressProviderRuntime
        {
            return Err(ControlPlaneError::PermissionDenied(
                "network_egress_provider_plugin_required",
            )
            .into());
        }
        Ok(())
    }

    fn ensure_console_package_kind(&self, kind: RoutedPluginPackageKind) -> Result<()> {
        self.ensure_model_provider_package_kind(kind)?;
        self.ensure_network_egress_provider_package_kind(kind)
    }
}

pub fn current_plugin_host_version() -> String {
    option_env!("FLOWBASE_API_SERVER_VERSION")
        .map(str::trim)
        .filter(|version| !version.is_empty())
        .unwrap_or(env!("CARGO_PKG_VERSION"))
        .to_string()
}

fn parse_semver(value: &str) -> Option<Version> {
    let version = value.trim().trim_start_matches('v');
    Version::parse(version).ok()
}

// Package manifests use a bare minimum; catalog entries can spell the same floor as >=.
fn minimum_version_text(requirement: &str) -> &str {
    let requirement = requirement.trim();
    requirement.strip_prefix(">=").unwrap_or(requirement).trim()
}

fn unmet_host_minimum(requirement: &str, current: &str) -> Option<Version> {
    // Wildcards and unrelated catalog syntax do not declare a comparable minimum.
    let minimum = parse_semver(minimum_version_text(requirement))?;
    let unmet = match parse_semver(current) {
        Some(host) => host.cmp_precedence(&minimum).is_lt(),
        None => minimum >= HARD_PLUGIN_HOST_MINIMUM,
    };
    unmet.then_some(minimum)
}

const HARD_PLUGIN_HOST_MINIMUM: Version = Version::new(0, 7, 0);

/// Hard floors apply to the declared minimum, not the package version. Older
/// declarations retain their existing confirmation policy at each entry point.
pub fn ensure_plugin_host_minimum(requirement: &str, current: &str) -> Result<()> {
    if unmet_host_minimum(requirement, current)
        .is_some_and(|minimum| minimum >= HARD_PLUGIN_HOST_MINIMUM)
    {
        let conflict = ControlPlaneError::Conflict(PLUGIN_HOST_VERSION_BELOW_MINIMUM_CONFLICT);
        let minimum = minimum_version_text(requirement);
        return Err(anyhow::Error::new(conflict).context(format!(
            "This plugin requires 1flowbase {minimum} or later (current: {current}). \
             Upgrade the host; this requirement cannot be overridden."
        )));
    }
    Ok(())
}

pub fn official_plugin_host_compatibility(
    minimum_host_version: &str,
    current_host_version: &str,
) -> OfficialPluginHostCompatibility {
    let is_below_minimum = unmet_host_minimum(minimum_host_version, current_host_version).is_some();
    let minimum_host_version = minimum_version_text(minimum_host_version);
    let status = if is_below_minimum {
        PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM
    } else {
        PLUGIN_HOST_COMPATIBILITY_COMPATIBLE
    };

    OfficialPluginHostCompatibility {
        minimum_host_version: minimum_host_version.to_string(),
        current_host_version: current_host_version.to_string(),
        status: status.to_string(),
        warning_reason: is_below_minimum
            .then(|| PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM.to_string()),
    }
}

pub(super) fn validate_official_plugin_compatibility_override(
    entry: &OfficialPluginSourceEntry,
    current_host_version: &str,
    compatibility_override: Option<&PluginCompatibilityOverride>,
) -> Result<Option<serde_json::Value>> {
    validate_plugin_compatibility_requirement(
        &entry.minimum_host_version,
        current_host_version,
        compatibility_override,
    )
}

pub(crate) fn validate_boot_requirement(
    minimum: &str,
    current: &str,
    metadata: &serde_json::Value,
) -> Result<()> {
    let acknowledged = metadata
        .get("compatibility_override")
        .and_then(|v| serde_json::from_value::<PluginCompatibilityOverride>(v.clone()).ok());
    validate_plugin_compatibility_requirement(minimum, current, acknowledged.as_ref()).map(|_| ())
}

pub(super) fn validate_plugin_compatibility_requirement(
    minimum_host_version: &str,
    current_host_version: &str,
    compatibility_override: Option<&PluginCompatibilityOverride>,
) -> Result<Option<serde_json::Value>> {
    let compatibility =
        official_plugin_host_compatibility(minimum_host_version, current_host_version);
    if compatibility.status != PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM {
        return Ok(None);
    }

    ensure_plugin_host_minimum(minimum_host_version, current_host_version)?;
    let Some(compatibility_override) = compatibility_override else {
        return Err(ControlPlaneError::Conflict(PLUGIN_HOST_VERSION_BELOW_MINIMUM_CONFLICT).into());
    };
    if compatibility_override.reason != PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM
        || compatibility_override.acknowledged_current_host_version != current_host_version
        || compatibility_override.acknowledged_minimum_host_version
            != compatibility.minimum_host_version
    {
        return Err(ControlPlaneError::InvalidInput(PLUGIN_COMPATIBILITY_OVERRIDE_INVALID).into());
    }

    Ok(Some(json!({
        "reason": compatibility_override.reason,
        "acknowledged_current_host_version": compatibility_override.acknowledged_current_host_version,
        "acknowledged_minimum_host_version": compatibility_override.acknowledged_minimum_host_version,
    })))
}

fn merge_install_detail_metadata(
    metadata_json: &mut serde_json::Value,
    detail_json: &serde_json::Value,
) {
    for key in [
        "install_kind",
        "official_plugin_id",
        "bootstrap_source",
        "domain_binding_owner",
    ] {
        if let Some(value) = detail_json.get(key).cloned() {
            metadata_json[key] = value;
        }
    }
    if let Some(compatibility_override) = detail_json.get("compatibility_override").cloned() {
        metadata_json["compatibility_override"] = compatibility_override;
    }
    if let Some(risk_override) = detail_json.get("risk_override").cloned() {
        metadata_json["risk_override"] = risk_override;
    }
    if let Some(risk_warnings) = detail_json.get("risk_warnings").cloned() {
        metadata_json["risk_warnings"] = risk_warnings;
    }
}

fn plugin_install_audit_detail(
    installation: &domain::PluginInstallationRecord,
    detail_json: &serde_json::Value,
    restart_required: bool,
) -> serde_json::Value {
    let mut audit_detail = json!({
        "provider_code": installation.provider_code,
        "plugin_id": installation.plugin_id,
    });
    if restart_required {
        audit_detail["restart_required"] = json!(true);
    }
    if let Some(compatibility_override) = detail_json.get("compatibility_override").cloned() {
        audit_detail["compatibility_override"] = compatibility_override;
    }
    if let Some(risk_override) = detail_json.get("risk_override").cloned() {
        audit_detail["risk_override"] = risk_override;
    }
    if let Some(risk_warnings) = detail_json.get("risk_warnings").cloned() {
        audit_detail["risk_warnings"] = risk_warnings;
    }
    audit_detail
}

mod contribution_authority;
pub use contribution_authority::*;

mod client_collector;
pub use client_collector::*;

#[cfg(test)]
pub(crate) use client_collector::_tests::collector_fixture_archive;

#[path = "managed_execution/workspace_governance.rs"]
mod managed_workspace_governance;
pub use managed_workspace_governance::ManagedWorkspaceGovernanceService;

#[path = "managed_execution/privacy_masking.rs"]
mod managed_privacy_masking;
pub use managed_privacy_masking::ManagedPrivacyMaskingService;

pub(crate) use family::node_installation_runtime_lock;
