use access_control::*;
use plugin_framework::{ManagedServiceManifest, PluginSettingsPageManifest};
use std::sync::{Arc, OnceLock};

#[derive(Debug, Clone)]
pub struct ManagedServiceDefinition {
    pub root_workspace_only: bool,
    pub resource_imports: Vec<control_plane::plugin_management::ResolvedPluginResource>,
    pub installation_id: uuid::Uuid,
    pub publisher_namespace: String,
    pub data_models: Vec<extension_contracts::PluginDataModelContribution>,
    pub plugin_code: String,
    pub plugin_version: String,
    pub display_name: String,
    pub description: String,
    pub declaration: ManagedServiceManifest,
    pub pages: Vec<PluginSettingsPageManifest>,
}

/// Registration clones (surfaces, dispatch, MCP and adapters) share one frozen definition.
/// Plans refer only to the definition, never back to the table that owns them.
#[derive(Debug, Clone)]
pub struct ManagedServiceRegistration {
    definition: Arc<ManagedServiceDefinition>,
    plans: Arc<OnceLock<Vec<Arc<ManagedOperationPlan>>>>,
}

#[derive(Debug)]
pub struct ManagedOperationPlan {
    definition: Arc<ManagedServiceDefinition>,
    index: usize,
    pub document_input: Option<serde_json::Value>,
}

impl std::ops::Deref for ManagedOperationPlan {
    type Target = plugin_framework::ManagedServiceOperation;
    fn deref(&self) -> &Self::Target {
        &self.definition.declaration.operations[self.index]
    }
}

impl std::ops::Deref for ManagedServiceRegistration {
    type Target = ManagedServiceDefinition;
    fn deref(&self) -> &Self::Target {
        &self.definition
    }
}

// Fixtures edit cloned candidates before publication. Never reuse the old projection.
#[cfg(any(test, feature = "test-support"))]
impl std::ops::DerefMut for ManagedServiceRegistration {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.plans = Arc::default();
        Arc::make_mut(&mut self.definition)
    }
}

impl ManagedServiceRegistration {
    pub fn new(definition: ManagedServiceDefinition) -> Self {
        Self {
            definition: Arc::new(definition),
            plans: Arc::default(),
        }
    }

    pub fn operation_plans(
        &self,
        document_input: fn(&plugin_framework::ManagedServiceOperation) -> Option<serde_json::Value>,
    ) -> &[Arc<ManagedOperationPlan>] {
        self.plans.get_or_init(|| {
            self.declaration
                .operations
                .iter()
                .enumerate()
                .map(|(index, operation)| {
                    Arc::new(ManagedOperationPlan {
                        definition: self.definition.clone(),
                        index,
                        document_input: document_input(operation),
                    })
                })
                .collect()
        })
    }

    pub fn resource_owner(
        &self,
        resource: &plugin_framework::ManagedServiceRecordResource,
    ) -> (&str, &str, &str) {
        self.resource_imports
            .iter()
            .find(|import| {
                import.record_resources.iter().any(|r| {
                    r.resource_code == resource.resource_code
                        && r.collection_code == resource.collection_code
                        && r.id_field == resource.id_field
                })
            })
            .map(|import| import.owner())
            .unwrap_or((
                &self.publisher_namespace,
                &self.plugin_code,
                &self.plugin_version,
            ))
    }
    pub fn resource_data_models(
        &self,
        resource: &plugin_framework::ManagedServiceRecordResource,
    ) -> &[extension_contracts::PluginDataModelContribution] {
        self.resource_imports
            .iter()
            .find(|import| {
                import.record_resources.iter().any(|r| {
                    r.resource_code == resource.resource_code
                        && r.collection_code == resource.collection_code
                        && r.id_field == resource.id_field
                })
            })
            .map(|import| import.data_models.as_slice())
            .unwrap_or(&self.data_models)
    }

    pub fn owner(&self) -> SettingsFeatureOwner {
        SettingsFeatureOwner {
            kind: SettingsFeatureOwnerKind::ManagedService,
            owner_id: self.plugin_code.clone(),
            version: self.plugin_version.clone(),
        }
    }
    pub fn feature(&self) -> Option<SettingsFeatureRegistration> {
        if self.pages.is_empty() {
            return None;
        }
        let f = self.declaration.feature.as_ref()?;
        Some(SettingsFeatureRegistration {
            root_workspace_only: self.root_workspace_only,
            feature_id: f.feature_id.clone(),
            owner: self.owner(),
            lifecycle: SettingsFeatureLifecycle::Active,
            console_surface: SettingsFeatureConsoleSurface {
                route_id: f.route_id.clone(),
                surface_key: format!("managed-service:{}", self.plugin_code),
                path: f.path.clone(),
                label_key: f.label.clone(),
                description_key: f.description.clone(),
                order: 1000,
            },
            api_routes: self
                .declaration
                .operations
                .iter()
                .map(|op| SettingsApiRoute {
                    method: op.method.clone(),
                    path: op.path.clone(),
                })
                .collect(),
        })
    }
    pub fn locale_catalog(&self) -> ConsoleLocaleCatalogContribution {
        if let Some(feature) = self.feature() {
            // Settings surfaces may have different captions; their permissions still belong to
            // the one plugin group.
            let mut contribution = self.plugin_locale_catalog();
            for text in [
                feature.console_surface.label_key,
                feature.console_surface.description_key,
            ] {
                if !contribution
                    .texts
                    .iter()
                    .any(|existing| existing.reference == text)
                {
                    contribution.texts.push(ConsoleLocaleText {
                        reference: text.clone(),
                        en_us: text.clone(),
                        zh_hans: text,
                    });
                }
            }
            return contribution;
        }
        self.plugin_locale_catalog()
    }
    fn plugin_locale_catalog(&self) -> ConsoleLocaleCatalogContribution {
        let texts = [&self.display_name, &self.description]
            .into_iter()
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .map(|text| ConsoleLocaleText {
                reference: text.clone(),
                en_us: text.clone(),
                zh_hans: text.clone(),
            })
            .collect();
        ConsoleLocaleCatalogContribution {
            owner: self.owner(),
            lifecycle: SettingsFeatureLifecycle::Active,
            texts,
            policy_groups: Vec::new(),
            plugin_groups: vec![ConsoleOtherPolicyGroupDisplay {
                group_id: self.plugin_code.clone(),
                label_ref: self.display_name.clone(),
                description_ref: self.description.clone(),
            }],
        }
    }
    pub fn operations(&self) -> Vec<ConsoleOperationRegistration> {
        self.declaration
            .operations
            .iter()
            .enumerate()
            .map(|(index, op)| ConsoleOperationRegistration {
                root_workspace_only: self.root_workspace_only,
                operation_id: op.interface_id.clone(),
                authorization_profile_id: Some(op.interface_id.clone()),
                owner: self.owner(),
                lifecycle: SettingsFeatureLifecycle::Active,
                policy_group: ConsolePolicyGroup::Plugin(self.plugin_code.clone()),
                order: index as i32,
                routes: vec![ConsoleRouteBinding {
                    method: op.method.clone(),
                    path: op.path.clone(),
                }],
                authorization: ConsoleAuthorization::Simple,
            })
            .collect()
    }
    pub fn metadata(&self) -> Vec<ConsoleInterfaceRegistration> {
        self.declaration
            .operations
            .iter()
            .flat_map(|op| {
                let mut rows = vec![ConsoleInterfaceRegistration {
                interface_id: op.interface_id.clone(),
                route: ConsoleRouteBinding {
                    method: op.method.clone(),
                    path: op.path.clone(),
                },
                summary: op.summary.clone(),
                description: op.description.clone(),
            }];
                if op.stream.is_some() {
                    rows.push(ConsoleInterfaceRegistration {
                        interface_id: format!("{}.stream-upgrade",op.interface_id),
                        route: ConsoleRouteBinding {method:"GET".into(),path:op.path.clone()},
                        summary: format!("Open {} stream", op.summary),
                        description: "Upgrades a single-use session and Origin bound ticket; execution remains authorized by the declared POST operation.".into(),
                    });
                }
                rows
            })
            .collect()
    }
}
