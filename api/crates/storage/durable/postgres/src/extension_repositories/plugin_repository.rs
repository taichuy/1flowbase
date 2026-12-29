use anyhow::{bail, Result};
use async_trait::async_trait;
use control_plane_contracts::{
    ports::{
        ActivatePluginArtifactInstanceInput, ActivatePluginArtifactOutcome,
        CommitPluginFamilyUninstallInput, CommitPluginInstallationInput,
        CommitProviderVersionSwitchInput, CreatePluginAssignmentInput, CreatePluginTaskInput,
        PluginRepository, ProviderVersionSwitchOutcome, RecordPluginArtifactCleanupFailureInput,
        RecordPluginRuntimeStatusInput, RefreshPluginArtifactInstanceInput,
        UpdatePluginDesiredStateInput, UpdatePluginTaskStatusInput,
        UpsertPluginArtifactInstanceInput, UpsertPluginInstallationInput,
        UpsertPluginPackageCatalogProjectionInput,
    },
    ControlPlaneContractError as ControlPlaneError,
};
use sqlx::Row;
use uuid::Uuid;

use crate::{
    mappers::plugin_mapper::{
        PgPluginMapper, StoredPluginArtifactCleanupRow, StoredPluginArtifactInstanceRow,
        StoredPluginAssignmentRow, StoredPluginInstallationRow,
        StoredPluginPackageCatalogProjectionRow, StoredPluginTaskRow,
    },
    repositories::PgControlPlaneStore,
};

pub(crate) fn map_installation(
    row: sqlx::postgres::PgRow,
) -> Result<domain::PluginInstallationRecord> {
    PgPluginMapper::to_installation_record(StoredPluginInstallationRow {
        id: row.get("id"),
        scope_id: row.get("scope_id"),
        category: row.get("category"),
        organization: row.get("organization"),
        provider_code: row.get("provider_code"),
        plugin_id: row.get("plugin_id"),
        plugin_version: row.get("plugin_version"),
        contract_version: row.get("contract_version"),
        protocol: row.get("protocol"),
        display_name: row.get("display_name"),
        source_kind: row.get("source_kind"),
        trust_level: row.get("trust_level"),
        verification_status: row.get("verification_status"),
        desired_state: row.get("desired_state"),
        expected_checksum: row.get("expected_checksum"),
        signature_status: row.get("signature_status"),
        signature_algorithm: row.get("signature_algorithm"),
        signing_key_id: row.get("signing_key_id"),
        legacy_manifest_compatibility: row.get("legacy_manifest_compatibility"),
        metadata_json: row.get("metadata_json"),
        is_system_reserved: row.get("is_system_reserved"),
        created_by: row.get("created_by"),
        updated_by: row.get("updated_by"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
    })
}

fn map_assignment(row: sqlx::postgres::PgRow) -> Result<domain::PluginAssignmentRecord> {
    PgPluginMapper::to_assignment_record(StoredPluginAssignmentRow {
        id: row.get("id"),
        installation_id: row.get("installation_id"),
        workspace_id: row.get("workspace_id"),
        provider_code: row.get("provider_code"),
        assigned_by: row.get("assigned_by"),
        created_at: row.get("created_at"),
    })
}

pub(super) fn map_artifact_instance(
    row: sqlx::postgres::PgRow,
) -> Result<domain::PluginArtifactInstanceRecord> {
    PgPluginMapper::to_artifact_instance_record(StoredPluginArtifactInstanceRow {
        node_id: row.get("node_id"),
        installation_id: row.get("installation_id"),
        local_version: row.get("local_version"),
        local_checksum: row.get("local_checksum"),
        local_path: row.get("local_path"),
        package_path: row.get("package_path"),
        manifest_fingerprint: row.get("manifest_fingerprint"),
        artifact_status: row.get("artifact_status"),
        runtime_status: row.get("runtime_status"),
        availability_status: row.get("availability_status"),
        checked_at: row.get("checked_at"),
        last_error: row.get("last_error"),
        is_current: row.get("is_current"),
    })
}

fn map_artifact_cleanup(row: sqlx::postgres::PgRow) -> domain::PluginArtifactCleanupRecord {
    PgPluginMapper::to_artifact_cleanup_record(StoredPluginArtifactCleanupRow {
        id: row.get("id"),
        node_id: row.get("node_id"),
        provider_code: row.get("provider_code"),
        tombstone_path: row.get("tombstone_path"),
        created_at: row.get("created_at"),
        last_error: row.get("last_error"),
        last_attempt_at: row.get("last_attempt_at"),
    })
}

fn map_task(row: sqlx::postgres::PgRow) -> Result<domain::PluginTaskRecord> {
    PgPluginMapper::to_task_record(StoredPluginTaskRow {
        id: row.get("id"),
        installation_id: row.get("installation_id"),
        workspace_id: row.get("workspace_id"),
        provider_code: row.get("provider_code"),
        task_kind: row.get("task_kind"),
        status: row.get("status"),
        status_message: row.get("status_message"),
        detail_json: row.get("detail_json"),
        created_by: row.get("created_by"),
        created_at: row.get("created_at"),
        updated_at: row.get("updated_at"),
        finished_at: row.get("finished_at"),
    })
}

fn map_catalog_projection(
    row: sqlx::postgres::PgRow,
) -> Result<domain::PluginPackageCatalogProjectionRecord> {
    PgPluginMapper::to_package_catalog_projection_record(StoredPluginPackageCatalogProjectionRow {
        installation_id: row.get("installation_id"),
        package_code: row.get("package_code"),
        package_version: row.get("package_version"),
        catalog_snapshot_json: row.get("catalog_snapshot_json"),
        projection_status: row.get("projection_status"),
        last_error_message: row.get("last_error_message"),
        refreshed_at: row.get("refreshed_at"),
        updated_at: row.get("updated_at"),
    })
}

pub(crate) async fn lock_managed_desired_state_scopes(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    installation_id: Uuid,
) -> Result<()> {
    lock_managed_desired_state_scopes_many(transaction, &[installation_id]).await
}

async fn lock_managed_desired_state_scopes_many(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    installation_ids: &[Uuid],
) -> Result<()> {
    // SYSTEM_SCOPE_ID is the smallest UUID; the remaining locks follow batch authority order.
    lock_managed_dependency_scope(transaction).await?;
    lock_managed_workspaces_under_dependency_fence(transaction, installation_ids).await
}

async fn lock_managed_workspaces_under_dependency_fence(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    installation_ids: &[Uuid],
) -> Result<()> {
    let workspaces: Vec<Uuid> = sqlx::query_scalar(
        r#"
        select workspace_id from plugin_contribution_authorization_revisions
        where installation_id = any($1)
        union
        select workspace_id from plugin_assignments where installation_id = any($1)
        union
        select $2::uuid from extension_installations
        where id = any($1) and contract_version = '1flowbase.extension-bus/v1'
          and coalesce(metadata_json #>> '{managed_service,scope}' = 'system'
              or metadata_json -> 'binding_targets' = '["system"]'::jsonb, false)
        order by workspace_id asc
        "#,
    )
    .bind(installation_ids)
    .bind(domain::SYSTEM_SCOPE_ID)
    .fetch_all(&mut **transaction)
    .await?;
    for workspace in workspaces {
        crate::plugin_contribution_authority_repository::lock_managed_workspace(
            transaction,
            workspace,
        )
        .await?;
    }
    Ok(())
}

async fn write_plugin_desired_state(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &UpdatePluginDesiredStateInput,
) -> Result<domain::PluginInstallationRecord> {
    let row = sqlx::query(
        r#"
            update extension_installations
            set
                desired_state = $2,
                updated_by = $3,
                updated_at = now()
            where id = $1 and plugin_id is not null
            returning
                id,
                scope_id,
                category,
                organization,
                artifact_id as provider_code,
                plugin_id,
                artifact_version as plugin_version,
                contract_version,
                protocol,
                display_name,
                source_kind,
                trust_level,
                verification_status,
                desired_state,
                expected_checksum,
                signature_status,
                signature_algorithm,
                signing_key_id,
                receipt ->> 'legacy_manifest_compatibility' as legacy_manifest_compatibility,
                metadata_json,
                is_system_reserved,
                created_by,
                updated_by,
                created_at,
                updated_at
            "#,
    )
    .bind(input.installation_id)
    .bind(input.desired_state.as_str())
    .bind(input.actor_user_id)
    .fetch_optional(&mut **transaction)
    .await?;

    let installation = row
        .map(map_installation)
        .transpose()?
        .ok_or(ControlPlaneError::NotFound("plugin_installation"))?;
    if installation.contract_version == "1flowbase.extension-bus/v1"
        && input.desired_state == domain::PluginDesiredState::Disabled
    {
        crate::lifecycle_outbox_repository::pause_managed_installation_deliveries(
            transaction,
            input.installation_id,
            None,
            None,
            control_plane_contracts::ports::LifecycleDeliveryPauseReason::InstallationInactive,
        )
        .await?;
    }
    Ok(installation)
}

#[async_trait]
impl PluginRepository for PgControlPlaneStore {
    async fn set_plugin_resource_bindings(
        &self,
        installation_id: Uuid,
        actor_user_id: Uuid,
        expected_metadata: &serde_json::Value,
        bindings: &serde_json::Value,
    ) -> Result<()> {
        let mut tx = self.pool().begin().await?;
        lock_managed_desired_state_scopes(&mut tx, installation_id).await?;
        let changed = sqlx::query(
            "update extension_installations
                set metadata_json = jsonb_set(metadata_json, '{resource_bindings}', $4::jsonb),
                    updated_by = $2, updated_at = now()
              where id = $1 and desired_state = 'disabled' and metadata_json = $3::jsonb
                and plugin_id is not null and contract_version = '1flowbase.extension-bus/v1'",
        )
        .bind(installation_id)
        .bind(actor_user_id)
        .bind(expected_metadata)
        .bind(bindings)
        .execute(&mut *tx)
        .await?;
        if changed.rows_affected() != 1 {
            bail!(ControlPlaneError::Conflict(
                "plugin_resource_binding_changed"
            ));
        }
        tx.commit().await?;
        Ok(())
    }

    async fn apply_managed_plugin_settings_templates(&self, installation_id: Uuid) -> Result<()> {
        crate::plugin_settings_template_repository::apply_managed_at_startup(self, installation_id)
            .await
    }
    async fn apply_native_plugin_settings_templates(
        &self,
        target: &domain::NativePluginTarget,
    ) -> Result<()> {
        crate::plugin_settings_template_repository::apply_at_startup(self, target).await
    }
    async fn native_plugin_target_is_applied(
        &self,
        target: &domain::NativePluginTarget,
    ) -> Result<bool> {
        crate::plugin_settings_template_repository::is_applied(self, target).await
    }
    async fn list_native_plugin_targets(&self) -> Result<Vec<domain::NativePluginTarget>> {
        crate::native_plugin_target_repository::list(self).await
    }

    async fn reconcile_legacy_native_plugin_target(
        &self,
        installation_id: Uuid,
    ) -> Result<Option<domain::NativePluginTarget>> {
        crate::native_plugin_target_repository::reconcile_legacy(self, installation_id).await
    }

    async fn complete_native_plugin_startup(
        &self,
        target: &domain::NativePluginTarget,
        node_id: &str,
        outcome: control_plane_contracts::ports::NativePluginStartupOutcome<'_>,
    ) -> Result<()> {
        crate::native_plugin_target_repository::complete_startup(self, target, node_id, outcome)
            .await
    }

    async fn begin_plugin_installation(
        &self,
        admission: &control_plane_contracts::ports::PluginInstallationAdmission,
    ) -> Result<Box<dyn control_plane_contracts::ports::PluginInstallationLease>> {
        crate::plugin_installation_commit_repository::begin_plugin_installation(self, admission)
            .await
    }

    async fn commit_plugin_installation(
        &self,
        input: &CommitPluginInstallationInput,
    ) -> Result<domain::PluginInstallationRecord> {
        crate::plugin_installation_commit_repository::commit_plugin_installation(self, input).await
    }

    async fn upsert_installation(
        &self,
        input: &UpsertPluginInstallationInput,
    ) -> Result<domain::PluginInstallationRecord> {
        let mut transaction = self.pool().begin().await?;
        // The conflict key may resolve to a different id than the caller's proposed id.
        // Fence before reading that identity, then lock its workspaces before the SQL row lock.
        lock_managed_dependency_scope(&mut transaction).await?;
        let existing_id: Option<Uuid> =
            sqlx::query_scalar("select id from extension_installations where plugin_id=$1")
                .bind(&input.plugin_id)
                .fetch_optional(&mut *transaction)
                .await?;
        lock_managed_workspaces_under_dependency_fence(
            &mut transaction,
            &[existing_id.unwrap_or(input.installation_id)],
        )
        .await?;
        let before = managed_dependency_facts(&mut transaction).await?;
        let row = sqlx::query(
            r#"
            insert into extension_installations (
                id,
                scope_id,
                category,
                organization,
                artifact_id,
                artifact_version,
                plugin_id,
                contract_version,
                protocol,
                display_name,
                source_kind,
                trust_level,
                verification_status,
                desired_state,
                expected_checksum,
                signature_status,
                signature_algorithm,
                signing_key_id,
                metadata_json,
                is_system_reserved,
                created_by,
                updated_by
            ) values (
                $1, $2, $3, $4, $5, $6, $7, $8, $9, $10,
                $11, $12, $13, $14, $15, $16, $17, $18, $19, $20,
                $21, $22
            )
            on conflict (plugin_id) where plugin_id is not null do update
            set
                scope_id = excluded.scope_id,
                category = excluded.category,
                organization = excluded.organization,
                artifact_id = excluded.artifact_id,
                artifact_version = excluded.artifact_version,
                contract_version = excluded.contract_version,
                protocol = excluded.protocol,
                display_name = excluded.display_name,
                source_kind = excluded.source_kind,
                trust_level = excluded.trust_level,
                verification_status = excluded.verification_status,
                -- Reinstalling a stable plugin identity must preserve its durable desired state.
                desired_state = extension_installations.desired_state,
                expected_checksum = excluded.expected_checksum,
                signature_status = excluded.signature_status,
                signature_algorithm = excluded.signature_algorithm,
                signing_key_id = excluded.signing_key_id,
                receipt = extension_installations.receipt - 'legacy_manifest_compatibility',
                metadata_json = case when extension_installations.metadata_json -> 'managed' is not null
                    and extension_installations.metadata_json -> 'managed' <> 'null'::jsonb
                    then extension_installations.metadata_json else excluded.metadata_json end,
                is_system_reserved = excluded.is_system_reserved,
                updated_by = excluded.updated_by,
                updated_at = now()
            where ((
                coalesce(extension_installations.metadata_json -> 'managed', 'null'::jsonb) = 'null'::jsonb
                and coalesce(excluded.metadata_json -> 'managed', 'null'::jsonb) = 'null'::jsonb
            ) or (
                coalesce(extension_installations.metadata_json -> 'managed', 'null'::jsonb) <> 'null'::jsonb
                and coalesce(excluded.metadata_json -> 'managed', 'null'::jsonb) <> 'null'::jsonb
                and extension_installations.expected_checksum is not null
                and extension_installations.expected_checksum = excluded.expected_checksum
            ))
                and extension_installations.organization = excluded.organization
                and extension_installations.artifact_id = excluded.artifact_id
                and extension_installations.category = excluded.category
            returning
                id,
                scope_id,
                category,
                organization,
                artifact_id as provider_code,
                plugin_id,
                artifact_version as plugin_version,
                contract_version,
                protocol,
                display_name,
                source_kind,
                trust_level,
                verification_status,
                desired_state,
                expected_checksum,
                signature_status,
                signature_algorithm,
                signing_key_id,
                receipt ->> 'legacy_manifest_compatibility' as legacy_manifest_compatibility,
                metadata_json,
                is_system_reserved,
                created_by,
                updated_by,
                created_at,
                updated_at
            "#,
        )
        .bind(input.installation_id)
        .bind(domain::SYSTEM_SCOPE_ID)
        .bind(input.category.as_str())
        .bind(&input.organization)
        .bind(&input.provider_code)
        .bind(&input.plugin_version)
        .bind(&input.plugin_id)
        .bind(&input.contract_version)
        .bind(&input.protocol)
        .bind(&input.display_name)
        .bind(&input.source_kind)
        .bind(&input.trust_level)
        .bind(input.verification_status.as_str())
        .bind(input.desired_state.as_str())
        .bind(input.expected_checksum.as_deref())
        .bind(input.signature_status.as_str())
        .bind(input.signature_algorithm.as_deref())
        .bind(input.signing_key_id.as_deref())
        .bind(&input.metadata_json)
        .bind(input.is_system_reserved)
        .bind(input.actor_user_id)
        .bind(input.actor_user_id)
        .fetch_one(&mut *transaction)
        .await?;

        let installation = map_installation(row)?;
        let after = managed_dependency_facts(&mut transaction).await?;
        before.guard_write(&after, installation.id, true)?;
        transaction.commit().await?;
        Ok(installation)
    }

    async fn get_installation(
        &self,
        installation_id: Uuid,
    ) -> Result<Option<domain::PluginInstallationRecord>> {
        let row = sqlx::query(
            r#"
            select
                id,
                scope_id,
                category,
                organization,
                artifact_id as provider_code,
                plugin_id,
                artifact_version as plugin_version,
                contract_version,
                protocol,
                display_name,
                source_kind,
                trust_level,
                verification_status,
                desired_state,
                expected_checksum,
                signature_status,
                signature_algorithm,
                signing_key_id,
                receipt ->> 'legacy_manifest_compatibility' as legacy_manifest_compatibility,
                metadata_json,
                is_system_reserved,
                created_by,
                updated_by,
                created_at,
                updated_at
            from extension_installations
            where id = $1
              and plugin_id is not null
            "#,
        )
        .bind(installation_id)
        .fetch_optional(self.pool())
        .await?;

        row.map(map_installation).transpose()
    }

    async fn get_current_local_installation(
        &self,
        node_id: &str,
        family: &domain::ExtensionCatalogIdentity,
    ) -> Result<Option<domain::LocalPluginInstallationRecord>> {
        let installation_id = sqlx::query_scalar::<_, Uuid>(
            r#"
            select installation.id
            from extension_installations installation
            join extension_artifact_instances artifact
              on artifact.installation_id = installation.id
             and artifact.node_id = $1
            where installation.category = $2
              and installation.organization = $3
              and installation.artifact_id = $4
              and installation.contract_version = '1flowbase.network_egress_provider/v1'
              and installation.metadata_json ->> 'plugin_type' = 'network_egress_provider'
              and artifact.artifact_status = 'ready'
              and artifact.is_current
            "#,
        )
        .bind(node_id)
        .bind(family.category().as_str())
        .bind(family.organization())
        .bind(family.artifact_id())
        .fetch_optional(self.pool())
        .await?;
        match installation_id {
            Some(installation_id) => self.get_local_installation(node_id, installation_id).await,
            None => Ok(None),
        }
    }

    async fn list_installations(&self) -> Result<Vec<domain::PluginInstallationRecord>> {
        let rows = sqlx::query(
            r#"
            select
                id,
                scope_id,
                category,
                organization,
                artifact_id as provider_code,
                plugin_id,
                artifact_version as plugin_version,
                contract_version,
                protocol,
                display_name,
                source_kind,
                trust_level,
                verification_status,
                desired_state,
                expected_checksum,
                signature_status,
                signature_algorithm,
                signing_key_id,
                receipt ->> 'legacy_manifest_compatibility' as legacy_manifest_compatibility,
                metadata_json,
                is_system_reserved,
                created_by,
                updated_by,
                created_at,
                updated_at
            from extension_installations
            where plugin_id is not null
            order by updated_at desc, id desc
            "#,
        )
        .fetch_all(self.pool())
        .await?;

        rows.into_iter().map(map_installation).collect()
    }

    async fn upsert_plugin_package_catalog_projection(
        &self,
        input: &UpsertPluginPackageCatalogProjectionInput,
    ) -> Result<domain::PluginPackageCatalogProjectionRecord> {
        let row = sqlx::query(
            r#"
            insert into plugin_package_catalog_projection (
                installation_id,
                package_code,
                package_version,
                catalog_snapshot_json,
                projection_status,
                last_error_message,
                refreshed_at
            ) values ($1, $2, $3, $4, $5, $6, $7)
            on conflict (installation_id) do update
            set package_code = excluded.package_code,
                package_version = excluded.package_version,
                catalog_snapshot_json = excluded.catalog_snapshot_json,
                projection_status = excluded.projection_status,
                last_error_message = excluded.last_error_message,
                refreshed_at = excluded.refreshed_at,
                updated_at = now()
            returning
                installation_id,
                package_code,
                package_version,
                catalog_snapshot_json,
                projection_status,
                last_error_message,
                refreshed_at,
                updated_at
            "#,
        )
        .bind(input.installation_id)
        .bind(&input.package_code)
        .bind(&input.package_version)
        .bind(&input.catalog_snapshot_json)
        .bind(input.projection_status.as_str())
        .bind(&input.last_error_message)
        .bind(input.refreshed_at)
        .fetch_one(self.pool())
        .await?;

        map_catalog_projection(row)
    }

    async fn get_plugin_package_catalog_projection(
        &self,
        installation_id: Uuid,
    ) -> Result<Option<domain::PluginPackageCatalogProjectionRecord>> {
        let row = sqlx::query(
            r#"
            select
                installation_id,
                package_code,
                package_version,
                catalog_snapshot_json,
                projection_status,
                last_error_message,
                refreshed_at,
                updated_at
            from plugin_package_catalog_projection
            where installation_id = $1
            "#,
        )
        .bind(installation_id)
        .fetch_optional(self.pool())
        .await?;

        row.map(map_catalog_projection).transpose()
    }

    async fn list_plugin_package_catalog_projections(
        &self,
    ) -> Result<Vec<domain::PluginPackageCatalogProjectionRecord>> {
        let rows = sqlx::query(
            r#"
            select
                installation_id,
                package_code,
                package_version,
                catalog_snapshot_json,
                projection_status,
                last_error_message,
                refreshed_at,
                updated_at
            from plugin_package_catalog_projection
            order by updated_at desc, installation_id desc
            "#,
        )
        .fetch_all(self.pool())
        .await?;

        rows.into_iter().map(map_catalog_projection).collect()
    }

    async fn delete_installation(&self, installation_id: Uuid) -> Result<()> {
        let mut transaction = self.pool().begin().await?;
        lock_managed_desired_state_scopes(&mut transaction, installation_id).await?;
        managed_dependency_facts(&mut transaction)
            .await?
            .guard_removal(&[installation_id], None, None)?;
        let deleted = sqlx::query_scalar::<_, Uuid>(
            r#"
            delete from extension_installations
            where id = $1 and plugin_id is not null
            returning id
            "#,
        )
        .bind(installation_id)
        .fetch_optional(&mut *transaction)
        .await?;

        if deleted.is_some() {
            transaction.commit().await?;
            Ok(())
        } else {
            bail!(ControlPlaneError::NotFound("plugin_installation"));
        }
    }

    async fn list_pending_restart_host_extensions(
        &self,
    ) -> Result<Vec<domain::PluginInstallationRecord>> {
        let rows = sqlx::query(
            r#"
            select
                id,
                scope_id,
                category,
                organization,
                artifact_id as provider_code,
                plugin_id,
                artifact_version as plugin_version,
                contract_version,
                protocol,
                display_name,
                source_kind,
                trust_level,
                verification_status,
                desired_state,
                expected_checksum,
                signature_status,
                signature_algorithm,
                signing_key_id,
                receipt ->> 'legacy_manifest_compatibility' as legacy_manifest_compatibility,
                metadata_json,
                is_system_reserved,
                created_by,
                updated_by,
                created_at,
                updated_at
            from extension_installations
            where desired_state = 'pending_restart'
              and category = 'host-extensions'
            order by updated_at desc, id desc
            "#,
        )
        .fetch_all(self.pool())
        .await?;

        rows.into_iter().map(map_installation).collect()
    }

    async fn update_desired_state(
        &self,
        input: &UpdatePluginDesiredStateInput,
    ) -> Result<domain::PluginInstallationRecord> {
        let installation = self
            .get_installation(input.installation_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("plugin_installation"))?;
        if installation.category == domain::ExtensionCategory::HostExtensions {
            return crate::native_plugin_target_repository::update_desired_state(self, input).await;
        }
        let mut transaction = self.pool().begin().await?;
        lock_plugin_family(
            &mut transaction,
            installation.category.as_str(),
            &installation.organization,
            &installation.provider_code,
        )
        .await?;
        lock_managed_desired_state_scopes(&mut transaction, input.installation_id).await?;
        guard_managed_desired_state(&mut transaction, input.installation_id, input.desired_state)
            .await?;
        let installation = write_plugin_desired_state(&mut transaction, input).await?;
        if input.desired_state == domain::PluginDesiredState::Disabled {
            crate::privacy_masking_repository::delete_policies_for_installations_in_tx(
                &mut transaction,
                &[input.installation_id],
            )
            .await?;
        }
        transaction.commit().await?;
        if input.desired_state == domain::PluginDesiredState::Disabled {
            self.observe_privacy_installation_invalidation(input.installation_id);
        }
        Ok(installation)
    }

    async fn compare_restore_desired_state(
        &self,
        input: &control_plane_contracts::ports::CompareRestorePluginDesiredStateInput,
    ) -> Result<bool> {
        let mut transaction = self.pool().begin().await?;
        lock_managed_desired_state_scopes(&mut transaction, input.installation_id).await?;
        // A stale rollback is a no-op, not a new lifecycle request. Validate only a matching CAS.
        let matches: bool = sqlx::query_scalar("select exists(select 1 from extension_installations where id=$1 and updated_at=$2 and desired_state=$3)")
            .bind(input.installation_id).bind(input.expected_updated_at).bind(input.expected_desired_state.as_str())
            .fetch_one(&mut *transaction).await?;
        if matches {
            guard_managed_desired_state(
                &mut transaction,
                input.installation_id,
                input.restore_desired_state,
            )
            .await?;
        }
        let changed = sqlx::query("update extension_installations set desired_state=$4,updated_by=$5,updated_at=now() where id=$1 and updated_at=$2 and desired_state=$3 and category <> 'host-extensions' and contract_version <> '1flowbase.host_extension/v1'")
            .bind(input.installation_id).bind(input.expected_updated_at)
            .bind(input.expected_desired_state.as_str()).bind(input.restore_desired_state.as_str())
            .bind(input.actor_user_id).execute(&mut *transaction).await?.rows_affected() == 1;
        if changed && input.restore_desired_state == domain::PluginDesiredState::Disabled {
            crate::lifecycle_outbox_repository::pause_managed_installation_deliveries(
                &mut transaction,
                input.installation_id,
                None,
                None,
                control_plane_contracts::ports::LifecycleDeliveryPauseReason::InstallationInactive,
            )
            .await?;
        }
        transaction.commit().await?;
        Ok(changed)
    }

    async fn upsert_artifact_instance(
        &self,
        input: &UpsertPluginArtifactInstanceInput,
    ) -> Result<domain::PluginArtifactInstanceRecord> {
        self.upsert_artifact_instance_impl(input).await
    }

    async fn refresh_artifact_instance(
        &self,
        input: &RefreshPluginArtifactInstanceInput,
    ) -> Result<Option<domain::PluginArtifactInstanceRecord>> {
        self.refresh_artifact_instance_impl(input).await
    }

    async fn record_artifact_runtime_status(
        &self,
        input: &RecordPluginRuntimeStatusInput,
    ) -> Result<domain::PluginArtifactInstanceRecord> {
        self.record_artifact_runtime_status_impl(input).await
    }

    async fn try_mark_active_artifact_instance(
        &self,
        input: &ActivatePluginArtifactInstanceInput,
    ) -> Result<ActivatePluginArtifactOutcome> {
        self.try_mark_active_artifact_instance_impl(input).await
    }

    async fn select_network_egress_current(
        &self,
        node_id: &str,
        installation_id: Uuid,
    ) -> Result<Option<domain::PluginArtifactInstanceRecord>> {
        self.select_network_egress_current_impl(node_id, installation_id)
            .await
    }

    async fn commit_plugin_family_uninstall(
        &self,
        input: &CommitPluginFamilyUninstallInput,
    ) -> Result<()> {
        self.commit_plugin_family_uninstall_impl(input).await
    }

    async fn list_plugin_artifact_cleanups(
        &self,
        node_id: &str,
    ) -> Result<Vec<domain::PluginArtifactCleanupRecord>> {
        self.list_plugin_artifact_cleanups_impl(node_id).await
    }

    async fn complete_plugin_artifact_cleanup(&self, cleanup_id: Uuid) -> Result<()> {
        self.complete_plugin_artifact_cleanup_impl(cleanup_id).await
    }

    async fn record_plugin_artifact_cleanup_failure(
        &self,
        input: &RecordPluginArtifactCleanupFailureInput,
    ) -> Result<()> {
        self.record_plugin_artifact_cleanup_failure_impl(input)
            .await
    }

    async fn get_artifact_instance(
        &self,
        node_id: &str,
        installation_id: Uuid,
    ) -> Result<Option<domain::PluginArtifactInstanceRecord>> {
        let row = sqlx::query(
            r#"
            select
                node_id,
                installation_id,
                local_version,
                local_checksum,
                local_path,
                package_path,
                manifest_fingerprint,
                artifact_status,
                runtime_status,
                availability_status,
                checked_at,
                last_error,
                is_current
            from extension_artifact_instances
            where node_id = $1 and installation_id = $2
            "#,
        )
        .bind(node_id)
        .bind(installation_id)
        .fetch_optional(self.pool())
        .await?;

        row.map(map_artifact_instance).transpose()
    }

    async fn list_artifact_instances(
        &self,
        node_id: &str,
    ) -> Result<Vec<domain::PluginArtifactInstanceRecord>> {
        let rows = sqlx::query(
            r#"
            select
                node_id,
                installation_id,
                local_version,
                local_checksum,
                local_path,
                package_path,
                manifest_fingerprint,
                artifact_status,
                runtime_status,
                availability_status,
                checked_at,
                last_error,
                is_current
            from extension_artifact_instances
            join extension_installations
              on extension_installations.id = extension_artifact_instances.installation_id
            where node_id = $1
              and extension_installations.plugin_id is not null
            order by checked_at desc, installation_id desc
            "#,
        )
        .bind(node_id)
        .fetch_all(self.pool())
        .await?;

        rows.into_iter().map(map_artifact_instance).collect()
    }

    async fn create_assignment(
        &self,
        input: &CreatePluginAssignmentInput,
    ) -> Result<domain::PluginAssignmentRecord> {
        let mut transaction = self.pool().begin().await?;
        family_instances::lock_family(&mut transaction, input.installation_id).await?;
        lock_managed_dependency_scope(&mut transaction).await?;
        crate::plugin_contribution_authority_repository::lock_managed_workspace(
            &mut transaction,
            input.workspace_id,
        )
        .await?;
        version_retirement::ensure_assignment_target_assignable(&mut transaction, input).await?;
        let row = sqlx::query(
            r#"
            insert into plugin_assignments (
                id,
                installation_id,
                workspace_id,
                provider_code,
                assigned_by
            ) values ($1, $2, $3, $4, $5)
            on conflict (workspace_id, provider_code) do update
            set
                installation_id = excluded.installation_id,
                assigned_by = excluded.assigned_by
            returning
                id,
                installation_id,
                workspace_id,
                provider_code,
                assigned_by,
                created_at
            "#,
        )
        .bind(Uuid::now_v7())
        .bind(input.installation_id)
        .bind(input.workspace_id)
        .bind(&input.provider_code)
        .bind(input.actor_user_id)
        .fetch_one(&mut *transaction)
        .await?;

        let assignment = map_assignment(row)?;
        transaction.commit().await?;
        Ok(assignment)
    }

    async fn create_initial_assignment(
        &self,
        input: &CreatePluginAssignmentInput,
    ) -> Result<Option<domain::PluginAssignmentRecord>> {
        let mut transaction = self.pool().begin().await?;
        lock_managed_dependency_scope(&mut transaction).await?;
        crate::plugin_contribution_authority_repository::lock_managed_workspace(
            &mut transaction,
            input.workspace_id,
        )
        .await?;
        if version_retirement::should_skip_initial_assignment(&mut transaction, input).await? {
            return Ok(None);
        }
        let row = sqlx::query("insert into plugin_assignments (id,installation_id,workspace_id,provider_code,assigned_by) values ($1,$2,$3,$4,$5) on conflict (workspace_id,provider_code) do nothing returning id,installation_id,workspace_id,provider_code,assigned_by,created_at")
            .bind(Uuid::now_v7()).bind(input.installation_id).bind(input.workspace_id)
            .bind(&input.provider_code).bind(input.actor_user_id)
            .fetch_optional(&mut *transaction).await?;
        let assignment = row.map(map_assignment).transpose()?;
        transaction.commit().await?;
        Ok(assignment)
    }

    async fn list_active_workspace_assignments(
        &self,
    ) -> Result<Vec<domain::PluginAssignmentRecord>> {
        let rows = sqlx::query(
            "select a.id, a.installation_id, a.workspace_id, a.provider_code, a.assigned_by, a.created_at
             from plugin_assignments a join extension_installations i on i.id = a.installation_id
             where i.desired_state = 'active_requested' order by a.workspace_id, a.installation_id",
        )
        .fetch_all(self.pool())
        .await?;
        rows.into_iter().map(map_assignment).collect()
    }

    async fn list_assignments(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<domain::PluginAssignmentRecord>> {
        let rows = sqlx::query(
            r#"
            select id, installation_id, workspace_id, provider_code, assigned_by, created_at
            from plugin_assignments
            where workspace_id = $1
            order by created_at desc, id desc
            "#,
        )
        .bind(workspace_id)
        .fetch_all(self.pool())
        .await?;

        rows.into_iter().map(map_assignment).collect()
    }

    async fn retire_unreferenced_installation(
        &self,
        input: &UpdatePluginDesiredStateInput,
    ) -> Result<Option<domain::PluginInstallationRecord>> {
        self.retire_unreferenced_installation_impl(input).await
    }

    async fn rollback_unreferenced_installation(
        &self,
        input: &UpdatePluginDesiredStateInput,
    ) -> Result<Option<domain::PluginInstallationRecord>> {
        self.rollback_unreferenced_installation_impl(input).await
    }

    async fn reconcile_family_instances(
        &self,
        workspace_id: Uuid,
        installation_id: Uuid,
    ) -> Result<u64> {
        family_instances::reconcile(self, workspace_id, installation_id).await
    }

    async fn commit_provider_version_switch(
        &self,
        input: &CommitProviderVersionSwitchInput,
    ) -> Result<ProviderVersionSwitchOutcome> {
        self.commit_provider_version_switch_impl(input).await
    }

    async fn list_referenced_installation_ids(&self) -> Result<Vec<Uuid>> {
        referenced_installation_ids(self.pool(), None).await
    }

    async fn installation_has_live_references(&self, installation_id: Uuid) -> Result<bool> {
        Ok(
            !referenced_installation_ids(self.pool(), Some(installation_id))
                .await?
                .is_empty(),
        )
    }

    async fn list_assigned_installation_ids(&self) -> Result<Vec<Uuid>> {
        let rows = sqlx::query_scalar(
            "select distinct installation_id from plugin_assignments order by installation_id",
        )
        .fetch_all(self.pool())
        .await?;
        Ok(rows)
    }

    async fn create_task(&self, input: &CreatePluginTaskInput) -> Result<domain::PluginTaskRecord> {
        let row = sqlx::query(
            r#"
            insert into plugin_tasks (
                id,
                installation_id,
                workspace_id,
                scope_kind,
                scope_id,
                provider_code,
                task_kind,
                status,
                status_message,
                detail_json,
                created_by,
                updated_by
            ) values (
                $1,
                $2,
                $3,
                case when $5 in ('assign', 'unassign') then 'workspace' else 'system' end,
                case when $5 in ('assign', 'unassign') then $3 else $4 end,
                $6,
                $5,
                $7,
                $8,
                $9,
                $10,
                $10
            )
            returning
                id,
                installation_id,
                workspace_id,
                provider_code,
                task_kind,
                status,
                status_message,
                detail_json,
                created_by,
                created_at,
                updated_at,
                finished_at
            "#,
        )
        .bind(input.task_id)
        .bind(input.installation_id)
        .bind(input.workspace_id)
        .bind(domain::SYSTEM_SCOPE_ID)
        .bind(input.task_kind.as_str())
        .bind(&input.provider_code)
        .bind(input.status.as_str())
        .bind(input.status_message.as_deref())
        .bind(&input.detail_json)
        .bind(input.actor_user_id)
        .fetch_one(self.pool())
        .await?;

        map_task(row)
    }

    async fn update_task_status(
        &self,
        input: &UpdatePluginTaskStatusInput,
    ) -> Result<domain::PluginTaskRecord> {
        let row = sqlx::query(
            r#"
            update plugin_tasks
            set
                status = $2,
                status_message = $3,
                detail_json = $4,
                updated_at = now(),
                finished_at = case
                    when $2 in ('succeeded', 'failed', 'canceled', 'timed_out')
                        then coalesce(finished_at, now())
                    else null
                end
            where id = $1
            returning
                id,
                installation_id,
                workspace_id,
                provider_code,
                task_kind,
                status,
                status_message,
                detail_json,
                created_by,
                created_at,
                updated_at,
                finished_at
            "#,
        )
        .bind(input.task_id)
        .bind(input.status.as_str())
        .bind(input.status_message.as_deref())
        .bind(&input.detail_json)
        .fetch_optional(self.pool())
        .await?;

        match row {
            Some(row) => map_task(row),
            None => bail!(ControlPlaneError::NotFound("plugin_task")),
        }
    }

    async fn get_task(&self, task_id: Uuid) -> Result<Option<domain::PluginTaskRecord>> {
        let row = sqlx::query(
            r#"
            select
                id,
                installation_id,
                workspace_id,
                provider_code,
                task_kind,
                status,
                status_message,
                detail_json,
                created_by,
                created_at,
                updated_at,
                finished_at
            from plugin_tasks
            where id = $1
            "#,
        )
        .bind(task_id)
        .fetch_optional(self.pool())
        .await?;

        row.map(map_task).transpose()
    }

    async fn list_tasks(&self) -> Result<Vec<domain::PluginTaskRecord>> {
        let rows = sqlx::query(
            r#"
            select
                id,
                installation_id,
                workspace_id,
                provider_code,
                task_kind,
                status,
                status_message,
                detail_json,
                created_by,
                created_at,
                updated_at,
                finished_at
            from plugin_tasks
            order by created_at desc, id desc
            "#,
        )
        .fetch_all(self.pool())
        .await?;

        rows.into_iter().map(map_task).collect()
    }
}

#[path = "plugin_repository/artifact_lifecycle.rs"]
mod artifact_lifecycle;
#[path = "plugin_repository/family_instances.rs"]
pub(crate) mod family_instances;
#[path = "plugin_repository/locked_artifact.rs"]
mod locked_artifact;
pub(crate) use locked_artifact::verify_locked_node_artifact_on_disk;
#[path = "plugin_repository/version_retirement.rs"]
mod version_retirement;

pub(crate) use version_retirement::{
    lock_active_plugin_reference_target, lock_active_plugin_workspace_assignment,
    lock_assigned_active_plugin_reference_target, lock_plugin_family, lock_plugin_reference_target,
    referenced_installation_ids,
};

use artifact_lifecycle::guard_managed_desired_state;
pub(crate) use artifact_lifecycle::{
    lock_managed_dependency_scope, lock_node_artifact_slot, lock_node_artifact_slot_shared,
    managed_dependency_facts, validate_managed_dependency_switch,
};
