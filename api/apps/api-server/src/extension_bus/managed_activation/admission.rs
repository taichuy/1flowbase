use super::*;
use control_plane::plugin_management::scope_solver::*;
use domain::{
    PluginArtifactInstanceRecord as Slot, PluginFaultDiagnosis as Fault,
    PluginFaultDomain::{Contract, Node},
    PluginQuarantineReasonCode as Reason,
};
use std::collections::BTreeSet;

pub(in super::super) type Expected = BTreeMap<(Uuid, Uuid), (i64, time::OffsetDateTime)>;
#[derive(Clone, Default)]
pub(in super::super) struct LowerLayer {
    pub keys: BTreeSet<ScopeExclusiveKey>,
    pub symbols: BTreeSet<ProviderKey>,
    sealed_slots: BTreeMap<ExtensionPointId, ScopeExclusiveKey>,
    pub system_modules: Vec<ModuleDescriptor>,
    pub system_grants: BTreeMap<ContributionId, ManagedContributionAuthority>,
    system: Vec<ScopeCandidate>,
}
#[derive(Default)]
pub(in super::super) struct Partition {
    pub activated: BTreeMap<ManagedExecutionIdentity, ManagedExecutionHandle>,
    pub admitted: BTreeSet<(Uuid, Uuid)>,
    pub grants: BTreeMap<(Uuid, Uuid, ContributionId), ManagedContributionAuthority>,
    pub expected: Expected,
    pub slots: BTreeMap<Uuid, Option<Slot>>,
    pub faults: BTreeMap<(Uuid, Uuid), Fault>,
}
impl Partition {
    pub(in super::super) fn check_partition(&self, members: &BTreeSet<(Uuid, Uuid)>) -> Result<()> {
        anyhow::ensure!(
            self.admitted.len() + self.faults.len() == members.len()
                && members
                    .iter()
                    .all(|key| self.admitted.contains(key) ^ self.faults.contains_key(key)),
            "managed scope partition changed"
        );
        Ok(())
    }
    pub(in super::super) fn node_outcomes(&self) -> (BTreeSet<Uuid>, BTreeMap<Uuid, Fault>) {
        let admitted = self
            .admitted
            .iter()
            .map(|(id, _)| *id)
            .collect::<BTreeSet<_>>();
        let mut faults = BTreeMap::new();
        for ((id, _), f) in &self.faults {
            if !admitted.contains(id) {
                faults.entry(*id).or_insert_with(|| f.clone());
            }
        }
        (admitted, faults)
    }
    pub(in super::super) fn check_slot(
        &self,
        id: Uuid,
        lease: &dyn ContributionAuthorityLease,
    ) -> Result<()> {
        let fields = |s: &Slot| {
            (
                s.artifact_status,
                s.manifest_fingerprint.clone(),
                s.local_version.clone(),
                s.local_checksum.clone(),
            )
        };
        anyhow::ensure!(
            self.slots
                .get(&id)
                .context("missing observed node slot")?
                .as_ref()
                .map(fields)
                == lease.node_artifact(id).map(fields),
            "managed quarantine slot changed during preparation"
        );
        Ok(())
    }
}
fn fault(domain: domain::PluginFaultDomain, reason: Reason, error: impl ToString) -> Fault {
    Fault {
        fault_domain: domain,
        reason_code: reason,
        detail: Some(error.to_string()),
    }
}
impl ManagedExtensionComposition {
    async fn unary_package(
        &self,
        installation: domain::PluginInstallationRecord,
        authority: domain::PluginContributionAuthoritySnapshot,
        slot: Option<Slot>,
        partition: &mut Partition,
        candidate: &mut ScopeCandidate,
    ) -> std::result::Result<PreparedPackage, Fault> {
        let local = slot.ok_or(Fault {
            fault_domain: Node,
            reason_code: Reason::ArtifactMissing,
            detail: None,
        })?;
        if !local.artifact_status.is_ready()
            || domain::has_local_artifact_warning(local.last_error.as_deref())
        {
            if let Some(f) = Fault::from_artifact_state(
                domain::PluginDesiredState::ActiveRequested,
                local.artifact_status,
                local.runtime_status,
                local.last_error.as_deref(),
            ) {
                return Err(f);
            }
        }
        let contract = |e| fault(Contract, Reason::ManifestIncompatible, e);
        let path = local
            .local_path
            .as_ref()
            .ok_or_else(|| fault(Node, Reason::ArtifactMissing, "no local path"))?;
        let raw = tokio::fs::read(Path::new(path).join("manifest.yaml"))
            .await
            .map_err(|e| fault(Node, Reason::ArtifactCorrupted, e))?;
        let mut manifest: PluginManifestV1 = plugin_framework::parse_plugin_manifest(
            std::str::from_utf8(&raw).map_err(|e| contract(e.to_string()))?,
        )
        .map_err(|e| contract(e.to_string()))?;
        *candidate = ScopeCandidate::from_manifest(installation.id, &manifest, None, None)
            .map_err(|e| contract(e.to_string()))?;
        if let Some(fault) = control_plane::plugin_management::installed_host_compatibility_fault(
            &manifest.minimum_host_version,
            &installation.metadata_json,
        ) {
            return Err(fault);
        }
        validate_durable_declarations(&installation, &manifest)
            .map_err(|e| fault(Contract, Reason::ArtifactMismatched, e))?;
        validate_console_assets(Path::new(path), &mut manifest, &installation)
            .map_err(|e| fault(Node, Reason::ArtifactCorrupted, e))?;
        let code = manifest
            .plugin_code()
            .map_err(|e| contract(e.to_string()))?
            .to_owned();
        let versioned = manifest
            .versioned_plugin_id()
            .map_err(|e| contract(e.to_string()))?;
        let managed = manifest
            .managed
            .ok_or_else(|| contract("missing managed declaration".into()))?;
        if installation.organization != manifest.publisher_namespace
            || code != installation.provider_code
            || installation.plugin_id != versioned
            || installation.plugin_version != manifest.version
            || installation.provider_code != managed.module.module_id.as_str()
            || serde_json::to_value(&managed).map_err(|e| contract(e.to_string()))?
                != installation.metadata_json["managed"]
        {
            return Err(fault(
                Contract,
                Reason::ArtifactMismatched,
                "durable identity differs from installed manifest",
            ));
        }
        control_plane::plugin_management::validate_installed_plugin_artifact(&installation, &local)
            .await
            .map_err(|e| fault(Node, Reason::ArtifactCorrupted, e))?;
        if managed
            .module
            .extension_points
            .iter()
            .any(|pt| !pt.is_managed_composition_event(&managed.module.module_id))
        {
            return Err(contract("managed point exceeds host namespace".into()));
        }
        for c in &managed.module.contributions {
            let permissions = self
                .policy
                .effective_permissions(&installation, authority.workspace_id, c, &authority)
                .map_err(|e| fault(Contract, Reason::AuthorizationMissing, e))?;
            let subject = managed_subject(
                installation.id,
                authority.workspace_id,
                c.contribution_id.clone(),
            )
            .map_err(|e| contract(e.to_string()))?;
            partition.grants.insert(
                (
                    installation.id,
                    authority.workspace_id,
                    c.contribution_id.clone(),
                ),
                ManagedContributionAuthority {
                    permissions,
                    subject,
                    revision: authority.revision,
                },
            );
        }
        Ok(PreparedPackage {
            installation,
            local_artifact: local,
            manifest: managed,
            artifact_fingerprint: ManagedArtifactFingerprint::from_bytes(&raw),
        })
    }
}

pub(in super::super) type Input = (
    domain::PluginInstallationRecord,
    domain::PluginContributionAuthoritySnapshot,
);
pub(in super::super) fn inventory(lease: &dyn ContributionAuthorityLease) -> Result<Vec<Input>> {
    lease
        .snapshots()
        .iter()
        .map(|s| {
            Ok((
                lease
                    .installation(s.installation_id)
                    .context("missing managed inventory row")?
                    .clone(),
                s.clone(),
            ))
        })
        .collect()
}
/// The compiler selects overrides before counting contributions. Only a sealed point's
/// append cardinality is unconditionally an exclusive claim; a trusted override is a selector.
fn sealed_slot(p: &ExtensionPointDescriptor) -> Option<ScopeExclusiveKey> {
    (p.override_policy == OverridePolicy::Sealed && !p.cardinality.accepts(2))
        .then(|| ScopeExclusiveKey::OverridePoint(p.point_id.as_str().into()))
}
impl LowerLayer {
    pub(in super::super) fn system_only(&self) -> Self {
        let mut local = Self {
            system_modules: self.system_modules.clone(),
            system_grants: self.system_grants.clone(),
            ..Self::default()
        };
        for c in &self.system {
            local.extend(c);
        }
        local
    }
    pub(in super::super) fn interface_module(&self) -> Result<ModuleDescriptor> {
        Ok(compile_managed_interface_module(
            self.keys.iter().filter_map(|key| match key {
                ScopeExclusiveKey::Interface(id) => Some(id.as_str()),
                _ => None,
            }),
        )?)
    }
    fn extend_interface_points(&mut self) -> Result<()> {
        let module = self.interface_module()?;
        self.symbols.extend(
            module
                .extension_points
                .into_iter()
                .map(|p| ProviderKey::from(Symbol::ExtensionPoint(p.point_id.as_str().into()))),
        );
        self.symbols.insert(
            Symbol::Module(
                module.module_id.as_str().into(),
                module.module_version.as_str().into(),
            )
            .into(),
        );
        Ok(())
    }
    fn extend(&mut self, c: &ScopeCandidate) {
        self.keys.extend(c.claimed_keys.iter().cloned());
        self.symbols.extend(c.provided_symbols.iter().cloned());
    }
}
impl ManagedExtensionComposition {
    pub(in super::super) async fn scope_inventory(&self, workspace: Uuid) -> Result<Vec<Input>> {
        let lease = self
            .store
            .lock_contribution_authority_batch(&[workspace], &[], &Default::default(), false, None)
            .await?;
        let rows = inventory(lease.as_ref())?;
        lease.release().await?;
        Ok(rows)
    }
    pub(in super::super) async fn add_published_system(
        &self,
        layer: &mut LowerLayer,
    ) -> Result<()> {
        let state = self.snapshots.lock().await;
        layer.system_modules = state.system_layer.system_modules.clone();
        layer.system_grants = state.system_layer.system_grants.clone();
        layer.keys.extend(state.system_layer.keys.iter().cloned());
        layer
            .symbols
            .extend(state.system_layer.symbols.iter().cloned());
        if self.interface_module.get().is_some() || self.host_reserved_keys.get().is_some() {
            layer.extend_interface_points()?;
        }
        Ok(())
    }
    pub(in super::super) fn host_layer(&self) -> Result<LowerLayer> {
        let mut host = ScopeCandidate {
            id: domain::SYSTEM_SCOPE_ID,
            unary_fault: None,
            claimed_keys: Default::default(),
            provided_symbols: Default::default(),
            requirements: Vec::new(),
        };
        for module in self.base_modules.iter().chain(self.interface_module.get()) {
            host.add_module(module);
        }
        let modules = || self.base_modules.iter().chain(self.interface_module.get());
        let sealed_slots: BTreeMap<_, _> = modules()
            .flat_map(|m| &m.extension_points)
            .filter_map(|p| sealed_slot(p).map(|key| (p.point_id.clone(), key)))
            .collect();
        host.claimed_keys.extend(
            modules()
                .filter(|m| m.activation == ModuleActivationDeclaration::Active)
                .flat_map(|m| &m.contributions)
                .filter_map(|c| sealed_slots.get(&c.point_id).cloned()),
        );
        host.claimed_keys
            .extend(self.host_reserved_keys.get().into_iter().flatten().cloned());
        let layer = LowerLayer {
            sealed_slots,
            keys: host.claimed_keys,
            symbols: host.provided_symbols,
            ..Default::default()
        };
        let mut layer = layer;
        if self.interface_module.get().is_none() && self.host_reserved_keys.get().is_some() {
            layer.extend_interface_points()?;
        }
        Ok(layer)
    }
    pub(in super::super) async fn resolve_scope(
        &self,
        (workspace, rows): (Uuid, Vec<Input>),
        exclude: Option<Uuid>,
        lower: &mut LowerLayer,
        partition: &mut Partition,
        owned: &[ManagedExecutionHandle],
        created: &mut Vec<ManagedExecutionHandle>,
    ) -> Result<Vec<PreparedPackage>> {
        let mut nodes = Vec::with_capacity(rows.len());
        let mut packages = BTreeMap::new();
        for (installation, authority) in rows {
            let id = installation.id;
            let slot = match partition.slots.entry(id) {
                std::collections::btree_map::Entry::Occupied(e) => e.get().clone(),
                std::collections::btree_map::Entry::Vacant(e) => e
                    .insert(self.store.get_artifact_instance(&self.node_id, id).await?)
                    .clone(),
            };
            partition.expected.insert(
                (id, workspace),
                (authority.revision, installation.updated_at),
            );
            if Some(id) == exclude {
                continue;
            }
            let mut fallback = ScopeCandidate::family(
                id,
                &installation.organization,
                installation
                    .plugin_id
                    .split_once('@')
                    .map_or(installation.plugin_id.as_str(), |(code, _)| code),
            );
            if let Some(module) = installation
                .metadata_json
                .get("managed")
                .and_then(|m| m.get("module"))
            {
                if let Ok(module) = serde_json::from_value(module.clone()) {
                    fallback.add_module(&module);
                }
            }
            match self
                .unary_package(installation, authority, slot, partition, &mut fallback)
                .await
            {
                Ok(package) => {
                    for c in &package.manifest.module.contributions {
                        if let Some(key) = lower.sealed_slots.get(&c.point_id) {
                            if c.mode == ContributionMode::Override {
                                fallback.unary_fault = Some(fault(
                                    Contract,
                                    Reason::ManifestIncompatible,
                                    "override of a sealed extension point",
                                ));
                                break;
                            }
                            if !fallback.claimed_keys.insert(key.clone()) {
                                fallback.unary_fault = Some(fault(
                                    domain::PluginFaultDomain::Graph,
                                    Reason::ResourceConflict,
                                    "multiple declarations for a single slot",
                                ));
                                break;
                            }
                        }
                    }
                    packages.insert(id, package);
                    nodes.push(fallback);
                }
                Err(f) => {
                    fallback.unary_fault = Some(f);
                    nodes.push(fallback);
                }
            }
        }
        let mut solution = solve_scope_composition(&lower.keys, &lower.symbols, &nodes);
        let order = solution.admitted_order.clone();
        for id in order {
            if solution.quarantined.contains_key(&id) {
                continue;
            }
            let package = &packages[&id];
            let start = created.len();
            if let Err(e) = self
                .activate_package(workspace, package, owned, created, partition)
                .await
            {
                use runtime_core::runtime_backend::RuntimeBackendError as Backend;
                if matches!(
                    e.downcast_ref::<Backend>(),
                    Some(
                        Backend::MissingBackend
                            | Backend::DuplicateBackend
                            | Backend::Unavailable(_)
                            | Backend::UnsupportedOperation(_)
                    )
                ) {
                    return Err(e);
                }
                for handle in created[start..].iter().rev() {
                    self.backend.deactivate_managed_contribution(handle).await?;
                }
                created.truncate(start);
                solution = prune_runtime_failures(
                    solution,
                    &BTreeMap::from([(id, fault(Node, Reason::RuntimeActivationFailed, e))]),
                );
            }
        }
        partition.faults.extend(
            solution
                .quarantined
                .into_iter()
                .map(|(id, f)| ((id, workspace), f)),
        );
        if workspace == domain::SYSTEM_SCOPE_ID {
            for c in nodes
                .iter()
                .filter(|c| !partition.faults.contains_key(&(c.id, workspace)))
            {
                lower.extend(c);
                lower.system.push(c.clone());
                let p = &packages[&c.id];
                let mut module = p.manifest.module.clone();
                module.activation = ModuleActivationDeclaration::Active;
                module.granted_permissions.clear();
                for contribution in &module.contributions {
                    let key = (c.id, workspace, contribution.contribution_id.clone());
                    lower.system_grants.insert(
                        contribution.contribution_id.clone(),
                        partition.grants[&key].clone(),
                    );
                }
                lower.system_modules.push(module);
            }
        }
        if workspace == domain::SYSTEM_SCOPE_ID && !lower.system.is_empty() {
            lower.extend_interface_points()?;
        }
        partition
            .admitted
            .extend(solution.admitted_order.iter().map(|id| (*id, workspace)));
        Ok(solution
            .admitted_order
            .into_iter()
            .map(|id| {
                packages
                    .remove(&id)
                    .expect("admitted package passed unary checks")
            })
            .collect())
    }
    async fn activate_package(
        &self,
        workspace: Uuid,
        p: &PreparedPackage,
        owned: &[ManagedExecutionHandle],
        created: &mut Vec<ManagedExecutionHandle>,
        partition: &mut Partition,
    ) -> Result<()> {
        let mut requests = Vec::with_capacity(p.manifest.module.contributions.len());
        for c in &p.manifest.module.contributions {
            let identity = execution_identity(workspace, p, c)?;
            if !partition.activated.contains_key(&identity) {
                requests.push(RuntimeManagedActivation {
                    plugin_id: p.installation.plugin_id.clone(),
                    artifact: RuntimeArtifactReference::new(p.installation.id.to_string())?,
                    identity,
                });
            }
        }
        let mut mounted = Vec::with_capacity(requests.len());
        let result = self
            .backend
            .activate_managed_package(requests, &mut mounted)
            .await;
        // Always register a partially mounted prefix for the existing rollback path.
        for handle in mounted {
            if !owned.contains(&handle) {
                created.push(handle.clone());
            }
            partition
                .activated
                .insert(handle.identity().clone(), handle);
        }
        result?;
        Ok(())
    }
}
pub(in super::super) fn execution_identity(
    workspace: Uuid,
    p: &PreparedPackage,
    c: &ContributionDescriptor,
) -> Result<ManagedExecutionIdentity> {
    Ok(ManagedExecutionIdentity::new(
        ManagedInstallationId::new(p.installation.id.to_string())?,
        ManagedWorkspaceId::new(workspace.to_string())?,
        c.contribution_id.clone(),
        p.artifact_fingerprint.clone(),
        p.manifest
            .execution_binding_fingerprint(&c.contribution_id)?,
    ))
}

fn validate_durable_declarations(
    installation: &domain::PluginInstallationRecord,
    m: &PluginManifestV1,
) -> Result<()> {
    let empty = serde_json::json!([]);
    for (key, value) in [
        (
            "plugin_dependencies",
            serde_json::to_value(&m.plugin_dependencies)?,
        ),
        (
            "resource_exports",
            serde_json::to_value(&m.resource_exports)?,
        ),
        (
            "resource_imports",
            serde_json::to_value(&m.resource_imports)?,
        ),
    ] {
        anyhow::ensure!(
            installation.metadata_json.get(key).unwrap_or(&empty) == &value,
            "durable {key} differs from installed manifest"
        );
    }
    if !m.resource_imports.is_empty() || !m.resource_exports.is_empty() {
        anyhow::ensure!(
            installation
                .metadata_json
                .get("data_models")
                .unwrap_or(&empty)
                == &serde_json::to_value(&m.data_models)?,
            "durable data models differ from installed manifest"
        );
    }
    Ok(())
}
fn validate_console_assets(
    root: &Path,
    m: &mut PluginManifestV1,
    installation: &domain::PluginInstallationRecord,
) -> Result<()> {
    use sha2::{Digest, Sha256};
    if m.managed_service.is_none() && m.shell_surfaces.is_empty() {
        return Ok(());
    }
    plugin_framework::validate_frontend_module_assets(root, m)?;
    plugin_framework::resolve_plugin_frontend_sources(root, m)?;
    for surface in &m.shell_surfaces {
        let source = plugin_framework::read_plugin_shell_surface_source(root, surface)?;
        let digest = format!(
            "{:x}",
            base16ct::HexDisplay(&Sha256::digest(source.as_bytes()))
        );
        anyhow::ensure!(
            installation.metadata_json["shell_surface_source_sha256"][&surface.contribution_code]
                .as_str()
                == Some(digest.as_str()),
            "shell surface digest mismatch"
        );
    }
    for page in &m.settings_pages {
        plugin_framework::read_plugin_settings_page_source(root, page)?;
    }
    Ok(())
}

#[cfg(test)]
#[path = "_tests/admission_partition.rs"]
mod partition_tests;
