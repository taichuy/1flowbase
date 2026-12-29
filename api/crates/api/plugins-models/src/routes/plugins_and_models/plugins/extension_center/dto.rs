use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};

use super::{PluginCompatibilityOverrideBody, PluginRiskOverrideBody};

#[derive(Debug, Default, Deserialize, IntoParams, Clone, Serialize)]
pub struct LocalExtensionInventoryQuery {
    /// Only read in-flight operations; do not materialize any inventory pages.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tasks_only: Option<bool>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_kind: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
}

#[derive(Debug, Default, Deserialize, IntoParams, Clone, Serialize)]
pub struct DeleteInstalledExtensionQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub scope: Option<String>,
}

#[derive(Debug, Serialize, ToSchema, Clone)]
pub struct ExtensionRiskWarningResponse {
    pub code: String,
    pub message: String,
    pub overridable: bool,
}

#[derive(Debug, Serialize, ToSchema, Clone)]
pub struct ExtensionCompatibilityWarningResponse {
    pub reason: String,
    pub current_host_version: String,
    pub minimum_host_version: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LocalExtensionInstalledVersionResponse {
    pub desired_state: Option<String>,
    pub runtime_status: Option<String>,
    pub availability_status: Option<String>,
    pub artifact_status: Option<String>,
    pub last_error: Option<String>,
    pub quarantine_reason_code: Option<String>,
    pub quarantine_fault_domain: Option<String>,
    pub contract_version: Option<String>,
    pub id: String,
    pub version: String,
    pub source_kind: String,
    pub trust_level: String,
    pub warnings: Vec<ExtensionRiskWarningResponse>,
    pub local_path: Option<String>,
    pub expected_checksum: Option<String>,
    pub local_checksum: Option<String>,
    pub signature_status: String,
    pub signature_algorithm: Option<String>,
    pub signing_key_id: Option<String>,
    pub status: String,
    pub is_current: bool,
    pub deletable: bool,
    pub delete_reasons: Vec<String>,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LocalExtensionInventoryEntryResponse {
    /// Local worker launch policy, not a sandbox attestation for this installation.
    /// Null for non-worker entries or if the runtime observation is unavailable.
    #[schema(value_type = Option<String>)]
    pub os_isolation_mode: Option<runtime_core::runtime_backend::OsIsolationMode>,
    pub artifact_status: Option<String>,
    pub last_error: Option<String>,
    pub quarantine_reason_code: Option<String>,
    pub quarantine_fault_domain: Option<String>,
    pub contract_version: Option<String>,
    pub id: String,
    pub catalog_id: String,
    pub category: String,
    pub organization: String,
    pub artifact_id: String,
    pub display_name: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub protocol: Option<String>,
    pub plugin_type: Option<String>,
    pub slot_group: Option<String>,
    pub slot_codes: Vec<String>,
    pub host_version_requirement: Option<String>,
    pub settings_path: Option<String>,
    pub version: String,
    pub node_id: String,
    pub source_kind: String,
    pub trust_level: String,
    pub warnings: Vec<ExtensionRiskWarningResponse>,
    pub local_path: Option<String>,
    pub expected_checksum: Option<String>,
    pub local_checksum: Option<String>,
    pub signature_status: String,
    pub signature_algorithm: Option<String>,
    pub signing_key_id: Option<String>,
    pub status: String,
    pub is_current: bool,
    pub desired_state: Option<String>,
    pub runtime_status: Option<String>,
    pub availability_status: Option<String>,
    pub application_action: String,
    pub application_status: String,
    pub created_by: String,
    pub created_at: String,
    pub updated_at: String,
    pub installed_versions: Vec<LocalExtensionInstalledVersionResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct LocalExtensionInventoryPageResponse {
    /// Current node lifecycle operations, keyed by stable catalog identity.
    pub active_tasks: std::collections::BTreeMap<String, String>,
    pub limit: usize,
    pub total_entries: usize,
    pub next_cursor: Option<String>,
    pub entries: Vec<LocalExtensionInventoryEntryResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExtensionInstallResponse {
    pub installation: LocalExtensionInventoryEntryResponse,
    pub local_artifact_was_present: bool,
    pub node_plugin_installation_id: Option<String>,
    pub application_action: String,
    pub application_status: String,
    pub managed_schema_preview: Option<ManagedSchemaPreviewResponse>,
    pub managed_schema_receipt: Option<ManagedSchemaApplyReceiptResponse>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ManagedSchemaPreviewEntryResponse {
    pub ownership_key: String,
    pub action: String,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ManagedSchemaPreviewResponse {
    pub owner_id: String,
    pub fingerprint: String,
    pub entries: Vec<ManagedSchemaPreviewEntryResponse>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct ManagedSchemaApplyReceiptResponse {
    pub receipt_id: String,
    pub owner_id: String,
    pub owner_version: String,
    pub fingerprint: String,
    pub created_objects: u32,
    pub existing_objects: u32,
    pub retained_objects: u32,
    pub applied_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExtensionRiskChallengeErrorResponse {
    pub status: u16,
    pub code: String,
    pub message: String,
    pub risk_challenge: ExtensionRiskChallengeResponse,
}

#[derive(Debug, Serialize, ToSchema, Clone)]
pub struct ExtensionRiskChallengeResponse {
    pub warnings: Vec<ExtensionRiskWarningResponse>,
    pub compatibility: Option<ExtensionCompatibilityWarningResponse>,
}

#[derive(Debug, Default, Deserialize, IntoParams, Clone, Serialize)]
pub struct ExtensionCatalogGatewayQuery {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub slot_code: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub q: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub limit: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cursor: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub refresh: Option<bool>,
}

#[derive(Debug, Serialize, ToSchema, Clone)]
pub struct ExtensionCatalogGatewayEntryResponse {
    pub category: String,
    pub id: String,
    pub name: String,
    pub organization: String,
    pub artifact: String,
    pub version: String,
    pub description: String,
    pub host_version_requirement: String,
    pub slot_group: Option<String>,
    pub slot_codes: Vec<String>,
    pub keywords: Vec<String>,
    #[schema(value_type = Object)]
    pub source: serde_json::Value,
    #[schema(value_type = Option<Object>)]
    pub signature: Option<serde_json::Value>,
    pub checksum: Option<String>,
    #[schema(value_type = Object)]
    pub download_locator: serde_json::Value,
    pub catalog_page: u32,
    pub catalog_source: String,
    pub current_version: Option<String>,
    pub installation_status: String,
    pub artifact_kind: Option<String>,
    pub installation_source: Option<String>,
    pub extension_installation_id: Option<String>,
    pub builtin_template_id: Option<String>,
    pub trust: String,
    pub warnings: Vec<ExtensionRiskWarningResponse>,
    pub compatibility: Option<ExtensionCompatibilityWarningResponse>,
    pub mcp_instances: Vec<McpExtensionTemplateInstanceResponse>,
}

#[derive(Debug, Serialize, ToSchema, Clone)]
pub struct McpExtensionTemplateInstanceResponse {
    pub instance_id: String,
    pub name: String,
    pub description_short: Option<String>,
    pub workspace_status: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExtensionCatalogGatewayPageResponse {
    pub category: String,
    pub freshness: String,
    pub catalog_page: String,
    pub catalog_page_number: u32,
    pub catalog_page_checksum: String,
    pub catalog_page_locator: String,
    pub limit: usize,
    pub next_cursor: Option<String>,
    pub total_entries: usize,
    pub entries: Vec<ExtensionCatalogGatewayEntryResponse>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct ExtensionUpdateCheckItemBody {
    pub catalog_id: String,
    pub current_version: String,
    pub installed_versions: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct ExtensionUpdateCheckBody {
    pub category: String,
    pub items: Vec<ExtensionUpdateCheckItemBody>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExtensionUpdateCheckItemResponse {
    pub catalog_id: String,
    pub current_version: String,
    pub latest_version: Option<String>,
    pub status: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ExtensionUpdateCheckResponse {
    pub category: String,
    pub items: Vec<ExtensionUpdateCheckItemResponse>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
pub struct InstallOfficialExtensionBody {
    pub category: String,
    pub catalog_id: String,
    pub version: String,
    pub compatibility_override: Option<PluginCompatibilityOverrideBody>,
    pub risk_override: Option<PluginRiskOverrideBody>,
}

#[derive(ToSchema)]
#[allow(dead_code)]
pub struct ExtensionUploadMultipartBody {
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    category: Option<String>,
    organization: Option<String>,
    artifact_id: Option<String>,
    version: Option<String>,
    risk_override: Option<String>,
    compatibility_override: Option<String>,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct GrantContributionPermissionRequest {
    pub contribution_id: String,
    pub permission: String,
    pub resource_scope: ContributionResourceScopeDto,
    pub permission_contract_id: String,
    pub permission_contract_version: String,
}

#[derive(Debug, Deserialize, ToSchema, Serialize)]
#[serde(deny_unknown_fields)]
pub struct RevokeContributionPermissionRequest {
    pub authorization_id: uuid::Uuid,
    pub expected_revision: i64,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ContributionAuthorizationResponse {
    pub installation_id: uuid::Uuid,
    pub workspace_id: uuid::Uuid,
    pub revision: i64,
    pub authorizations: Vec<ContributionPermissionAuthorizationResponse>,
}

impl TryFrom<domain::PluginContributionAuthoritySnapshot> for ContributionAuthorizationResponse {
    type Error = crate::error_response::ApiError;

    fn try_from(value: domain::PluginContributionAuthoritySnapshot) -> Result<Self, Self::Error> {
        Ok(Self {
            installation_id: value.installation_id,
            workspace_id: value.workspace_id,
            revision: value.revision,
            authorizations: value
                .authorizations
                .into_iter()
                .map(TryInto::try_into)
                .collect::<Result<Vec<_>, _>>()?,
        })
    }
}

#[derive(Debug, Serialize, Deserialize, ToSchema)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum ContributionResourceScopeDto {
    Workspace,
    System,
    OwnedCollection { collection_code: String },
}

#[derive(Debug, Serialize, ToSchema)]
pub struct ContributionPermissionAuthorizationResponse {
    pub id: uuid::Uuid,
    pub installation_id: uuid::Uuid,
    pub workspace_id: uuid::Uuid,
    pub contribution_id: String,
    pub point_id: String,
    pub permission: String,
    pub resource_scope: ContributionResourceScopeDto,
    pub permission_contract_id: String,
    pub permission_contract_version: String,
    pub status: String,
    pub granted_by: uuid::Uuid,
    pub revoked_by: Option<uuid::Uuid>,
    pub granted_at: String,
    pub revoked_at: Option<String>,
    pub revision: i64,
}

impl TryFrom<domain::PluginContributionAuthorization>
    for ContributionPermissionAuthorizationResponse
{
    type Error = crate::error_response::ApiError;

    fn try_from(value: domain::PluginContributionAuthorization) -> Result<Self, Self::Error> {
        Ok(Self {
            id: value.id,
            installation_id: value.installation_id,
            workspace_id: value.workspace_id,
            contribution_id: value.contribution_id,
            point_id: value.point_id,
            permission: value.permission,
            resource_scope: value.resource_scope.into(),
            permission_contract_id: value.permission_contract_id,
            permission_contract_version: value.permission_contract_version,
            status: match value.status {
                domain::ContributionAuthorizationStatus::Active => "active",
                domain::ContributionAuthorizationStatus::Revoked => "revoked",
            }
            .into(),
            granted_by: value.granted_by,
            revoked_by: value.revoked_by,
            granted_at: super::format_time(value.granted_at)?,
            revoked_at: value.revoked_at.map(super::format_time).transpose()?,
            revision: value.revision,
        })
    }
}

impl From<ContributionResourceScopeDto> for domain::ContributionResourceScope {
    fn from(value: ContributionResourceScopeDto) -> Self {
        match value {
            ContributionResourceScopeDto::Workspace => Self::Workspace,
            ContributionResourceScopeDto::System => Self::System,
            ContributionResourceScopeDto::OwnedCollection { collection_code } => {
                Self::OwnedCollection { collection_code }
            }
        }
    }
}
impl From<domain::ContributionResourceScope> for ContributionResourceScopeDto {
    fn from(value: domain::ContributionResourceScope) -> Self {
        match value {
            domain::ContributionResourceScope::Workspace => Self::Workspace,
            domain::ContributionResourceScope::System => Self::System,
            domain::ContributionResourceScope::OwnedCollection { collection_code } => {
                Self::OwnedCollection { collection_code }
            }
        }
    }
}
