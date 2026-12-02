use std::{fs, path::Path};

use sha2::{Digest, Sha256};

use crate::{
    error::{FrameworkResult, PluginFrameworkError},
    FrontendModuleAssetManifest, PluginManifestV1,
};

pub fn validate_frontend_module_assets(
    package_root: &Path,
    manifest: &PluginManifestV1,
) -> FrameworkResult<()> {
    for surface in &manifest.shell_surfaces {
        crate::read_plugin_shell_surface_source(package_root, surface)?;
        crate::resolve_frontend_code_modules(package_root, &mut surface.code_modules.clone())?;
    }
    for module in manifest.frontend_code_modules() {
        for asset in &module.assets {
            load_frontend_module_asset(package_root, asset)?;
        }
    }
    Ok(())
}

pub fn load_frontend_module_asset(
    package_root: &Path,
    asset: &FrontendModuleAssetManifest,
) -> FrameworkResult<Vec<u8>> {
    let root = package_root
        .canonicalize()
        .map_err(|error| PluginFrameworkError::io(Some(package_root), error.to_string()))?;
    let candidate = root.join(&asset.path);
    let resolved = candidate.canonicalize().map_err(|error| {
        PluginFrameworkError::invalid_provider_package(format!(
            "registered frontend module asset {} is unavailable: {error}",
            asset.path
        ))
    })?;
    if !resolved.starts_with(&root) || !resolved.is_file() {
        return Err(PluginFrameworkError::invalid_provider_package(
            "registered frontend module asset must be a file within the plugin package",
        ));
    }
    let bytes = fs::read(&resolved)
        .map_err(|error| PluginFrameworkError::io(Some(&resolved), error.to_string()))?;
    let actual = format!("{:x}", base16ct::HexDisplay(&Sha256::digest(&bytes)));
    if actual != asset.sha256 {
        return Err(PluginFrameworkError::invalid_provider_package(format!(
            "registered frontend module asset {} SHA-256 mismatch",
            asset.path
        )));
    }
    Ok(bytes)
}
