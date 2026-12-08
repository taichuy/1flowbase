use super::*;

#[derive(Clone)]
pub(crate) struct MemoryPluginManagementRepository {
    pub(crate) actor: ActorContext,
    installation_lease: Arc<tokio::sync::Mutex<()>>,
    installations: Arc<RwLock<HashMap<Uuid, PluginInstallationRecord>>>,
    native_targets: Arc<RwLock<Vec<domain::NativePluginTarget>>>,
    artifact_instances: Arc<RwLock<HashMap<(String, Uuid), PluginArtifactInstanceRecord>>>,
    artifact_cleanups: Arc<RwLock<HashMap<Uuid, domain::PluginArtifactCleanupRecord>>>,
    catalog_projections: Arc<RwLock<HashMap<Uuid, PluginPackageCatalogProjectionRecord>>>,
    plugin_ids: Arc<RwLock<HashMap<String, Uuid>>>,
    assignments: Arc<RwLock<Vec<PluginAssignmentRecord>>>,
    fail_worker_demand_query: Arc<RwLock<bool>>,
    tasks: Arc<RwLock<HashMap<Uuid, PluginTaskRecord>>>,
    instances: Arc<RwLock<HashMap<Uuid, ModelProviderInstanceRecord>>>,
    preview_sessions: Arc<RwLock<HashMap<Uuid, domain::ModelProviderPreviewSessionRecord>>>,
    caches: Arc<RwLock<HashMap<Uuid, ModelProviderCatalogCacheRecord>>>,
    main_instances: Arc<RwLock<HashMap<(Uuid, String), domain::ModelProviderMainInstanceRecord>>>,
    node_contributions: Arc<RwLock<Vec<domain::NodeContributionRegistryEntry>>>,
    js_dependencies: Arc<RwLock<Vec<domain::JsDependencyRegistryEntry>>>,
    frontend_blocks: Arc<RwLock<Vec<domain::FrontendBlockCatalogEntry>>>,
    audit_events: Arc<RwLock<Vec<String>>>,
    fail_next_audit: Arc<RwLock<bool>>,
    artifact_snapshot_updates: Arc<RwLock<Vec<Uuid>>>,
    created_task_status_override: Arc<RwLock<Option<PluginTaskStatus>>>,
    fail_installation_catalog_commit: Arc<RwLock<bool>>,
    fail_family_uninstall_commit_after_artifact: Arc<RwLock<Option<usize>>>,
    console_policies: Arc<RwLock<Vec<domain::RoleConsolePolicy>>>,
}

impl MemoryPluginManagementRepository {
    fn main_instance_key(workspace_id: Uuid, provider_code: &str) -> (Uuid, String) {
        (workspace_id, provider_code.to_string())
    }

    pub(crate) fn new(actor: ActorContext) -> Self {
        Self {
            actor,
            installation_lease: Arc::new(tokio::sync::Mutex::new(())),
            installations: Arc::new(RwLock::new(HashMap::new())),
            native_targets: Arc::new(RwLock::new(Vec::new())),
            artifact_instances: Arc::new(RwLock::new(HashMap::new())),
            artifact_cleanups: Arc::new(RwLock::new(HashMap::new())),
            catalog_projections: Arc::new(RwLock::new(HashMap::new())),
            plugin_ids: Arc::new(RwLock::new(HashMap::new())),
            assignments: Arc::new(RwLock::new(Vec::new())),
            fail_worker_demand_query: Arc::new(RwLock::new(false)),
            tasks: Arc::new(RwLock::new(HashMap::new())),
            instances: Arc::new(RwLock::new(HashMap::new())),
            preview_sessions: Arc::new(RwLock::new(HashMap::new())),
            caches: Arc::new(RwLock::new(HashMap::new())),
            main_instances: Arc::new(RwLock::new(HashMap::new())),
            node_contributions: Arc::new(RwLock::new(Vec::new())),
            js_dependencies: Arc::new(RwLock::new(Vec::new())),
            frontend_blocks: Arc::new(RwLock::new(Vec::new())),
            audit_events: Arc::new(RwLock::new(Vec::new())),
            fail_next_audit: Arc::new(RwLock::new(false)),
            artifact_snapshot_updates: Arc::new(RwLock::new(Vec::new())),
            created_task_status_override: Arc::new(RwLock::new(None)),
            fail_installation_catalog_commit: Arc::new(RwLock::new(false)),
            fail_family_uninstall_commit_after_artifact: Arc::new(RwLock::new(None)),
            console_policies: Arc::new(RwLock::new(Vec::new())),
        }
    }

    pub(crate) async fn seed_catalog_assignment(&self, installation_id: Uuid, provider_code: &str) {
        self.assignments.write().await.push(PluginAssignmentRecord {
            id: Uuid::now_v7(),
            installation_id,
            workspace_id: self.actor.current_workspace_id,
            provider_code: provider_code.into(),
            assigned_by: self.actor.user_id,
            created_at: OffsetDateTime::now_utc(),
        });
    }

    pub(crate) async fn set_native_targets(&self, targets: Vec<domain::NativePluginTarget>) {
        *self.native_targets.write().await = targets;
    }

    pub(crate) async fn set_console_operation(
        &self,
        group: domain::ConsolePolicyGroup,
        operation_id: &str,
    ) {
        *self.console_policies.write().await = vec![domain::RoleConsolePolicy::new(
            Uuid::now_v7(),
            vec![domain::RoleConsoleGroupPolicy::custom(
                group,
                vec![domain::ConsoleOperationPolicy::simple(
                    domain::ConsoleOperationId::try_from(operation_id)
                        .expect("plugin console operation id must be valid"),
                    true,
                )],
            )],
        )];
    }

    pub(crate) async fn fail_worker_demand_query(&self) {
        *self.fail_worker_demand_query.write().await = true;
    }

    pub(crate) async fn fail_next_audit(&self) {
        *self.fail_next_audit.write().await = true;
    }

    pub(crate) async fn audit_events(&self) -> Vec<String> {
        self.audit_events.read().await.clone()
    }

    pub(crate) async fn pending_artifact_cleanup_count(&self) -> usize {
        self.artifact_cleanups.read().await.len()
    }

    pub(crate) async fn fail_next_installation_catalog_commit(&self) {
        *self.fail_installation_catalog_commit.write().await = true;
    }

    pub(crate) async fn fail_next_family_uninstall_commit_after_first_artifact(&self) {
        *self
            .fail_family_uninstall_commit_after_artifact
            .write()
            .await = Some(1);
    }

    pub(crate) async fn mark_installation_builtin(&self, installation_id: Uuid) {
        self.installations
            .write()
            .await
            .get_mut(&installation_id)
            .expect("test installation must exist")
            .source_kind = "builtin".to_string();
    }

    pub(crate) async fn set_installation_contract_version(
        &self,
        installation_id: Uuid,
        contract_version: &str,
    ) {
        self.installations
            .write()
            .await
            .get_mut(&installation_id)
            .expect("test installation must exist")
            .contract_version = contract_version.to_string();
    }

    pub(crate) async fn mark_installation_as_network_egress_provider(&self, installation_id: Uuid) {
        let mut installations = self.installations.write().await;
        let installation = installations
            .get_mut(&installation_id)
            .expect("test installation must exist");
        installation.contract_version =
            plugin_framework::NETWORK_EGRESS_PROVIDER_CONTRACT.to_string();
        installation.protocol = "stdio_json_worker".to_string();
        installation.metadata_json["plugin_type"] =
            serde_json::Value::String("network_egress_provider".to_string());
    }

    pub(crate) async fn artifact_snapshot_update_count(&self) -> usize {
        self.artifact_snapshot_updates.read().await.len()
    }

    pub(crate) async fn set_installation_category(
        &self,
        installation_id: Uuid,
        category: ExtensionCategory,
    ) {
        self.installations
            .write()
            .await
            .get_mut(&installation_id)
            .expect("test installation must exist")
            .category = category;
    }

    pub(crate) async fn set_installation_created_at(
        &self,
        installation_id: Uuid,
        created_at: OffsetDateTime,
    ) {
        self.installations
            .write()
            .await
            .get_mut(&installation_id)
            .expect("test installation must exist")
            .created_at = created_at;
    }

    pub(crate) async fn remove_artifact_snapshot(&self, node_id: &str, installation_id: Uuid) {
        self.artifact_instances
            .write()
            .await
            .remove(&(node_id.to_string(), installation_id));
    }

    pub(crate) async fn set_expected_checksum(
        &self,
        installation_id: Uuid,
        expected_checksum: Option<String>,
    ) {
        self.installations
            .write()
            .await
            .get_mut(&installation_id)
            .expect("installation should exist")
            .expected_checksum = expected_checksum;
    }

    pub(crate) async fn set_legacy_manifest_compatibility(
        &self,
        installation_id: Uuid,
        compatibility: Option<String>,
    ) {
        self.installations
            .write()
            .await
            .get_mut(&installation_id)
            .expect("installation should exist")
            .legacy_manifest_compatibility = compatibility;
    }

    pub(crate) async fn remove_catalog_projection(&self, installation_id: Uuid) {
        self.catalog_projections
            .write()
            .await
            .remove(&installation_id);
    }

    pub(crate) async fn assignment_installation_id(&self, provider_code: &str) -> Uuid {
        self.assignments
            .read()
            .await
            .iter()
            .find(|assignment| assignment.provider_code == provider_code)
            .map(|assignment| assignment.installation_id)
            .unwrap()
    }

    pub(crate) async fn cache_refresh_statuses(&self) -> Vec<String> {
        let mut statuses = self
            .caches
            .read()
            .await
            .values()
            .map(|cache| cache.refresh_status.as_str().to_string())
            .collect::<Vec<_>>();
        statuses.sort();
        statuses
    }

    pub(crate) async fn set_created_task_status_override(&self, status: PluginTaskStatus) {
        *self.created_task_status_override.write().await = Some(status);
    }

    pub(crate) async fn seed_instance_with_ready_cache(
        &self,
        installation_id: Uuid,
        provider_code: &str,
        display_name: &str,
    ) -> Uuid {
        let now = OffsetDateTime::now_utc();
        let instance_id = Uuid::now_v7();
        self.instances.write().await.insert(
            instance_id,
            ModelProviderInstanceRecord {
                id: instance_id,
                workspace_id: self.actor.current_workspace_id,
                installation_id,
                provider_code: provider_code.to_string(),
                protocol: "openai_compatible".to_string(),
                display_name: display_name.to_string(),
                status: ModelProviderInstanceStatus::Ready,
                config_json: json!({ "base_url": "https://api.example.com" }),
                configured_models: vec![],
                enabled_model_ids: vec![],
                included_in_main: true,
                created_by: self.actor.user_id,
                updated_by: self.actor.user_id,
                created_at: now,
                updated_at: now,
            },
        );
        self.caches.write().await.insert(
            instance_id,
            ModelProviderCatalogCacheRecord {
                provider_instance_id: instance_id,
                model_discovery_mode: ModelProviderDiscoveryMode::Hybrid,
                refresh_status: ModelProviderCatalogRefreshStatus::Ready,
                source: ModelProviderCatalogSource::Hybrid,
                models_json: json!([{ "model_id": "fixture_chat" }]),
                last_error_message: None,
                refreshed_at: Some(now),
                updated_at: now,
            },
        );
        instance_id
    }
}

#[async_trait]
impl RoleConsolePolicyReader for MemoryPluginManagementRepository {
    async fn load_role_console_policies_for_user(
        &self,
        _actor: &domain::ActorContext,
    ) -> Result<Vec<domain::RoleConsolePolicy>> {
        Ok(self.console_policies.read().await.clone())
    }
}

#[async_trait]
impl ExtensionInstallationRepository for MemoryPluginManagementRepository {
    async fn upsert_extension_installation(
        &self,
        _input: &UpsertExtensionInstallationInput,
    ) -> anyhow::Result<domain::ExtensionInstallationRecord> {
        anyhow::bail!("extension inventory writes use the dedicated repository fixture")
    }

    async fn find_extension_installation(
        &self,
        _node_id: &str,
        _identity: &domain::ExtensionInstallationIdentity,
    ) -> anyhow::Result<Option<domain::ExtensionInstallationRecord>> {
        anyhow::bail!("extension inventory reads use the dedicated repository fixture")
    }

    async fn find_extension_installation_by_id(
        &self,
        _node_id: &str,
        _installation_id: Uuid,
    ) -> anyhow::Result<Option<domain::ExtensionInstallationRecord>> {
        anyhow::bail!("extension inventory reads use the dedicated repository fixture")
    }

    async fn list_extension_installations_for_node(
        &self,
        _node_id: &str,
    ) -> anyhow::Result<Vec<domain::ExtensionInstallationRecord>> {
        anyhow::bail!("extension inventory reads use the dedicated repository fixture")
    }

    async fn set_extension_installation_status(
        &self,
        _node_id: &str,
        _installation_id: Uuid,
        _status: domain::ExtensionInstallationStatus,
    ) -> anyhow::Result<()> {
        anyhow::bail!("extension inventory writes use the dedicated repository fixture")
    }

    async fn select_current_extension_installation(
        &self,
        _node_id: &str,
        _installation_id: Uuid,
    ) -> anyhow::Result<Option<domain::ExtensionInstallationRecord>> {
        anyhow::bail!("extension inventory writes use the dedicated repository fixture")
    }

    async fn extension_deletion_decision(
        &self,
        node_id: &str,
        installation_id: Uuid,
    ) -> anyhow::Result<Option<domain::ExtensionDeletionDecision>> {
        let Some(installation) = self
            .installations
            .read()
            .await
            .get(&installation_id)
            .cloned()
        else {
            return Ok(None);
        };
        let mut reasons = Vec::new();
        if installation.is_system_reserved {
            reasons.push("system_reserved".to_string());
        }
        if self
            .artifact_instances
            .read()
            .await
            .get(&(node_id.to_string(), installation_id))
            .is_some_and(|artifact| artifact.is_current)
        {
            reasons.push("current_version".to_string());
        }
        if self
            .assignments
            .read()
            .await
            .iter()
            .any(|assignment| assignment.installation_id == installation_id)
        {
            reasons.push("workspace_assignment".to_string());
        }
        if self.tasks.read().await.values().any(|task| {
            task.installation_id == Some(installation_id)
                && matches!(
                    task.status,
                    PluginTaskStatus::Queued | PluginTaskStatus::Running
                )
        }) {
            reasons.push("active_task".to_string());
        }
        if self
            .instances
            .read()
            .await
            .values()
            .any(|instance| instance.installation_id == installation_id)
        {
            reasons.push("model_provider_instance".to_string());
        }
        reasons.sort();
        reasons.dedup();
        Ok(Some(domain::ExtensionDeletionDecision {
            deletable: reasons.is_empty(),
            reasons,
        }))
    }

    async fn remove_extension_installation(
        &self,
        _node_id: &str,
        _installation_id: Uuid,
    ) -> anyhow::Result<Option<domain::ExtensionInstallationRecord>> {
        anyhow::bail!("extension inventory writes use the dedicated repository fixture")
    }
}

struct MemoryInstallationLease {
    existing_installation_id: Option<Uuid>,
    repository: MemoryPluginManagementRepository,
    _guard: tokio::sync::OwnedMutexGuard<()>,
}

#[async_trait]
impl crate::ports::PluginInstallationLease for MemoryInstallationLease {
    async fn node_runtime_is_active(&mut self, node_id: &str) -> Result<bool> {
        let Some(id) = self.existing_installation_id else {
            return Ok(false);
        };
        Ok(self
            .repository
            .get_artifact_instance(node_id, id)
            .await?
            .is_some_and(|artifact| artifact.runtime_status == domain::PluginRuntimeStatus::Active))
    }

    async fn commit(
        &mut self,
        input: &CommitPluginInstallationInput,
    ) -> Result<PluginInstallationRecord> {
        self.repository.commit_plugin_installation(input).await
    }
    async fn release(self: Box<Self>) -> Result<()> {
        Ok(())
    }
}

impl MemoryPluginManagementRepository {
    async fn retire_unreferenced_installation_with_policy(
        &self,
        input: &UpdatePluginDesiredStateInput,
        require_serving_sibling: bool,
    ) -> Result<Option<PluginInstallationRecord>> {
        let referenced = self.list_referenced_installation_ids().await?;
        let mut installations = self.installations.write().await;
        let Some(candidate) = installations.get(&input.installation_id).cloned() else {
            return Ok(None);
        };
        let has_serving_sibling = || {
            installations.values().any(|sibling| {
                sibling.id != candidate.id
                    && sibling.category == candidate.category
                    && sibling.organization == candidate.organization
                    && sibling.provider_code == candidate.provider_code
                    && sibling.desired_state == PluginDesiredState::ActiveRequested
                    && (domain::managed_installation_scope(sibling, domain::DEFAULT_SCOPE_ID)
                        == domain::SYSTEM_SCOPE_ID
                        || referenced.contains(&sibling.id))
            })
        };
        if candidate.desired_state != PluginDesiredState::ActiveRequested
            || candidate.is_system_reserved
            || candidate.source_kind == "builtin"
            || candidate.category == ExtensionCategory::HostExtensions
            || referenced.contains(&candidate.id)
            || (require_serving_sibling && !has_serving_sibling())
        {
            return Ok(None);
        }
        let record = installations
            .get_mut(&input.installation_id)
            .expect("checked installation exists");
        record.desired_state = PluginDesiredState::Disabled;
        record.updated_by = Some(input.actor_user_id);
        record.updated_at = OffsetDateTime::now_utc();
        for artifact in self.artifact_instances.write().await.values_mut() {
            if artifact.installation_id == input.installation_id {
                artifact.runtime_status = domain::PluginRuntimeStatus::Inactive;
                artifact.availability_status = domain::PluginAvailabilityStatus::Disabled;
            }
        }
        Ok(Some(record.clone()))
    }
}

#[async_trait]
impl PluginRepository for MemoryPluginManagementRepository {
    async fn begin_plugin_installation(
        &self,
        admission: &crate::ports::PluginInstallationAdmission,
    ) -> Result<Box<dyn crate::ports::PluginInstallationLease>> {
        let guard = self.installation_lease.clone().lock_owned().await;
        let installations = self.installations.read().await;
        let existing = installations
            .values()
            .find(|record| record.plugin_id == admission.plugin_id);
        if let Some(existing) = existing {
            let managed = existing
                .metadata_json
                .get("managed")
                .is_some_and(|value| !value.is_null());
            match &admission.content {
                crate::ports::PluginInstallationContentIdentity::ManagedArchive { checksum }
                    if managed && existing.expected_checksum.as_ref() == Some(checksum) => {}
                crate::ports::PluginInstallationContentIdentity::Legacy if !managed => {}
                _ => anyhow::bail!("managed_archive_identity_conflict"),
            }
        }
        Ok(Box::new(MemoryInstallationLease {
            existing_installation_id: existing.map(|record| record.id),
            repository: self.clone(),
            _guard: guard,
        }))
    }

    async fn commit_plugin_installation(
        &self,
        input: &CommitPluginInstallationInput,
    ) -> Result<PluginInstallationRecord> {
        let installations = self.installations.read().await.clone();
        let plugin_ids = self.plugin_ids.read().await.clone();
        let catalog_projections = self.catalog_projections.read().await.clone();
        let artifact_instances = self.artifact_instances.read().await.clone();
        let node_contributions = self.node_contributions.read().await.clone();
        let js_dependencies = self.js_dependencies.read().await.clone();
        let frontend_blocks = self.frontend_blocks.read().await.clone();

        let result = async {
            let installation = self.upsert_installation(&input.installation).await?;
            let mut artifact_instance = input.artifact_instance.clone();
            artifact_instance.installation_id = installation.id;
            self.upsert_artifact_instance(&artifact_instance).await?;
            if let Some(package_catalog) = &input.package_catalog {
                let mut package_catalog = package_catalog.clone();
                package_catalog.installation_id = installation.id;
                self.upsert_plugin_package_catalog_projection(&package_catalog)
                    .await?;
            }
            let mut node_contributions = input.node_contributions.clone();
            node_contributions.installation_id = installation.id;
            self.replace_installation_node_contributions(&node_contributions)
                .await?;
            let mut js_dependencies = input.js_dependencies.clone();
            js_dependencies.installation_id = installation.id;
            self.replace_installation_js_dependencies(&js_dependencies)
                .await?;
            if std::mem::take(&mut *self.fail_installation_catalog_commit.write().await) {
                anyhow::bail!("frontend block catalog constraint violation");
            }
            let mut frontend_blocks = input.frontend_blocks.clone();
            frontend_blocks.installation_id = installation.id;
            self.replace_installation_frontend_blocks(&frontend_blocks)
                .await?;
            Ok(installation)
        }
        .await;

        if result.is_err() {
            *self.installations.write().await = installations;
            *self.plugin_ids.write().await = plugin_ids;
            *self.catalog_projections.write().await = catalog_projections;
            *self.artifact_instances.write().await = artifact_instances;
            *self.node_contributions.write().await = node_contributions;
            *self.js_dependencies.write().await = js_dependencies;
            *self.frontend_blocks.write().await = frontend_blocks;
        }
        result
    }

    async fn upsert_installation(
        &self,
        input: &UpsertPluginInstallationInput,
    ) -> Result<PluginInstallationRecord> {
        let now = OffsetDateTime::now_utc();
        let existing_id = self.plugin_ids.read().await.get(&input.plugin_id).copied();
        let id = existing_id.unwrap_or(input.installation_id);
        let mut installations = self.installations.write().await;
        let existing = installations.get(&id);
        let created_at = existing.map(|item| item.created_at).unwrap_or(now);
        let desired_state = existing
            .map(|item| item.desired_state)
            .unwrap_or(input.desired_state);
        let metadata_json = existing
            .filter(|record| {
                record
                    .metadata_json
                    .get("managed")
                    .is_some_and(|value| !value.is_null())
            })
            .map(|record| record.metadata_json.clone())
            .unwrap_or_else(|| input.metadata_json.clone());
        let record = PluginInstallationRecord {
            id,
            scope_id: domain::SYSTEM_SCOPE_ID,
            category: input.category,
            organization: input.organization.clone(),
            provider_code: input.provider_code.clone(),
            plugin_id: input.plugin_id.clone(),
            plugin_version: input.plugin_version.clone(),
            contract_version: input.contract_version.clone(),
            protocol: input.protocol.clone(),
            display_name: input.display_name.clone(),
            source_kind: input.source_kind.clone(),
            trust_level: input.trust_level.clone(),
            verification_status: input.verification_status,
            desired_state,
            expected_checksum: input.expected_checksum.clone(),
            signature_status: input.signature_status,
            signature_algorithm: input.signature_algorithm.clone(),
            signing_key_id: input.signing_key_id.clone(),
            legacy_manifest_compatibility: None,
            metadata_json,
            is_system_reserved: input.is_system_reserved,
            created_by: input.actor_user_id,
            updated_by: Some(input.actor_user_id),
            created_at,
            updated_at: now,
        };
        installations.insert(id, record.clone());
        self.plugin_ids
            .write()
            .await
            .insert(input.plugin_id.clone(), id);
        Ok(record)
    }

    async fn get_installation(
        &self,
        installation_id: Uuid,
    ) -> Result<Option<PluginInstallationRecord>> {
        Ok(self
            .installations
            .read()
            .await
            .get(&installation_id)
            .cloned())
    }

    async fn list_installations(&self) -> Result<Vec<PluginInstallationRecord>> {
        Ok(self.installations.read().await.values().cloned().collect())
    }

    async fn list_native_plugin_targets(&self) -> Result<Vec<domain::NativePluginTarget>> {
        Ok(self.native_targets.read().await.clone())
    }

    async fn upsert_plugin_package_catalog_projection(
        &self,
        input: &UpsertPluginPackageCatalogProjectionInput,
    ) -> Result<PluginPackageCatalogProjectionRecord> {
        let record = PluginPackageCatalogProjectionRecord {
            installation_id: input.installation_id,
            package_code: input.package_code.clone(),
            package_version: input.package_version.clone(),
            catalog_snapshot_json: input.catalog_snapshot_json.clone(),
            projection_status: input.projection_status,
            last_error_message: input.last_error_message.clone(),
            refreshed_at: input.refreshed_at,
            updated_at: OffsetDateTime::now_utc(),
        };
        self.catalog_projections
            .write()
            .await
            .insert(input.installation_id, record.clone());
        Ok(record)
    }

    async fn get_plugin_package_catalog_projection(
        &self,
        installation_id: Uuid,
    ) -> Result<Option<PluginPackageCatalogProjectionRecord>> {
        Ok(self
            .catalog_projections
            .read()
            .await
            .get(&installation_id)
            .cloned())
    }

    async fn list_plugin_package_catalog_projections(
        &self,
    ) -> Result<Vec<PluginPackageCatalogProjectionRecord>> {
        Ok(self
            .catalog_projections
            .read()
            .await
            .values()
            .cloned()
            .collect())
    }

    async fn delete_installation(&self, installation_id: Uuid) -> Result<()> {
        let removed = self.installations.write().await.remove(&installation_id);
        let Some(_) = removed else {
            return Err(ControlPlaneError::NotFound("plugin_installation").into());
        };

        self.plugin_ids
            .write()
            .await
            .retain(|_, id| *id != installation_id);
        self.catalog_projections
            .write()
            .await
            .remove(&installation_id);
        self.assignments
            .write()
            .await
            .retain(|assignment| assignment.installation_id != installation_id);
        self.node_contributions
            .write()
            .await
            .retain(|entry| entry.installation_id != installation_id);
        self.js_dependencies
            .write()
            .await
            .retain(|entry| entry.installation_id != installation_id);
        self.frontend_blocks
            .write()
            .await
            .retain(|entry| entry.installation_id != installation_id);
        Ok(())
    }

    async fn list_pending_restart_host_extensions(&self) -> Result<Vec<PluginInstallationRecord>> {
        Ok(self
            .installations
            .read()
            .await
            .values()
            .filter(|installation| {
                matches!(
                    installation.desired_state,
                    PluginDesiredState::PendingRestart
                )
            })
            .cloned()
            .collect())
    }

    async fn update_desired_state(
        &self,
        input: &UpdatePluginDesiredStateInput,
    ) -> Result<PluginInstallationRecord> {
        let mut installations = self.installations.write().await;
        let installation = installations
            .get_mut(&input.installation_id)
            .ok_or(ControlPlaneError::NotFound("plugin_installation"))?;
        installation.desired_state = input.desired_state;
        installation.updated_at = OffsetDateTime::now_utc();
        Ok(installation.clone())
    }

    async fn compare_restore_desired_state(
        &self,
        input: &control_plane_contracts::ports::CompareRestorePluginDesiredStateInput,
    ) -> Result<bool> {
        let mut installations = self.installations.write().await;
        let Some(installation) = installations.get_mut(&input.installation_id) else {
            return Ok(false);
        };
        if installation.updated_at != input.expected_updated_at
            || installation.desired_state != input.expected_desired_state
            || installation.category == ExtensionCategory::HostExtensions
            || crate::host_extension::is_host_extension_installation(installation)
        {
            return Ok(false);
        }
        installation.desired_state = input.restore_desired_state;
        installation.updated_by = Some(input.actor_user_id);
        installation.updated_at = OffsetDateTime::now_utc();
        Ok(true)
    }

    async fn upsert_artifact_instance(
        &self,
        input: &UpsertPluginArtifactInstanceInput,
    ) -> Result<PluginArtifactInstanceRecord> {
        self.artifact_snapshot_updates
            .write()
            .await
            .push(input.installation_id);
        let record = PluginArtifactInstanceRecord {
            node_id: input.node_id.clone(),
            installation_id: input.installation_id,
            local_version: input.local_version.clone(),
            local_checksum: input.local_checksum.clone(),
            local_path: input.local_path.clone(),
            package_path: input.package_path.clone(),
            manifest_fingerprint: input.manifest_fingerprint.clone(),
            artifact_status: input.artifact_status,
            runtime_status: input.runtime_status,
            availability_status: input.availability_status,
            checked_at: input.checked_at,
            last_error: input.last_error.clone(),
            is_current: input.is_current,
        };
        self.artifact_instances.write().await.insert(
            (record.node_id.clone(), record.installation_id),
            record.clone(),
        );
        Ok(record)
    }

    async fn commit_plugin_family_uninstall(
        &self,
        input: &CommitPluginFamilyUninstallInput,
    ) -> Result<()> {
        let fail_after_artifact = self
            .fail_family_uninstall_commit_after_artifact
            .write()
            .await
            .take();

        let records = input
            .artifact_instances
            .iter()
            .map(|artifact| PluginArtifactInstanceRecord {
                node_id: artifact.node_id.clone(),
                installation_id: artifact.installation_id,
                local_version: artifact.local_version.clone(),
                local_checksum: artifact.local_checksum.clone(),
                local_path: artifact.local_path.clone(),
                package_path: artifact.package_path.clone(),
                manifest_fingerprint: artifact.manifest_fingerprint.clone(),
                artifact_status: artifact.artifact_status,
                runtime_status: artifact.runtime_status,
                availability_status: artifact.availability_status,
                checked_at: artifact.checked_at,
                last_error: artifact.last_error.clone(),
                is_current: artifact.is_current,
            })
            .collect::<Vec<_>>();
        let mut artifacts = self.artifact_instances.read().await.clone();
        for (index, record) in records.into_iter().enumerate() {
            artifacts.insert((record.node_id.clone(), record.installation_id), record);
            if fail_after_artifact == Some(index.saturating_add(1)) {
                anyhow::bail!("injected plugin family uninstall commit failure");
            }
        }
        let mut cleanups = self.artifact_cleanups.read().await.clone();
        for cleanup in &input.artifact_cleanups {
            cleanups.insert(
                cleanup.cleanup_id,
                domain::PluginArtifactCleanupRecord {
                    id: cleanup.cleanup_id,
                    node_id: cleanup.node_id.clone(),
                    provider_code: cleanup.provider_code.clone(),
                    tombstone_path: cleanup.tombstone_path.clone(),
                    created_at: cleanup.created_at,
                    last_error: None,
                    last_attempt_at: None,
                },
            );
        }
        *self.artifact_instances.write().await = artifacts;
        *self.artifact_cleanups.write().await = cleanups;
        self.audit_events
            .write()
            .await
            .push(input.audit_log.event_code.clone());
        Ok(())
    }

    async fn list_plugin_artifact_cleanups(
        &self,
        node_id: &str,
    ) -> Result<Vec<domain::PluginArtifactCleanupRecord>> {
        Ok(self
            .artifact_cleanups
            .read()
            .await
            .values()
            .filter(|cleanup| cleanup.node_id == node_id)
            .cloned()
            .collect())
    }

    async fn complete_plugin_artifact_cleanup(&self, cleanup_id: Uuid) -> Result<()> {
        self.artifact_cleanups.write().await.remove(&cleanup_id);
        Ok(())
    }

    async fn record_plugin_artifact_cleanup_failure(
        &self,
        input: &RecordPluginArtifactCleanupFailureInput,
    ) -> Result<()> {
        if let Some(cleanup) = self
            .artifact_cleanups
            .write()
            .await
            .get_mut(&input.cleanup_id)
        {
            cleanup.last_error = Some(input.last_error.clone());
            cleanup.last_attempt_at = Some(input.attempted_at);
        }
        Ok(())
    }

    async fn get_artifact_instance(
        &self,
        node_id: &str,
        installation_id: Uuid,
    ) -> Result<Option<PluginArtifactInstanceRecord>> {
        Ok(self
            .artifact_instances
            .read()
            .await
            .get(&(node_id.to_string(), installation_id))
            .cloned())
    }

    async fn list_artifact_instances(
        &self,
        node_id: &str,
    ) -> Result<Vec<PluginArtifactInstanceRecord>> {
        Ok(self
            .artifact_instances
            .read()
            .await
            .values()
            .filter(|record| record.node_id == node_id)
            .cloned()
            .collect())
    }

    async fn create_assignment(
        &self,
        input: &CreatePluginAssignmentInput,
    ) -> Result<PluginAssignmentRecord> {
        let installations = self.installations.read().await;
        let target = installations
            .get(&input.installation_id)
            .ok_or(ControlPlaneError::NotFound("plugin_installation"))?;
        let managed = target.contract_version == "1flowbase.extension-bus/v1";
        let disabled = target.desired_state == PluginDesiredState::Disabled;
        let active_system_sibling = managed
            && domain::managed_installation_scope(target, domain::DEFAULT_SCOPE_ID)
                == domain::SYSTEM_SCOPE_ID
            && installations.values().any(|v| {
                v.id != target.id
                    && v.category == target.category
                    && v.organization == target.organization
                    && v.provider_code == target.provider_code
                    && v.desired_state == PluginDesiredState::ActiveRequested
            });

        let mut assignments = self.assignments.write().await;
        let existing = assignments.iter_mut().find(|assignment| {
            assignment.workspace_id == input.workspace_id
                && assignment.provider_code == input.provider_code
        });
        let replaced = existing
            .as_ref()
            .map(|a| a.installation_id)
            .filter(|id| *id != target.id);
        let managed = managed
            || replaced
                .and_then(|id| installations.get(&id))
                .is_some_and(|v| v.contract_version == "1flowbase.extension-bus/v1");
        if active_system_sibling || (managed && replaced.is_some() && disabled) {
            return Err(ControlPlaneError::Conflict("plugin_installation_disabled").into());
        }
        if let Some(id) = replaced {
            if managed
                || self
                    .instances
                    .read()
                    .await
                    .values()
                    .any(|i| i.workspace_id == input.workspace_id && i.installation_id == id)
            {
                return Err(
                    ControlPlaneError::Conflict("plugin_assignment_switch_required").into(),
                );
            }
        }
        if !managed && disabled {
            return Err(ControlPlaneError::Conflict("plugin_installation_disabled").into());
        }
        if let Some(existing) = existing {
            existing.installation_id = input.installation_id;
            existing.assigned_by = input.actor_user_id;
            return Ok(existing.clone());
        }

        let record = PluginAssignmentRecord {
            id: Uuid::now_v7(),
            installation_id: input.installation_id,
            workspace_id: input.workspace_id,
            provider_code: input.provider_code.clone(),
            assigned_by: input.actor_user_id,
            created_at: OffsetDateTime::now_utc(),
        };
        assignments.push(record.clone());
        Ok(record)
    }

    async fn create_initial_assignment(
        &self,
        input: &CreatePluginAssignmentInput,
    ) -> Result<Option<PluginAssignmentRecord>> {
        let mut assignments = self.assignments.write().await;
        if assignments.iter().any(|assignment| {
            assignment.workspace_id == input.workspace_id
                && assignment.provider_code == input.provider_code
        }) {
            return Ok(None);
        }
        let record = PluginAssignmentRecord {
            id: Uuid::now_v7(),
            installation_id: input.installation_id,
            workspace_id: input.workspace_id,
            provider_code: input.provider_code.clone(),
            assigned_by: input.actor_user_id,
            created_at: OffsetDateTime::now_utc(),
        };
        assignments.push(record.clone());
        Ok(Some(record))
    }

    async fn list_assignments(&self, workspace_id: Uuid) -> Result<Vec<PluginAssignmentRecord>> {
        Ok(self
            .assignments
            .read()
            .await
            .iter()
            .filter(|assignment| assignment.workspace_id == workspace_id)
            .cloned()
            .collect())
    }

    async fn retire_unreferenced_installation(
        &self,
        input: &UpdatePluginDesiredStateInput,
    ) -> Result<Option<PluginInstallationRecord>> {
        self.retire_unreferenced_installation_with_policy(input, true)
            .await
    }

    async fn rollback_unreferenced_installation(
        &self,
        input: &UpdatePluginDesiredStateInput,
    ) -> Result<Option<PluginInstallationRecord>> {
        self.retire_unreferenced_installation_with_policy(input, false)
            .await
    }

    async fn reconcile_family_instances(&self, workspace_id: Uuid, target: Uuid) -> Result<u64> {
        let installations = self.installations.read().await;
        let selected = installations
            .get(&target)
            .ok_or(ControlPlaneError::NotFound("plugin_installation"))?;
        if selected.desired_state != PluginDesiredState::ActiveRequested
            || !self
                .assignments
                .read()
                .await
                .iter()
                .any(|a| a.workspace_id == workspace_id && a.installation_id == target)
        {
            return Ok(0);
        }
        let mut moved = 0;
        for row in self.instances.write().await.values_mut() {
            if row.workspace_id == workspace_id
                && row.installation_id != target
                && installations.get(&row.installation_id).is_some_and(|s| {
                    s.category == selected.category
                        && s.organization == selected.organization
                        && s.provider_code == selected.provider_code
                        && s.contract_version == selected.contract_version
                })
            {
                row.installation_id = target;
                row.protocol.clone_from(&selected.protocol);
                moved += 1;
            }
        }
        if moved > 0 {
            self.audit_events
                .write()
                .await
                .push("plugin.family_instances_reconciled".into());
        }
        Ok(moved)
    }

    async fn commit_provider_version_switch(
        &self,
        input: &control_plane_contracts::ports::CommitProviderVersionSwitchInput,
    ) -> Result<control_plane_contracts::ports::ProviderVersionSwitchOutcome> {
        use crate::ports::{ModelProviderRepository, UpsertModelProviderCatalogCacheInput};
        let currently_assigned = self
            .list_assignments(input.workspace_id)
            .await?
            .iter()
            .any(|a| {
                a.provider_code == input.provider_code
                    && a.installation_id == input.current_installation_id
            });
        if !currently_assigned {
            return Err(
                crate::errors::ControlPlaneError::Conflict("plugin_assignment_changed").into(),
            );
        }
        let target = self
            .get_installation(input.target_installation_id)
            .await?
            .ok_or(crate::errors::ControlPlaneError::NotFound(
                "plugin_installation",
            ))?;
        if target.desired_state == PluginDesiredState::Disabled {
            return Err(
                crate::errors::ControlPlaneError::Conflict("plugin_installation_disabled").into(),
            );
        }
        if !self
            .get_artifact_instance(&input.node_id, input.target_installation_id)
            .await?
            .is_some_and(|artifact| input.matches_active_artifact(&artifact))
        {
            return Err(crate::errors::ControlPlaneError::PluginUnavailable.into());
        }
        let migrated_count = if let Some((mode, source)) = input.provider_catalog {
            let migrated = {
                let mut instances = self.instances.write().await;
                let mut moved = Vec::new();
                for instance in instances.values_mut() {
                    if instance.workspace_id == input.workspace_id
                        && instance.provider_code == input.provider_code
                    {
                        instance.installation_id = input.target_installation_id;
                        instance.protocol = input.target_protocol.clone();
                        instance.updated_by = input.actor_user_id;
                        instance.updated_at = OffsetDateTime::now_utc();
                        moved.push(instance.clone());
                    }
                }
                moved
            };
            for instance in &migrated {
                self.upsert_catalog_cache(&UpsertModelProviderCatalogCacheInput {
                    provider_instance_id: instance.id,
                    model_discovery_mode: mode,
                    refresh_status: domain::ModelProviderCatalogRefreshStatus::Idle,
                    source,
                    models_json: serde_json::json!([]),
                    last_error_message: None,
                    refreshed_at: None,
                })
                .await?;
            }
            migrated.len()
        } else {
            0
        };
        self.create_assignment(&CreatePluginAssignmentInput {
            installation_id: input.target_installation_id,
            workspace_id: input.workspace_id,
            provider_code: input.provider_code.clone(),
            actor_user_id: input.actor_user_id,
        })
        .await?;
        let retired_previous = self
            .retire_unreferenced_installation(&UpdatePluginDesiredStateInput {
                installation_id: input.current_installation_id,
                desired_state: PluginDesiredState::Disabled,
                actor_user_id: input.actor_user_id,
            })
            .await?;
        {
            let mut artifacts = self.artifact_instances.write().await;
            for (key, artifact) in artifacts.iter_mut() {
                if key.0 == input.node_id
                    && (key.1 == input.current_installation_id
                        || key.1 == input.target_installation_id)
                {
                    artifact.is_current = key.1 == input.target_installation_id;
                    if key.1 == input.current_installation_id && retired_previous.is_some() {
                        artifact.runtime_status = domain::PluginRuntimeStatus::Inactive;
                        artifact.availability_status = domain::PluginAvailabilityStatus::Disabled;
                    }
                }
            }
        }
        Ok(
            control_plane_contracts::ports::ProviderVersionSwitchOutcome {
                migrated_instance_count: migrated_count,
                retired_previous,
            },
        )
    }

    async fn list_referenced_installation_ids(&self) -> Result<Vec<Uuid>> {
        let mut ids = std::collections::BTreeSet::new();
        ids.extend(
            self.assignments
                .read()
                .await
                .iter()
                .map(|record| record.installation_id),
        );
        ids.extend(
            self.instances
                .read()
                .await
                .values()
                .map(|record| record.installation_id),
        );
        ids.extend(
            self.native_targets
                .read()
                .await
                .iter()
                .map(|record| record.installation_id),
        );
        let now = OffsetDateTime::now_utc();
        ids.extend(
            self.preview_sessions
                .read()
                .await
                .values()
                .filter(|record| record.expires_at > now)
                .filter_map(|record| record.installation_id),
        );
        Ok(ids.into_iter().collect())
    }

    async fn list_active_workspace_assignments(&self) -> Result<Vec<PluginAssignmentRecord>> {
        let active: std::collections::HashSet<_> = self
            .list_installations()
            .await?
            .into_iter()
            .filter(|i| i.desired_state == PluginDesiredState::ActiveRequested)
            .map(|i| i.id)
            .collect();
        let mut assignments: Vec<_> = self
            .assignments
            .read()
            .await
            .iter()
            .filter(|a| active.contains(&a.installation_id))
            .cloned()
            .collect();
        assignments.sort_by_key(|a| (a.workspace_id, a.installation_id));
        Ok(assignments)
    }

    async fn list_assigned_installation_ids(&self) -> Result<Vec<Uuid>> {
        if *self.fail_worker_demand_query.read().await {
            anyhow::bail!("all-workspace demand query unavailable");
        }
        let mut installation_ids = self
            .assignments
            .read()
            .await
            .iter()
            .map(|assignment| assignment.installation_id)
            .collect::<Vec<_>>();
        installation_ids.sort_unstable();
        installation_ids.dedup();
        Ok(installation_ids)
    }

    async fn create_task(&self, input: &CreatePluginTaskInput) -> Result<PluginTaskRecord> {
        let now = OffsetDateTime::now_utc();
        let status_override = *self.created_task_status_override.read().await;
        let record = PluginTaskRecord {
            id: input.task_id,
            installation_id: input.installation_id,
            workspace_id: input.workspace_id,
            provider_code: input.provider_code.clone(),
            task_kind: input.task_kind,
            status: status_override.unwrap_or(input.status),
            status_message: input.status_message.clone(),
            detail_json: input.detail_json.clone(),
            created_by: input.actor_user_id,
            created_at: now,
            updated_at: now,
            finished_at: None,
        };
        self.tasks.write().await.insert(record.id, record.clone());
        Ok(record)
    }

    async fn update_task_status(
        &self,
        input: &UpdatePluginTaskStatusInput,
    ) -> Result<PluginTaskRecord> {
        let mut tasks = self.tasks.write().await;
        let task = tasks
            .get_mut(&input.task_id)
            .ok_or(ControlPlaneError::NotFound("plugin_task"))?;
        task.status = input.status;
        task.status_message = input.status_message.clone();
        task.detail_json = input.detail_json.clone();
        task.updated_at = OffsetDateTime::now_utc();
        task.finished_at = input.status.is_terminal().then_some(task.updated_at);
        Ok(task.clone())
    }

    async fn get_task(&self, task_id: Uuid) -> Result<Option<PluginTaskRecord>> {
        Ok(self.tasks.read().await.get(&task_id).cloned())
    }

    async fn list_tasks(&self) -> Result<Vec<PluginTaskRecord>> {
        Ok(self.tasks.read().await.values().cloned().collect())
    }
}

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

#[path = "repository/authentication.rs"]
mod authentication;
#[path = "repository/provider_repository.rs"]
mod provider_repository;
