mod activation;
mod installed_artifact;
pub use installed_artifact::verified_installed_managed_manifest;
pub(crate) use installed_artifact::{
    read_verified_package_asset, verified_installed_managed_artifact,
};

use anyhow::Result;
use domain::{ActorContext, ContributionResourceScope, PluginContributionAuthoritySnapshot};
use serde_json::json;
use sha2::Digest;
use uuid::Uuid;

use crate::{
    audit::audit_log,
    errors::ControlPlaneError,
    ports::{
        GrantContributionAuthorizationInput, PluginContributionAuthorityRepository,
        PluginRepository, RevokeContributionAuthorizationInput, RoleConsolePolicyReader,
    },
};

pub const CONTRIBUTION_AUTHORIZATION_GRANT: &str =
    "extension_center.contribution_authorizations.grant";
pub const CONTRIBUTION_AUTHORIZATION_REVOKE: &str =
    "extension_center.contribution_authorizations.revoke";
pub const CONTRIBUTION_AUTHORIZATION_VIEW: &str =
    "extension_center.contribution_authorizations.view";

// Host-only feature grant. Never add this to the package permission ceiling:
// activation derives grants from that ceiling, whereas same-origin requires a separate Root action.
const SETTINGS_ORIGIN_POINT: &str = "1flowbase.settings-page";
const SETTINGS_ORIGIN_PERMISSION: &str = "settings.same_origin";
const SETTINGS_ORIGIN_CONTRACT: &str = "plugin-settings";

fn settings_scope(scope_id: Uuid) -> ContributionResourceScope {
    if scope_id == domain::SYSTEM_SCOPE_ID {
        ContributionResourceScope::System
    } else {
        ContributionResourceScope::Workspace
    }
}

pub fn settings_origin_approved(
    snapshot: &PluginContributionAuthoritySnapshot,
    installation_id: Uuid,
    scope_id: Uuid,
    feature_id: &str,
) -> bool {
    snapshot.installation_id == installation_id
        && snapshot.workspace_id == scope_id
        && snapshot.authorizations.iter().any(|grant| {
            grant.installation_id == installation_id
                && grant.workspace_id == scope_id
                && grant.point_id == SETTINGS_ORIGIN_POINT
                && grant.contribution_id == feature_id
                && grant.permission == SETTINGS_ORIGIN_PERMISSION
                && grant.permission_contract_id == SETTINGS_ORIGIN_CONTRACT
                && grant.permission_contract_version == "1"
                && grant.resource_scope == settings_scope(scope_id)
                && grant.status == domain::ContributionAuthorizationStatus::Active
                && grant.revoked_at.is_none()
                && grant.revoked_by.is_none()
        })
}

#[derive(Debug, Clone)]
pub struct GrantContributionPermission {
    pub contribution_id: String,
    pub permission: String,
    pub resource_scope: ContributionResourceScope,
    pub permission_contract_id: String,
    pub permission_contract_version: String,
}
#[derive(Debug, Clone)]
pub struct RevokeContributionPermission {
    pub authorization_id: Uuid,
    pub expected_revision: i64,
}

#[derive(Debug, Clone, serde::Serialize)]
struct HostContributionPermissionRule {
    point_id: String,
    permission: String,
    permission_contract_id: &'static str,
    point_contract_version: &'static str,
    resource_scope: ContributionResourceScope,
}

/// Compiled host grant ceilings, never constructed from package permissions or extension points.
#[derive(Debug, Clone)]
pub struct HostContributionGrantPolicy {
    rules: Vec<HostContributionPermissionRule>,
}

impl HostContributionGrantPolicy {
    pub fn root_composition() -> Self {
        let mut rules = [
            "authorization",
            "admission",
            "before",
            "after",
            "failure",
            "completion",
        ]
        .into_iter()
        .map(|phase| HostContributionPermissionRule {
            point_id: format!("1flowbase.model-definitions.create.{phase}"),
            permission: format!("hook.model_definitions.create.{phase}"),
            permission_contract_id: "managed-hook",
            point_contract_version: "1",
            resource_scope: ContributionResourceScope::Workspace,
        })
        .collect::<Vec<_>>();
        for (point_id, permission) in [
            (
                extension_contracts::NOTIFICATION_POINT,
                extension_contracts::NOTIFICATION_SEND_PERMISSION,
            ),
            (
                extension_contracts::NOTIFICATION_RECEIVE_POINT,
                extension_contracts::NOTIFICATION_RECEIVE_PERMISSION,
            ),
        ] {
            rules.push(HostContributionPermissionRule {
                point_id: point_id.into(),
                permission: permission.into(),
                permission_contract_id: "notification",
                point_contract_version: extension_contracts::NOTIFICATION_CONTRACT_V1,
                resource_scope: ContributionResourceScope::Workspace,
            });
        }
        rules.push(HostContributionPermissionRule {
            point_id: extension_contracts::AUTHENTICATION_POINT.into(),
            permission: extension_contracts::AUTHENTICATION_PERMISSION.into(),
            permission_contract_id: "authentication",
            point_contract_version: extension_contracts::AUTHENTICATION_CONTRACT_V1,
            resource_scope: ContributionResourceScope::System,
        });
        rules.push(HostContributionPermissionRule {
            point_id: extension_contracts::WORKSPACE_POLICY_POINT.into(),
            permission: extension_contracts::WORKSPACE_POLICY_PERMISSION.into(),
            permission_contract_id: extension_contracts::WORKSPACE_POLICY_CONTRACT_ID,
            point_contract_version: extension_contracts::WORKSPACE_POLICY_CONTRACT_V1,
            resource_scope: ContributionResourceScope::System,
        });
        rules.push(HostContributionPermissionRule {
            point_id: extension_contracts::SHELL_SURFACE_POINT.into(),
            permission: extension_contracts::SHELL_SURFACE_MOUNT_PERMISSION.into(),
            permission_contract_id: "shell-surface",
            point_contract_version: extension_contracts::SHELL_SURFACE_CONTRACT_V1,
            resource_scope: ContributionResourceScope::System,
        });
        // Only this Boot Core-owned frontend point may delegate trusted host mounting.
        // Workspace assignment and durable authority remain enforced by their existing owners.
        rules.push(HostContributionPermissionRule {
            point_id: crate::frontend_block_catalog::FRONTEND_BLOCK_CONTRIBUTION_POINT_ID.into(),
            permission: crate::frontend_block_catalog::FRONTEND_BLOCK_TRUSTED_UI_MOUNT_PERMISSION
                .into(),
            permission_contract_id:
                crate::frontend_block_catalog::FRONTEND_BLOCK_CONTRIBUTION_CONTRACT_ID,
            point_contract_version:
                crate::frontend_block_catalog::FRONTEND_BLOCK_CONTRIBUTION_CONTRACT_VERSION,
            resource_scope: ContributionResourceScope::Workspace,
        });
        Self { rules }
    }

    pub const IDENTITY: &'static str = "1flowbase.managed-root-composition-authority/v1";

    pub fn identity(&self) -> String {
        let bytes =
            serde_json::to_vec(&self.rules).expect("compiled host authority rules serialize");
        format!(
            "{}:sha256:{:x}",
            Self::IDENTITY,
            base16ct::HexDisplay(&sha2::Sha256::digest(
                [
                    bytes.as_slice(),
                    b"canonical-interface-managed-hook/v1;managed-event-schema/v2;application-logs/v1;plugin-resource-imports/v1;http-egress/v1;plugin-ephemeral/v1;execution-gate/v1;authentication/v1;workspace-governance/v1;workspace-policy/v1;privacy-masking/v1;frontend-block-trusted-host/v1;shell-surface-ui-mount/v1"
                ]
                .concat()
            ))
        )
    }

    /// Intersects exact durable grants with the current compiled host ceiling. The caller
    /// supplies the descriptor from verified installed bytes, never from a worker message.
    pub fn effective_permissions(
        &self,
        installation: &domain::PluginInstallationRecord,
        workspace_id: Uuid,
        contribution: &plugin_framework::extension_bus::ContributionDescriptor,
        snapshot: &PluginContributionAuthoritySnapshot,
    ) -> Result<std::collections::BTreeSet<plugin_framework::extension_bus::PermissionCode>> {
        if snapshot.installation_id != installation.id || snapshot.workspace_id != workspace_id {
            return Err(ControlPlaneError::PermissionDenied(
                "contribution_authority_scope_mismatch",
            )
            .into());
        }
        let mut permissions = std::collections::BTreeSet::new();
        for authorization in &snapshot.authorizations {
            if authorization.installation_id != installation.id
                || authorization.workspace_id != workspace_id
                || authorization.contribution_id != contribution.contribution_id.as_str()
                || authorization.point_id != contribution.point_id.as_str()
                || authorization.status != domain::ContributionAuthorizationStatus::Active
            {
                continue;
            }
            let request = GrantContributionPermission {
                contribution_id: authorization.contribution_id.clone(),
                permission: authorization.permission.clone(),
                resource_scope: authorization.resource_scope.clone(),
                permission_contract_id: authorization.permission_contract_id.clone(),
                permission_contract_version: authorization.permission_contract_version.clone(),
            };
            if self.admits(installation, contribution, &request) {
                permissions.insert(plugin_framework::extension_bus::PermissionCode::new(
                    authorization.permission.clone(),
                )?);
            }
        }
        if contribution.required_permissions.is_empty()
            || !contribution.required_permissions.is_subset(&permissions)
        {
            return Err(ControlPlaneError::PermissionDenied(
                "managed_contribution_authorization_required",
            )
            .into());
        }
        Ok(permissions)
    }

    fn admits(
        &self,
        installation: &domain::PluginInstallationRecord,
        contribution: &plugin_framework::extension_bus::ContributionDescriptor,
        request: &GrantContributionPermission,
    ) -> bool {
        if contribution.point_id.as_str() == extension_contracts::SHELL_SURFACE_POINT
            && domain::managed_installation_scope(installation, domain::DEFAULT_SCOPE_ID)
                != domain::SYSTEM_SCOPE_ID
        {
            return false;
        }
        if contribution.point_id.as_str()
            == crate::frontend_block_catalog::FRONTEND_BLOCK_CONTRIBUTION_POINT_ID
            && (contribution.mode != plugin_framework::extension_bus::ContributionMode::Append
                || contribution.contributor_module_id.as_str() != installation.provider_code)
        {
            return false;
        }
        if contribution.point_id.as_str() == extension_contracts::AUTHENTICATION_POINT {
            return domain::managed_installation_scope(installation, domain::DEFAULT_SCOPE_ID)
                == domain::SYSTEM_SCOPE_ID
                && contribution.contract_version.as_str()
                    == extension_contracts::AUTHENTICATION_CONTRACT_V1
                && request.permission_contract_version == "1"
                && request.resource_scope == ContributionResourceScope::System
                && (matches!(
                    (
                        request.permission.as_str(),
                        request.permission_contract_id.as_str()
                    ),
                    (
                        extension_contracts::AUTHENTICATION_PERMISSION,
                        "authentication"
                    ) | ("network.http.request", "http-egress")
                ) || (request.permission == "ephemeral.manage"
                    && request.permission_contract_id == "plugin-ephemeral"
                    && installation
                        .metadata_json
                        .pointer("/managed_service_permissions/storage")
                        .and_then(serde_json::Value::as_str)
                        == Some("host_managed")));
        }
        let is_policy =
            contribution.point_id.as_str() == extension_contracts::WORKSPACE_POLICY_POINT;
        if is_policy || contribution.point_id.as_str() == plugin_framework::MANAGED_SERVICE_POINT {
            use extension_contracts::*;
            let is_system =
                domain::managed_installation_scope(installation, domain::DEFAULT_SCOPE_ID)
                    == domain::SYSTEM_SCOPE_ID;
            return is_system
                && contribution.contract_version.as_str() == "1"
                && request.permission_contract_version == "1"
                && match request.permission.as_str() {
                    WORKSPACE_POLICY_PERMISSION if is_policy => {
                        request.permission_contract_id == WORKSPACE_POLICY_CONTRACT_ID
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    WORKSPACE_GOVERNANCE_READ_PERMISSION
                    | WORKSPACE_GOVERNANCE_MANAGE_PERMISSION => {
                        request.permission_contract_id == WORKSPACE_GOVERNANCE_CONTRACT_ID
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    PRIVACY_SUBJECTS_READ_PERMISSION
                    | PRIVACY_POLICY_SYNC_PERMISSION
                    | PRIVACY_LOGS_READ_PERMISSION
                        if !is_policy =>
                    {
                        request.permission_contract_id == PRIVACY_MASKING_CONTRACT_ID
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    "service.execute" if !is_policy => {
                        request.permission_contract_id == "managed-service"
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    "file.read.content" if !is_policy => {
                        request.permission_contract_id == "file-read"
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    "file.import.resource" if !is_policy => {
                        request.permission_contract_id == "file-import"
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    "application.logs.read" | "application.logs.import" if !is_policy => {
                        request.permission_contract_id == "application-logs"
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    "network.http.request" if !is_policy => {
                        request.permission_contract_id == "http-egress"
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    "execution.gate" => {
                        request.permission_contract_id == "execution-gate"
                            && request.resource_scope == ContributionResourceScope::System
                    }
                    "credential.manage" | "ephemeral.manage" if !is_policy => {
                        request.permission_contract_id
                            == if request.permission == "ephemeral.manage" {
                                "plugin-ephemeral"
                            } else {
                                "plugin-credential"
                            }
                            && request.resource_scope == ContributionResourceScope::System
                            && installation
                                .metadata_json
                                .pointer("/managed_service_permissions/secrets")
                                .and_then(serde_json::Value::as_str)
                                == Some("host_managed")
                    }
                    "plugin_data.owned.read" | "plugin_data.owned.write" => {
                        request.permission_contract_id == "plugin-data"
                            && matches!(&request.resource_scope, ContributionResourceScope::OwnedCollection { collection_code }
                            if !collection_code.is_empty() && collection_code.len() <= 128 && collection_code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'))
                    }
                    _ => false,
                };
        }
        if let Some(phase) = plugin_framework::extension_bus::managed_interface_point_phase(
            contribution.point_id.as_str(),
        ) {
            return request.permission_contract_version == "1"
                && request.permission_contract_id == "managed-interface"
                && contribution.contract_version.as_str() == "1"
                && request.resource_scope == ContributionResourceScope::Workspace
                && request.permission
                    == plugin_framework::extension_bus::managed_interface_permission(phase);
        }
        // The host opens finite event/owned-data capabilities, never arbitrary RPC. Exact point
        // registration is additionally enforced by graph compilation and admission; publication
        // validates the publisher-owned registered schema under the current authority lease.
        let event_subscriber = contribution
            .required_permissions
            .iter()
            .any(|p| p.as_str() == "event.subscribe");
        if event_subscriber
            && matches!(
                request.permission.as_str(),
                "event.subscribe" | "event.publish"
            )
        {
            return request.permission_contract_id == "managed-event"
                && request.permission_contract_version == "1"
                && request.resource_scope == ContributionResourceScope::Workspace;
        }
        if request.permission == "plugin_data.owned.write"
            && (event_subscriber
                || contribution.point_id.as_str() == "1flowbase.plugin-data.owned-collection")
        {
            return request.permission_contract_id == "plugin-data"
                && request.permission_contract_version == "1"
                && matches!(&request.resource_scope, ContributionResourceScope::OwnedCollection { collection_code }
                    if !collection_code.is_empty() && collection_code.len() <= 128 && collection_code.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
        }
        request.permission_contract_version == "1"
            && self.rules.iter().any(|rule| {
                rule.point_id == contribution.point_id.as_str()
                    && rule.point_contract_version == contribution.contract_version.as_str()
                    && rule.permission == request.permission
                    && rule.permission_contract_id == request.permission_contract_id
                    && rule.resource_scope == request.resource_scope
            })
    }
}

pub struct PluginContributionAuthorityService<R> {
    repository: R,
    host_policy: HostContributionGrantPolicy,
    candidate_node_id: Option<String>,
}
impl<R> PluginContributionAuthorityService<R>
where
    R: PluginContributionAuthorityRepository + PluginRepository + RoleConsolePolicyReader,
{
    pub fn new(repository: R, host_policy: HostContributionGrantPolicy) -> Self {
        Self {
            repository,
            host_policy,
            candidate_node_id: None,
        }
    }

    pub fn with_node_id(mut self, node_id: impl Into<String>) -> Self {
        self.candidate_node_id = Some(node_id.into());
        self
    }

    pub async fn grant(
        &self,
        actor: &ActorContext,
        installation_id: Uuid,
        request: GrantContributionPermission,
    ) -> Result<PluginContributionAuthoritySnapshot> {
        let settings_origin = request.permission == SETTINGS_ORIGIN_PERMISSION;
        if settings_origin && !actor.is_root {
            return Err(
                ControlPlaneError::PermissionDenied("settings_origin_root_required").into(),
            );
        }
        self.ensure_operation(actor, CONTRIBUTION_AUTHORIZATION_GRANT)
            .await?;
        let installation = self.managed_installation(installation_id).await?;
        let scope_id =
            domain::managed_installation_scope(&installation, actor.current_workspace_id);
        let managed: plugin_framework::ManagedManifest =
            serde_json::from_value(installation.metadata_json.get("managed").cloned().ok_or(
                ControlPlaneError::InvalidInput("managed_contribution_declaration"),
            )?)?;
        if managed.module.module_id.as_str() != installation.provider_code
            || managed.module.module_version.as_str() != installation.plugin_version
        {
            return Err(
                ControlPlaneError::Conflict("managed_contribution_identity_mismatch").into(),
            );
        }
        let point_id = if settings_origin {
            if request.permission_contract_id != SETTINGS_ORIGIN_CONTRACT
                || request.permission_contract_version != "1"
                || request.resource_scope != settings_scope(scope_id)
                || installation
                    .metadata_json
                    .pointer("/managed_service/feature/feature_id")
                    .and_then(serde_json::Value::as_str)
                    != Some(request.contribution_id.as_str())
            {
                return Err(
                    ControlPlaneError::PermissionDenied("settings_origin_target_mismatch").into(),
                );
            }
            SETTINGS_ORIGIN_POINT
        } else {
            let contribution = managed
                .module
                .contributions
                .iter()
                .find(|contribution| {
                    contribution.contribution_id.as_str() == request.contribution_id
                })
                .ok_or(ControlPlaneError::NotFound("managed_contribution"))?;
            if !self
                .host_policy
                .admits(&installation, contribution, &request)
                || !contribution
                    .required_permissions
                    .iter()
                    .any(|permission| permission.as_str() == request.permission)
            {
                return Err(ControlPlaneError::PermissionDenied(
                    "contribution_permission_not_delegable",
                )
                .into());
            }
            contribution.point_id.as_str()
        };
        let event = audit_log(
            Some(actor.current_workspace_id),
            Some(actor.user_id),
            "plugin_installation",
            Some(installation_id),
            "plugin.contribution_authorization.granted",
            json!({
                "contribution_id": request.contribution_id, "point_id": point_id,
                "permission": request.permission, "resource_scope": request.resource_scope,
                "permission_contract_id": request.permission_contract_id, "permission_contract_version": request.permission_contract_version,
            }),
        );
        self.repository
            .grant_contribution_authorization(&GrantContributionAuthorizationInput {
                candidate_node_id: self.candidate_node_id.clone(),
                expected_installation_updated_at: installation.updated_at,
                installation_id,
                workspace_id: scope_id,
                contribution_id: request.contribution_id,
                point_id: point_id.to_string(),
                permission: request.permission,
                resource_scope: request.resource_scope,
                permission_contract_id: request.permission_contract_id,
                permission_contract_version: request.permission_contract_version,
                actor_user_id: actor.user_id,
                audit_log: event,
            })
            .await
    }

    pub async fn revoke(
        &self,
        actor: &ActorContext,
        installation_id: Uuid,
        request: RevokeContributionPermission,
    ) -> Result<PluginContributionAuthoritySnapshot> {
        self.ensure_operation(actor, CONTRIBUTION_AUTHORIZATION_REVOKE)
            .await?;
        let installation = self.managed_installation(installation_id).await?;
        let scope_id =
            domain::managed_installation_scope(&installation, actor.current_workspace_id);
        if request.expected_revision < 0 {
            return Err(ControlPlaneError::InvalidInput("expected_revision").into());
        }
        self.repository.revoke_contribution_authorization(&RevokeContributionAuthorizationInput {
            installation_id, workspace_id: scope_id, authorization_id: request.authorization_id,
            expected_revision: request.expected_revision, actor_user_id: actor.user_id,
            audit_log: audit_log(Some(actor.current_workspace_id), Some(actor.user_id), "plugin_installation", Some(installation_id), "plugin.contribution_authorization.revoked", json!({"authorization_id": request.authorization_id, "expected_revision": request.expected_revision})),
        }).await
    }

    pub async fn query(
        &self,
        actor: &ActorContext,
        installation_id: Uuid,
    ) -> Result<PluginContributionAuthoritySnapshot> {
        self.ensure_operation(actor, CONTRIBUTION_AUTHORIZATION_VIEW)
            .await?;
        let installation = self.managed_installation(installation_id).await?;
        let scope_id =
            domain::managed_installation_scope(&installation, actor.current_workspace_id);
        let snapshot = self
            .repository
            .query_contribution_authority(
                installation_id,
                scope_id,
                &audit_log(
                    Some(actor.current_workspace_id),
                    Some(actor.user_id),
                    "plugin_installation",
                    Some(installation_id),
                    "plugin.contribution_authorization.viewed",
                    json!({}),
                ),
            )
            .await;
        match snapshot {
            // A fresh system installation has no durable authority history yet. Root may
            // inspect its empty state; reading must not create a revision row or grant.
            Err(error)
                if actor.is_root
                    && matches!(
                        error.downcast_ref::<ControlPlaneError>(),
                        Some(ControlPlaneError::PermissionDenied(
                            "contribution_workspace_history_required"
                        ))
                    ) =>
            {
                Ok(PluginContributionAuthoritySnapshot {
                    installation_id,
                    workspace_id: scope_id,
                    revision: 0,
                    authorizations: Vec::new(),
                })
            }
            result => result,
        }
    }

    async fn ensure_operation(&self, actor: &ActorContext, operation: &str) -> Result<()> {
        if actor.is_root {
            return Ok(());
        }
        let policies = self
            .repository
            .load_role_console_policies_for_user(actor)
            .await?;
        let group = domain::ConsolePolicyGroup::settings_feature("system.extension-center")?;
        let operation = domain::ConsoleOperationId::try_from(operation)?;
        if domain::effective_console_simple_operation(&policies, &group, &operation) {
            Ok(())
        } else {
            Err(ControlPlaneError::PermissionDenied("permission_denied").into())
        }
    }

    async fn managed_installation(
        &self,
        installation_id: Uuid,
    ) -> Result<domain::PluginInstallationRecord> {
        let installation = self
            .repository
            .get_installation(installation_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("plugin_installation"))?;
        if installation.category == domain::ExtensionCategory::HostExtensions
            || installation.contract_version != "1flowbase.extension-bus/v1"
        {
            return Err(ControlPlaneError::PermissionDenied(
                "managed_contribution_installation_required",
            )
            .into());
        }
        // The repository validates exact assignment, explicit same-family candidate grant, or
        // durable history under its authority lock. A read must never manufacture history.
        Ok(installation)
    }
}
