use super::snapshot_preparation::admission::{inventory, Partition};
use super::*;
use control_plane_contracts::ports::ManagedInstallationSwitch;

impl ManagedExtensionComposition {
    /// The owned operation completes publication even if its protocol waiter is dropped.
    pub(crate) async fn switch_installation(
        self: &Arc<Self>,
        workspace_id: Uuid,
        current: Uuid,
        target: Uuid,
        audit: domain::AuditLogRecord,
        task: domain::PluginTaskRecord,
    ) -> Result<domain::PluginTaskRecord> {
        let permit = self
            .operations
            .admit(control_plane_contracts::ports::ManagedOwnedOperation::Candidate)?;
        let owner = self.clone();
        tokio::spawn(async move {
            let _permit = permit;
            let result = owner.switch_candidate(workspace_id, current, target, audit).await;
            let mut detail = task.detail_json.clone();
            detail["migrated_instance_count"] = serde_json::json!(result.as_ref().copied().unwrap_or(0));
            let finalized = owner.store.update_task_status(&control_plane_contracts::ports::UpdatePluginTaskStatusInput {
                task_id: task.id,
                status: if result.is_ok() { domain::PluginTaskStatus::Succeeded } else { domain::PluginTaskStatus::Failed },
                status_message: Some(match &result { Ok(_) => "switched".into(), Err(error) => error.to_string() }),
                detail_json: detail,
            }).await;
            if let Err(error) = &finalized {
                tracing::error!(task_id = %task.id, error = %error, "managed switch task finalization failed");
            }
            if let Err(error) = &result {
                tracing::warn!(task_id = %task.id, error = %error, "managed switch failed");
            }
            result?;
            finalized

        })
        .await
        .context("managed switch owner terminated")?
    }

    async fn switch_candidate(
        &self,
        workspace_id: Uuid,
        current: Uuid,
        target: Uuid,
        audit: domain::AuditLogRecord,
    ) -> Result<u64> {
        let started = std::time::Instant::now();
        let _assembly = self.assembly.lock().await;
        let old = self.snapshot(workspace_id).await;
        let previous = self.snapshots.lock().await.clone();
        let owned = previous
            .current
            .values()
            .chain(previous.retained.values().flatten())
            .flat_map(|s| s.bindings.values().map(|b| b.handle.clone()))
            .collect::<Vec<_>>();
        drop(previous);
        let rows = self.scope_inventory(workspace_id).await?;
        let mut input = ManagedInstallationSwitch {
            workspace_id,
            current_installation_id: current,
            target_installation_id: target,
            installation_ids: rows.iter().map(|(i, _)| i.id).collect(),
            quarantined_installations: Default::default(),
            validate_manifest:
                control_plane::plugin_management::validate_installed_managed_manifest,
            node_id: self.node_id.clone(),
        };
        let lease = self.store.lock_managed_installation_switch(&input).await?;
        let rows = inventory(lease.authority())?;
        lease.release().await?;
        let mut handles = Vec::new();
        let switched = async {
            let mut partition = Partition::default();
            let mut lower = self.host_layer()?;
            if workspace_id != domain::SYSTEM_SCOPE_ID {
                self.add_published_system(&mut lower).await?;
            }
            let packages = self
                .resolve_scope(
                    (workspace_id, rows),
                    Some(current),
                    &mut lower,
                    &mut partition,
                    &owned,
                    &mut handles,
                )
                .await?;
            if let Some(f) = partition.faults.get(&(target, workspace_id)) {
                bail!("{}", f.encode_last_error());
            }
            anyhow::ensure!(
                packages.iter().any(|p| p.installation.id == target),
                "managed target not admitted"
            );
            let (admitted_ids, quarantined_map) = partition.node_outcomes();
            input.quarantined_installations = quarantined_map.keys().copied().collect();
            let expected = &partition.expected;
            let resolved = std::time::Instant::now();
            let contributions = if self.publisher()?.is_some() {
                self.candidate_console_contributions(
                    (workspace_id == domain::SYSTEM_SCOPE_ID).then_some(packages.as_slice()),
                )
                .await?
            } else {
                Default::default()
            };
            let interface_module = self
                .publisher()?
                .map(|publisher| publisher.interface_module(&contributions.services))
                .transpose()?;

            let candidate = self
                .prepare_snapshot(
                    workspace_id,
                    &packages,
                    interface_module.as_ref(),
                    &partition,
                    &lower,
                )
                .await?;
            let mut generation_snapshots = self.current_snapshots().await;
            generation_snapshots.insert(workspace_id, candidate.clone());
            let prepared_host = self
                .prepare_host_generation(contributions, generation_snapshots)
                .await?;
            let prepared = std::time::Instant::now();
            let event_catalog = prepared_host
                .as_ref()
                .map(|(_, prepared)| prepared.event_catalog.clone());
            let permission_catalog = prepared_host
                .as_ref()
                .map(|(_, prepared)| prepared.permission_catalog.clone());
            let mut lease = self.store.lock_managed_installation_switch(&input).await?;
            Self::validate_candidate(expected, lease.authority())?;
            let selected = lease
                .authority()
                .snapshots()
                .iter()
                .filter(|s| s.installation_id != current)
                .map(|s| (s.installation_id, s.workspace_id))
                .collect();
            partition.check_partition(&selected)?;

            for id in input
                .quarantined_installations
                .iter()
                .copied()
                .chain([current])
            {
                partition.check_slot(id, lease.authority())?;
            }
            Self::validate_loaded_artifacts(&packages, lease.authority())?;
            Self::validate_package_files(&packages).await?;
            let validated = std::time::Instant::now();
            let compatible_types =
                control_plane::notifications::compatible_notification_migration_types(
                    &lease
                        .authority()
                        .installation(current)
                        .context("managed current missing")?
                        .metadata_json,
                    &lease
                        .authority()
                        .installation(target)
                        .context("managed target missing")?
                        .metadata_json,
                )?;
            lease
                .stage_runtime_partition(&self.node_id, &admitted_ids, &quarantined_map)
                .await?;
            let mut visible = self.snapshots.lock().await;
            // All fallible compilation and activation precedes this durable commit.
            // The owned task cannot be cancelled by a dropped request while committing.
            let migrated = lease
                .commit_with_catalog(audit, permission_catalog, compatible_types, event_catalog)
                .await?;
            if let Some(old) = old {
                let retained = visible
                    .retained
                    .entry(old.graph.fingerprint().as_str().into())
                    .or_default();
                if !retained.iter().any(|s| s.same_execution_snapshot(&old)) {
                    retained.push(old.clone());
                }
            }
            if workspace_id == domain::SYSTEM_SCOPE_ID {
                visible.system_layer = lower.system_only();
                visible.system_installations = packages
                    .iter()
                    .map(|p| (p.installation.id, p.installation.clone()))
                    .collect();
            }
            self.register_candidate_lifecycle_sources(workspace_id, &candidate);
            visible.current.insert(workspace_id, candidate);
            if let Some((publisher, prepared)) = prepared_host {
                publisher.publish(prepared);
            }
            drop(visible);
            self.reclaim_unreferenced_retained_locked().await;
            self.notify_reclamation();
            tracing::debug!(
                resolve_ms = (resolved - started).as_millis(),
                preparation_ms = (prepared - resolved).as_millis(),
                verify_ms = (validated - prepared).as_millis(),
                commit_and_reclaim_ms = validated.elapsed().as_millis(),
                "managed version switch completed"
            );
            Ok::<_, anyhow::Error>(migrated)
        }
        .await;
        if switched.is_err() {
            for handle in handles {
                if let Err(error) = self.backend.deactivate_managed_contribution(&handle).await {
                    tracing::warn!(%error, "managed rejected candidate cleanup failed");
                }
            }
        }
        switched
    }
}
