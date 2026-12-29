//! Managed communications operations inside Capability Execute's input_payload/result.
//! Host encrypts managed secrets independently of config and never projects patches to clients.
use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::{
    identity, invalid, receive::bounded_id, ContractResult, NotificationAttachmentDownloadOutcome,
    NotificationAttachmentReference, NotificationReceiveOutcome, NotificationTypeDescriptor,
    NOTIFICATION_MAX_ATTACHMENT_CHUNK_BYTES, NOTIFICATION_MAX_RECEIVE_BATCH_BYTES,
    NOTIFICATION_MAX_RECEIVE_MESSAGES, NOTIFICATION_MAX_RECEIVE_WAIT_SECONDS,
};

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationAuthorizationDescriptor {
    pub actions: Vec<NotificationAuthorizationAction>,
    pub managed_secret_keys: Vec<String>,
    /// Displayable secret -> managed key holding the exact public challenge value.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub display_challenge: BTreeMap<String, String>,
    /// Encrypted account identities, not credentials. Only exact values in validated
    /// send-receipt recipient/conversation fields may be projected by Host.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub managed_identity_keys: Vec<String>,
    /// Declares that an authorized account also has an independent delivery window.
    #[serde(default)]
    pub supports_delivery_window: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationAuthorizationAction {
    pub code: String,
    pub label: String,
    pub kind: NotificationAuthorizationActionKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationAuthorizationActionKind {
    QrCode,
    ExternalLink,
    UserCode,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum NotificationAuthorizationOperation {
    Begin { action: String },
    Poll,
    Cancel,
    Maintain,
}

impl<'de> Deserialize<'de> for NotificationAuthorizationOperation {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        // Serde unit variants ignore extra fields even with deny_unknown_fields.
        // Empty struct wire variants retain the public enum while rejecting injection.
        #[derive(Deserialize)]
        #[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
        enum WireOperation {
            Begin { action: String },
            Poll {},
            Cancel {},
            Maintain {},
        }
        Ok(match WireOperation::deserialize(deserializer)? {
            WireOperation::Begin { action } => Self::Begin { action },
            WireOperation::Poll {} => Self::Poll,
            WireOperation::Cancel {} => Self::Cancel,
            WireOperation::Maintain {} => Self::Maintain,
        })
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationAuthorizationStatus {
    Unauthorized,
    Pending,
    Authorized,
    Invalid,
}

/// Provider-owned evidence and deadline; Host projects expiry without defining its duration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationDeliveryWindowStatus {
    Unknown,
    WaitingForMessage,
    Active,
    Expired,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationDeliveryWindowView {
    pub status: NotificationDeliveryWindowStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub last_received_at_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at_ms: Option<u64>,
}

impl NotificationDeliveryWindowView {
    pub fn validate(&self) -> ContractResult {
        let has_pair = match (self.last_received_at_ms, self.expires_at_ms) {
            (None, None) => false,
            (Some(last), Some(expiry)) if last > 0 && expiry > last => true,
            _ => {
                return Err(invalid(
                    "delivery window requires positive ordered timestamp pair",
                ))
            }
        };
        match self.status {
            NotificationDeliveryWindowStatus::Active
            | NotificationDeliveryWindowStatus::Expired
                if !has_pair =>
            {
                Err(invalid(
                    "active or expired delivery window requires timestamps",
                ))
            }
            NotificationDeliveryWindowStatus::WaitingForMessage if has_pair => {
                Err(invalid("waiting delivery window cannot carry timestamps"))
            }
            _ => Ok(()),
        }
    }
}

/// Canonical client DTO. Enabled/disabled is an independent administrator setting.
/// No credential, recipient id, context token or provider error belongs in this view.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationAuthorizationView {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_window: Option<NotificationDeliveryWindowView>,
    pub status: NotificationAuthorizationStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub user_action: Option<NotificationAuthorizationUserAction>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
// The flattened tagged enum rejects every unknown remaining field.
pub struct NotificationAuthorizationUserAction {
    #[serde(flatten)]
    pub challenge: AuthChallenge,
    pub poll_interval_seconds: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub expires_at: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum AuthChallenge {
    QrCode {
        // @field-contract-compat source=uri alias=qr_code_url remove_by=2027-06-30
        #[serde(alias = "qr_code_url")]
        uri: String,
    },
    ExternalLink {
        url: String,
    },
    UserCode {
        code: String,
        verification_uri: String,
    },
}

impl AuthChallenge {
    pub fn kind(&self) -> NotificationAuthorizationActionKind {
        use NotificationAuthorizationActionKind as Kind;
        match self {
            Self::QrCode { .. } => Kind::QrCode,
            Self::ExternalLink { .. } => Kind::ExternalLink,
            Self::UserCode { .. } => Kind::UserCode,
        }
    }
}

/// Host-injected secrets are separate from user config and never client supplied.
/// Includes encrypted QR credentials, bot token, bound scanned user id and provider context. Cursor is a separate Host-owned field.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationRuntimeInput {
    /// Public evidence injected by Host, separate from both config and managed secrets.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub delivery_window: Option<NotificationDeliveryWindowView>,
    pub operation: NotificationOperation,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub managed_secrets: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum NotificationOperation {
    SetActivity {
        target: NotificationSendTarget,
        state: NotificationActivityState,
    },
    Authorize {
        operation: NotificationAuthorizationOperation,
    },
    Send {
        /// Host-owned send-log UUID, only sent to channels declaring send receipts.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        request_id: Option<String>,
        input_payload: Value,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        target: Option<NotificationSendTarget>,
    },
    Receive {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        cursor: Option<Value>,
        max_messages: u32,
        wait_seconds: u32,
    },
    DownloadAttachment {
        attachment: NotificationAttachmentReference,
        offset: u64,
        max_bytes: u32,
    },
}

/// Ephemeral conversation activity, separate from durable messages and send outcomes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationActivityState {
    Replying,
    Idle,
}

/// Immutable external provider destination captured from the committed inbound message.
/// These identities are not Host conversation or sender UUIDs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationSendTarget {
    pub sender_id: String,
    pub conversation_id: String,
    pub provider_message_id: String,
}

/// Provider acceptance evidence for one Host request, never delivery or read confirmation.
/// Recipient and conversation identities belong to the provider, not the Host UUID namespace.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct NotificationSendReceipt {
    pub request_id: String,
    pub recipient_id: String,
    pub conversation_id: String,
    /// Only an actual provider-issued message identity may populate this field.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub provider_message_id: Option<String>,
    /// The actual client-generated identity sent to the provider, if supported.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub client_message_id: Option<String>,
}

impl NotificationSendReceipt {
    pub fn validate(&self) -> ContractResult {
        if !bounded_id(&self.request_id)
            || uuid::Uuid::parse_str(&self.request_id).is_err()
            || !bounded_id(&self.recipient_id)
            || !bounded_id(&self.conversation_id)
            || self
                .provider_message_id
                .as_deref()
                .is_some_and(|id| !bounded_id(id))
            || self
                .client_message_id
                .as_deref()
                .is_some_and(|id| !bounded_id(id))
        {
            return Err(invalid(
                "send receipt requires a request UUID and bounded provider identities",
            ));
        }
        Ok(())
    }

    /// Bind acceptance to the original request and immutable external reply destination.
    pub fn validate_for(
        &self,
        request_id: &str,
        target: Option<&NotificationSendTarget>,
    ) -> ContractResult {
        self.validate()?;
        if self.request_id != request_id
            || target.is_some_and(|target| {
                self.recipient_id != target.sender_id
                    || self.conversation_id != target.conversation_id
            })
        {
            return Err(invalid(
                "send receipt does not match the request or external destination",
            ));
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NotificationFailureCode {
    AuthorizationRequired,
    AuthorizationInvalid,
    RecipientNotReady,
    SubscriptionRequired,
    SubscriptionExpired,
    SubscriptionUnavailable,
    ProviderRejected,
    ProviderResultUnknown,
}

/// Unknown is a separate terminal delivery state, never a confirmed failure or success.
/// Only a provider-confirmed success may return a schema-checked result.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "status", rename_all = "snake_case", deny_unknown_fields)]
pub enum NotificationSendOutcome {
    Succeeded {
        result: Value,
    },
    Failed {
        failure_code: NotificationFailureCode,
    },
    Unknown {
        failure_code: NotificationFailureCode,
    },
}

impl NotificationSendOutcome {
    pub fn unknown() -> Self {
        Self::Unknown {
            failure_code: NotificationFailureCode::ProviderResultUnknown,
        }
    }

    pub fn validate(&self, descriptor: &NotificationTypeDescriptor) -> ContractResult {
        match self {
            Self::Succeeded { result } => descriptor.validate_output(result),
            Self::Failed {
                failure_code: NotificationFailureCode::ProviderResultUnknown,
            } => Err(invalid("ambiguous send outcome must be unknown")),
            Self::Unknown { failure_code }
                if *failure_code != NotificationFailureCode::ProviderResultUnknown =>
            {
                Err(invalid("unknown outcome requires provider_result_unknown"))
            }
            _ => Ok(()),
        }
    }
}

/// Host-only result envelope. Persist the patch encrypted before returning only the public view.
/// Null patch values delete keys; omitted keys stay unchanged. Never log this envelope.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case", deny_unknown_fields)]
pub enum NotificationRuntimeResult {
    Activity {
        applied: bool,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        managed_secret_patch: BTreeMap<String, Value>,
    },
    Receive {
        outcome: NotificationReceiveOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authorization: Option<NotificationAuthorizationView>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        managed_secret_patch: BTreeMap<String, Value>,
    },
    DownloadAttachment {
        outcome: NotificationAttachmentDownloadOutcome,
    },
    Authorization {
        authorization: NotificationAuthorizationView,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        managed_secret_patch: BTreeMap<String, Value>,
    },
    Send {
        outcome: NotificationSendOutcome,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        receipt: Option<NotificationSendReceipt>,
        /// Omitted means no change; recipient_not_ready must not revoke account authorization.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        authorization: Option<NotificationAuthorizationView>,
        #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
        managed_secret_patch: BTreeMap<String, Value>,
    },
}

impl NotificationAuthorizationDescriptor {
    pub fn validate(&self) -> ContractResult {
        let mut actions = BTreeSet::new();
        let mut keys = BTreeSet::new();
        if self.actions.is_empty()
            || self.actions.iter().any(|action| {
                !identity(&action.code)
                    || action.code.contains('/')
                    || action.label.trim().is_empty()
                    || !actions.insert(&action.code)
            })
        {
            return Err(invalid("authorization requires unique labeled actions"));
        }
        if self.managed_secret_keys.is_empty()
            || self
                .managed_secret_keys
                .iter()
                .any(|key| !identity(key) || key.contains('/') || !keys.insert(key))
        {
            return Err(invalid("authorization requires unique managed secret keys"));
        }
        if self.display_challenge.iter().any(|(key, cached)| {
            !keys.contains(key)
                || self.display_challenge.get(cached) != Some(cached)
                || self.managed_identity_keys.contains(key)
        }) {
            return Err(invalid(
                "display challenges require declared managed display values",
            ));
        }
        let mut identities = BTreeSet::new();
        if self
            .managed_identity_keys
            .iter()
            .any(|key| !self.managed_secret_keys.contains(key) || !identities.insert(key))
        {
            return Err(invalid(
                "managed identities must be a unique subset of managed secret keys",
            ));
        }
        Ok(())
    }

    pub fn validate_secret_keys(&self, secrets: &BTreeMap<String, Value>) -> ContractResult {
        if secrets
            .keys()
            .any(|key| !self.managed_secret_keys.contains(key))
        {
            return Err(invalid("undeclared managed secret key"));
        }
        if self
            .managed_identity_keys
            .iter()
            .filter_map(|key| secrets.get(key))
            .any(|value| !value.is_null() && !value.as_str().is_some_and(bounded_id))
        {
            return Err(invalid(
                "managed identity values must be bounded identities",
            ));
        }
        Ok(())
    }
}

impl NotificationAuthorizationView {
    pub fn validate(&self) -> ContractResult {
        if let Some(window) = &self.delivery_window {
            window.validate()?;
        }
        if (self.status == NotificationAuthorizationStatus::Pending) != self.user_action.is_some() {
            return Err(invalid("only pending authorization requires a user action"));
        }
        if let Some(action) = &self.user_action {
            let target = match &action.challenge {
                AuthChallenge::QrCode { uri } => uri,
                AuthChallenge::ExternalLink { url } => url,
                AuthChallenge::UserCode {
                    code,
                    verification_uri,
                } => {
                    if code.trim().is_empty() || code.chars().any(char::is_control) {
                        return Err(invalid("user code must be displayable"));
                    }
                    verification_uri
                }
            };
            let url = url::Url::parse(target)
                .map_err(|_| invalid("authorization requires a displayable URL"))?;
            if url.scheme() != "https"
                || url.host_str().is_none()
                || !url.username().is_empty()
                || url.password().is_some()
                || action.poll_interval_seconds == 0
            {
                return Err(invalid(
                    "authorization requires a displayable URL and positive polling interval",
                ));
            }
        }
        Ok(())
    }
}

impl NotificationRuntimeInput {
    pub fn validate(&self, descriptor: &NotificationTypeDescriptor) -> ContractResult {
        descriptor.validate()?;
        if let Some(authorization) = &descriptor.authorization {
            authorization.validate_secret_keys(&self.managed_secrets)?;
        } else if !self.managed_secrets.is_empty() {
            return Err(invalid("managed secrets require declared authorization"));
        }
        if let Some(window) = &self.delivery_window {
            window.validate()?;
        }
        match &self.operation {
            NotificationOperation::SetActivity { target, .. } => {
                if !descriptor
                    .receive
                    .as_ref()
                    .is_some_and(|receive| receive.supports_activity)
                    || [
                        &target.sender_id,
                        &target.conversation_id,
                        &target.provider_message_id,
                    ]
                    .iter()
                    .any(|id| {
                        id.trim().is_empty() || id.len() > 1024 || id.chars().any(char::is_control)
                    })
                {
                    return Err(invalid(
                        "activity requires declared capability and bounded committed destination",
                    ));
                }
                Ok(())
            }

            NotificationOperation::Authorize { operation } => {
                let authorization = descriptor
                    .authorization
                    .as_ref()
                    .ok_or_else(|| invalid("authorization capability is not declared"))?;
                if let NotificationAuthorizationOperation::Begin { action } = operation {
                    if !authorization
                        .actions
                        .iter()
                        .any(|declared| &declared.code == action)
                    {
                        return Err(invalid("undeclared notification authorization action"));
                    }
                }
                Ok(())
            }
            NotificationOperation::Receive {
                cursor,
                max_messages,
                wait_seconds,
            } => {
                if descriptor.receive.is_none()
                    || *max_messages == 0
                    || *max_messages > NOTIFICATION_MAX_RECEIVE_MESSAGES
                    || *wait_seconds > NOTIFICATION_MAX_RECEIVE_WAIT_SECONDS
                    || cursor.as_ref().is_some_and(|value| {
                        serde_json::to_vec(value).map_or(true, |bytes| {
                            bytes.len() > NOTIFICATION_MAX_RECEIVE_BATCH_BYTES
                        })
                    })
                {
                    return Err(invalid("receive capability or polling budget is invalid"));
                }
                Ok(())
            }
            NotificationOperation::DownloadAttachment {
                attachment,
                offset,
                max_bytes,
            } => {
                if descriptor.receive.is_none()
                    || *max_bytes == 0
                    || *max_bytes > NOTIFICATION_MAX_ATTACHMENT_CHUNK_BYTES
                    || offset.checked_add(*max_bytes as u64).is_none()
                {
                    return Err(invalid(
                        "attachment download capability or budget is invalid",
                    ));
                }
                attachment.validate()
            }
            NotificationOperation::Send {
                request_id,
                input_payload,
                target,
            } => {
                if request_id.as_deref().is_some_and(|id| {
                    !descriptor
                        .receive
                        .as_ref()
                        .is_some_and(|receive| receive.supports_send_receipts)
                        || !bounded_id(id)
                        || uuid::Uuid::parse_str(id).is_err()
                }) {
                    return Err(invalid(
                        "send request UUID requires declared receipt support",
                    ));
                }
                if target.as_ref().is_some_and(|target| {
                    [
                        &target.sender_id,
                        &target.conversation_id,
                        &target.provider_message_id,
                    ]
                    .iter()
                    .any(|id| !bounded_id(id))
                }) {
                    return Err(invalid(
                        "reply target requires bounded message and recipient identities",
                    ));
                }
                descriptor.validate_input(input_payload)
            }
        }
    }
}

impl NotificationRuntimeResult {
    pub fn validate_for(
        &self,
        input: &NotificationRuntimeInput,
        descriptor: &NotificationTypeDescriptor,
    ) -> ContractResult {
        input.validate(descriptor)?;
        let validate_view = |view: &NotificationAuthorizationView| -> ContractResult {
            view.validate()?;
            if let Some(action) = &view.user_action {
                let selected = match &input.operation {
                    NotificationOperation::Authorize {
                        operation: NotificationAuthorizationOperation::Begin { action },
                    } => Some(action),
                    _ => None,
                };
                if !descriptor.authorization.as_ref().is_some_and(|auth| {
                    auth.actions.iter().any(|candidate| {
                        candidate.kind == action.challenge.kind()
                            && selected.is_none_or(|code| code == &candidate.code)
                    })
                }) {
                    return Err(invalid("undeclared authorization challenge"));
                }
            }
            Ok(())
        };
        let validate_patch = |patch: &BTreeMap<String, Value>| -> ContractResult {
            if descriptor.receive.is_some() && patch.contains_key("cursor") {
                return Err(invalid(
                    "cursor may only be returned as a durable inbox candidate",
                ));
            }
            match &descriptor.authorization {
                Some(declared) => declared.validate_secret_keys(patch),
                None if patch.is_empty() => Ok(()),
                None => Err(invalid(
                    "managed secret patch requires declared authorization",
                )),
            }
        };
        match (self, &input.operation) {
            (
                Self::Activity {
                    managed_secret_patch,
                    ..
                },
                NotificationOperation::SetActivity { .. },
            ) => validate_patch(managed_secret_patch),

            (
                Self::Receive {
                    outcome,
                    authorization,
                    managed_secret_patch,
                },
                NotificationOperation::Receive { max_messages, .. },
            ) => {
                if let NotificationReceiveOutcome::Succeeded { batch } = outcome {
                    batch.validate(*max_messages)?;
                }
                if let Some(view) = authorization {
                    validate_view(view)?;
                }
                validate_patch(managed_secret_patch)
            }
            (
                Self::DownloadAttachment { outcome },
                NotificationOperation::DownloadAttachment {
                    offset, max_bytes, ..
                },
            ) => outcome.validate(*offset, *max_bytes),
            (
                Self::Authorization {
                    authorization,
                    managed_secret_patch,
                },
                NotificationOperation::Authorize { .. },
            ) => {
                validate_view(authorization)?;
                validate_patch(managed_secret_patch)
            }
            (
                Self::Send {
                    outcome,
                    receipt,
                    authorization,
                    managed_secret_patch,
                },
                NotificationOperation::Send {
                    request_id, target, ..
                },
            ) => {
                outcome.validate(descriptor)?;
                match (request_id.as_deref(), receipt) {
                    (Some(request_id), Some(receipt)) => {
                        receipt.validate_for(request_id, target.as_ref())?;
                    }
                    (Some(_), None)
                        if matches!(outcome, NotificationSendOutcome::Succeeded { .. }) =>
                    {
                        return Err(invalid("successful correlated send requires a receipt"));
                    }
                    (None, Some(_)) => {
                        return Err(invalid("send receipt requires a Host request UUID"));
                    }
                    _ => {}
                }
                if let Some(view) = authorization {
                    validate_view(view)?;
                    let expected = match outcome {
                        NotificationSendOutcome::Succeeded { .. } => {
                            Some(NotificationAuthorizationStatus::Authorized)
                        }
                        NotificationSendOutcome::Failed {
                            failure_code: NotificationFailureCode::AuthorizationRequired,
                        } => Some(NotificationAuthorizationStatus::Unauthorized),
                        NotificationSendOutcome::Failed {
                            failure_code: NotificationFailureCode::AuthorizationInvalid,
                        } => Some(NotificationAuthorizationStatus::Invalid),
                        NotificationSendOutcome::Failed {
                            failure_code:
                                NotificationFailureCode::RecipientNotReady
                                | NotificationFailureCode::SubscriptionRequired
                                | NotificationFailureCode::SubscriptionExpired
                                | NotificationFailureCode::SubscriptionUnavailable,
                        } => Some(NotificationAuthorizationStatus::Authorized),
                        _ => None,
                    };
                    if expected.is_some_and(|status| view.status != status) {
                        return Err(invalid("send outcome conflicts with authorization status"));
                    }
                } else if matches!(
                    outcome,
                    NotificationSendOutcome::Failed {
                        failure_code: NotificationFailureCode::AuthorizationRequired
                            | NotificationFailureCode::AuthorizationInvalid
                    }
                ) {
                    return Err(invalid(
                        "authorization failure requires an updated public status",
                    ));
                }
                validate_patch(managed_secret_patch)
            }
            _ => Err(invalid(
                "notification response does not match requested operation",
            )),
        }
    }
}
