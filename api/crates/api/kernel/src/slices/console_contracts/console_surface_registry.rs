#[path = "shell_surface.rs"]
mod shell_surface;
pub use shell_surface::RegisteredShellSurface;

use std::{
    collections::HashSet,
    error::Error,
    fmt::{Display, Formatter},
};

use access_control::{
    accessible_console_navigation_with_contributions, builtin_console_navigation,
    ConsoleNavigation, ConsoleNavigationItem, ConsoleNavigationSlot, ConsolePermissionBinding,
    ConsolePermissionRequirement, ConsoleRouteDefinition, ConsoleSurfaceKind,
};
use domain::ActorContext;
use plugin_framework::{
    host_extension_contribution::{
        HostExtensionConsoleNavigationSlot, HostExtensionConsolePermissionRequirement,
        HostExtensionConsoleSurfaceKind,
    },
    HostExtensionContributionManifest,
};

/// Console navigation is compiled with the route and operation registries at boot. It has no
/// runtime mutation path, so a navigation read cannot observe a different HostExtension set from
/// the authorization registry that protects its API routes.
#[derive(Debug, Clone)]
pub struct ConsoleSurfaceRegistry {
    contributions: Vec<ConsoleNavigation>,
    pages: Vec<NativeSettingsPage>,
    shell_surfaces: Vec<RegisteredShellSurface>,
    native_features: Vec<(String, String, String)>,
    native_targets: Vec<domain::NativePluginTarget>,
    managed_services: Vec<crate::managed_services::ManagedServiceRegistration>,
}

#[derive(Debug, Clone)]
pub struct NativeSettingsPage {
    pub route_id: String,
    pub feature_id: String,
    pub plugin_code: String,
    pub plugin_version: String,
    pub contribution_code: String,
    pub code_modules: Vec<plugin_framework::FrontendBlockCodeModuleManifest>,
}

impl ConsoleSurfaceRegistry {
    pub fn from_host_extension_contributions<'a>(
        contributions: impl IntoIterator<Item = &'a HostExtensionContributionManifest>,
    ) -> Result<Self, ConsoleSurfaceRegistryError> {
        let builtin = builtin_console_navigation();
        let mut route_ids = builtin
            .route_definitions
            .iter()
            .map(|route| route.route_id.clone())
            .collect::<HashSet<_>>();
        let mut paths = builtin
            .route_definitions
            .iter()
            .map(|route| route.path.clone())
            .collect::<HashSet<_>>();
        let mut item_ids = builtin
            .navigation_items
            .iter()
            .map(|item| item.item_id.clone())
            .collect::<HashSet<_>>();
        let mut binding_ids = builtin
            .permission_bindings
            .iter()
            .map(|binding| binding.binding_id.clone())
            .collect::<HashSet<_>>();
        let mut compiled = Vec::new();
        let mut pages = Vec::new();
        let mut native_features = Vec::new();

        for contribution in contributions {
            for page in &contribution.settings_pages {
                let feature = contribution
                    .settings_features
                    .iter()
                    .find(|f| f.feature_id == page.feature_id)
                    .expect("validated native settings page");
                pages.push(NativeSettingsPage {
                    route_id: feature.console_surface.route_id.clone(),
                    feature_id: page.feature_id.clone(),
                    plugin_code: contribution.extension_id.clone(),
                    plugin_version: contribution.version.clone(),
                    contribution_code: page.contribution_code.clone(),
                    code_modules: page.code_modules.clone(),
                });
            }
            for feature in &contribution.settings_features {
                native_features.push((
                    feature.feature_id.clone(),
                    contribution.extension_id.clone(),
                    contribution.version.clone(),
                ));
            }
            let navigation = host_extension_console_navigation(contribution);
            validate_console_navigation(
                &navigation,
                &mut route_ids,
                &mut paths,
                &mut item_ids,
                &mut binding_ids,
            )?;
            compiled.push(navigation);
        }

        Ok(Self {
            contributions: compiled,
            shell_surfaces: Vec::new(),
            pages,
            native_features,
            native_targets: Vec::new(),
            managed_services: Vec::new(),
        })
    }

    pub fn shell_surfaces(&self) -> &[RegisteredShellSurface] {
        &self.shell_surfaces
    }

    pub fn with_shell_surfaces(
        mut self,
        mut surfaces: Vec<RegisteredShellSurface>,
    ) -> Result<Self, ConsoleSurfaceRegistryError> {
        surfaces.sort_by(|a, b| a.surface_id.cmp(&b.surface_id));
        if surfaces
            .windows(2)
            .any(|w| w[0].surface_id == w[1].surface_id)
        {
            return Err(ConsoleSurfaceRegistryError::new(
                "duplicate shell surface id",
            ));
        }
        self.shell_surfaces = surfaces;
        Ok(self)
    }

    pub fn managed_services(&self) -> &[crate::managed_services::ManagedServiceRegistration] {
        &self.managed_services
    }
    pub fn with_managed_services(
        mut self,
        services: Vec<crate::managed_services::ManagedServiceRegistration>,
    ) -> Result<Self, ConsoleSurfaceRegistryError> {
        let mut route_ids = builtin_console_navigation()
            .route_definitions
            .into_iter()
            .map(|r| r.route_id)
            .collect::<HashSet<_>>();
        let mut paths = builtin_console_navigation()
            .route_definitions
            .into_iter()
            .map(|r| r.path)
            .collect::<HashSet<_>>();
        let mut item_ids = builtin_console_navigation()
            .navigation_items
            .into_iter()
            .map(|r| r.item_id)
            .collect::<HashSet<_>>();
        let mut binding_ids = builtin_console_navigation()
            .permission_bindings
            .into_iter()
            .map(|r| r.binding_id)
            .collect::<HashSet<_>>();
        for navigation in &self.contributions {
            validate_console_navigation(
                navigation,
                &mut route_ids,
                &mut paths,
                &mut item_ids,
                &mut binding_ids,
            )?;
        }
        for service in &services {
            if service.feature().is_none() {
                continue;
            }
            let feature = service
                .declaration
                .feature
                .as_ref()
                .expect("registered settings feature");
            let navigation = ConsoleNavigation {
                route_definitions: vec![ConsoleRouteDefinition {
                    route_id: feature.route_id.clone(),
                    surface_key: format!("managed-service:{}", service.plugin_code),
                    path: feature.path.clone(),
                    surface_kind: ConsoleSurfaceKind::ManagedService,
                }],
                navigation_items: vec![ConsoleNavigationItem {
                    item_id: format!("{}.settings", service.plugin_code),
                    route_id: feature.route_id.clone(),
                    parent_item_id: Some("settings".into()),
                    label_key: feature.label.clone(),
                    navigation_slot: ConsoleNavigationSlot::Settings,
                    order: 1000,
                }],
                permission_bindings: vec![ConsolePermissionBinding {
                    binding_id: format!("{}.access", feature.feature_id),
                    route_id: feature.route_id.clone(),
                    permission_codes: vec![format!(
                        "settings_feature.access.{}",
                        feature.feature_id
                    )],
                    requirement: ConsolePermissionRequirement::AnyPermission,
                }],
            };
            validate_console_navigation(
                &navigation,
                &mut route_ids,
                &mut paths,
                &mut item_ids,
                &mut binding_ids,
            )?;
            self.contributions.push(navigation);
            for page in &service.pages {
                self.pages.push(NativeSettingsPage {
                    route_id: feature.route_id.clone(),
                    feature_id: feature.feature_id.clone(),
                    plugin_code: service.plugin_code.clone(),
                    plugin_version: service.plugin_version.clone(),
                    contribution_code: page.contribution_code.clone(),
                    code_modules: page.code_modules.clone(),
                });
            }
        }
        self.managed_services = services;
        Ok(self)
    }

    pub fn with_native_targets(mut self, targets: Vec<domain::NativePluginTarget>) -> Self {
        self.native_targets = targets;
        self
    }

    pub fn native_targets(&self) -> &[domain::NativePluginTarget] {
        &self.native_targets
    }
    pub fn page(&self, route_id: &str) -> Option<&NativeSettingsPage> {
        self.pages.iter().find(|p| p.route_id == route_id)
    }
    pub fn pages(&self) -> &[NativeSettingsPage] {
        &self.pages
    }
    pub fn target_for_feature(&self, feature_id: &str) -> Option<&domain::NativePluginTarget> {
        let (_, owner, _) = self
            .native_features
            .iter()
            .find(|(id, _, _)| id == feature_id)?;
        self.native_targets.iter().find(|t| &t.artifact_id == owner)
    }
    pub(crate) fn is_native_feature(&self, feature_id: &str) -> bool {
        self.native_features.iter().any(|(id, _, _)| {
            id == feature_id
                && (self.pages.iter().any(|p| p.feature_id == *id)
                    || self.target_for_feature(feature_id).is_some())
        })
    }

    pub fn accessible_navigation(&self, actor: &ActorContext) -> ConsoleNavigation {
        accessible_console_navigation_with_contributions(actor, &self.contributions)
    }
}

impl Default for ConsoleSurfaceRegistry {
    fn default() -> Self {
        Self::from_host_extension_contributions([])
            .expect("builtin console navigation must have unique identifiers")
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ConsoleSurfaceRegistryError {
    message: String,
}

impl ConsoleSurfaceRegistryError {
    fn new(message: impl Into<String>) -> Self {
        Self {
            message: message.into(),
        }
    }
}

impl Display for ConsoleSurfaceRegistryError {
    fn fmt(&self, formatter: &mut Formatter<'_>) -> std::fmt::Result {
        self.message.fmt(formatter)
    }
}

impl Error for ConsoleSurfaceRegistryError {}

fn validate_console_navigation(
    contribution: &ConsoleNavigation,
    route_ids: &mut HashSet<String>,
    paths: &mut HashSet<String>,
    item_ids: &mut HashSet<String>,
    binding_ids: &mut HashSet<String>,
) -> Result<(), ConsoleSurfaceRegistryError> {
    for route in &contribution.route_definitions {
        ensure_unique_insert(
            route_ids,
            route.route_id.clone(),
            "duplicate console route id",
        )?;
        ensure_unique_insert(paths, route.path.clone(), "duplicate console route path")?;
    }
    for item in &contribution.navigation_items {
        ensure_unique_insert(
            item_ids,
            item.item_id.clone(),
            "duplicate console navigation item id",
        )?;
    }
    for binding in &contribution.permission_bindings {
        ensure_unique_insert(
            binding_ids,
            binding.binding_id.clone(),
            "duplicate console permission binding id",
        )?;
    }
    Ok(())
}

fn ensure_unique_insert(
    seen: &mut HashSet<String>,
    value: String,
    message: &str,
) -> Result<(), ConsoleSurfaceRegistryError> {
    if !seen.insert(value.clone()) {
        return Err(ConsoleSurfaceRegistryError::new(format!(
            "{message}: {value}"
        )));
    }
    Ok(())
}

fn host_extension_console_navigation(
    contribution: &HostExtensionContributionManifest,
) -> ConsoleNavigation {
    let surfaces = &contribution.console_surfaces;

    let mut navigation = ConsoleNavigation {
        route_definitions: surfaces
            .route_definitions
            .iter()
            .map(|route| ConsoleRouteDefinition {
                route_id: route.route_id.clone(),
                surface_key: route.surface_key.clone(),
                path: route.path.clone(),
                surface_kind: console_surface_kind(route.surface_kind),
            })
            .collect(),
        navigation_items: surfaces
            .navigation_items
            .iter()
            .map(|item| ConsoleNavigationItem {
                item_id: item.item_id.clone(),
                route_id: item.route_id.clone(),
                parent_item_id: Some(item.parent_item_id.clone()),
                label_key: item.label_key.clone(),
                navigation_slot: console_navigation_slot(item.navigation_slot),
                order: item.order,
            })
            .collect(),
        permission_bindings: surfaces
            .permission_bindings
            .iter()
            .map(|binding| ConsolePermissionBinding {
                binding_id: binding.binding_id.clone(),
                route_id: binding.route_id.clone(),
                permission_codes: binding.permission_codes.clone(),
                requirement: console_permission_requirement(binding.requirement),
            })
            .collect(),
    };
    for page in &contribution.settings_pages {
        // The same feature owns its API scope and its fixed page; page declarations grant no API access.
        let feature = contribution
            .settings_features
            .iter()
            .find(|feature| feature.feature_id == page.feature_id)
            .expect("validated native settings page feature");
        let surface = &feature.console_surface;
        navigation.route_definitions.push(ConsoleRouteDefinition {
            route_id: surface.route_id.clone(),
            surface_key: surface.surface_key.clone(),
            path: surface.path.clone(),
            surface_kind: ConsoleSurfaceKind::HostExtension,
        });
        navigation.navigation_items.push(ConsoleNavigationItem {
            item_id: format!("{}.navigation", page.feature_id),
            route_id: surface.route_id.clone(),
            parent_item_id: Some("settings".to_string()),
            label_key: surface.label_key.clone(),
            navigation_slot: ConsoleNavigationSlot::Settings,
            order: surface.order,
        });
        navigation
            .permission_bindings
            .push(ConsolePermissionBinding {
                binding_id: format!("{}.access", page.feature_id),
                route_id: surface.route_id.clone(),
                permission_codes: vec![format!("settings_feature.access.{}", page.feature_id)],
                requirement: ConsolePermissionRequirement::AnyPermission,
            });
    }
    navigation
}

fn console_surface_kind(kind: HostExtensionConsoleSurfaceKind) -> ConsoleSurfaceKind {
    match kind {
        HostExtensionConsoleSurfaceKind::System => ConsoleSurfaceKind::System,
        HostExtensionConsoleSurfaceKind::DynamicPage => ConsoleSurfaceKind::DynamicPage,
        HostExtensionConsoleSurfaceKind::HostExtension => ConsoleSurfaceKind::HostExtension,
    }
}

fn console_navigation_slot(slot: HostExtensionConsoleNavigationSlot) -> ConsoleNavigationSlot {
    match slot {
        HostExtensionConsoleNavigationSlot::Primary => ConsoleNavigationSlot::Primary,
        HostExtensionConsoleNavigationSlot::Secondary => ConsoleNavigationSlot::Secondary,
        HostExtensionConsoleNavigationSlot::Settings => ConsoleNavigationSlot::Settings,
    }
}

fn console_permission_requirement(
    requirement: HostExtensionConsolePermissionRequirement,
) -> ConsolePermissionRequirement {
    match requirement {
        HostExtensionConsolePermissionRequirement::Authenticated => {
            ConsolePermissionRequirement::Authenticated
        }
        HostExtensionConsolePermissionRequirement::AnyPermission => {
            ConsolePermissionRequirement::AnyPermission
        }
    }
}
