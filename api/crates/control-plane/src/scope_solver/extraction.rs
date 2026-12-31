use super::*;
use extension_contracts::extension_bus::{ContributionMode, ModuleDescriptor};
use plugin_framework::{
    HostExtensionContributionManifest, PluginManifestV1, PluginResourceAccess,
    PluginResourceCollection,
};
fn write(a: PluginResourceAccess) -> bool {
    a == PluginResourceAccess::ReadWrite
}
fn collections(input: &[PluginResourceCollection]) -> BTreeMap<String, bool> {
    input
        .iter()
        .map(|c| (c.collection_code.clone(), write(c.access)))
        .collect()
}
impl ScopeCandidate {
    pub fn family(id: Uuid, organization: &str, plugin_code: &str) -> Self {
        Self {
            id,
            unary_fault: None,
            claimed_keys: BTreeSet::from([ScopeExclusiveKey::Family {
                organization: organization.into(),
                plugin_code: plugin_code.into(),
            }]),
            provided_symbols: BTreeSet::from([Symbol::Family(
                organization.into(),
                plugin_code.into(),
            )
            .into()]),
            requirements: Vec::new(),
        }
    }
    pub fn add_module(&mut self, module: &ModuleDescriptor) {
        use ScopeExclusiveKey as K;
        self.claimed_keys
            .insert(K::Module(module.module_id.as_str().into()));
        self.provided_symbols.insert(
            Symbol::Module(
                module.module_id.as_str().into(),
                module.module_version.as_str().into(),
            )
            .into(),
        );
        for dep in &module.dependencies {
            self.requirements
                .push(ScopeRequirement::Symbol(Symbol::Module(
                    dep.module_id.as_str().into(),
                    dep.required_version.as_str().into(),
                )));
        }
        for point in &module.extension_points {
            let id = point.point_id.as_str();
            self.claimed_keys.insert(K::ExtensionPoint(id.into()));
            self.provided_symbols
                .insert(Symbol::ExtensionPoint(id.into()).into());
        }
        for c in &module.contributions {
            let id = c.contribution_id.as_str();
            self.claimed_keys.insert(K::Contribution(id.into()));
            self.provided_symbols
                .insert(Symbol::Contribution(id.into()).into());
        }
        for c in &module.contributions {
            let point = c.point_id.as_str();
            if c.mode == ContributionMode::Override {
                self.claimed_keys.insert(K::OverridePoint(point.into()));
            }
            for target in std::iter::once(Symbol::ExtensionPoint(point.into())).chain(
                c.ordering
                    .before
                    .iter()
                    .chain(&c.ordering.after)
                    .map(|id| Symbol::Contribution(id.as_str().into())),
            ) {
                // Local targets are grounded by the same atomic package; the bus compiler orders its contributions.
                if !self.provided_symbols.contains(&target.clone().into()) {
                    self.requirements.push(ScopeRequirement::Symbol(target));
                }
            }
        }
    }
    pub fn from_manifest(
        id: Uuid,
        m: &PluginManifestV1,
        host: Option<&HostExtensionContributionManifest>,
        unary_fault: Option<PluginFaultDiagnosis>,
    ) -> anyhow::Result<Self> {
        use ScopeExclusiveKey as K;
        let code = m.plugin_code()?;
        let mut c = Self::family(id, &m.publisher_namespace, code);
        c.unary_fault = unary_fault;
        if let Some(managed) = &m.managed {
            c.add_module(&managed.module);
        }
        for dep in &m.plugin_dependencies {
            c.requirements.push(ScopeRequirement::Symbol(Symbol::Family(
                dep.publisher_namespace.clone(),
                dep.plugin_code.clone(),
            )));
        }
        for e in &m.resource_exports {
            c.provided_symbols.insert(ProviderKey {
                symbol: Symbol::Resource(
                    m.publisher_namespace.clone(),
                    code.into(),
                    e.resource_code.clone(),
                ),
                export: Some(ResourceGrant {
                    collections: collections(&e.collections),
                    records: e
                        .record_resources
                        .iter()
                        .map(|r| {
                            (
                                r.resource_code.clone(),
                                RecordBinding {
                                    collection_code: r.collection_code.clone(),
                                    id_field: r.id_field.clone(),
                                },
                            )
                        })
                        .collect(),
                    credentials: e.credentials.map(write),
                }),
            });
        }
        for i in m.resource_imports.iter().filter(|i| !i.is_optional()) {
            c.requirements.push(ScopeRequirement::Resource {
                symbol: Symbol::Resource(
                    i.provider.publisher_namespace.clone(),
                    i.provider.plugin_code.clone(),
                    i.resource_code.clone(),
                ),
                collections: collections(&i.collections),
                records: i
                    .record_resources
                    .iter()
                    .map(|code| {
                        let binding = m
                            .managed_service
                            .iter()
                            .flat_map(|s| &s.record_resources)
                            .find(|r| &r.resource_code == code)
                            .ok_or_else(|| {
                                anyhow::anyhow!("import has no declared record binding: {code}")
                            })?;
                        Ok((
                            code.clone(),
                            RecordBinding {
                                collection_code: binding.collection_code.clone(),
                                id_field: binding.id_field.clone(),
                            },
                        ))
                    })
                    .collect::<anyhow::Result<_>>()?,
                credentials: i.credentials.map(write),
            });
        }
        c.claimed_keys.extend(
            m.settings_pages
                .iter()
                .map(|p| K::SettingsFeature(p.feature_id.clone())),
        );
        c.claimed_keys.extend(
            m.shell_surfaces
                .iter()
                .map(|s| K::ShellSurface(format!("{code}:{}", s.contribution_code))),
        );
        if let Some(s) = &m.managed_service {
            if let Some(f) = &s.feature {
                c.claimed_keys
                    .insert(K::SettingsFeature(f.feature_id.clone()));
            }
            for op in &s.operations {
                c.claimed_keys.insert(K::Interface(op.interface_id.clone()));
                c.claimed_keys.insert(K::http_route(&op.method, &op.path));
                if op.stream.is_some() {
                    c.claimed_keys.insert(K::http_route("GET", &op.path));
                }
            }
        }
        if let Some(h) = host {
            c.claimed_keys.extend(
                h.settings_features
                    .iter()
                    .map(|f| K::SettingsFeature(f.feature_id.clone())),
            );
            for op in &h.interface_operations {
                c.claimed_keys.insert(K::Interface(op.operation_id.clone()));
                c.claimed_keys
                    .insert(K::http_route(op.method.as_str(), &op.path));
            }
            c.claimed_keys
                .extend(h.routes.iter().map(|r| K::http_route(&r.method, &r.path)));
        }
        Ok(c)
    }
}
