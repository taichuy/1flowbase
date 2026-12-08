//! Connect validated runtime candidates to the host's single ingress publication owner.
use super::*;
use crate::managed_publication::{ManagedGenerationPublisher, PreparedGeneration};
use crate::managed_services::ManagedConsoleContributions;

impl ManagedExtensionComposition {
    pub(crate) fn attach_generation_publisher(
        self: &Arc<Self>,
        publisher: std::sync::Weak<ManagedGenerationPublisher>,
    ) -> Result<()> {
        self.generation_publisher
            .set(publisher)
            .map_err(|_| anyhow::anyhow!("managed generation publisher already attached"))?;
        self.start_reclamation();
        Ok(())
    }

    pub(crate) async fn current_snapshots(&self) -> BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>> {
        self.snapshots.lock().await.current.clone()
    }

    /// No ingress, generation source or worker can acquire the private host template.
    /// The authority owner prepares the complete generation from this solve's admitted
    /// system packages and publishes it only after the partition/catalog lease commits.
    pub(crate) async fn publish_boot_generation(
        self: &Arc<Self>,
        publisher: &Arc<ManagedGenerationPublisher>,
    ) -> Result<crate::generation_dispatch::GenerationLease> {
        anyhow::ensure!(
            self.interface_module.get().is_some(),
            "boot requires compiled native interfaces"
        );
        self.reconcile_boot_inventory(Some(publisher.clone()))
            .await?;
        let lease = publisher
            .current_generation()
            .context("committed boot generation has no dispatch owner")?;
        anyhow::ensure!(
            lease
                .state
                .extension_boot_snapshot
                .as_ref()
                .is_some_and(|boot| boot.has_pinned_managed_snapshots()),
            "boot generation was not pinned"
        );
        Ok(lease)
    }

    #[cfg_attr(test, api_test_selection::group(contracts))]
    #[cfg(test)]
    pub(crate) async fn reconcile_boot_scopes(self: &Arc<Self>) -> Result<()> {
        self.reconcile_boot_inventory(None).await
    }

    async fn reconcile_boot_inventory(
        self: &Arc<Self>,
        publisher: Option<Arc<ManagedGenerationPublisher>>,
    ) -> Result<()> {
        let permit = self
            .operations
            .admit(control_plane_contracts::ports::ManagedOwnedOperation::Candidate)?;
        let owner = self.clone();
        tokio::spawn(async move {
            let _permit = permit;
            // Keep publication alive even if the startup caller is cancelled while the
            // authority owner is preparing or committing the candidate.
            if let Some(publisher) = &publisher {
                owner.attach_generation_publisher(Arc::downgrade(publisher))?;
            }
            let inventory = owner
                .store
                .lock_contribution_authority_batch(&[], &[], &Default::default(), true, None)
                .await?;
            let workspaces = inventory
                .snapshots()
                .iter()
                .map(|snapshot| snapshot.workspace_id)
                .chain([domain::SYSTEM_SCOPE_ID])
                .collect::<std::collections::BTreeSet<_>>();
            inventory.release().await?;
            owner
                .rebuild_workspaces_owned_with_event_catalog_and_pin(
                    workspaces.clone(),
                    true,
                    None,
                    None,
                )
                .await?;
            *owner.boot_scopes.lock().await = workspaces;
            Ok(())
        })
        .await
        .context("managed boot reconciliation owner terminated")?
    }

    #[cfg_attr(test, api_test_selection::group(contracts))]
    #[cfg(test)]
    async fn boot_refresh_workspaces(&self) -> std::collections::BTreeSet<Uuid> {
        let mut scopes = self.boot_scopes.lock().await.clone();
        scopes.extend(self.current_snapshots().await.into_keys());
        scopes
    }

    /// Complete startup graphs after the interface catalogue is attached, before ingress is pinned.
    #[cfg_attr(test, api_test_selection::group(contracts))]
    #[cfg(test)]
    pub(crate) async fn refresh_boot_snapshots(self: &Arc<Self>) -> Result<()> {
        anyhow::ensure!(
            self.generation_publisher.get().is_none() && self.interface_module.get().is_some(),
            "managed boot refresh requires an attached interface catalogue and unpublished ingress"
        );
        let workspaces = self.boot_refresh_workspaces().await;
        let operation = self
            .operations
            .admit(control_plane_contracts::ports::ManagedOwnedOperation::Candidate)?;
        let owner = self.clone();
        tokio::spawn(async move {
            let _operation = operation;
            owner
                .rebuild_workspaces_owned_with_event_catalog_and_pin(workspaces, true, None, None)
                .await
                .map(|_| ())
        })
        .await
        .context("managed boot refresh owner terminated")?
    }

    /// Complete startup graphs, synchronize the boot event catalog inside the open authority
    /// transaction, publish `visible.current` before releasing database locks, and pin the boot
    /// snapshot only after the transaction commits.
    #[cfg_attr(test, api_test_selection::group(contracts))]
    #[cfg(test)]
    pub(crate) async fn refresh_boot_snapshots_with_event_catalog_and_pin<B, P>(
        self: &Arc<Self>,
        build_event_catalog: B,
        pin_after_commit: P,
    ) -> Result<BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>>>
    where
        B: FnOnce(
                BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>>,
            ) -> std::pin::Pin<
                Box<
                    dyn std::future::Future<
                            Output = Result<domain::event_center::EventCatalogSnapshot>,
                        > + Send,
                >,
            > + Send
            + 'static,
        P: FnOnce(&BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>>) -> Result<()> + Send + 'static,
    {
        anyhow::ensure!(
            self.generation_publisher.get().is_none() && self.interface_module.get().is_some(),
            "managed boot refresh requires an attached interface catalogue and unpublished ingress"
        );
        let workspaces = self.boot_refresh_workspaces().await;
        let operation = self
            .operations
            .admit(control_plane_contracts::ports::ManagedOwnedOperation::Candidate)?;
        let owner = self.clone();
        tokio::spawn(async move {
            let _operation = operation;
            owner
                .rebuild_workspaces_owned_with_event_catalog_and_pin(
                    workspaces,
                    true,
                    Some(Box::new(build_event_catalog)),
                    Some(Box::new(pin_after_commit)),
                )
                .await
        })
        .await
        .context("managed boot refresh owner terminated")?
    }

    pub(super) fn publisher(&self) -> Result<Option<Arc<ManagedGenerationPublisher>>> {
        self.generation_publisher
            .get()
            .map(|weak| {
                weak.upgrade()
                    .context("managed generation publisher is no longer available")
            })
            .transpose()
    }

    pub(crate) async fn admitted_system_installations(
        &self,
    ) -> Vec<domain::PluginInstallationRecord> {
        self.snapshots
            .lock()
            .await
            .system_installations
            .values()
            .cloned()
            .collect()
    }

    pub(super) async fn candidate_console_contributions(
        &self,
        system_packages: Option<&[PreparedPackage]>,
    ) -> Result<ManagedConsoleContributions> {
        let installations = match system_packages {
            Some(packages) => packages.iter().map(|p| p.installation.clone()).collect(),
            None => self.admitted_system_installations().await,
        };
        crate::managed_services::load_installations(&self.store, &self.node_id, &installations)
            .await
    }

    pub(super) async fn prepare_host_generation(
        &self,
        registrations: ManagedConsoleContributions,
        snapshots: BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>>,
    ) -> Result<Option<(Arc<ManagedGenerationPublisher>, PreparedGeneration)>> {
        match self.publisher()? {
            Some(publisher) => {
                let prepared = publisher
                    .prepare_contributions(registrations, snapshots)
                    .await?;
                Ok(Some((publisher, prepared)))
            }
            None => Ok(None), // Boot assembly and standalone execution fixtures have no ingress yet.
        }
    }
}
