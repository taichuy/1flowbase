use anyhow::Result;
use async_trait::async_trait;
use domain::{AuditLogRecord, ContributionResourceScope, PluginContributionAuthoritySnapshot};
use extension_contracts::extension_bus::ManagedContributionSubject;
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
};
use uuid::Uuid;

pub struct GrantContributionAuthorizationInput {
    /// Host-injected node; required only for explicit same-family candidate authorization.
    pub candidate_node_id: Option<String>,
    pub expected_installation_updated_at: time::OffsetDateTime,
    pub installation_id: Uuid,
    pub workspace_id: Uuid,
    pub contribution_id: String,
    pub point_id: String,
    pub permission: String,
    pub resource_scope: ContributionResourceScope,
    pub permission_contract_id: String,
    pub permission_contract_version: String,
    pub actor_user_id: Uuid,
    pub audit_log: AuditLogRecord,
}

pub struct RevokeContributionAuthorizationInput {
    pub installation_id: Uuid,
    pub workspace_id: Uuid,
    pub authorization_id: Uuid,
    pub expected_revision: i64,
    pub actor_user_id: Uuid,
    pub audit_log: AuditLogRecord,
}

/// Node-local publication must validate the installed package under the node slot lock.
pub struct ManagedArtifactVerification<'a> {
    pub node_id: &'a str,
    pub validate_manifest: super::plugin::ValidateInstalledPluginManifest,
}

pub struct ManagedInstallationSwitch {
    /// Frozen out of this node's candidate, but still members of the fenced inventory.
    /// The source may be quarantined; the target may not.
    pub quarantined_installations: std::collections::BTreeSet<Uuid>,
    pub validate_manifest: super::plugin::ValidateInstalledPluginManifest,
    pub workspace_id: Uuid,
    pub current_installation_id: Uuid,
    pub target_installation_id: Uuid,
    pub node_id: String,
    /// Expected candidate inventory. Quarantined IDs, source and target are unioned into it.
    pub installation_ids: Vec<Uuid>,
}

pub trait ManagedInstallationSwitchLease: Send {
    /// Stage sibling outcomes; commit_with_catalog selects and activates the admitted target.
    fn stage_runtime_partition<'a>(
        &'a mut self,
        _node_id: &'a str,
        _admitted: &'a BTreeSet<Uuid>,
        _quarantined: &'a BTreeMap<Uuid, domain::PluginFaultDiagnosis>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async {
            anyhow::bail!("runtime partition staging requires a node publication lease")
        })
    }
    fn authority(&self) -> &dyn ContributionAuthorityLease;
    fn commit(
        self: Box<Self>,
        audit_log: AuditLogRecord,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> {
        let commit = self.commit_with_catalog(audit_log, None, Vec::new(), None);
        Box::pin(async move { commit.await.map(|_| ()) })
    }
    /// Atomically migrate channels accepted by the business owner, select the version and
    /// publish permissions and event definitions. Reject channels outside the compatible type set.
    /// Returns the number of migrated notification instances.
    fn commit_with_catalog(
        self: Box<Self>,
        audit_log: AuditLogRecord,
        catalog: Option<crate::CompiledConsolePolicyCatalog>,
        compatible_notification_types: Vec<String>,
        event_catalog: Option<domain::event_center::EventCatalogSnapshot>,
    ) -> Pin<Box<dyn Future<Output = Result<u64>> + Send>>;
    fn release(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<()>> + Send>>;
}

/// Holds the same serialization lock as grant/revoke until release or drop. The caller must
/// keep this lease through actual admission (or execution when no separate admission exists).
/// Reading snapshot().revision and releasing before asynchronous admission is not sufficient.
/// A lease carries current facts, not an automatic permission decision.
pub trait ContributionAuthorityLease: Send {
    /// Stage the complete fenced node partition in this transaction, without publishing it.
    fn stage_runtime_partition<'a>(
        &'a mut self,
        _node_id: &'a str,
        _admitted: &'a BTreeSet<Uuid>,
        _quarantined: &'a BTreeMap<Uuid, domain::PluginFaultDiagnosis>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async {
            anyhow::bail!("runtime partition staging requires a node publication lease")
        })
    }
    fn snapshot(&self) -> &PluginContributionAuthoritySnapshot;
    fn snapshots(&self) -> &[PluginContributionAuthoritySnapshot];
    fn installation(&self, installation_id: Uuid) -> Option<&domain::PluginInstallationRecord>;
    /// Node-local artifact observed under the publication lease, if requested.
    fn node_artifact(&self, _: Uuid) -> Option<&domain::PluginArtifactInstanceRecord> {
        None
    }
    /// Current facts read on this lease's connection. System-workspace leases include the
    /// provider inventory under the system fence; workspace leases retain their scoped facts.
    /// Consumer grants remain in snapshot(); provider facts never confer consumer authority.
    fn installations(&self) -> &std::collections::BTreeMap<Uuid, domain::PluginInstallationRecord>;

    /// Execute Host-validated plugin data against this lease's transaction. Authority
    /// remains fenced until the data and any receipt commit together. No second pool checkout.
    fn commit_plugin_data<'a>(
        self: Box<Self>,
        binding: &'a extension_contracts::PluginDataBinding,
        request: &'a extension_contracts::PluginDataRequest,
    ) -> extension_contracts::PluginDataFuture<'a>
    where
        Self: 'a;

    /// Reuse this lease's connection. Hold shared channel/binding locks until release/commit;
    /// callers must not borrow another repository connection while the authority lease is held.
    fn load_communication_command_context<'a>(
        &'a mut self,
        subject: &'a ManagedContributionSubject,
        event_id: Uuid,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<Option<super::CommunicationCommandValidationContext>>>
                + Send
                + 'a,
        >,
    >;
    /// Commit a typed command reply and its receipt under the current authority lock.
    fn commit_communication_command_reply(
        self: Box<Self>,
        input: super::CompleteManagedCommunicationCommand,
    ) -> Pin<Box<dyn Future<Output = Result<super::CommunicationCommandRecord>> + Send>>;
    /// Commit the typed owned subscriber effect and its receipt under the current authority lock.
    fn commit_owned_event_effect(
        self: Box<Self>,
        subject: ManagedContributionSubject,
        event_id: Uuid,
        point_id: String,
        operations: Vec<extension_contracts::PluginDataOperation>,
        deadline_unix_ms: i64,
    ) -> Pin<Box<dyn Future<Output = Result<extension_contracts::PluginDataResponse>> + Send>>;
    /// Commit a validated derived fact using the connection already owned by this lease.
    fn commit_derived_lifecycle_fact(
        self: Box<Self>,
        input: super::RecordLifecycleFactInput,
        publication: super::FrozenLifecyclePublication,
    ) -> Pin<Box<dyn Future<Output = Result<super::LifecycleOutboxRecord>> + Send>>;
    fn commit_resume_managed_delivery(
        self: Box<Self>,
        input: super::ResumeManagedLifecycleDelivery,
    ) -> Pin<Box<dyn Future<Output = Result<super::LifecycleOutboxRecord>> + Send>>;
    /// Apply settings defaults for the locked, enabled system installations and commit this
    /// authority lease atomically, including optional permission and event catalogs. An empty list skips
    /// template application; any failure rolls back defaults and grants.
    fn stage_managed_settings_templates<'a>(
        &'a mut self,
        installation_ids: Vec<Uuid>,
        catalog: Option<crate::CompiledConsolePolicyCatalog>,
        event_catalog: Option<domain::event_center::EventCatalogSnapshot>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>>;
    fn commit_managed_settings_templates(
        self: Box<Self>,
        installation_ids: Vec<Uuid>,
        catalog: Option<crate::CompiledConsolePolicyCatalog>,
        event_catalog: Option<domain::event_center::EventCatalogSnapshot>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send>>;
    fn release(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<()>> + Send>>;
}

#[async_trait]
pub trait PluginContributionAuthorityRepository: Send + Sync {
    async fn lock_managed_installation_switch(
        &self,
        input: &ManagedInstallationSwitch,
    ) -> Result<Box<dyn ManagedInstallationSwitchLease>>;
    /// Lock the union of explicit workspaces and expected scopes, then include all live
    /// active managed members. A global check also fences scopes not known to the caller.
    /// Quarantine skips executable verification only, never membership, revision, or slot locks.
    /// Compare *all* returned scope and node facts with preparation before publication.
    async fn lock_contribution_authority_batch(
        &self,
        workspaces: &[Uuid],
        scopes: &[(Uuid, Uuid)],
        quarantined_installations: &std::collections::BTreeSet<Uuid>,
        verify_all_active_scopes: bool,
        node: Option<ManagedArtifactVerification<'_>>,
    ) -> Result<Box<dyn ContributionAuthorityLease>>;
    async fn contribution_authority_workspaces(&self, installation_id: Uuid) -> Result<Vec<Uuid>>;
    /// One lock per installation/workspace provides all contribution facts without self-deadlock.
    async fn lock_installation_contribution_authority(
        &self,
        installation_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Box<dyn ContributionAuthorityLease>>;
    async fn grant_contribution_authorization(
        &self,
        input: &GrantContributionAuthorizationInput,
    ) -> Result<PluginContributionAuthoritySnapshot>;
    async fn revoke_contribution_authorization(
        &self,
        input: &RevokeContributionAuthorizationInput,
    ) -> Result<PluginContributionAuthoritySnapshot>;
    async fn query_contribution_authority(
        &self,
        installation_id: Uuid,
        workspace_id: Uuid,
        audit_log: &AuditLogRecord,
    ) -> Result<PluginContributionAuthoritySnapshot>;
    async fn lock_contribution_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>>;
    /// Read-only admission for one frozen contribution, fenced against grant, revoke,
    /// and lifecycle changes. Does not require the provider installation inventory.
    async fn lock_contribution_execution_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        self.lock_contribution_authority(subject).await
    }
    /// Resource callbacks inspect authority, but do not mutate its grants or selection.
    /// Readers may overlap; grant/revoke/lifecycle writers must wait for every lease.
    /// Keep this guard through the actual data/credential operation, including writes.
    async fn lock_managed_callback_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        self.lock_contribution_authority(subject).await
    }
    /// Same read fence for Host-owned record existence and live-provider observations.
    async fn lock_installation_resource_authority(
        &self,
        installation_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        self.lock_installation_contribution_authority(installation_id, workspace_id)
            .await
    }
    /// Read-only authority guard for authentication HTTP exchanges. Concurrent reads may
    /// overlap; authority writers must wait until every guard is released or dropped.
    /// Consumers only inspect facts and release this guard; they must not commit effects.
    /// Stores without shared guards retain the existing exclusive safety boundary.
    async fn lock_authentication_http_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        self.lock_contribution_authority(subject).await
    }
}
