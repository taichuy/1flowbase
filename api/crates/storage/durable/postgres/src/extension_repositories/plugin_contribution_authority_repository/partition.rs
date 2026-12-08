use super::*;

impl PgControlPlaneStore {
    pub(super) async fn lock_publication_batch(
        &self,
        workspaces: &[Uuid],
        scopes: &[(Uuid, Uuid)],
        quarantined_installations: &BTreeSet<Uuid>,
        verify_all_active_scopes: bool,
        node: Option<ManagedArtifactVerification<'_>>,
    ) -> Result<Box<dyn ContributionAuthorityLease>> {
        if node.is_none() && !quarantined_installations.is_empty() {
            return Err(Error::InvalidInput("managed_quarantine_requires_node").into());
        }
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
        if !quarantined_installations.is_subset(&active_installations) {
            return Err(Error::Conflict("managed_workspace_candidate_changed").into());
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
            for &id in active_installations.difference(quarantined_installations) {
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
            quarantined_installations: quarantined_installations.clone(),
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
}
