use crate::managed_authority_artifacts::{lock_node_artifacts, verify_managed_artifact};
use crate::PgControlPlaneStore;
use anyhow::Result;
use async_trait::async_trait;
use control_plane_contracts::{
    ports::{
        ContributionAuthorityLease, GrantContributionAuthorizationInput,
        ManagedArtifactVerification, ManagedInstallationSwitch, ManagedInstallationSwitchLease,
        PluginContributionAuthorityRepository, RevokeContributionAuthorizationInput,
        ValidateInstalledPluginManifest,
    },
    ControlPlaneContractError as Error,
};
use domain::{
    ContributionAuthorizationStatus, PluginContributionAuthoritySnapshot,
    PluginContributionAuthorization,
};
use extension_contracts::extension_bus::ManagedContributionSubject;
use extension_contracts::{PluginDataBinding, PluginDataRequest};
use sqlx::{Postgres, Row, Transaction};
use std::{
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
};
use uuid::Uuid;

struct PgContributionAuthorityLease {
    lifecycle_observer:
        Option<std::sync::Arc<dyn control_plane_contracts::ports::LifecycleFactObserver>>,
    privacy_masking_invalidation_observer: Option<
        std::sync::Arc<dyn control_plane_contracts::ports::PrivacyMaskingInvalidationObserver>,
    >,
    managed_operations:
        std::sync::Arc<dyn control_plane_contracts::ports::ManagedOperationLifetime>,
    transaction: Transaction<'static, Postgres>,
    snapshots: Vec<PluginContributionAuthoritySnapshot>,
    installations: BTreeMap<Uuid, domain::PluginInstallationRecord>,
    node_artifacts: BTreeMap<Uuid, domain::PluginArtifactInstanceRecord>,
}
struct PgManagedInstallationSwitchLease {
    authority: PgContributionAuthorityLease,
    workspace_id: Uuid,
    current: Uuid,
    target: Uuid,
    node_id: String,
    system_service: bool,
    validate_manifest: ValidateInstalledPluginManifest,
}
impl ManagedInstallationSwitchLease for PgManagedInstallationSwitchLease {
    fn authority(&self) -> &dyn ContributionAuthorityLease {
        &self.authority
    }
    fn release(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> {
        Box::pin(async move {
            self.authority.transaction.commit().await?;
            Ok(())
        })
    }
    fn commit_with_catalog(
        mut self: Box<Self>,
        audit_log: domain::AuditLogRecord,
        catalog: Option<control_plane_contracts::CompiledConsolePolicyCatalog>,
        compatible_notification_types: Vec<String>,
        event_catalog: Option<domain::event_center::EventCatalogSnapshot>,
    ) -> Pin<Box<dyn Future<Output = Result<u64>> + Send>> {
        Box::pin(async move {
            for id in self
                .authority
                .snapshots
                .iter()
                .map(|scope| scope.installation_id)
                .filter(|id| *id != self.current)
            {
                verify_managed_artifact(
                    &self.authority.installations,
                    &self.authority.node_artifacts,
                    id,
                    self.validate_manifest,
                )
                .await?;
            }
            let revision = self
                .authority
                .snapshots
                .iter()
                .find(|snapshot| snapshot.installation_id == self.target)
                .ok_or(Error::InvalidInput("managed_candidate_authority"))?
                .revision;
            let transaction = &mut self.authority.transaction;
            let mut migrated_instances = 0;
            if !self.system_service {
                // The workspace lease also serializes channel creation with selection changes.
                let types: Vec<String> = sqlx::query_scalar("select type_code from notification_instances where workspace_id=$1 and installation_id=$2 order by id for update")
                    .bind(self.workspace_id).bind(self.current).fetch_all(&mut **transaction).await?;
                if types
                    .iter()
                    .any(|code| !compatible_notification_types.contains(code))
                {
                    return Err(Error::Conflict("notification_type_migration_incompatible").into());
                }
                migrated_instances = sqlx::query("update notification_instances set installation_id=$3,authorization_revision=authorization_revision+1,updated_at=now() where workspace_id=$1 and installation_id=$2")
                    .bind(self.workspace_id).bind(self.current).bind(self.target).execute(&mut **transaction).await?.rows_affected();
            }
            if self.system_service {
                let target = self
                    .authority
                    .installations
                    .get(&self.target)
                    .ok_or(Error::InvalidInput("managed_candidate_installation"))?;
                if control_plane_contracts::ports::has_managed_workspace_ui(target) {
                    sqlx::query("update plugin_assignments set installation_id=$2,assigned_by=$3 where installation_id=$1")
                        .bind(self.current).bind(self.target).bind(audit_log.actor_user_id)
                        .execute(&mut **transaction).await?;
                }
            } else {
                let changed = sqlx::query("update plugin_assignments set installation_id=$3,assigned_by=$4 where workspace_id=$1 and installation_id=$2")
                    .bind(self.workspace_id).bind(self.current).bind(self.target).bind(audit_log.actor_user_id).execute(&mut **transaction).await?.rows_affected();
                if changed != 1 {
                    return Err(Error::Conflict("managed_assignment_changed").into());
                }
            }
            sqlx::query("update extension_installations set desired_state='active_requested',updated_at=now(),updated_by=$2 where id=$1")
                .bind(self.target).bind(audit_log.actor_user_id).execute(&mut **transaction).await?;
            // The system installation is the selection itself. For workspace plugins, only
            // retire the old version after the last live reference and dependency are gone.
            let retire_current = crate::plugin_repository::referenced_installation_ids(
                &mut **transaction,
                Some(self.current),
            )
            .await?
            .is_empty()
                && crate::plugin_repository::managed_dependency_facts(transaction)
                    .await?
                    .guard_removal(&[self.current], None, None)
                    .is_ok();
            if self.system_service && !retire_current {
                return Err(Error::Conflict("managed_installation_in_use").into());
            }
            if retire_current {
                sqlx::query("update extension_installations set desired_state='disabled',updated_at=now(),updated_by=$2 where id=$1")
                    .bind(self.current).bind(audit_log.actor_user_id).execute(&mut **transaction).await?;
                crate::lifecycle_outbox_repository::pause_managed_installation_deliveries(
                    transaction, self.current, None, None,
                    control_plane_contracts::ports::LifecycleDeliveryPauseReason::InstallationInactive,
                ).await?;
                if self.system_service {
                    crate::privacy_masking_repository::transfer_official_policies_for_switch_in_tx(
                        transaction,
                        self.current,
                        self.target,
                    )
                    .await?;
                }
                crate::privacy_masking_repository::delete_policies_for_installations_in_tx(
                    transaction,
                    &[self.current],
                )
                .await?;
            }
            if self.system_service {
                let installation = self
                    .authority
                    .installations
                    .get(&self.target)
                    .ok_or(Error::InvalidInput("managed_candidate_installation"))?;
                crate::plugin_settings_template_repository::apply_managed_in_transaction(
                    transaction,
                    installation,
                )
                .await?;
            }
            sqlx::query(
                r#"
                update extension_artifact_instances set
                    is_current = (installation_id = $3),
                    runtime_status = case
                        when installation_id = $3 then 'active'
                        else runtime_status
                    end,
                    availability_status = case
                        when installation_id = $3 then 'available'
                        when $4 then 'disabled'
                        else availability_status
                    end,
                    last_error = case when installation_id = $3 then null else last_error end,
                    checked_at = greatest(now(), checked_at + interval '1 microsecond')
                where node_id = $1 and installation_id in ($2, $3)
                "#,
            )
            .bind(&self.node_id)
            .bind(self.current)
            .bind(self.target)
            .bind(retire_current)
            .execute(&mut **transaction)
            .await?;
            if let Some(catalog) = catalog {
                crate::role_repository::sync_console_permission_catalog_in_transaction(
                    transaction,
                    &catalog,
                )
                .await?;
            }
            if let Some(event_catalog) = event_catalog {
                crate::event_center_repository::catalog::synchronize_in_transaction(
                    transaction,
                    &event_catalog,
                )
                .await?;
            }
            let mut audit_log = audit_log;
            audit_log.payload["migrated_instance_count"] = serde_json::json!(migrated_instances);
            append_audit(transaction, &audit_log, revision).await?;
            let privacy_observer = self
                .authority
                .privacy_masking_invalidation_observer
                .clone();
            let retired_installation = retire_current.then_some(self.current);
            self.authority.transaction.commit().await?;
            if let (Some(observer), Some(installation_id)) = (privacy_observer, retired_installation)
            {
                observer.invalidate_installation(installation_id);
            }
            Ok(migrated_instances)
        })
    }
}

impl ContributionAuthorityLease for PgContributionAuthorityLease {
    fn snapshot(&self) -> &PluginContributionAuthoritySnapshot {
        &self.snapshots[0]
    }
    fn snapshots(&self) -> &[PluginContributionAuthoritySnapshot] {
        &self.snapshots
    }
    fn installation(&self, installation_id: Uuid) -> Option<&domain::PluginInstallationRecord> {
        self.installations.get(&installation_id)
    }
    fn node_artifact(
        &self,
        installation_id: Uuid,
    ) -> Option<&domain::PluginArtifactInstanceRecord> {
        self.node_artifacts.get(&installation_id)
    }
    fn installations(&self) -> &BTreeMap<Uuid, domain::PluginInstallationRecord> {
        &self.installations
    }

    fn commit_plugin_data<'a>(
        mut self: Box<Self>,
        binding: &'a PluginDataBinding,
        request: &'a PluginDataRequest,
    ) -> extension_contracts::PluginDataFuture<'a>
    where
        Self: 'a,
    {
        Box::pin(async move {
            use crate::plugin_data_repository::{execute_request_in_transaction, storage_error};
            let result =
                execute_request_in_transaction(&mut self.transaction, binding, request).await?;
            self.transaction.commit().await.map_err(storage_error)?;
            Ok(result)
        })
    }

    fn load_communication_command_context<'a>(
        &'a mut self,
        subject: &'a ManagedContributionSubject,
        event_id: Uuid,
    ) -> Pin<
        Box<
            dyn Future<
                    Output = Result<
                        Option<
                            control_plane_contracts::ports::CommunicationCommandValidationContext,
                        >,
                    >,
                > + Send
                + 'a,
        >,
    > {
        Box::pin(async move {
            let installation_id = Uuid::parse_str(subject.installation_id().as_str())?;
            let workspace_id = Uuid::parse_str(subject.workspace_id().as_str())?;
            if !self.installations.contains_key(&installation_id)
                || !self.snapshots.iter().any(|snapshot| {
                    snapshot.installation_id == installation_id
                        && snapshot.workspace_id == workspace_id
                })
            {
                return Err(Error::PermissionDenied("command_context_authority_scope").into());
            }
            crate::communications::commands::validation_context(
                &mut self.transaction,
                subject,
                event_id,
            )
            .await
        })
    }
    fn commit_communication_command_reply(
        mut self: Box<Self>,
        input: control_plane_contracts::ports::CompleteManagedCommunicationCommand,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<control_plane_contracts::ports::CommunicationCommandRecord>>
                + Send,
        >,
    > {
        Box::pin(async move {
            let installation_id = Uuid::parse_str(input.subject.installation_id().as_str())?;
            let workspace_id = Uuid::parse_str(input.subject.workspace_id().as_str())?;
            let installation = self
                .installations
                .get(&installation_id)
                .ok_or(Error::PermissionDenied("command_installation"))?;
            let authority = self
                .snapshots
                .iter()
                .find(|snapshot| {
                    snapshot.installation_id == installation_id
                        && snapshot.workspace_id == workspace_id
                })
                .ok_or(Error::PermissionDenied("command_authority"))?;
            anyhow::ensure!(
                installation.desired_state == domain::PluginDesiredState::ActiveRequested
                    && authority.authorizations.iter().any(|grant| {
                        grant.contribution_id == input.subject.contribution_id().as_str()
                            && grant.point_id == extension_contracts::COMMUNICATION_COMMAND_POINT
                            && grant.permission == "event.subscribe"
                            && grant.permission_contract_id == "managed-event"
                            && grant.permission_contract_version == "1"
                            && grant.resource_scope == domain::ContributionResourceScope::Workspace
                            && grant.status == domain::ContributionAuthorizationStatus::Active
                    }),
                "command current subscription authority revoked"
            );
            let result =
                crate::communications::commands::complete_managed(&mut self.transaction, input)
                    .await?;
            self.transaction.commit().await?;
            Ok(result)
        })
    }
    fn commit_owned_event_effect(
        mut self: Box<Self>,
        subject: ManagedContributionSubject,
        event_id: Uuid,
        point_id: String,
        operations: Vec<extension_contracts::PluginDataOperation>,
        deadline_unix_ms: i64,
    ) -> Pin<Box<dyn Future<Output = Result<extension_contracts::PluginDataResponse>> + Send>> {
        Box::pin(async move {
            use extension_contracts::{
                PluginDataBinding, PluginDataOperation, PluginDataPermission, PluginDataRequest,
                PluginDataTarget,
            };
            let installation_id = Uuid::parse_str(subject.installation_id().as_str())?;
            let workspace_id = Uuid::parse_str(subject.workspace_id().as_str())?;
            let installation = self
                .installations
                .get(&installation_id)
                .ok_or(Error::PermissionDenied("managed_effect_installation"))?;
            let authority = self
                .snapshots
                .iter()
                .find(|snapshot| {
                    snapshot.installation_id == installation_id
                        && snapshot.workspace_id == workspace_id
                })
                .ok_or(Error::PermissionDenied("managed_effect_scope"))?;
            extension_contracts::validate_owned_event_operations(&operations)?;
            let module: extension_contracts::ModuleDescriptor =
                serde_json::from_value(installation.metadata_json["managed"]["module"].clone())?;
            let contribution = module
                .contributions
                .iter()
                .find(|entry| {
                    entry.contribution_id == *subject.contribution_id()
                        && entry.point_id.as_str() == point_id
                })
                .ok_or(Error::PermissionDenied("managed_effect_contribution"))?;
            if installation.desired_state != domain::PluginDesiredState::ActiveRequested
                || contribution.contributor_module_id.as_str() != installation.provider_code
                || !contribution
                    .required_permissions
                    .iter()
                    .any(|p| p.as_str() == "plugin_data.owned.write")
            {
                return Err(Error::PermissionDenied("managed_effect_current_identity").into());
            }
            for operation in &operations {
                let PluginDataOperation::Upsert {
                    target: PluginDataTarget::OwnedCollection { collection_code },
                    ..
                } = operation
                else {
                    return Err(Error::PermissionDenied("managed_effect_owned_collection").into());
                };
                if !authority.authorizations.iter().any(|grant| {
                    grant.contribution_id == subject.contribution_id().as_str()
                        && grant.point_id == point_id
                        && grant.permission == "plugin_data.owned.write"
                        && grant.permission_contract_id == "plugin-data"
                        && grant.permission_contract_version == "1"
                        && grant.resource_scope
                            == domain::ContributionResourceScope::OwnedCollection {
                                collection_code: collection_code.clone(),
                            }
                        && grant.status == domain::ContributionAuthorizationStatus::Active
                }) {
                    return Err(Error::PermissionDenied(
                        "managed_effect_same_contribution_write_required",
                    )
                    .into());
                }
            }
            let binding = PluginDataBinding {
                record_permissions: None,
                managed_subject: None,
                publisher_namespace: installation.organization.clone(),
                plugin_code: installation.provider_code.clone(),
                plugin_version: installation.plugin_version.clone(),
                storage_binding: "main".into(),
                workspace_id: workspace_id.to_string(),
                actor_id: None,
                // Stable host subject, deliberately independent of worker generation/artifact.
                provider_instance_id: format!(
                    "managed-event:{}:{}:{}",
                    installation_id,
                    workspace_id,
                    subject.contribution_id().as_str()
                ),
                permissions: [PluginDataPermission::Write].into_iter().collect(),
                deadline_unix_ms,
            };
            let request = PluginDataRequest {
                idempotency_key: Some(format!("managed-event/v1/{event_id}")),
                operations,
            };
            let response = crate::plugin_data_repository::execute_request_in_transaction(
                &mut self.transaction,
                &binding,
                &request,
            )
            .await?;
            self.transaction.commit().await?;
            Ok(response)
        })
    }
    fn commit_derived_lifecycle_fact(
        mut self: Box<Self>,
        input: control_plane_contracts::ports::RecordLifecycleFactInput,
        publication: control_plane_contracts::ports::FrozenLifecyclePublication,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<control_plane_contracts::ports::LifecycleOutboxRecord>>
                + Send,
        >,
    > {
        Box::pin(async move {
            let permit = self
                .managed_operations
                .admit(control_plane_contracts::ports::ManagedOwnedOperation::DerivedPublication)?;
            tokio::spawn(async move {
                let _permit = permit;
                let event_id = input.event_id;
                let result = async move {
                    let record =
                crate::lifecycle_outbox_repository::record_derived_lifecycle_fact_in_transaction_with_outcome(
                    &mut self.transaction,
                    &input,
                )
                .await;
                    let (record, inserted) = match record {
                        Ok(record) => record,
                        Err(error) => {
                            self.transaction.rollback().await?;
                            drop(publication);
                            return Err(error);
                        }
                    };
                    self.transaction.commit().await?;
                    if inserted { if let Some(observer) = &self.lifecycle_observer { observer.published(&input); } }
                    publication.committed();
                    Ok(record)
                }
                .await;
                if let Err(error) = &result {
                    tracing::warn!(%event_id,%error,"derived publication transaction owner failed");
                }
                result
            })
            .await
            .map_err(|error| anyhow::anyhow!("derived publication owner terminated: {error}"))?
        })
    }
    fn commit_resume_managed_delivery(
        mut self: Box<Self>,
        input: control_plane_contracts::ports::ResumeManagedLifecycleDelivery,
    ) -> Pin<
        Box<
            dyn Future<Output = Result<control_plane_contracts::ports::LifecycleOutboxRecord>>
                + Send,
        >,
    > {
        Box::pin(async move {
            let record =
                crate::lifecycle_outbox_repository::resume_managed_delivery_in_transaction(
                    &mut self.transaction,
                    &input,
                )
                .await?;
            self.transaction.commit().await?;
            Ok(record)
        })
    }
    fn stage_managed_settings_templates<'a>(
        &'a mut self,
        installation_ids: Vec<Uuid>,
        catalog: Option<control_plane_contracts::CompiledConsolePolicyCatalog>,
        event_catalog: Option<domain::event_center::EventCatalogSnapshot>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
        Box::pin(async move {
            for id in installation_ids.into_iter().collect::<BTreeSet<_>>() {
                let installation = self.installations.get(&id).ok_or(Error::PermissionDenied(
                    "managed_settings_installation_not_locked",
                ))?;
                if installation.desired_state != domain::PluginDesiredState::ActiveRequested
                    || domain::managed_installation_scope(installation, domain::DEFAULT_SCOPE_ID)
                        != domain::SYSTEM_SCOPE_ID
                    || !self.snapshots.iter().any(|snapshot| {
                        snapshot.installation_id == id
                            && snapshot.workspace_id == domain::SYSTEM_SCOPE_ID
                    })
                {
                    return Err(Error::PermissionDenied(
                        "managed_settings_active_system_authority_required",
                    )
                    .into());
                }
                crate::plugin_settings_template_repository::apply_managed_in_transaction(
                    &mut self.transaction,
                    installation,
                )
                .await?;
            }
            if let Some(catalog) = catalog {
                crate::role_repository::sync_console_permission_catalog_in_transaction(
                    &mut self.transaction,
                    &catalog,
                )
                .await?;
            }
            if let Some(event_catalog) = event_catalog {
                crate::event_center_repository::catalog::synchronize_in_transaction(
                    &mut self.transaction,
                    &event_catalog,
                )
                .await?;
            }
            Ok(())
        })
    }
    fn commit_managed_settings_templates(
        mut self: Box<Self>,
        installation_ids: Vec<Uuid>,
        catalog: Option<control_plane_contracts::CompiledConsolePolicyCatalog>,
        event_catalog: Option<domain::event_center::EventCatalogSnapshot>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> {
        Box::pin(async move {
            self.stage_managed_settings_templates(installation_ids, catalog, event_catalog)
                .await?;
            self.transaction.commit().await?;
            Ok(())
        })
    }
    fn release(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> {
        Box::pin(async move {
            self.transaction.commit().await?;
            Ok(())
        })
    }
}

async fn begin_locked(
    store: &PgControlPlaneStore,
    installation_id: Uuid,
    workspace_id: Uuid,
) -> Result<Transaction<'static, Postgres>> {
    let mut transaction = store.pool().begin().await?;
    lock_scope(&mut transaction, installation_id, workspace_id).await?;
    Ok(transaction)
}

pub(crate) async fn lock_managed_workspace(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('managed-workspace:' || $1::text, 0))",
    )
    .bind(workspace_id.to_string())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

async fn lock_authority_history(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
    workspace_id: Uuid,
) -> Result<()> {
    lock_managed_workspace(transaction, workspace_id).await?;
    let installation: Option<Uuid> = sqlx::query_scalar("select id from extension_installations where id=$1 and contract_version='1flowbase.extension-bus/v1' for share")
        .bind(installation_id).fetch_optional(&mut **transaction).await?;
    if installation.is_none() {
        return Err(Error::NotFound("managed_installation").into());
    }
    let assigned: bool = sqlx::query_scalar("select exists(select 1 from plugin_assignments where installation_id=$1 and workspace_id=$2)")
        .bind(installation_id).bind(workspace_id).fetch_one(&mut **transaction).await?;
    if assigned {
        lock_scope(transaction, installation_id, workspace_id).await?;
    } else {
        let revision: Option<i64> = sqlx::query_scalar("select revision from plugin_contribution_authorization_revisions where installation_id=$1 and workspace_id=$2 for update")
            .bind(installation_id).bind(workspace_id).fetch_optional(&mut **transaction).await?;
        if revision.is_none() {
            return Err(Error::PermissionDenied("contribution_workspace_history_required").into());
        }
    }
    Ok(())
}

async fn lock_candidate_grant(
    transaction: &mut Transaction<'_, Postgres>,
    input: &GrantContributionAuthorizationInput,
) -> Result<()> {
    lock_managed_workspace(transaction, input.workspace_id).await?;
    if input.workspace_id == domain::SYSTEM_SCOPE_ID {
        return lock_scope(transaction, input.installation_id, input.workspace_id).await;
    }
    let assigned: bool = sqlx::query_scalar("select exists(select 1 from plugin_assignments where installation_id=$1 and workspace_id=$2)")
        .bind(input.installation_id).bind(input.workspace_id).fetch_one(&mut **transaction).await?;
    if assigned {
        return lock_scope(transaction, input.installation_id, input.workspace_id).await;
    }
    let node_id = input
        .candidate_node_id
        .as_ref()
        .ok_or(Error::PermissionDenied("candidate_node_required"))?;
    let family: Option<Uuid> = sqlx::query_scalar("select a.id from plugin_assignments a join extension_installations assigned_installation on assigned_installation.id=a.installation_id join extension_installations candidate on candidate.id=$1 where a.workspace_id=$2 and a.provider_code=candidate.artifact_id and assigned_installation.organization=candidate.organization and assigned_installation.artifact_id=candidate.artifact_id and assigned_installation.contract_version='1flowbase.extension-bus/v1' and candidate.contract_version='1flowbase.extension-bus/v1' for share of a,assigned_installation,candidate")
        .bind(input.installation_id).bind(input.workspace_id).fetch_optional(&mut **transaction).await?;
    if family.is_none() {
        return Err(Error::PermissionDenied("candidate_workspace_family_required").into());
    }
    let artifact: Option<Uuid> = sqlx::query_scalar("select installation_id from extension_artifact_instances where installation_id=$1 and node_id=$2 and artifact_status='ready' for share")
        .bind(input.installation_id).bind(node_id).fetch_optional(&mut **transaction).await?;
    if artifact.is_none() {
        return Err(Error::PermissionDenied("candidate_node_artifact_required").into());
    }
    sqlx::query("insert into plugin_contribution_authorization_revisions (installation_id,workspace_id) values ($1,$2) on conflict do nothing")
        .bind(input.installation_id).bind(input.workspace_id).execute(&mut **transaction).await?;
    sqlx::query("select revision from plugin_contribution_authorization_revisions where installation_id=$1 and workspace_id=$2 for update")
        .bind(input.installation_id).bind(input.workspace_id).fetch_one(&mut **transaction).await?;
    Ok(())
}

#[derive(Clone, Copy)]
pub(super) enum AuthorityLockMode {
    Exclusive,
    SharedRead,
}

async fn lock_scope(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
    workspace_id: Uuid,
) -> Result<()> {
    lock_scope_for(
        transaction,
        installation_id,
        workspace_id,
        AuthorityLockMode::Exclusive,
    )
    .await
}

async fn lock_scope_for(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
    workspace_id: Uuid,
    mode: AuthorityLockMode,
) -> Result<()> {
    match mode {
        AuthorityLockMode::Exclusive => lock_managed_workspace(transaction, workspace_id).await?,
        AuthorityLockMode::SharedRead => {
            // Same key as every authority writer, but compatible with other authority observations.
            sqlx::query("select pg_advisory_xact_lock_shared(hashtextextended('managed-workspace:' || $1::text, 0))")
                .bind(workspace_id.to_string()).execute(&mut **transaction).await?;
        }
    }
    lock_scope_membership(transaction, installation_id, workspace_id).await??;
    match mode {
        AuthorityLockMode::Exclusive => {
            lock_exclusive_scope_revision(transaction, installation_id, workspace_id).await?;
        }
        AuthorityLockMode::SharedRead => {
            // Activation prepares this row. Read guards never create or upgrade it.
            let revision: Option<i64> = sqlx::query_scalar("select revision from plugin_contribution_authorization_revisions where installation_id=$1 and workspace_id=$2 for share")
                .bind(installation_id).bind(workspace_id).fetch_optional(&mut **transaction).await?;
            if revision.is_none() {
                return Err(
                    Error::PermissionDenied("authentication_authority_not_initialized").into(),
                );
            }
        }
    }
    Ok(())
}

// Lock ownership before reading the revision. Only missing ownership is represented
// by the inner error; transaction and query failures always propagate to the caller.
async fn lock_scope_membership(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
    workspace_id: Uuid,
) -> Result<std::result::Result<time::OffsetDateTime, Error>> {
    // Assignment and installation locks also prevent these ownership facts changing while
    // a host admission lease is held. Every authority writer takes locks in this order.
    let updated_at: Option<time::OffsetDateTime> = sqlx::query_scalar(
        "select updated_at from extension_installations where id=$1 and plugin_id is not null for share",
    )
    .bind(installation_id)
    .fetch_optional(&mut **transaction)
    .await?;
    let Some(updated_at) = updated_at else {
        return Ok(Err(Error::NotFound("plugin_installation")));
    };
    let assignment: Option<Uuid> = sqlx::query_scalar(
        "select id from plugin_assignments where installation_id=$1 and workspace_id=$2 for share",
    )
    .bind(installation_id)
    .bind(workspace_id)
    .fetch_optional(&mut **transaction)
    .await?;
    if workspace_id == domain::SYSTEM_SCOPE_ID {
        // Match domain::managed_installation_scope, including non-service system contributions.
        let system: bool = sqlx::query_scalar("select contract_version='1flowbase.extension-bus/v1' and coalesce(metadata_json #>> '{managed_service,scope}' = 'system' or metadata_json -> 'binding_targets' = '[\"system\"]'::jsonb, false) from extension_installations where id=$1")
            .bind(installation_id).fetch_one(&mut **transaction).await?;
        if !system {
            return Ok(Err(Error::PermissionDenied(
                "managed_system_service_required",
            )));
        }
    } else if assignment.is_none() {
        return Ok(Err(Error::PermissionDenied(
            "contribution_workspace_assignment_required",
        )));
    }
    Ok(Ok(updated_at))
}

async fn lock_exclusive_scope_revision(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
    workspace_id: Uuid,
) -> Result<i64> {
    sqlx::query("insert into plugin_contribution_authorization_revisions (installation_id,workspace_id) values ($1,$2) on conflict do nothing")
                .bind(installation_id).bind(workspace_id).execute(&mut **transaction).await?;
    Ok(sqlx::query_scalar("select revision from plugin_contribution_authorization_revisions where installation_id=$1 and workspace_id=$2 for update")
                .bind(installation_id).bind(workspace_id).fetch_one(&mut **transaction).await?)
}

impl PgControlPlaneStore {
    /// Fence a previously published member only while it still owns this scope.
    pub async fn observe_prior_managed_scope(
        &self,
        installation_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Option<(i64, time::OffsetDateTime)>> {
        let mut tx = self.pool().begin().await?;
        lock_managed_workspace(&mut tx, workspace_id).await?;
        let observed = match lock_scope_membership(&mut tx, installation_id, workspace_id).await? {
            Ok(updated_at) => Some((
                lock_exclusive_scope_revision(&mut tx, installation_id, workspace_id).await?,
                updated_at,
            )),
            Err(_) => None,
        };
        tx.commit().await?;
        Ok(observed)
    }
}

async fn snapshot(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
    workspace_id: Uuid,
    contribution_id: Option<&str>,
) -> Result<PluginContributionAuthoritySnapshot> {
    let revision = sqlx::query_scalar("select revision from plugin_contribution_authorization_revisions where installation_id=$1 and workspace_id=$2")
        .bind(installation_id).bind(workspace_id).fetch_one(&mut **transaction).await?;
    let rows = sqlx::query("select * from plugin_contribution_authorizations where installation_id=$1 and workspace_id=$2 and ($3::text is null or contribution_id=$3) order by contribution_id,permission,id")
        .bind(installation_id).bind(workspace_id).bind(contribution_id).fetch_all(&mut **transaction).await?;
    let authorizations = rows
        .into_iter()
        .map(|row| -> Result<PluginContributionAuthorization> {
            let status: String = row.try_get("status")?;
            Ok(PluginContributionAuthorization {
                id: row.try_get("id")?,
                installation_id: row.try_get("installation_id")?,
                workspace_id: row.try_get("workspace_id")?,
                contribution_id: row.try_get("contribution_id")?,
                point_id: row.try_get("point_id")?,
                permission: row.try_get("permission")?,
                resource_scope: serde_json::from_value(row.try_get("resource_scope")?)?,
                permission_contract_id: row.try_get("permission_contract_id")?,
                permission_contract_version: row.try_get("permission_contract_version")?,
                status: match status.as_str() {
                    "active" => ContributionAuthorizationStatus::Active,
                    "revoked" => ContributionAuthorizationStatus::Revoked,
                    _ => {
                        return Err(Error::InvalidInput("contribution_authorization_status").into());
                    }
                },
                granted_by: row.try_get("granted_by")?,
                revoked_by: row.try_get("revoked_by")?,
                granted_at: row.try_get("granted_at")?,
                revoked_at: row.try_get("revoked_at")?,
                revision: row.try_get("revision")?,
            })
        })
        .collect::<Result<Vec<_>>>()?;
    Ok(PluginContributionAuthoritySnapshot {
        installation_id,
        workspace_id,
        revision,
        authorizations,
    })
}

async fn next_revision(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
    workspace_id: Uuid,
) -> Result<i64> {
    Ok(sqlx::query_scalar("update plugin_contribution_authorization_revisions set revision=revision+1,updated_at=now() where installation_id=$1 and workspace_id=$2 returning revision")
        .bind(installation_id).bind(workspace_id).fetch_one(&mut **transaction).await?)
}

async fn append_audit(
    transaction: &mut Transaction<'_, Postgres>,
    event: &domain::AuditLogRecord,
    revision: i64,
) -> Result<()> {
    let mut payload = event.payload.clone();
    payload["authority_revision"] = serde_json::json!(revision);
    sqlx::query("insert into audit_logs (id,workspace_id,scope_id,actor_user_id,target_type,target_id,event_code,payload,created_by,updated_by,created_at,updated_at) values ($1,$2,$2,$3,$4,$5,$6,$7,$3,$3,$8,$8)")
        .bind(event.id).bind(event.workspace_id).bind(event.actor_user_id).bind(&event.target_type).bind(event.target_id).bind(&event.event_code).bind(&payload).bind(event.created_at)
        .execute(&mut **transaction).await?;
    Ok(())
}

async fn locked_installation(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
) -> Result<domain::PluginInstallationRecord> {
    let row = sqlx::query("select *, artifact_id as provider_code, artifact_version as plugin_version, receipt->>'legacy_manifest_compatibility' as legacy_manifest_compatibility from extension_installations where id=$1")
        .bind(installation_id).fetch_one(&mut **transaction).await?;
    crate::plugin_repository::map_installation(row)
}

/// Called only after taking the system managed-workspace fence. Provider lifecycle
/// writers use the same fence; inventory reads reuse this transaction/connection.
/// Disabled rows stay visible so dependency checks can tell missing from disabled.
async fn locked_installations(
    transaction: &mut Transaction<'_, Postgres>,
    subjects: &[Uuid],
) -> Result<BTreeMap<Uuid, domain::PluginInstallationRecord>> {
    authority_installations(transaction, subjects, false).await
}

async fn read_system_resource_installations(
    transaction: &mut Transaction<'_, Postgres>,
    installation_id: Uuid,
) -> Result<BTreeMap<Uuid, domain::PluginInstallationRecord>> {
    authority_installations(transaction, &[installation_id], true).await
}

// Authority checks need full metadata only for their subjects; other installations keep
// the dependency/resource keys they read. Keep missing keys distinct from explicit JSON
// nulls, including inside exported definitions.
async fn authority_installations(
    transaction: &mut Transaction<'_, Postgres>,
    subjects: &[Uuid],
    active_only: bool,
) -> Result<BTreeMap<Uuid, domain::PluginInstallationRecord>> {
    let rows = sqlx::query(r#"
        select id, scope_id, category, organization, artifact_id as provider_code, plugin_id,
               artifact_version as plugin_version, contract_version, protocol, display_name,
               source_kind, trust_level, verification_status, desired_state, expected_checksum,
               signature_status, signature_algorithm, signing_key_id,
               receipt->>'legacy_manifest_compatibility' as legacy_manifest_compatibility,
               is_system_reserved, created_by, updated_by, created_at, updated_at,
               case when id = any($1) then metadata_json else coalesce((
                   select jsonb_object_agg(key, value) from (values
                       ('plugin_dependencies', metadata_json->'plugin_dependencies'),
                       ('resource_imports', metadata_json->'resource_imports'),
                       ('resource_exports', metadata_json->'resource_exports'),
                       ('data_models', metadata_json->'data_models'),
                       ('binding_targets', metadata_json->'binding_targets'),
                       ('managed_service', case when jsonb_typeof(metadata_json->'managed_service') = 'object'
                           then jsonb_build_object('scope', metadata_json #> '{managed_service,scope}') end)
                   ) as projection(key, value) where value is not null
               ), '{}'::jsonb) end as metadata_json
        from extension_installations
        where plugin_id is not null
          and (id = any($1) or not $2 or desired_state = 'active_requested')
        order by id
    "#)
    .bind(subjects)
    .bind(active_only)
    .fetch_all(&mut **transaction)
    .await?;
    rows.into_iter()
        .map(|row| {
            let installation = crate::plugin_repository::map_installation(row)?;
            Ok((installation.id, installation))
        })
        .collect()
}

async fn read_resource_authority(
    store: &PgControlPlaneStore,
    installation_id: Uuid,
    workspace_id: Uuid,
    contribution_id: Option<&str>,
) -> Result<Box<dyn ContributionAuthorityLease>> {
    let mut transaction = store.pool().begin().await?;
    lock_scope_for(
        &mut transaction,
        installation_id,
        workspace_id,
        AuthorityLockMode::SharedRead,
    )
    .await?;
    let snapshot = snapshot(
        &mut transaction,
        installation_id,
        workspace_id,
        contribution_id,
    )
    .await?;
    let installations = if workspace_id == domain::SYSTEM_SCOPE_ID {
        read_system_resource_installations(&mut transaction, installation_id).await?
    } else {
        [(
            installation_id,
            locked_installation(&mut transaction, installation_id).await?,
        )]
        .into()
    };
    Ok(Box::new(PgContributionAuthorityLease {
        lifecycle_observer: store.lifecycle_observer.clone(),
        privacy_masking_invalidation_observer: store.privacy_masking_invalidation_observer.clone(),
        managed_operations: store.managed_operations.clone(),
        transaction,
        snapshots: vec![snapshot],
        installations,
        node_artifacts: BTreeMap::new(),
    }))
}

// Caller holds the managed workspace fence, also for the system scope.
async fn active_managed_installation_ids_in_scope(
    transaction: &mut Transaction<'_, Postgres>,
    workspace_id: Uuid,
) -> Result<Vec<Uuid>> {
    if workspace_id == domain::SYSTEM_SCOPE_ID {
        return Ok(sqlx::query_scalar(
            r#"
            select id from extension_installations
            where contract_version = '1flowbase.extension-bus/v1' and plugin_id is not null
              and desired_state = 'active_requested'
              and coalesce(metadata_json #>> '{managed_service,scope}' = 'system'
                           or metadata_json -> 'binding_targets' = '["system"]'::jsonb, false)
        "#,
        )
        .fetch_all(&mut **transaction)
        .await?);
    }
    Ok(sqlx::query_scalar(r#"
        select i.id from plugin_assignments a join extension_installations i on i.id = a.installation_id
        where a.workspace_id = $1 and i.contract_version = '1flowbase.extension-bus/v1'
          and i.plugin_id is not null and i.desired_state = 'active_requested'
          and not coalesce(i.metadata_json #>> '{managed_service,scope}' = 'system'
                           or i.metadata_json -> 'binding_targets' = '["system"]'::jsonb, false)
    "#).bind(workspace_id).fetch_all(&mut **transaction).await?)
}

// Acquire only after installation, assignment and revision locks. The switch owns
// the artifact slots to serialize inserts as well as updates before marking the target active.

#[async_trait]
impl PluginContributionAuthorityRepository for PgControlPlaneStore {
    async fn lock_managed_installation_switch(
        &self,
        input: &ManagedInstallationSwitch,
    ) -> Result<Box<dyn ManagedInstallationSwitchLease>> {
        let mut transaction = self.pool().begin().await?;
        crate::plugin_repository::lock_managed_dependency_scope(&mut transaction).await?;
        lock_managed_workspace(&mut transaction, input.workspace_id).await?;
        if input.workspace_id == domain::SYSTEM_SCOPE_ID {
            // Workspace writers take this scope before the installation row, including
            // notification creation, which does not take the global dependency fence.
            let assigned: Vec<Uuid> = sqlx::query_scalar("select distinct workspace_id from plugin_assignments where installation_id=$1 order by workspace_id")
                .bind(input.current_installation_id).fetch_all(&mut *transaction).await?;
            for workspace in assigned {
                lock_managed_workspace(&mut transaction, workspace).await?;
            }
        }
        let mut ids = input
            .installation_ids
            .iter()
            .copied()
            .collect::<BTreeSet<_>>();
        ids.insert(input.current_installation_id);
        ids.insert(input.target_installation_id);
        for id in &ids {
            sqlx::query("select id from extension_installations where id=$1 for update")
                .bind(id)
                .fetch_one(&mut *transaction)
                .await?;
        }
        let current = locked_installation(&mut transaction, input.current_installation_id).await?;
        let target = locked_installation(&mut transaction, input.target_installation_id).await?;
        if current.organization != target.organization
            || current.provider_code != target.provider_code
            || current.contract_version != "1flowbase.extension-bus/v1"
            || target.contract_version != current.contract_version
        {
            return Err(Error::PermissionDenied("managed_candidate_family_mismatch").into());
        }
        let system_service = domain::managed_installation_scope(&current, domain::DEFAULT_SCOPE_ID)
            == domain::SYSTEM_SCOPE_ID;
        let target_system_service =
            domain::managed_installation_scope(&target, domain::DEFAULT_SCOPE_ID)
                == domain::SYSTEM_SCOPE_ID;
        if system_service != target_system_service
            || (system_service && input.workspace_id != domain::SYSTEM_SCOPE_ID)
            || (!system_service && input.workspace_id == domain::SYSTEM_SCOPE_ID)
            || current.id == target.id
        {
            return Err(Error::PermissionDenied("managed_candidate_scope_mismatch").into());
        }
        if system_service {
            if current.desired_state != domain::PluginDesiredState::ActiveRequested
                || target.desired_state == domain::PluginDesiredState::ActiveRequested
            {
                return Err(Error::Conflict("managed_system_selection_changed").into());
            }
        } else {
            let assignment: Option<Uuid> = sqlx::query_scalar("select id from plugin_assignments where workspace_id=$1 and installation_id=$2 for update")
                .bind(input.workspace_id).bind(current.id).fetch_optional(&mut *transaction).await?;
            if assignment.is_none() {
                return Err(Error::Conflict("managed_assignment_changed").into());
            }
        }
        crate::plugin_repository::validate_managed_dependency_switch(
            &mut transaction,
            current.id,
            target.id,
            &input.node_id,
            input.workspace_id,
        )
        .await?;
        let mut active =
            active_managed_installation_ids_in_scope(&mut transaction, input.workspace_id)
                .await?
                .into_iter()
                .collect::<BTreeSet<_>>();
        active.insert(current.id);
        active.insert(target.id);
        if active != ids {
            return Err(Error::Conflict("managed_workspace_candidate_changed").into());
        }
        let mut installations = BTreeMap::new();
        let mut snapshots = Vec::new();
        for &id in &ids {
            if id == target.id {
                let revision: Option<i64> = sqlx::query_scalar("select revision from plugin_contribution_authorization_revisions where installation_id=$1 and workspace_id=$2 for update")
                    .bind(id).bind(input.workspace_id).fetch_optional(&mut *transaction).await?;
                if revision.is_none() {
                    return Err(Error::PermissionDenied(
                        "managed_candidate_authorization_required",
                    )
                    .into());
                }
            } else {
                lock_scope(&mut transaction, id, input.workspace_id).await?;
            }
            installations.insert(id, locked_installation(&mut transaction, id).await?);
            snapshots.push(snapshot(&mut transaction, id, input.workspace_id, None).await?);
        }
        if system_service {
            let subjects = installations.keys().copied().collect::<Vec<_>>();
            installations.extend(locked_installations(&mut transaction, &subjects).await?);
        }
        let ids = ids.into_iter().collect::<Vec<_>>();
        let node_artifacts = lock_node_artifacts(
            &mut transaction,
            &input.node_id,
            &ids,
            AuthorityLockMode::Exclusive,
        )
        .await?;
        if !node_artifacts.get(&target.id).is_some_and(|artifact| {
            artifact.artifact_status.is_ready()
                && artifact.local_path.is_some()
                && !domain::has_local_artifact_warning(artifact.last_error.as_deref())
        }) {
            return Err(Error::Conflict("managed_candidate_artifact_unavailable").into());
        }
        Ok(Box::new(PgManagedInstallationSwitchLease {
            authority: PgContributionAuthorityLease {
                lifecycle_observer: self.lifecycle_observer.clone(),
            privacy_masking_invalidation_observer: self
                .privacy_masking_invalidation_observer
                .clone(),
                managed_operations: self.managed_operations.clone(),
                transaction,
                snapshots,
                installations,
                node_artifacts,
            },
            workspace_id: input.workspace_id,
            current: current.id,
            target: target.id,
            node_id: input.node_id.clone(),
            system_service,
            validate_manifest: input.validate_manifest,
        }))
    }

    async fn lock_contribution_authority_batch(
        &self,
        workspaces: &[Uuid],
        scopes: &[(Uuid, Uuid)],
        verify_all_active_scopes: bool,
        node: Option<ManagedArtifactVerification<'_>>,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        let mut locked_workspaces = workspaces
            .iter()
            .copied()
            .chain(scopes.iter().map(|&(_, workspace)| workspace))
            .collect::<BTreeSet<_>>();
        if !verify_all_active_scopes && locked_workspaces.is_empty() {
            return Err(Error::InvalidInput("empty_contribution_authority_batch").into());
        }
        let includes_system_scope = locked_workspaces.contains(&domain::SYSTEM_SCOPE_ID);
        let mut transaction = self.pool().begin().await?;
        if verify_all_active_scopes {
            // Managed writers take the system fence before introducing a new scope.
            locked_workspaces.insert(domain::SYSTEM_SCOPE_ID);
            lock_managed_workspace(&mut transaction, domain::SYSTEM_SCOPE_ID).await?;
            let active_workspaces: Vec<Uuid> = sqlx::query_scalar(
                r#"
                select distinct a.workspace_id
                from plugin_assignments a
                join extension_installations i on i.id = a.installation_id
                where i.contract_version = '1flowbase.extension-bus/v1'
                  and i.plugin_id is not null and i.desired_state = 'active_requested'
                order by a.workspace_id
            "#,
            )
            .fetch_all(&mut *transaction)
            .await?;
            locked_workspaces.extend(active_workspaces);
        }
        for &workspace in &locked_workspaces {
            if !verify_all_active_scopes || workspace != domain::SYSTEM_SCOPE_ID {
                lock_managed_workspace(&mut transaction, workspace).await?;
            }
        }
        let mut all_scopes = scopes.iter().copied().collect::<BTreeSet<_>>();
        let mut active_installations = BTreeSet::new();
        for &workspace in &locked_workspaces {
            let active_ids =
                active_managed_installation_ids_in_scope(&mut transaction, workspace).await?;
            active_installations.extend(active_ids.iter().copied());
            all_scopes.extend(active_ids.into_iter().map(|id| (id, workspace)));
        }
        let mut snapshots = Vec::new();
        let mut installations = BTreeMap::new();
        for (installation_id, workspace_id) in all_scopes {
            lock_scope(&mut transaction, installation_id, workspace_id).await?;
            installations.insert(
                installation_id,
                locked_installation(&mut transaction, installation_id).await?,
            );
            snapshots.push(snapshot(&mut transaction, installation_id, workspace_id, None).await?);
        }
        let node_artifacts = if let Some(node) = node {
            let ids = installations.keys().copied().collect::<Vec<_>>();
            let artifacts = lock_node_artifacts(
                &mut transaction,
                node.node_id,
                &ids,
                AuthorityLockMode::SharedRead,
            )
            .await?;
            for id in active_installations {
                verify_managed_artifact(&installations, &artifacts, id, node.validate_manifest)
                    .await?;
            }
            artifacts
        } else {
            BTreeMap::new()
        };
        if includes_system_scope {
            let subjects = installations.keys().copied().collect::<Vec<_>>();
            installations.extend(locked_installations(&mut transaction, &subjects).await?);
        }
        Ok(Box::new(PgContributionAuthorityLease {
            lifecycle_observer: self.lifecycle_observer.clone(),
            privacy_masking_invalidation_observer: self
                .privacy_masking_invalidation_observer
                .clone(),
            managed_operations: self.managed_operations.clone(),
            transaction,
            snapshots,
            installations,
            node_artifacts,
        }))
    }

    async fn contribution_authority_workspaces(&self, installation_id: Uuid) -> Result<Vec<Uuid>> {
        Ok(sqlx::query_scalar("select workspace_id from plugin_assignments where installation_id=$1 union select '00000000-0000-0000-0000-000000000000'::uuid from extension_installations where id=$1 and contract_version='1flowbase.extension-bus/v1' and coalesce(metadata_json #>> '{managed_service,scope}' = 'system' or metadata_json -> 'binding_targets' = '[\"system\"]'::jsonb, false) order by workspace_id")
            .bind(installation_id).fetch_all(self.pool()).await?)
    }
    async fn lock_installation_contribution_authority(
        &self,
        installation_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        let mut transaction = begin_locked(self, installation_id, workspace_id).await?;
        let snapshot = snapshot(&mut transaction, installation_id, workspace_id, None).await?;
        let installations = if workspace_id == domain::SYSTEM_SCOPE_ID {
            locked_installations(&mut transaction, &[installation_id]).await?
        } else {
            [(
                installation_id,
                locked_installation(&mut transaction, installation_id).await?,
            )]
            .into()
        };
        Ok(Box::new(PgContributionAuthorityLease {
            lifecycle_observer: self.lifecycle_observer.clone(),
            privacy_masking_invalidation_observer: self
                .privacy_masking_invalidation_observer
                .clone(),
            managed_operations: self.managed_operations.clone(),
            transaction,
            snapshots: vec![snapshot],
            installations,
            node_artifacts: BTreeMap::new(),
        }))
    }

    async fn grant_contribution_authorization(
        &self,
        input: &GrantContributionAuthorizationInput,
    ) -> Result<PluginContributionAuthoritySnapshot> {
        let mut transaction = self.pool().begin().await?;
        lock_candidate_grant(&mut transaction, input).await?;
        let observed: time::OffsetDateTime =
            sqlx::query_scalar("select updated_at from extension_installations where id=$1")
                .bind(input.installation_id)
                .fetch_one(&mut *transaction)
                .await?;
        if observed != input.expected_installation_updated_at {
            return Err(Error::Conflict("contribution_installation_changed").into());
        }
        let revision =
            next_revision(&mut transaction, input.installation_id, input.workspace_id).await?;
        sqlx::query("insert into plugin_contribution_authorizations (id,installation_id,workspace_id,contribution_id,point_id,permission,resource_scope,permission_contract_id,permission_contract_version,status,granted_by,revision) values ($1,$2,$3,$4,$5,$6,$7,$8,$9,'active',$10,$11) on conflict (installation_id,workspace_id,contribution_id,point_id,permission,resource_scope,permission_contract_id,permission_contract_version) do update set status='active',granted_by=excluded.granted_by,granted_at=now(),revoked_by=null,revoked_at=null,revision=excluded.revision")
            .bind(Uuid::now_v7()).bind(input.installation_id).bind(input.workspace_id).bind(&input.contribution_id).bind(&input.point_id).bind(&input.permission).bind(serde_json::to_value(&input.resource_scope)?).bind(&input.permission_contract_id).bind(&input.permission_contract_version).bind(input.actor_user_id).bind(revision)
            .execute(&mut *transaction).await?;
        append_audit(&mut transaction, &input.audit_log, revision).await?;
        let snapshot = snapshot(
            &mut transaction,
            input.installation_id,
            input.workspace_id,
            None,
        )
        .await?;
        transaction.commit().await?;
        Ok(snapshot)
    }

    async fn revoke_contribution_authorization(
        &self,
        input: &RevokeContributionAuthorizationInput,
    ) -> Result<PluginContributionAuthoritySnapshot> {
        let mut transaction = self.pool().begin().await?;
        lock_authority_history(&mut transaction, input.installation_id, input.workspace_id).await?;
        let current: i64 = sqlx::query_scalar("select revision from plugin_contribution_authorization_revisions where installation_id=$1 and workspace_id=$2")
            .bind(input.installation_id).bind(input.workspace_id).fetch_one(&mut *transaction).await?;
        if current != input.expected_revision {
            return Err(Error::Conflict("contribution_authority_revision_conflict").into());
        }
        let revision =
            next_revision(&mut transaction, input.installation_id, input.workspace_id).await?;
        let updated = sqlx::query("update plugin_contribution_authorizations set status='revoked',revoked_by=$4,revoked_at=now(),revision=$5 where id=$1 and installation_id=$2 and workspace_id=$3 and status='active'")
            .bind(input.authorization_id).bind(input.installation_id).bind(input.workspace_id).bind(input.actor_user_id).bind(revision).execute(&mut *transaction).await?;
        if updated.rows_affected() != 1 {
            return Err(Error::NotFound("active_contribution_authorization").into());
        }
        let row = sqlx::query(
            "select contribution_id, permission from plugin_contribution_authorizations where id=$1",
        )
        .bind(input.authorization_id)
        .fetch_one(&mut *transaction)
        .await?;
        let contribution_id: String = row.try_get("contribution_id")?;
        let revoked_permission: String = row.try_get("permission")?;
        crate::lifecycle_outbox_repository::pause_managed_installation_deliveries(
            &mut transaction,
            input.installation_id,
            Some(input.workspace_id),
            Some(&contribution_id),
            control_plane_contracts::ports::LifecycleDeliveryPauseReason::AuthorityRevoked,
        )
        .await?;
        let invalidate_privacy = revoked_permission == extension_contracts::PRIVACY_POLICY_SYNC_PERMISSION;
        if invalidate_privacy {
            crate::privacy_masking_repository::delete_policies_for_installations_in_tx(
                &mut transaction,
                &[input.installation_id],
            )
            .await?;
        }
        append_audit(&mut transaction, &input.audit_log, revision).await?;
        let snapshot = snapshot(
            &mut transaction,
            input.installation_id,
            input.workspace_id,
            None,
        )
        .await?;
        transaction.commit().await?;
        if invalidate_privacy {
            self.observe_privacy_installation_invalidation(input.installation_id);
        }
        Ok(snapshot)
    }

    async fn query_contribution_authority(
        &self,
        installation_id: Uuid,
        workspace_id: Uuid,
        audit_log: &domain::AuditLogRecord,
    ) -> Result<PluginContributionAuthoritySnapshot> {
        let mut transaction = self.pool().begin().await?;
        lock_authority_history(&mut transaction, installation_id, workspace_id).await?;
        let snapshot = snapshot(&mut transaction, installation_id, workspace_id, None).await?;
        append_audit(&mut transaction, audit_log, snapshot.revision).await?;
        transaction.commit().await?;
        Ok(snapshot)
    }

    async fn lock_contribution_execution_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        let installation_id = Uuid::parse_str(subject.installation_id().as_str())?;
        let workspace_id = Uuid::parse_str(subject.workspace_id().as_str())?;
        let mut transaction = self.pool().begin().await?;
        lock_scope_for(
            &mut transaction,
            installation_id,
            workspace_id,
            AuthorityLockMode::SharedRead,
        )
        .await?;
        let snapshot = snapshot(
            &mut transaction,
            installation_id,
            workspace_id,
            Some(subject.contribution_id().as_str()),
        )
        .await?;
        let installation = locked_installation(&mut transaction, installation_id).await?;
        Ok(Box::new(PgContributionAuthorityLease {
            lifecycle_observer: self.lifecycle_observer.clone(),
            privacy_masking_invalidation_observer: self
                .privacy_masking_invalidation_observer
                .clone(),
            managed_operations: self.managed_operations.clone(),
            transaction,
            snapshots: vec![snapshot],
            installations: [(installation_id, installation)].into(),
            node_artifacts: BTreeMap::new(),
        }))
    }

    async fn lock_managed_callback_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        read_resource_authority(
            self,
            Uuid::parse_str(subject.installation_id().as_str())?,
            Uuid::parse_str(subject.workspace_id().as_str())?,
            Some(subject.contribution_id().as_str()),
        )
        .await
    }

    async fn lock_installation_resource_authority(
        &self,
        installation_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        read_resource_authority(self, installation_id, workspace_id, None).await
    }

    async fn lock_authentication_http_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        read_resource_authority(
            self,
            Uuid::parse_str(subject.installation_id().as_str())?,
            Uuid::parse_str(subject.workspace_id().as_str())?,
            Some(subject.contribution_id().as_str()),
        )
        .await
    }

    async fn lock_contribution_authority(
        &self,
        subject: &ManagedContributionSubject,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        let installation_id = Uuid::parse_str(subject.installation_id().as_str())?;
        let workspace_id = Uuid::parse_str(subject.workspace_id().as_str())?;
        let mut transaction = begin_locked(self, installation_id, workspace_id).await?;
        let snapshot = snapshot(
            &mut transaction,
            installation_id,
            workspace_id,
            Some(subject.contribution_id().as_str()),
        )
        .await?;
        let installations = if workspace_id == domain::SYSTEM_SCOPE_ID {
            locked_installations(&mut transaction, &[installation_id]).await?
        } else {
            [(
                installation_id,
                locked_installation(&mut transaction, installation_id).await?,
            )]
            .into()
        };
        Ok(Box::new(PgContributionAuthorityLease {
            lifecycle_observer: self.lifecycle_observer.clone(),
            privacy_masking_invalidation_observer: self
                .privacy_masking_invalidation_observer
                .clone(),
            managed_operations: self.managed_operations.clone(),
            transaction,
            snapshots: vec![snapshot],
            installations,
            node_artifacts: BTreeMap::new(),
        }))
    }
}

#[cfg(test)]
#[path = "plugin_contribution_authority_repository/_tests/lease.rs"]
mod lease_tests;
