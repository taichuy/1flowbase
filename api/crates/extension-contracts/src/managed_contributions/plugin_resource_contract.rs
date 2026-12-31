//! Provider-owned exports and consumer-requested rights. No deployment participant registry.
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginDependency {
    pub publisher_namespace: String,
    pub plugin_code: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginResourceAccess {
    ReadOnly,
    ReadWrite,
}
impl PluginResourceAccess {
    pub fn allows(self, requested: Self) -> bool {
        self == Self::ReadWrite || requested == Self::ReadOnly
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginResourceCollection {
    pub collection_code: String,
    pub access: PluginResourceAccess,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginResourceRecordBinding {
    pub resource_code: String,
    pub collection_code: String,
    pub id_field: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginResourceExport {
    pub resource_code: String,
    #[serde(default)]
    pub collections: Vec<PluginResourceCollection>,
    #[serde(default)]
    pub record_resources: Vec<PluginResourceRecordBinding>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<PluginResourceAccess>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PluginResourceImport {
    #[serde(default, skip_serializing_if = "PluginResourceImportMode::is_required")]
    pub mode: PluginResourceImportMode,
    pub provider: PluginDependency,
    pub resource_code: String,
    #[serde(default)]
    pub collections: Vec<PluginResourceCollection>,
    #[serde(default)]
    pub record_resources: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub credentials: Option<PluginResourceAccess>,
}

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PluginResourceImportMode {
    #[default]
    Required,
    Optional,
}
impl PluginResourceImportMode {
    fn is_required(&self) -> bool {
        *self == Self::Required
    }
}

/// Host-owned installation selection. Never accepted inside a package declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "source_mode", rename_all = "snake_case", deny_unknown_fields)]
pub enum PluginResourceSource {
    Local,
    External {
        provider_installation_id: uuid::Uuid,
    },
}

impl PluginResourceImport {
    pub fn is_optional(&self) -> bool {
        self.mode == PluginResourceImportMode::Optional
    }

    pub fn pinned_provider(
        &self,
        metadata: &serde_json::Value,
    ) -> anyhow::Result<Option<uuid::Uuid>> {
        if !self.is_optional() {
            return Ok(None);
        }
        let Some(bindings) = metadata.get("resource_bindings") else {
            return Ok(None);
        };
        let bindings = bindings
            .as_object()
            .ok_or_else(|| anyhow::anyhow!("invalid_resource_bindings"))?;
        match bindings
            .get(&self.resource_code)
            .map(PluginResourceSource::deserialize)
            .transpose()?
        {
            None | Some(PluginResourceSource::Local) => Ok(None),
            Some(PluginResourceSource::External {
                provider_installation_id,
            }) => Ok(Some(provider_installation_id)),
        }
    }

    /// Only required or explicitly selected imports participate in dependency checks.
    pub fn external_imports(metadata: &serde_json::Value) -> anyhow::Result<Vec<Self>> {
        let Some(value) = metadata.get("resource_imports") else {
            return Ok(Vec::new());
        };
        let mut selected = Vec::new();
        for import in Vec::<Self>::deserialize(value)? {
            if !import.is_optional() || import.pinned_provider(metadata)?.is_some() {
                selected.push(import);
            }
        }
        Ok(selected)
    }
}
