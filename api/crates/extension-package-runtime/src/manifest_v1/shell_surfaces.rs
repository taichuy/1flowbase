use super::*;
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginShellSurfaceMenuEntryManifest {
    pub slot: String,
    pub label: String,
    pub label_zh: Option<String>,
    pub icon: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct PluginShellSurfaceManifest {
    pub contribution_code: String,
    pub slot: String,
    pub title: String,
    pub title_zh: Option<String>,
    pub source_file: String,
    pub language: String,
    #[serde(default)]
    pub code_modules: Vec<FrontendBlockCodeModuleManifest>,
    #[serde(default)]
    pub required_roles: Vec<String>,
    #[serde(default)]
    pub required_permissions: Vec<String>,
    pub menu_entry: Option<PluginShellSurfaceMenuEntryManifest>,
}

pub(super) fn validate_shell_surfaces(manifest: &PluginManifestV1) -> FrameworkResult<()> {
    if !manifest.shell_surfaces.is_empty()
        && (manifest.manifest_version != 2
            || !manifest.binding_targets.iter().any(|t| t == "system"))
    {
        return Err(PluginFrameworkError::invalid_provider_package(
            "shell_surfaces requires a v2 manifest with system binding target",
        ));
    }
    for surface in &manifest.shell_surfaces {
        validate_non_empty(&surface.title, "shell_surfaces[].title")?;
        validate_non_empty(
            &surface.contribution_code,
            "shell_surfaces[].contribution_code",
        )?;
        if !surface
            .contribution_code
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-".contains(&c))
        {
            return Err(PluginFrameworkError::invalid_provider_package(
                "invalid shell surface contribution_code",
            ));
        }
        validate_allowed(&surface.slot, "shell_surfaces[].slot", &["global_overlay"])?;
        validate_allowed(
            &surface.language,
            "shell_surfaces[].language",
            &["jsx", "tsx"],
        )?;
        frontend_sources::validate_package_source_path(&surface.source_file)?;
        if Path::new(&surface.source_file)
            .extension()
            .and_then(|e| e.to_str())
            != Some(surface.language.as_str())
        {
            return Err(PluginFrameworkError::invalid_provider_package(
                "shell surface source extension must match language",
            ));
        }
        for role in &surface.required_roles {
            validate_allowed(
                role,
                "shell_surfaces[].required_roles[]",
                &["root", "admin", "member"],
            )?;
        }
        for permission in &surface.required_permissions {
            validate_non_empty(permission, "shell_surfaces[].required_permissions[]")?;
        }
        if let Some(menu) = &surface.menu_entry {
            validate_allowed(
                &menu.slot,
                "shell_surfaces[].menu_entry.slot",
                &["account_menu"],
            )?;
            validate_non_empty(&menu.label, "shell_surfaces[].menu_entry.label")?;
            if let Some(icon) = &menu.icon {
                validate_allowed(
                    icon,
                    "shell_surfaces[].menu_entry.icon",
                    &["compass", "book", "bulb", "question", "rocket", "appstore"],
                )?;
            }
        }
        validate_frontend_code_modules(&surface.code_modules)?;
    }
    Ok(())
}

pub fn read_plugin_shell_surface_source(
    package_root: &Path,
    surface: &PluginShellSurfaceManifest,
) -> FrameworkResult<String> {
    frontend_sources::read_package_source(
        package_root,
        &surface.source_file,
        frontend_sources::TEMPLATE_SOURCE_LIMIT,
    )
}
