extern crate self as domain;

pub mod ai_native_operation;
pub mod application;
pub mod audit;
pub mod auth;
pub mod base;
#[path = "modeling_types/builtin_data_model.rs"]
pub mod builtin_data_model;
pub mod console_policy;
pub mod data_source;
#[path = "extension_models/extension_installation.rs"]
pub mod extension_installation;
pub mod file_management;
pub mod flow;
pub mod frontend_block_catalog;
pub mod frontstage;
pub mod i18n_catalog;
#[path = "extension_models/js_dependency.rs"]
pub mod js_dependency;
pub mod mcp_bundle;
pub mod mcp_management;
pub mod model_provider;
#[path = "modeling_types/modeling.rs"]
pub mod modeling;
pub mod network_egress;
#[path = "extension_models/node_contribution.rs"]
pub mod node_contribution;
pub mod orchestration;
pub mod pagination;
pub use pagination::{
    CountedPage, CursorPage, CursorRequest, PageRequest, PageSlice, PaginationError,
};
#[path = "extension_models/plugin_worker.rs"]
pub mod plugin_worker;
#[path = "modeling_types/resource.rs"]
pub mod resource;
#[path = "modeling_types/resource_filter.rs"]
pub mod resource_filter;
pub mod runtime_observability;
pub mod scope;
pub mod system_backup;
pub mod system_defaults;
pub mod ui_management;

pub use ai_native_operation::{AiNativeCompactProfile, AiNativeGenerateProfile, AiNativeOperation};
pub use application::{
    ApplicationApiSection, ApplicationEnvironmentVariable, ApplicationKind, ApplicationLogsSection,
    ApplicationMonitoringSection, ApplicationOrchestrationSection, ApplicationPublicationStatus,
    ApplicationRecord, ApplicationSections, ApplicationTag, ApplicationTagCatalogEntry,
    ApplicationType, WorkflowTriggerType, APPLICATION_KIND_TREE,
};
pub use audit::AuditLogRecord;
pub use auth::{
    password_local_contact_identity_claims, password_local_identity_claims, ActorContext,
    ApiKeyKind, ApiKeyRecord, AuthenticationConnectionRecord, BoundRole, ExternalIdentityClaim,
    LoginEntryRecord, PermissionDefinition, RoleScopeKind, RoleTemplate, SessionRecord,
    UserAuthIdentity, UserRecord, UserStatus, VerifiedExternalIdentity, AUTH_SUBJECT_TYPE_ACCOUNT,
    AUTH_SUBJECT_TYPE_EMAIL, AUTH_SUBJECT_TYPE_PHONE, BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
    PASSWORD_LOCAL_CONNECTION_ID,
};
pub use base::BaseFields;
pub use builtin_data_model::{
    builtin_contract_for_model, builtin_data_model_contract, data_model_capabilities,
    data_model_field_capabilities, BuiltinDataModelContract, BuiltinDataModelFieldContract,
    BuiltinDataModelKind, DataModelCapabilities, DataModelFieldCapabilities,
    DataModelFieldOwnership, DataModelRecordCapabilities,
};
pub use console_policy::{
    effective_console_row_scope, effective_console_simple_operation,
    evaluate_application_row_access_plan, evaluate_application_simple_access_plan,
    ApplicationVisibilityPlan, ConsoleOperationId, ConsoleOperationPolicy,
    ConsoleOperationRowScope, ConsolePolicyGroup, ConsolePolicyGroupId, ConsolePolicyGroupKind,
    ConsolePolicyIdentifierError, ConsolePolicyMode, ConsolePolicyStrategy, KindVisibilityPlan,
    RoleApplicationKindScope, RoleApplicationScope, RoleApplicationScopeMode,
    RoleConsoleGroupPolicy, RoleConsolePolicy,
};
pub use data_source::{
    data_source_secret_ref, DataSourceCatalogCacheRecord, DataSourceCatalogRefreshStatus,
    DataSourceDefaults, DataSourceInstanceRecord, DataSourceInstanceStatus,
    DataSourcePreviewSessionRecord, DataSourceSecretRecord,
};
pub use extension_installation::{
    ExtensionApplicationAction, ExtensionCatalogIdentity, ExtensionCategory,
    ExtensionCompatibilityWarning, ExtensionDeletionDecision, ExtensionInstallationIdentity,
    ExtensionInstallationReceipt, ExtensionInstallationRecord, ExtensionInstallationStatus,
    ExtensionIntegrityWarning, ExtensionRiskChallenge, ExtensionSignatureStatus,
};
pub use file_management::{
    FileStorageHealthStatus, FileStorageRecord, FileTableRecord, FileTableScopeKind,
};
pub use flow::{
    default_flow_document, default_flow_document_for_application, FlowChangeKind, FlowDraftRecord,
    FlowEditorState, FlowRecord, FlowVersionRecord, FlowVersionTrigger,
    FLOW_AUTOSAVE_INTERVAL_SECONDS, FLOW_HISTORY_LIMIT, FLOW_SCHEMA_VERSION,
    FLOW_USER_PROTECTION_LIMIT, WORKFLOW_SYNC_TIMEOUT_MS,
};
pub use frontend_block_catalog::{
    FrontendBlockCatalogEntry, FrontendBlockCodeModule, FrontendBlockContextContract,
    FrontendBlockPermissions, FrontendModuleAsset, FrontendModuleAssetRole, FrontendModuleBinding,
};
pub use frontstage::{
    FrontstageBlockDescendantProjection, FrontstageBlockNodeRecord, FrontstageBlockNodeSummary,
    FrontstageBlockPresentation, FrontstageBlockSearchResult, FrontstageBlockSubtreeImpact,
    FrontstagePageKind, FrontstagePageRecord, FrontstagePageTreeNode,
};
pub use i18n_catalog::{
    ActiveOfficialCatalogMessage, CatalogDigest, CatalogLocale, CatalogMessageIdentity,
    CatalogSeedFile, CatalogTranslation, CatalogVersion, I18nCatalogInvariantError,
    ObsoleteCatalogMessage, OfficialCatalogMessage, VerifiedCatalogRelease,
    WorkspaceCatalogRevision, WorkspaceCatalogState, I18N_CATALOG_SEED_SCHEMA_VERSION,
    I18N_CATALOG_SOURCE_LOCALE,
};
pub use js_dependency::{
    ApplicationJsDependencySelection, JsDependencyPermissions, JsDependencyRegistryEntry,
};
pub use mcp_bundle::{
    McpBundleEffectSummary, McpBundleFile, McpBundleFileKind, McpBundleGroup,
    McpBundleImportReport, McpBundleInstance, McpBundleInstanceDiscoveryPolicy,
    McpBundleItemEffect, McpBundleItemReport, McpBundleManifest, McpBundlePackage,
    McpBundlePreview, McpBundleSharedToolImpact, McpBundleTool, McpBundleToolBinding,
    McpBundleUpstreamConnection, McpBundleVersionStatus, MCP_BUNDLE_SCHEMA_VERSION,
};
pub use mcp_management::{
    is_mcp_assistant_client_capability, McpCallToolResult, McpCatalogSnapshot,
    McpDescriptionCheckResult, McpExportPackage, McpFieldMapping, McpGroupRecord,
    McpInstanceDiscoveryPolicyRecord, McpInstanceRecord, McpInstanceStatus,
    McpInterfaceCatalogEntry, McpInterfaceCatalogSource, McpListItemKind, McpListItemSummary,
    McpManagedBundleSource, McpRiskLevel, McpToolAvailabilityStatus, McpToolBindingRecord,
    McpToolExecutionTarget, McpToolRecord, McpToolStatus, McpUpstreamAuthType,
    McpUpstreamConnectionRecord, McpUpstreamConnectionStatus, McpUpstreamSourceStatus,
    McpUpstreamToolSourceRecord, McpUpstreamTransport, WebMcpExposure,
    MCP_ASSISTANT_CLIENT_CAPABILITY_CODES,
};
pub use model_provider::{
    has_local_artifact_warning, LoadedRuntimeArtifactIdentity, LocalPluginInstallationRecord,
    ModelCatalogSyncRunRecord, ModelFailoverQueueItemRecord, ModelFailoverQueueSnapshotRecord,
    ModelFailoverQueueTemplateRecord, ModelProviderCatalogCacheRecord,
    ModelProviderCatalogEntryRecord, ModelProviderCatalogRefreshStatus, ModelProviderCatalogSource,
    ModelProviderCatalogSourceRecord, ModelProviderConfiguredModel, ModelProviderDiscoveryMode,
    ModelProviderDistributionConfigValue, ModelProviderDistributionRule,
    ModelProviderInstanceRecord, ModelProviderInstanceStatus, ModelProviderMainInstanceRecord,
    ModelProviderMainModelRoutingPolicy, ModelProviderMainModelRoutingPolicyRecord,
    ModelProviderPreviewSessionRecord, ModelProviderSecretRecord, ModelProviderValidationStatus,
    NativePluginTarget, PluginArtifactCleanupRecord, PluginArtifactInstanceRecord,
    PluginArtifactInstanceStatus, PluginArtifactStatus, PluginAssignmentRecord,
    PluginAvailabilityStatus, PluginDesiredState, PluginFaultDiagnosis, PluginFaultDomain,
    PluginInstallationRecord, PluginPackageCatalogProjectionRecord,
    PluginPackageCatalogProjectionStatus, PluginQuarantineReasonCode, PluginRuntimeStatus,
    PluginTaskKind, PluginTaskRecord, PluginTaskStatus, PluginVerificationStatus,
    RuntimeArtifactMarkerIdentity, DEFAULT_MODEL_PRICING_MODEL_ID,
    DEFAULT_MODEL_PRICING_PROVIDER_CODE,
};
pub use modeling::{
    DataModelAdvisorFinding, DataModelAdvisorSeverity, DataModelOwnerKind, DataModelProtection,
    DataModelScopeKind, DataModelSourceKind, DataModelStatus, MetadataAvailabilityStatus,
    ModelDefinitionRecord, ModelFieldKind, ModelFieldRecord, RoleDataModelPolicyRecord,
    RoleDataPolicyRecord, RoleDataPolicyScope, ScopeDataModelGrantRecord,
    ScopeDataModelPermissionProfile, CORE_DATA_MODEL_TEMPLATE_PROVIDER,
    GENERAL_DATA_MODEL_TEMPLATE_CODE, GENERAL_DATA_MODEL_TEMPLATE_VERSION,
};
pub use network_egress::{
    HttpNodeNetworkEgress, NetworkEgressConsumerSelector, NetworkEgressConsumerSelectorParseError,
    NetworkEgressHealthStatus, NetworkEgressPool, NetworkEgressPoolMember,
    NetworkEgressPoolMemberHealth, NetworkEgressPoolMemberProbeStatus,
    NetworkEgressPoolSelectionStrategy, NetworkEgressProjectionRecord,
    NetworkEgressProviderLifecycle, NetworkEgressProviderRecord, NetworkEgressProviderSecretRecord,
    NetworkEgressRoute, StaticProxyProtocol,
};
pub use node_contribution::{NodeContributionDependencyStatus, NodeContributionRegistryEntry};
pub use orchestration::{
    ApplicationConversationRunSummary, ApplicationRunChildTaskProjectionSource,
    ApplicationRunChildTaskTrace, ApplicationRunConversationContextItem,
    ApplicationRunConversationMessageItem, ApplicationRunConversationOutputState,
    ApplicationRunDetail, ApplicationRunLogSummary, ApplicationRunLogTask,
    ApplicationRunSourceNodeMetadata, ApplicationRunSourceRunMetadata, ApplicationRunStitchedTrace,
    ApplicationRunSubagentTrace, ApplicationRunSummary, ApplicationRunTaskRoundProjectionSource,
    ApplicationRunTaskRoundTrace, ApplicationRunTraceNodeContentRecord,
    ApplicationRunTraceNodeRecord, ApplicationRunTraceProjectionDiagnostic,
    ApplicationRunTraceProjectionSource, ApplicationRunTraceProjectionStatus,
    ApplicationRunTraceProjectionStatusRecord, CallbackTaskRecord, CallbackTaskStatus,
    CheckpointRecord, CompiledPlanRecord, ContainerRoundPath, DataModelSideEffectReceiptRecord,
    FlowRunCallbackResumeAttemptRecord, FlowRunCallbackResumeAttemptStatus, FlowRunExecutionStage,
    FlowRunInvocationContext, FlowRunInvocationSource, FlowRunMode, FlowRunPrincipal,
    FlowRunPrincipalKind, FlowRunRecord, FlowRunStatus, NodeDebugPreviewResult,
    NodeExecutionIdentity, NodeLastRun, NodeRunRecord, NodeRunStatus, RunEventRecord,
    RuntimeDebugArtifactRecord,
};
pub use plugin_worker::{PluginWorkerLeaseRecord, PluginWorkerStatus};
pub use resource::runtime_model_resource_code;
pub use resource_filter::{ResourceFilterExpr, ResourceFilterOperator};
pub use runtime_observability::{
    AuditHashRecord, BillingSessionRecord, BillingSessionStatus, CanonicalRuntimeContentRecord,
    CapabilityInvocationRecord, ContextProjectionRecord, ContextTransitionActor,
    ContextTransitionKind, ContextVersionRecord, CostLedgerRecord, CreditLedgerRecord,
    InvocationContextBindingRecord, ModelFailoverAttemptLedgerRecord, RecoveryCoordinate,
    RecoveryHistoryRecord, RecoveryStateCode, RuntimeEventDurability, RuntimeEventLayer,
    RuntimeEventRecord, RuntimeEventSource, RuntimeEventVisibility, RuntimeItemKind,
    RuntimeItemRecord, RuntimeItemStatus, RuntimeSpanKind, RuntimeSpanRecord, RuntimeSpanStatus,
    RuntimeTrustLevel, UsageLedgerRecord, UsageLedgerStatus,
};
pub use scope::{
    ScopeContext, TenantRecord, TenantStatus, WorkspaceMembershipStatus, WorkspaceRecord,
    DEFAULT_SCOPE_ID, SYSTEM_SCOPE_ID,
};
pub use system_backup::*;
pub use system_defaults::{
    DefaultUpgradePolicy, DEFAULT_AUTO_INCLUDE_NEW_PROVIDER_INSTANCES,
    DEFAULT_CODE_ISOLATION_TIMEOUT_MS,
};
pub use ui_management::{
    validate_ui_code_template, validate_ui_component_record_fields, UiCodeTemplate,
    UiCodeTemplateLanguage, UiCodeTemplateRevision, UiComponentRecord, UiComponentRecordOrigin,
    UiComponentRecordUpstream, UiManagementInvariantError, UI_CODE_TEMPLATE_SOURCE_LIMIT,
};

pub fn crate_name() -> &'static str {
    "domain"
}

#[cfg(test)]
mod _tests;

#[cfg(test)]
mod attribution_exports_tests {
    #[test]
    fn attribution_types_are_available_from_the_domain_root() {
        let principal = crate::FlowRunPrincipal {
            kind: crate::FlowRunPrincipalKind::UserApiKey,
            id: Some(uuid::Uuid::now_v7()),
            display_name: None,
        };
        let context = crate::FlowRunInvocationContext {
            execution_stage: crate::FlowRunExecutionStage::Published,
            invocation_source: crate::FlowRunInvocationSource::WorkflowHttp,
            principal,
        };

        assert_eq!(
            context.principal.kind,
            crate::FlowRunPrincipalKind::UserApiKey
        );
    }
}

#[path = "extension_models/plugin_contribution_authority.rs"]
pub mod plugin_contribution_authority;
pub use plugin_contribution_authority::*;

pub mod organization;
pub use organization::{
    Department, DepartmentPage, DepartmentTreeItem, MemberDepartments, DEPARTMENT_MODEL_ID,
};

pub mod client_collector;
pub use client_collector::*;

pub mod notifications;
pub use notifications::*;

pub mod event_center;
pub use event_center::*;

#[path = "extension_models/record_permissions.rs"]
pub mod record_permissions;
pub use record_permissions::*;
