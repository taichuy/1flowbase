//! Read-only metadata for existing model settings. No executable or template intake.
use crate::{
    FrameworkResult, PluginConsumptionKind, PluginExecutionMode, PluginFormFieldSchema,
    PluginFrameworkError, PluginManifestV1,
};
use serde::Deserialize;
use std::{fs, path::Path};

#[derive(Debug, Deserialize)]
pub struct InstalledSourceSchema {
    pub source_code: String,
    #[serde(default)]
    pub config_schema: Vec<PluginFormFieldSchema>,
}

impl InstalledSourceSchema {
    pub fn read(root: impl AsRef<Path>) -> FrameworkResult<Self> {
        let root = root.as_ref();
        let path = root.join("manifest.yaml");
        let raw = fs::read_to_string(&path)
            .map_err(|e| PluginFrameworkError::io(Some(&path), e.to_string()))?;
        let manifest = crate::parse_plugin_manifest(&raw)?;
        validate_manifest(&manifest)?;
        let code = manifest.plugin_code()?;
        let path = root.join("datasource").join(format!("{code}.yaml"));
        let raw = fs::read_to_string(&path)
            .map_err(|e| PluginFrameworkError::io(Some(&path), e.to_string()))?;
        let schema: Self = serde_yaml::from_str(&raw)
            .map_err(|e| PluginFrameworkError::serialization(Some(&path), e.to_string()))?;
        if schema.source_code != code {
            return Err(PluginFrameworkError::invalid_provider_package(
                "source_code does not match plugin_id",
            ));
        }
        Ok(schema)
    }
}

fn validate_manifest(manifest: &PluginManifestV1) -> FrameworkResult<()> {
    if manifest.consumption_kind != PluginConsumptionKind::RuntimeExtension {
        return Err(PluginFrameworkError::invalid_provider_package(
            "data source package must declare consumption_kind=runtime_extension",
        ));
    }
    if !manifest.slot_codes.iter().any(|slot| slot == "data_source") {
        return Err(PluginFrameworkError::invalid_provider_package(
            "data source package must declare slot_codes including data_source",
        ));
    }
    if manifest.contract_version != "1flowbase.data_source/v1" {
        return Err(PluginFrameworkError::invalid_provider_package(
            "data source package must declare contract_version=1flowbase.data_source/v1",
        ));
    }
    if manifest.execution_mode != PluginExecutionMode::ProcessPerCall {
        return Err(PluginFrameworkError::invalid_provider_package(
            "data source package must declare execution_mode=process_per_call",
        ));
    }
    if manifest.runtime.protocol != "stdio_json" {
        return Err(PluginFrameworkError::invalid_provider_package(
            "data source package must declare runtime.protocol=stdio_json",
        ));
    }
    Ok(())
}
