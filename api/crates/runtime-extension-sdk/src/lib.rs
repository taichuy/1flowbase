//! Minimal author-side helpers for versioned RuntimeExtension Host Services.
//!
//! This crate contains typed clients and a versioned stdio dispatcher with cooperative write flow control.
//! It owns no Host registry, process supervisor, storage or business routing.

/// Reuse the SDK runtime for worker entrypoints without a second runtime dependency.
pub use tokio;
mod application_logs;
pub use application_logs::{ApplicationLogsClient, ApplicationLogsClientError};
pub use extension_contracts::{
    ApplicationLogsRequest, ApplicationLogsResponse, CapabilityExecutionBudget,
    CAPABILITY_STDIO_FRAME_BYTES,
};
pub use extension_contracts::{
    AuthenticationCookie, AuthenticationProviderDescriptor, AuthenticationRequest,
    AuthenticationResponse, AUTHENTICATION_CONTRACT_V1, AUTHENTICATION_PERMISSION,
    AUTHENTICATION_PLUGIN_COOKIE_PREFIX, AUTHENTICATION_POINT,
};
mod http_egress;
pub use extension_contracts::{
    ApplicationLogsApplication, ApplicationLogsRecord, HostServiceError,
};
pub use extension_contracts::{HttpEgressRequest, HttpEgressResponse};
pub use http_egress::{HttpEgressClient, HttpEgressClientError};
mod managed_hook;
mod multiplex;
mod owner_binding;
pub use owner_binding::{ResourceOwnerBindingConflict, ResourceOwnerBindings};
mod notification;
mod plugin_data;
mod simulator;

pub use extension_contracts::{
    CapabilityStdioError, CapabilityStdioMethod, CapabilityStdioRequest, CapabilityStdioResponse,
    NotificationAuthorizationActionLocale, NotificationAuthorizationLocale,
    NotificationFieldLocale, NotificationFormLocale, NotificationLogDescriptor,
    NotificationLogExtraField, NotificationLogSnapshot, NotificationLogSource,
    NotificationTypeDescriptor, NotificationTypeLocale,
};
pub use extension_contracts::{
    ManagedCreateHookInput, ManagedCreateView, ManagedHookHostFrame, ManagedHookOutcome,
    ManagedHookTerminal,
};
pub use extension_contracts::{
    ManagedInterfaceHostFrame, ManagedInterfaceInput, ManagedInterfaceView,
    ManagedProjectionContract,
};
pub use extension_contracts::{
    ManagedInterfaceReferenceHostFrame, ManagedInterfaceReferenceInput,
    ManagedInterfaceReferenceView, ManagedInterfaceReferenceWorkerFrame,
    ManagedProjectionReference,
};
pub use extension_contracts::{
    MultiplexEnvelope, MultiplexHostMessage, MultiplexHostService, MultiplexWorkerMessage,
    MULTIPLEX_CALL_EVENT_BUDGET_BYTES, MULTIPLEX_OUTPUT_BUDGET_BYTES, STDIO_JSON_MULTIPLEX_V1,
};
pub use extension_contracts::{
    AuthChallenge, NotificationActivityState, NotificationAttachmentDownloadOutcome,
    NotificationAttachmentReference, NotificationAuthorizationAction,
    NotificationAuthorizationActionKind, NotificationAuthorizationDescriptor,
    NotificationAuthorizationOperation, NotificationAuthorizationStatus,
    NotificationAuthorizationUserAction, NotificationAuthorizationView, NotificationContractError,
    NotificationDeliveryWindowStatus, NotificationDeliveryWindowView, NotificationFailureCode,
    NotificationMcpOperation, NotificationMcpToolDescriptor, NotificationMessageReference,
    NotificationOperation, NotificationReceiveBatch, NotificationReceiveDescriptor,
    NotificationReceiveOutcome, NotificationReceivedAttachment, NotificationReceivedMessage,
    NotificationRuntimeInput, NotificationRuntimeResult, NotificationSendOutcome,
    NotificationSendReceipt, NotificationSendTarget, NotificationSender,
    NOTIFICATION_MAX_ATTACHMENT_CHUNK_BYTES, NOTIFICATION_MAX_RECEIVE_BATCH_BYTES,
    NOTIFICATION_MAX_RECEIVE_MESSAGES, NOTIFICATION_MAX_RECEIVE_WAIT_SECONDS,
    NOTIFICATION_RECEIVE_PERMISSION, NOTIFICATION_RECEIVE_POINT,
};
pub use managed_hook::{
    serve_managed_hook, serve_managed_interface_hook, serve_managed_interface_reference_hook,
};
pub use multiplex::{
    serve, serve_duplex, serve_duplex_io, serve_io, MultiplexEmitter, MultiplexError,
    MultiplexInput, MultiplexResourceLease,
};
pub use notification::{
    complete_authorizable_notification, execute_authorizable_notification, execute_communication,
    execute_notification, notification_send_receipt, prepare_authorizable_notification,
};
pub use plugin_data::{PluginDataClient, PluginDataClientError, RuntimeExtensionSdkError};
pub use simulator::PluginDataHostSimulator;

pub use extension_contracts::{
    PluginDataError, PluginDataFilter, PluginDataFilterOperator, PluginDataOperation,
    PluginDataOperationResult, PluginDataOrder, PluginDataOrderDirection, PluginDataPage,
    PluginDataRequest, PluginDataResponse, PluginDataRow, PluginDataTarget, PluginDataValue,
};

#[cfg(test)]
mod _tests;

mod managed_event;
pub use extension_contracts::{
    CommunicationCommandReply, CommunicationCommandReplyContentError, CommunicationCommandRequest,
    CommunicationMessageBlock, CommunicationMessageContent, CommunicationMessageInline,
    COMMUNICATION_COMMAND_REPLY_MAX_BYTES,
};
pub use extension_contracts::{
    ManagedEventHostFrame, ManagedEventOutcome, ManagedEventPayload, ManagedEventPublication,
    ManagedEventSchema, ManagedEventStatus,
};
pub use managed_event::{serve_communication_command, serve_managed_event};

#[path = "host_services/authentication_exchange.rs"]
mod authentication_exchange;
pub use authentication_exchange::{
    AuthenticationExchangeClient, AuthenticationExchangeClientError,
};
pub use extension_contracts::{
    AuthenticationExchangeError, AuthenticationExchangeOutcomeKind, AuthenticationExchangeRequest,
    AuthenticationExchangeResponse,
};
#[path = "host_services/plugin_ephemeral.rs"]
mod plugin_ephemeral;
pub use extension_contracts::{
    PluginEphemeralError, PluginEphemeralRequest, PluginEphemeralResponse,
};
pub use plugin_ephemeral::{PluginEphemeralClient, PluginEphemeralClientError};

#[path = "host_services/plugin_credential.rs"]
mod plugin_credential;
pub use extension_contracts::{
    PluginCredentialError, PluginCredentialRequest, PluginCredentialResponse,
};
pub use plugin_credential::{PluginCredentialClient, PluginCredentialClientError};

mod file_import;
pub use extension_contracts::{FileImportError, FileImportRequest, FileImportResponse};
pub use file_import::{FileImportClient, FileImportClientError};

mod file_read;
pub use extension_contracts::{FileReadError, FileReadMetadata};
pub use file_read::{FileReadClient, FileReadClientError, FileReader, TransferReport};

pub use extension_contracts::ManagedServiceCallContext;

/// Optional per-call synchronous JavaScript and release-anchored packaged scripts.
#[cfg(feature = "javascript")]
pub use sync_js_runtime as javascript;

#[path = "host_services/plugin_execution_gate.rs"]
mod plugin_execution_gate;
pub use extension_contracts::{
    PluginExecutionGateError, PluginExecutionGateRequest, PluginExecutionGateResponse,
};
pub use plugin_execution_gate::{
    PluginExecutionGateClient, PluginExecutionGateClientError, PluginExecutionGatePermit,
};

#[path = "host_services/protocol_tap.rs"]
mod protocol_tap;
pub use extension_contracts::protocol_tap::{
    ProtocolTapIngestBatch, ProtocolTapRequest, ProtocolTapResponse, ProtocolTapSubscription,
    TapMode, TapProtocol, PROTOCOL_TAP_PAYLOAD, PROTOCOL_TAP_READ, PROTOCOL_TAP_V1,
    TELEMETRY_GET_SUBSCRIPTION, TELEMETRY_INGEST_BATCH, TELEMETRY_SET_SUBSCRIPTION,
};
pub use protocol_tap::{ProtocolTapClient, ProtocolTapClientError};

#[path = "host_services/workspace_governance.rs"]
mod workspace_governance;
pub use extension_contracts::{
    WorkspaceGovernanceCallerDto, WorkspaceGovernanceInitialMemberDto, WorkspaceGovernanceRequest,
    WorkspaceGovernanceResponse, WorkspaceGovernanceTenantDto, WorkspaceGovernanceTenantTargetDto,
    WorkspaceGovernanceUserDto, WorkspaceGovernanceUserQueryDto, WorkspaceGovernanceWorkspaceDto,
    WorkspaceGovernanceWorkspaceSummaryDto, WORKSPACE_GOVERNANCE_MANAGE_PERMISSION,
    WORKSPACE_GOVERNANCE_READ_PERMISSION,
};
pub use workspace_governance::*;
#[path = "host_services/workspace_policy.rs"]
mod workspace_policy;
pub use extension_contracts::workspace_policy_contract::*;
pub use workspace_policy::{workspace_policy_input, workspace_policy_output};

#[path = "host_services/privacy_masking.rs"]
mod privacy_masking;
pub use extension_contracts::{
    PrivacyMaskingAgentFlowSubjectDto, PrivacyMaskingBuiltinRuleDescriptorDto,
    PrivacyMaskingCallerDto, PrivacyMaskingFieldRuleDto, PrivacyMaskingLogEntryDto,
    PrivacyMaskingLogMatchDto, PrivacyMaskingModelInstanceSubjectDto,
    PrivacyMaskingOutputBindingDto, PrivacyMaskingOutputTargetDto, PrivacyMaskingOutputTargetKind,
    PrivacyMaskingPathStep, PrivacyMaskingPreviewHitDto, PrivacyMaskingRequest,
    PrivacyMaskingResponse, PrivacyMaskingRuleDto, PrivacyMaskingRuleKind, PrivacyMaskingRuleMode,
    PrivacyMaskingSubjectBindingDto, PrivacyMaskingSubjectKind, PrivacyMaskingWorkspacePolicyDto,
    PRIVACY_LOGS_READ_PERMISSION, PRIVACY_MASKING_CONTRACT_ID, PRIVACY_MASKING_CONTRACT_V1,
    PRIVACY_POLICY_SYNC_PERMISSION, PRIVACY_SUBJECTS_READ_PERMISSION,
};
pub use privacy_masking::*;

/// Compute a canonical 32-byte SHA-256 digest using the workspace crypto implementation.
pub fn sha256_digest(bytes: &[u8]) -> [u8; 32] {
    <sha2::Sha256 as sha2::Digest>::digest(bytes).into()
}
