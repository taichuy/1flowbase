use super::*;

#[async_trait]
impl NodeContributionRepository for MemoryPluginManagementRepository {
    async fn replace_installation_node_contributions(
        &self,
        input: &ReplaceInstallationNodeContributionsInput,
    ) -> Result<()> {
        let mut rows = self.node_contributions.write().await;
        rows.retain(|entry| entry.installation_id != input.installation_id);
        rows.extend(
            input
                .entries
                .iter()
                .map(|entry| domain::NodeContributionRegistryEntry {
                    installation_id: input.installation_id,
                    provider_code: input.provider_code.clone(),
                    plugin_unique_identifier: entry.plugin_unique_identifier.clone(),
                    package_id: entry.package_id.clone(),
                    plugin_id: input.plugin_id.clone(),
                    plugin_version: input.plugin_version.clone(),
                    contribution_code: entry.contribution_code.clone(),
                    node_shell: entry.node_shell.clone(),
                    category: entry.category.clone(),
                    title: entry.title.clone(),
                    description: entry.description.clone(),
                    icon: entry.icon.clone(),
                    schema_ui: entry.schema_ui.clone(),
                    schema_version: entry.schema_version.clone(),
                    output_schema: entry.output_schema.clone(),
                    contribution_checksum: entry.contribution_checksum.clone(),
                    compiled_contribution_hash: entry.compiled_contribution_hash.clone(),
                    output_schema_snapshot: entry.output_schema_snapshot.clone(),
                    side_effect_policy: entry.side_effect_policy.clone(),
                    infra_contracts: entry.infra_contracts.clone(),
                    required_auth: entry.required_auth.clone(),
                    visibility: entry.visibility.clone(),
                    experimental: entry.experimental,
                    dependency_installation_kind: entry.dependency_installation_kind.clone(),
                    dependency_plugin_version_range: entry.dependency_plugin_version_range.clone(),
                    dependency_status: NodeContributionDependencyStatus::MissingPlugin,
                }),
        );
        Ok(())
    }

    async fn list_node_contributions(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<domain::NodeContributionRegistryEntry>> {
        let rows = self.node_contributions.read().await.clone();
        let assignments = self.assignments.read().await.clone();
        let installations = self.installations.read().await.clone();

        Ok(rows
            .into_iter()
            .map(|mut entry| {
                let assigned = assignments.iter().any(|assignment| {
                    assignment.workspace_id == workspace_id
                        && assignment.installation_id == entry.installation_id
                });
                let pinned_installation = installations.get(&entry.installation_id);
                entry.dependency_status = match (assigned, pinned_installation) {
                    (false, _) | (_, None) => NodeContributionDependencyStatus::MissingPlugin,
                    (true, Some(installation))
                        if matches!(installation.desired_state, PluginDesiredState::Disabled) =>
                    {
                        NodeContributionDependencyStatus::DisabledPlugin
                    }
                    (true, Some(_)) => NodeContributionDependencyStatus::Ready,
                };
                entry
            })
            .collect())
    }
}

#[async_trait]
impl JsDependencyRepository for MemoryPluginManagementRepository {
    async fn replace_installation_js_dependencies(
        &self,
        input: &ReplaceInstallationJsDependenciesInput,
    ) -> Result<()> {
        let mut rows = self.js_dependencies.write().await;
        rows.retain(|entry| entry.installation_id != input.installation_id);
        rows.extend(
            input
                .entries
                .iter()
                .map(|entry| domain::JsDependencyRegistryEntry {
                    installation_id: input.installation_id,
                    provider_code: input.provider_code.clone(),
                    plugin_id: input.plugin_id.clone(),
                    plugin_version: input.plugin_version.clone(),
                    alias: entry.alias.clone(),
                    package: entry.package.clone(),
                    version: entry.version.clone(),
                    target: entry.target.clone(),
                    artifact_path: entry.artifact_path.clone(),
                    integrity: entry.integrity.clone(),
                    permissions: entry.permissions.clone(),
                }),
        );
        Ok(())
    }

    async fn list_workspace_js_dependencies(
        &self,
        workspace_id: Uuid,
    ) -> Result<Vec<domain::JsDependencyRegistryEntry>> {
        let rows = self.js_dependencies.read().await.clone();
        let assignments = self.assignments.read().await.clone();

        Ok(rows
            .into_iter()
            .filter(|entry| {
                assignments.iter().any(|assignment| {
                    assignment.workspace_id == workspace_id
                        && assignment.installation_id == entry.installation_id
                })
            })
            .collect())
    }
}

#[async_trait]
impl FrontendBlockCatalogRepository for MemoryPluginManagementRepository {
    async fn replace_installation_frontend_blocks(
        &self,
        input: &ReplaceInstallationFrontendBlocksInput,
    ) -> Result<()> {
        let mut rows = self.frontend_blocks.write().await;
        rows.retain(|entry| entry.installation_id != input.installation_id);
        rows.extend(
            input
                .entries
                .iter()
                .map(|entry| domain::FrontendBlockCatalogEntry {
                    installation_id: input.installation_id,
                    provider_code: input.provider_code.clone(),
                    plugin_id: input.plugin_id.clone(),
                    plugin_version: input.plugin_version.clone(),
                    contribution_code: entry.contribution_code.clone(),
                    title: entry.title.clone(),
                    runtime: entry.runtime.clone(),
                    entry: entry.entry.clone(),
                    ui_registration: entry.ui_registration.clone(),
                    block_registration: entry.block_registration,
                    code_template: entry.code_template.clone(),
                    code_template_version: entry.code_template_version.clone(),
                    code_template_language: entry.code_template_language.clone(),
                    code_modules: entry.code_modules.clone(),
                    context_contract: entry.context_contract.clone(),
                    permissions: entry.permissions.clone(),
                    ui_capabilities: entry.ui_capabilities.clone(),
                }),
        );
        Ok(())
    }

    async fn list_workspace_frontend_blocks(
        &self,
        _node_id: &str,
        workspace_id: Uuid,
    ) -> Result<Vec<domain::FrontendBlockCatalogEntry>> {
        let rows = self.frontend_blocks.read().await.clone();
        let assignments = self.assignments.read().await.clone();

        Ok(rows
            .into_iter()
            .filter(|entry| {
                assignments.iter().any(|assignment| {
                    assignment.workspace_id == workspace_id
                        && assignment.installation_id == entry.installation_id
                })
            })
            .collect())
    }
}
