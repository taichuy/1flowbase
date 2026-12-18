use super::*;

impl ManagedInstallationSwitchLease for PgManagedInstallationSwitchLease {
    fn stage_runtime_partition<'a>(
        &'a mut self,
        node_id: &'a str,
        admitted: &'a BTreeSet<Uuid>,
        quarantined: &'a BTreeMap<Uuid, domain::PluginFaultDiagnosis>,
    ) -> Pin<Box<dyn Future<Output = Result<()>> + Send + 'a>> {
        self.authority
            .stage_runtime_partition(node_id, admitted, quarantined)
    }
    fn authority(&self) -> &dyn ContributionAuthorityLease {
        &self.authority
    }
    fn release(self: Box<Self>) -> Pin<Box<dyn Future<Output = Result<()>> + Send>> {
        Box::pin(async move {
            self.authority.transaction.rollback().await?;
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
                .filter(|id| {
                    *id != self.current && !self.authority.quarantined_installations.contains(id)
                })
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
                migrated_instances += family_instances::adopt_channels(
                    transaction,
                    self.workspace_id,
                    self.target,
                    &self.family,
                    Some(self.current),
                )
                .await?;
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
                    crate::privacy_masking_repository::transfer_policies_for_switch_in_tx(
                        transaction,
                        self.current,
                        self.target,
                        &self.authority.snapshots,
                    )
                    .await?;
                } else {
                    crate::privacy_masking_repository::delete_policies_for_installations_in_tx(
                        transaction,
                        &[self.current],
                    )
                    .await?;
                }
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
            let privacy_observer = self.authority.privacy_masking_invalidation_observer.clone();
            let retired_installation = retire_current.then_some(self.current);
            self.authority.transaction.commit().await?;
            if let (Some(observer), Some(installation_id)) =
                (privacy_observer, retired_installation)
            {
                observer.invalidate_installation(installation_id);
            }
            Ok(migrated_instances)
        })
    }
}
