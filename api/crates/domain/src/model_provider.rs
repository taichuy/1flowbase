use serde::{Deserialize, Serialize};
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{ExtensionCategory, ExtensionSignatureStatus};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginVerificationStatus {
    Pending,
    Valid,
    Invalid,
}

impl PluginVerificationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Pending => "pending",
            Self::Valid => "valid",
            Self::Invalid => "invalid",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginTaskKind {
    Install,
    Upgrade,
    Uninstall,
    Enable,
    Disable,
    Assign,
    Unassign,
    SwitchVersion,
}

impl PluginTaskKind {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Install => "install",
            Self::Upgrade => "upgrade",
            Self::Uninstall => "uninstall",
            Self::Enable => "enable",
            Self::Disable => "disable",
            Self::Assign => "assign",
            Self::Unassign => "unassign",
            Self::SwitchVersion => "switch_version",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginDesiredState {
    Disabled,
    PendingRestart,
    ActiveRequested,
}

impl PluginDesiredState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::PendingRestart => "pending_restart",
            Self::ActiveRequested => "active_requested",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginArtifactStatus {
    Missing,
    Staged,
    Ready,
    Corrupted,
    InstallIncomplete,
}

impl PluginArtifactStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Staged => "staged",
            Self::Ready => "ready",
            Self::Corrupted => "corrupted",
            Self::InstallIncomplete => "install_incomplete",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginArtifactInstanceStatus {
    Missing,
    Ready,
    Outdated,
    Mismatched,
    Corrupted,
    LoadFailed,
}

impl PluginArtifactInstanceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Missing => "missing",
            Self::Ready => "ready",
            Self::Outdated => "outdated",
            Self::Mismatched => "mismatched",
            Self::Corrupted => "corrupted",
            Self::LoadFailed => "load_failed",
        }
    }

    pub fn is_ready(self) -> bool {
        matches!(self, Self::Ready)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginRuntimeStatus {
    Inactive,
    Active,
    LoadFailed,
}

impl PluginRuntimeStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Inactive => "inactive",
            Self::Active => "active",
            Self::LoadFailed => "load_failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginFaultDomain {
    Node,
    Contract,
    Graph,
}
impl PluginFaultDomain {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Node => "node",
            Self::Contract => "contract",
            Self::Graph => "graph",
        }
    }
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginQuarantineReasonCode {
    ArtifactMissing,
    ArtifactOutdated,
    ArtifactMismatched,
    ArtifactCorrupted,
    ManifestIncompatible,
    HostVersionIncompatible,
    AuthorizationMissing,
    DependencyMissing,
    DependencyCycle,
    DependencyQuarantined,
    ResourceConflict,
    RuntimeActivationFailed,
}
impl PluginQuarantineReasonCode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::ArtifactMissing => "artifact_missing",
            Self::ArtifactOutdated => "artifact_outdated",
            Self::ArtifactMismatched => "artifact_mismatched",
            Self::ArtifactCorrupted => "artifact_corrupted",
            Self::ManifestIncompatible => "manifest_incompatible",
            Self::HostVersionIncompatible => "host_version_incompatible",
            Self::AuthorizationMissing => "authorization_missing",
            Self::DependencyMissing => "dependency_missing",
            Self::DependencyCycle => "dependency_cycle",
            Self::DependencyQuarantined => "dependency_quarantined",
            Self::ResourceConflict => "resource_conflict",
            Self::RuntimeActivationFailed => "runtime_activation_failed",
        }
    }
}
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginFaultDiagnosis {
    pub fault_domain: PluginFaultDomain,
    pub reason_code: PluginQuarantineReasonCode,
    pub detail: Option<String>,
}

impl PluginFaultDiagnosis {
    pub fn encode_last_error(&self) -> String {
        let mut encoded = format!(
            "plugin_fault:{}:{}",
            self.fault_domain.as_str(),
            self.reason_code.as_str()
        );
        if let Some(detail) = &self.detail {
            let mut words = detail.split_whitespace();
            if let Some(first) = words.next() {
                encoded.push(':');
                encoded.push_str(first);
                for word in words {
                    encoded.push(' ');
                    encoded.push_str(word);
                }
            }
        }
        encoded
    }

    fn parse(error: &str) -> Option<Self> {
        use serde::de::value::{BorrowedStrDeserializer, Error};
        let mut fields = error.strip_prefix("plugin_fault:")?.splitn(3, ':');
        Some(Self {
            fault_domain: PluginFaultDomain::deserialize(BorrowedStrDeserializer::<Error>::new(
                fields.next()?,
            ))
            .ok()?,
            reason_code: PluginQuarantineReasonCode::deserialize(
                BorrowedStrDeserializer::<Error>::new(fields.next()?),
            )
            .ok()?,
            detail: fields.next().map(str::to_owned),
        })
    }

    pub fn from_artifact_state(
        desired_state: PluginDesiredState,
        artifact_status: PluginArtifactInstanceStatus,
        runtime_status: PluginRuntimeStatus,
        last_error: Option<&str>,
    ) -> Option<Self> {
        use PluginArtifactInstanceStatus as A;
        use PluginFaultDomain::{Contract, Node};
        use PluginQuarantineReasonCode as R;
        if desired_state == PluginDesiredState::Disabled
            || (artifact_status.is_ready()
                && runtime_status == PluginRuntimeStatus::Active
                && !has_local_artifact_warning(last_error))
        {
            return None;
        }
        if let Some(diagnosis) = last_error.and_then(Self::parse) {
            return Some(diagnosis);
        }
        let (fault_domain, reason_code) = match last_error {
            Some("artifact_missing" | "artifact_marker_missing") => (Node, R::ArtifactMissing),
            Some("local_version_outdated") => (Node, R::ArtifactOutdated),
            Some("plugin_id_mismatch") => (Contract, R::ArtifactMismatched),
            Some("manifest_invalid") => (Contract, R::ManifestIncompatible),
            Some(
                "manifest_missing"
                | "artifact_marker_corrupted"
                | "checksum_mismatch"
                | "checksum_missing"
                | "manifest_fingerprint_mismatch",
            ) => (Node, R::ArtifactCorrupted),
            _ => match artifact_status {
                A::Missing => (Node, R::ArtifactMissing),
                A::Outdated => (Node, R::ArtifactOutdated),
                A::Mismatched => (Contract, R::ArtifactMismatched),
                A::Corrupted => (Node, R::ArtifactCorrupted),
                A::LoadFailed => (Node, R::RuntimeActivationFailed),
                A::Ready if runtime_status == PluginRuntimeStatus::LoadFailed => {
                    (Node, R::RuntimeActivationFailed)
                }
                A::Ready => return None,
            },
        };
        Some(Self {
            fault_domain,
            reason_code,
            detail: None,
        })
    }
}

#[cfg(test)]
#[path = "_tests/plugin_fault/diagnosis.rs"]
mod fault_tests;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginAvailabilityStatus {
    Disabled,
    PendingRestart,
    ArtifactMissing,
    InstallIncomplete,
    LoadFailed,
    Available,
}

impl PluginAvailabilityStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Disabled => "disabled",
            Self::PendingRestart => "pending_restart",
            Self::ArtifactMissing => "artifact_missing",
            Self::InstallIncomplete => "install_incomplete",
            Self::LoadFailed => "load_failed",
            Self::Available => "available",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginTaskStatus {
    Queued,
    Running,
    Succeeded,
    Failed,
    Canceled,
    TimedOut,
}

impl PluginTaskStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Queued => "queued",
            Self::Running => "running",
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Canceled => "canceled",
            Self::TimedOut => "timed_out",
        }
    }

    pub fn is_terminal(self) -> bool {
        matches!(
            self,
            Self::Succeeded | Self::Failed | Self::Canceled | Self::TimedOut
        )
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginInstallationRecord {
    pub id: Uuid,
    pub scope_id: Uuid,
    pub category: ExtensionCategory,
    pub organization: String,
    pub provider_code: String,
    pub plugin_id: String,
    pub plugin_version: String,
    pub contract_version: String,
    pub protocol: String,
    pub display_name: String,
    pub source_kind: String,
    pub trust_level: String,
    pub verification_status: PluginVerificationStatus,
    pub desired_state: PluginDesiredState,
    pub expected_checksum: Option<String>,
    pub signature_status: ExtensionSignatureStatus,
    pub signature_algorithm: Option<String>,
    pub signing_key_id: Option<String>,
    pub legacy_manifest_compatibility: Option<String>,
    pub metadata_json: serde_json::Value,
    pub is_system_reserved: bool,
    pub created_by: Uuid,
    pub updated_by: Option<Uuid>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

/// One exact, restart-scoped native target. Revision fences attempts; application generation
/// changes only on a first selection or a switch of installation, never on re-enable.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NativePluginTarget {
    pub scope_id: Uuid,
    pub category: ExtensionCategory,
    pub organization: String,
    pub artifact_id: String,
    pub installation_id: Uuid,
    pub selection_revision: i64,
    pub enabled: bool,
    pub application_generation: i64,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginArtifactInstanceRecord {
    pub node_id: String,
    pub installation_id: Uuid,
    pub local_version: Option<String>,
    pub local_checksum: Option<String>,
    pub local_path: Option<String>,
    pub package_path: Option<String>,
    pub manifest_fingerprint: Option<String>,
    pub artifact_status: PluginArtifactInstanceStatus,
    pub runtime_status: PluginRuntimeStatus,
    pub availability_status: PluginAvailabilityStatus,
    pub checked_at: OffsetDateTime,
    pub last_error: Option<String>,
    pub is_current: bool,
}

/// A durable cleanup obligation for an artifact that has already been made unavailable.
///
/// The tombstone path is intentionally separate from an artifact's executable paths: after an
/// uninstall commits, the artifact record must remain `missing` even when physical deletion needs
/// another attempt.
/// Warnings retain Ready inventory status but prevent activation or cutover.
pub fn has_local_artifact_warning(last_error: Option<&str>) -> bool {
    matches!(
        last_error,
        Some("checksum_mismatch" | "checksum_missing" | "manifest_fingerprint_mismatch")
    )
}

/// Identity of the manifest parsed by a runtime host, not its pre-load inventory record.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LoadedRuntimeArtifactIdentity {
    pub manifest_fingerprint: String,
    pub plugin_version: String,
    pub marker: Option<RuntimeArtifactMarkerIdentity>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Deserialize)]
pub struct RuntimeArtifactMarkerIdentity {
    pub plugin_id: String,
    pub version: String,
    pub checksum: Option<String>,
    pub manifest_fingerprint: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginArtifactCleanupRecord {
    pub id: Uuid,
    pub node_id: String,
    pub provider_code: String,
    pub tombstone_path: String,
    pub created_at: OffsetDateTime,
    pub last_error: Option<String>,
    pub last_attempt_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalPluginInstallationRecord {
    pub installation: PluginInstallationRecord,
    pub artifact: PluginArtifactInstanceRecord,
}

impl std::ops::Deref for LocalPluginInstallationRecord {
    type Target = PluginInstallationRecord;

    fn deref(&self) -> &Self::Target {
        &self.installation
    }
}

impl LocalPluginInstallationRecord {
    pub fn local_path(&self) -> Option<&str> {
        self.artifact.local_path.as_deref()
    }

    pub fn availability_status(&self) -> PluginAvailabilityStatus {
        self.artifact.availability_status
    }

    pub fn runtime_status(&self) -> PluginRuntimeStatus {
        self.artifact.runtime_status
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginPackageCatalogProjectionStatus {
    Ok,
    Missing,
    Failed,
}

impl PluginPackageCatalogProjectionStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Ok => "ok",
            Self::Missing => "missing",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginPackageCatalogProjectionRecord {
    pub installation_id: Uuid,
    pub package_code: String,
    pub package_version: String,
    pub catalog_snapshot_json: serde_json::Value,
    pub projection_status: PluginPackageCatalogProjectionStatus,
    pub last_error_message: Option<String>,
    pub refreshed_at: Option<OffsetDateTime>,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginAssignmentRecord {
    pub id: Uuid,
    pub installation_id: Uuid,
    pub workspace_id: Uuid,
    pub provider_code: String,
    pub assigned_by: Uuid,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PluginTaskRecord {
    pub id: Uuid,
    pub installation_id: Option<Uuid>,
    pub workspace_id: Option<Uuid>,
    pub provider_code: String,
    pub task_kind: PluginTaskKind,
    pub status: PluginTaskStatus,
    pub status_message: Option<String>,
    pub detail_json: serde_json::Value,
    pub created_by: Option<Uuid>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelProviderInstanceStatus {
    Draft,
    Ready,
    Invalid,
    Disabled,
}

impl ModelProviderInstanceStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Draft => "draft",
            Self::Ready => "ready",
            Self::Invalid => "invalid",
            Self::Disabled => "disabled",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelProviderValidationStatus {
    Succeeded,
    Failed,
}

impl ModelProviderValidationStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelProviderDiscoveryMode {
    Static,
    Dynamic,
    Hybrid,
}

impl ModelProviderDiscoveryMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Dynamic => "dynamic",
            Self::Hybrid => "hybrid",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelProviderCatalogRefreshStatus {
    Idle,
    Refreshing,
    Ready,
    Failed,
}

impl ModelProviderCatalogRefreshStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Idle => "idle",
            Self::Refreshing => "refreshing",
            Self::Ready => "ready",
            Self::Failed => "failed",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ModelProviderCatalogSource {
    Static,
    Dynamic,
    Hybrid,
}

impl ModelProviderCatalogSource {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Static => "static",
            Self::Dynamic => "dynamic",
            Self::Hybrid => "hybrid",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum ModelProviderDistributionRule {
    #[default]
    None,
    RoundRobin,
    RetryRoundRobin,
    Dynamic {
        rule_id: String,
        rule_version: String,
        contract_version: String,
        config: std::collections::BTreeMap<String, ModelProviderDistributionConfigValue>,
    },
}

impl ModelProviderDistributionRule {
    pub fn as_str(&self) -> &str {
        match self {
            Self::None => "none",
            Self::RoundRobin => "round_robin",
            Self::RetryRoundRobin => "retry_round_robin",
            Self::Dynamic { rule_id, .. } => rule_id,
        }
    }

    pub fn rule_id(&self) -> &str {
        match self {
            Self::None => "builtin.none",
            Self::RoundRobin => "builtin.round_robin",
            Self::RetryRoundRobin => "builtin.retry_round_robin",
            Self::Dynamic { rule_id, .. } => rule_id,
        }
    }

    pub fn contract_version(&self) -> &str {
        match self {
            Self::Dynamic {
                contract_version, ..
            } => contract_version,
            _ => "1",
        }
    }

    pub fn rule_version(&self) -> &str {
        match self {
            Self::Dynamic { rule_version, .. } => rule_version,
            _ => "1",
        }
    }

    pub fn config(
        &self,
    ) -> &std::collections::BTreeMap<String, ModelProviderDistributionConfigValue> {
        static EMPTY: std::sync::OnceLock<
            std::collections::BTreeMap<String, ModelProviderDistributionConfigValue>,
        > = std::sync::OnceLock::new();
        match self {
            Self::Dynamic { config, .. } => config,
            _ => EMPTY.get_or_init(Default::default),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "value", rename_all = "snake_case")]
pub enum ModelProviderDistributionConfigValue {
    String(String),
    Integer(i64),
    Boolean(bool),
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderConfiguredModel {
    pub model_id: String,
    pub enabled: bool,
    pub context_window_override_tokens: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supports_multimodal: Option<bool>,
    #[serde(default = "default_model_pricing_provider_code")]
    pub pricing_provider_code: String,
    #[serde(default = "default_model_pricing_model_id")]
    pub pricing_model_id: String,
}

pub const DEFAULT_MODEL_PRICING_PROVIDER_CODE: &str = "zero";
pub const DEFAULT_MODEL_PRICING_MODEL_ID: &str = "any";

fn default_model_pricing_provider_code() -> String {
    DEFAULT_MODEL_PRICING_PROVIDER_CODE.to_string()
}

fn default_model_pricing_model_id() -> String {
    DEFAULT_MODEL_PRICING_MODEL_ID.to_string()
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderMainModelRoutingPolicy {
    pub model_id: String,
    pub distribution_rule: ModelProviderDistributionRule,
    pub provider_instance_ids: Vec<Uuid>,
    pub excluded_provider_instance_ids: Vec<Uuid>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderMainModelRoutingPolicyRecord {
    pub workspace_id: Uuid,
    pub provider_code: String,
    pub model_id: String,
    pub distribution_rule: ModelProviderDistributionRule,
    pub provider_instance_ids: Vec<Uuid>,
    pub excluded_provider_instance_ids: Vec<Uuid>,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderMainInstanceRecord {
    pub workspace_id: Uuid,
    pub provider_code: String,
    pub auto_include_new_instances: bool,
    pub revision: i64,
    pub model_routing_policies: Vec<ModelProviderMainModelRoutingPolicyRecord>,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderInstanceRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub installation_id: Uuid,
    pub provider_code: String,
    pub protocol: String,
    pub display_name: String,
    pub status: ModelProviderInstanceStatus,
    pub config_json: serde_json::Value,
    pub configured_models: Vec<ModelProviderConfiguredModel>,
    pub enabled_model_ids: Vec<String>,
    pub included_in_main: bool,
    pub created_by: Uuid,
    pub updated_by: Uuid,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderPreviewSessionRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub actor_user_id: Uuid,
    pub installation_id: Option<Uuid>,
    pub instance_id: Option<Uuid>,
    pub config_fingerprint: String,
    pub models_json: serde_json::Value,
    pub expires_at: OffsetDateTime,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderCatalogCacheRecord {
    pub provider_instance_id: Uuid,
    pub model_discovery_mode: ModelProviderDiscoveryMode,
    pub refresh_status: ModelProviderCatalogRefreshStatus,
    pub source: ModelProviderCatalogSource,
    pub models_json: serde_json::Value,
    pub last_error_message: Option<String>,
    pub refreshed_at: Option<OffsetDateTime>,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderCatalogSourceRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub source_kind: String,
    pub plugin_id: String,
    pub provider_code: String,
    pub display_name: String,
    pub base_url_ref: Option<String>,
    pub auth_secret_ref: Option<String>,
    pub protocol: String,
    pub status: String,
    pub last_sync_run_id: Option<Uuid>,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelCatalogSyncRunRecord {
    pub id: Uuid,
    pub catalog_source_id: Uuid,
    pub status: String,
    pub error_message_ref: Option<String>,
    pub discovered_count: i64,
    pub imported_count: i64,
    pub disabled_count: i64,
    pub started_at: OffsetDateTime,
    pub finished_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderCatalogEntryRecord {
    pub id: Uuid,
    pub provider_instance_id: Option<Uuid>,
    pub catalog_source_id: Uuid,
    pub upstream_model_id: String,
    pub display_label: String,
    pub protocol: String,
    pub capability_snapshot: serde_json::Value,
    pub parameter_schema_ref: Option<String>,
    pub context_window: Option<i64>,
    pub max_output_tokens: Option<i64>,
    pub pricing_ref: Option<String>,
    pub fetched_at: OffsetDateTime,
    pub status: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFailoverQueueTemplateRecord {
    pub id: Uuid,
    pub workspace_id: Uuid,
    pub name: String,
    pub version: i64,
    pub status: String,
    pub created_by: Uuid,
    pub created_at: OffsetDateTime,
    pub updated_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFailoverQueueItemRecord {
    pub id: Uuid,
    pub queue_template_id: Uuid,
    pub sort_index: i32,
    pub provider_instance_id: Uuid,
    pub provider_instance_display_name: String,
    pub provider_code: String,
    pub upstream_model_id: String,
    pub protocol: String,
    pub enabled: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelFailoverQueueSnapshotRecord {
    pub id: Uuid,
    pub queue_template_id: Uuid,
    pub version: i64,
    pub items: serde_json::Value,
    pub created_at: OffsetDateTime,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModelProviderSecretRecord {
    pub provider_instance_id: Uuid,
    pub encrypted_secret_json: serde_json::Value,
    pub secret_version: i32,
    pub updated_at: OffsetDateTime,
}
