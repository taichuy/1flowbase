use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
};

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::{
    capability_kind::PluginConsumptionKind,
    error::{FrameworkResult, PluginFrameworkError},
    manifest_v1::{
        parse_legacy_installed_plugin_manifest, parse_plugin_manifest,
        LegacyInstalledManifestEligibility, PluginManifestV1,
    },
    provider_contract::{
        ModelDiscoveryMode, PluginFormOption, PluginFormSchema, ProviderAuthManifest,
        ProviderModelDescriptor, ProviderModelSource, ProviderOperationalCapability,
    },
};

pub const DEFAULT_PROVIDER_LOCALE: &str = "en_US";

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProviderMetadata {
    #[serde(default)]
    pub author: String,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub label: BTreeMap<String, String>,
    #[serde(default)]
    pub description: BTreeMap<String, String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProviderDefinitionRef {
    pub definition: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProviderExecutableSpec {
    pub path: String,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct ProviderRuntimeSpec {
    pub kind: String,
    pub protocol: String,
    pub executable: ProviderExecutableSpec,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct ProviderRuntimeLimits {
    pub memory_bytes: Option<u64>,
    pub invoke_timeout_ms: Option<u64>,
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Default)]
pub struct ProviderCapabilitiesManifest {
    #[serde(default)]
    pub model_types: Vec<String>,
}

/// Display-only URL example. Runtime routing stays inside the provider.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderEndpointPreview {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    pub template: String,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub protocols: BTreeMap<String, ProviderEndpointRoute>,
    #[serde(default)]
    pub normalize_chat_path: bool,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub query_defaults: BTreeMap<String, String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub version_query: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ProviderEndpointRoute {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub prefix: Option<String>,
    pub template: String,
}

impl ProviderEndpointPreview {
    /// Closed RFC 6570 subset: reserved expansion of the base and optional
    /// literal prefix, simple model expansion. No access to arbitrary config.
    pub(crate) fn validate(&self) -> FrameworkResult<()> {
        fn valid_path(path: &str) -> bool {
            path.starts_with('/')
                && !path.contains("//")
                && path
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"/-._~:".contains(&c))
                && !path.split('/').any(|part| matches!(part, "." | ".."))
        }
        let routes = std::iter::once((&self.template, &self.prefix)).chain(
            self.protocols
                .values()
                .map(|route| (&route.template, &route.prefix)),
        );
        for (template, prefix) in routes {
            let start = if prefix.is_some() {
                "{+base_url}{+prefix}"
            } else {
                "{+base_url}"
            };
            if prefix.as_deref().is_some_and(|p| !valid_path(p))
                || !template
                    .strip_prefix(start)
                    .is_some_and(|path| valid_path(&path.replace("{model}", "model")))
            {
                return Err(PluginFrameworkError::invalid_provider_package(
                    "invalid endpoint_preview RFC 6570 template or prefix",
                ));
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderConfigField {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub endpoint_preview: Option<ProviderEndpointPreview>,
    pub key: String,
    #[serde(rename = "type")]
    pub field_type: String,
    #[serde(default)]
    pub label: Option<String>,
    #[serde(default)]
    pub control: Option<String>,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub advanced: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub placeholder: Option<String>,
    #[serde(default)]
    pub default_value: Option<Value>,
    #[serde(default)]
    pub options: Vec<PluginFormOption>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderDefinition {
    pub provider_code: String,
    pub display_name: String,
    pub protocol: String,
    pub help_url: Option<String>,
    pub default_base_url: Option<String>,
    pub model_discovery_mode: ModelDiscoveryMode,
    pub supports_model_fetch_without_credentials: bool,
    pub parameter_form: Option<PluginFormSchema>,
    pub form_schema: Vec<ProviderConfigField>,
    pub auth: Option<ProviderAuthManifest>,
    pub operational_capabilities: BTreeSet<ProviderOperationalCapability>,
}

impl ProviderDefinition {
    pub fn supports_operational_capability(
        &self,
        capability: ProviderOperationalCapability,
    ) -> bool {
        self.operational_capabilities.contains(&capability)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderI18nCatalog {
    pub default_locale: String,
    pub bundles: BTreeMap<String, Value>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct ProviderPackage {
    pub root: PathBuf,
    pub manifest: PluginManifestV1,
    pub manifest_fingerprint: String,
    pub provider: ProviderDefinition,
    pub predefined_models: Vec<ProviderModelDescriptor>,
    pub i18n: ProviderI18nCatalog,
}

impl ProviderPackage {
    pub fn load_from_dir(path: impl AsRef<Path>) -> FrameworkResult<Self> {
        Self::load_from_dir_with_manifest(path, parse_plugin_manifest)
    }

    pub fn load_legacy_installed_from_dir(
        path: impl AsRef<Path>,
        eligibility: &LegacyInstalledManifestEligibility,
    ) -> FrameworkResult<Self> {
        Self::load_from_dir_with_manifest(path, |raw| {
            parse_legacy_installed_plugin_manifest(raw, eligibility)
        })
    }

    fn load_from_dir_with_manifest(
        path: impl AsRef<Path>,
        parse_manifest: impl FnOnce(&str) -> FrameworkResult<PluginManifestV1>,
    ) -> FrameworkResult<Self> {
        let root = path.as_ref().to_path_buf();
        if !root.is_dir() {
            return Err(PluginFrameworkError::invalid_provider_package(format!(
                "provider package root must be a directory: {}",
                root.display()
            )));
        }

        let manifest_path = root.join("manifest.yaml");
        let manifest_raw = fs::read_to_string(&manifest_path)
            .map_err(|error| PluginFrameworkError::io(Some(&manifest_path), error.to_string()))?;
        let manifest = parse_manifest(&manifest_raw)?;
        let provider_code = provider_code_from_plugin_id(&manifest)?;
        validate_manifest(&manifest)?;
        manifest.permissions.verify_bundled_subprocesses(&root)?;

        let runtime_entry = root.join(&manifest.runtime.entry);
        if !runtime_entry.is_file() {
            return Err(PluginFrameworkError::invalid_provider_package(format!(
                "runtime entry does not exist: {}",
                runtime_entry.display()
            )));
        }

        let provider_path = root.join("provider").join(format!("{provider_code}.yaml"));
        let mut raw_provider: RawProviderDefinition = load_yaml(&provider_path)?;
        if raw_provider.provider_code != provider_code {
            return Err(PluginFrameworkError::invalid_provider_package(format!(
                "provider_code {} does not match plugin_id prefix {}",
                raw_provider.provider_code, provider_code
            )));
        }
        // Only the manifest owns preview rules. The catalog persists the
        // projection on the base_url field, never in instance configuration.
        if raw_provider
            .config_schema
            .iter()
            .any(|field| field.endpoint_preview.is_some())
        {
            return Err(PluginFrameworkError::invalid_provider_package(
                "declare endpoint_preview in manifest.yaml",
            ));
        }
        if let Some(preview) = &manifest.endpoint_preview {
            let base = raw_provider
                .config_schema
                .iter_mut()
                .find(|field| field.key == "base_url" && field.field_type == "string")
                .ok_or_else(|| {
                    PluginFrameworkError::invalid_provider_package(
                        "endpoint_preview requires a base_url string field",
                    )
                })?;
            base.endpoint_preview = Some(preview.clone());
        }
        if let Some(auth) = raw_provider.auth.as_ref() {
            validate_provider_auth(auth)?;
        }

        let provider = ProviderDefinition {
            provider_code: raw_provider.provider_code.clone(),
            display_name: raw_provider
                .display_name
                .unwrap_or_else(|| manifest.display_name.clone()),
            protocol: raw_provider
                .protocol
                .unwrap_or_else(|| raw_provider.provider_code.clone()),
            help_url: raw_provider.help_url,
            default_base_url: raw_provider.default_base_url,
            model_discovery_mode: ModelDiscoveryMode::try_from(raw_provider.model_discovery)?,
            supports_model_fetch_without_credentials: raw_provider
                .supports_model_fetch_without_credentials,
            parameter_form: raw_provider.parameter_form,
            form_schema: raw_provider.config_schema,
            auth: raw_provider.auth,
            operational_capabilities: [
                ProviderOperationalCapability::ConfigurationValidation,
                ProviderOperationalCapability::ModelListing,
                ProviderOperationalCapability::UsageWindows,
                ProviderOperationalCapability::ResetCredits,
            ]
            .into_iter()
            .filter(|capability| capability.declared_by(&manifest.runtime.capabilities))
            .collect(),
        };

        let i18n = load_i18n_catalog(&root.join("i18n"))?;
        let predefined_models = load_predefined_models(&root.join("models").join("llm"))?;

        Ok(Self {
            root,
            manifest,
            manifest_fingerprint: crate::canonical_manifest_fingerprint(manifest_raw.as_bytes()),
            provider,
            predefined_models,
            i18n,
        })
    }

    pub fn identifier(&self) -> String {
        self.manifest
            .versioned_plugin_id()
            .expect("provider package manifest identity is validated")
    }

    pub fn manifest_path(&self) -> PathBuf {
        self.root.join("manifest.yaml")
    }

    pub fn runtime_entry(&self) -> PathBuf {
        self.root.join(&self.manifest.runtime.entry)
    }

    pub fn resolve_i18n_value(&self, locale: Option<&str>, key: &str) -> Option<String> {
        if let Some(locale) = locale {
            if let Some(bundle) = self.i18n.bundles.get(locale) {
                if let Some(value) = resolve_nested_string(bundle, key) {
                    return Some(value);
                }
            }
        }

        self.i18n
            .bundles
            .get(&self.i18n.default_locale)
            .and_then(|bundle| resolve_nested_string(bundle, key))
    }
}

#[derive(Debug, Deserialize)]
struct RawProviderDefinition {
    provider_code: String,
    display_name: Option<String>,
    protocol: Option<String>,
    help_url: Option<String>,
    default_base_url: Option<String>,
    model_discovery: String,
    #[serde(default)]
    supports_model_fetch_without_credentials: bool,
    #[serde(default)]
    parameter_form: Option<PluginFormSchema>,
    #[serde(default)]
    config_schema: Vec<ProviderConfigField>,
    #[serde(default)]
    auth: Option<ProviderAuthManifest>,
}

#[derive(Debug, Deserialize)]
struct RawModelDescriptor {
    model: String,
    label: String,
    family: Option<String>,
    #[serde(default)]
    capabilities: Vec<String>,
    #[serde(default)]
    supports_multimodal: bool,
    context_window: Option<u64>,
    max_output_tokens: Option<u64>,
    #[serde(default)]
    provider_metadata: Value,
}

#[derive(Debug, Default, Deserialize)]
struct RawModelPositions {
    #[serde(default)]
    items: Vec<String>,
}

fn validate_manifest(manifest: &PluginManifestV1) -> FrameworkResult<()> {
    if manifest.consumption_kind != PluginConsumptionKind::RuntimeExtension {
        return Err(PluginFrameworkError::invalid_provider_package(
            "model provider package must declare consumption_kind=runtime_extension",
        ));
    }
    if !manifest
        .slot_codes
        .iter()
        .any(|slot| slot == "model_provider")
    {
        return Err(PluginFrameworkError::invalid_provider_package(
            "model provider package must declare slot_codes including model_provider",
        ));
    }
    match manifest.execution_mode {
        crate::PluginExecutionMode::ProcessPerCall if manifest.runtime.protocol == "stdio_json" => {
        }
        crate::PluginExecutionMode::StatefulProviderWorker
            if manifest.runtime.protocol == "stdio_json_worker"
                || manifest.runtime.protocol == extension_contracts::STDIO_JSON_MULTIPLEX_V1 => {}
        _ => {
            return Err(PluginFrameworkError::invalid_provider_package(
                "model provider package requires process_per_call/stdio_json or stateful_provider_worker with stdio_json_worker or stdio_json_multiplex_v1",
            ));
        }
    }
    Ok(())
}

fn validate_provider_auth(auth: &ProviderAuthManifest) -> FrameworkResult<()> {
    let mut action_codes = std::collections::BTreeSet::new();
    for action in &auth.actions {
        if action.code.trim().is_empty() || action.label.trim().is_empty() {
            return Err(PluginFrameworkError::invalid_provider_package(
                "provider auth actions must declare non-empty code and label",
            ));
        }
        if !action_codes.insert(action.code.as_str()) {
            return Err(PluginFrameworkError::invalid_provider_package(format!(
                "duplicate provider auth action: {}",
                action.code
            )));
        }
        if action.user_action_kinds.is_empty() {
            return Err(PluginFrameworkError::invalid_provider_package(format!(
                "provider auth action must declare user_action_kinds: {}",
                action.code
            )));
        }
    }

    let mut secret_keys = std::collections::BTreeSet::new();
    for key in &auth.managed_secret_keys {
        if key.trim().is_empty() || !secret_keys.insert(key.as_str()) {
            return Err(PluginFrameworkError::invalid_provider_package(
                "provider auth managed_secret_keys must be non-empty and unique",
            ));
        }
    }
    Ok(())
}

fn provider_code_from_plugin_id(manifest: &PluginManifestV1) -> FrameworkResult<&str> {
    manifest.plugin_code()
}

fn load_predefined_models(models_dir: &Path) -> FrameworkResult<Vec<ProviderModelDescriptor>> {
    if !models_dir.is_dir() {
        return Ok(Vec::new());
    }

    let positions_path = models_dir.join("_position.yaml");
    let positions = if positions_path.is_file() {
        load_yaml::<RawModelPositions>(&positions_path)?.items
    } else {
        Vec::new()
    };
    let order_lookup: HashMap<String, usize> = positions
        .into_iter()
        .enumerate()
        .map(|(index, item)| (item, index))
        .collect();

    let mut models = Vec::new();
    for entry in read_dir_sorted(models_dir)? {
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        if path.file_name().and_then(|value| value.to_str()) == Some("_position.yaml") {
            continue;
        }
        if !matches!(
            path.extension().and_then(|value| value.to_str()),
            Some("yaml" | "yml")
        ) {
            continue;
        }

        let raw_model: RawModelDescriptor = load_yaml(&path)?;
        if raw_model.family.as_deref() != Some("llm") {
            continue;
        }

        let capabilities = raw_model
            .capabilities
            .iter()
            .map(|value| value.to_ascii_lowercase())
            .collect::<Vec<_>>();
        models.push(ProviderModelDescriptor {
            model_id: raw_model.model,
            display_name: raw_model.label,
            source: ProviderModelSource::Static,
            supports_streaming: capabilities.iter().any(|value| value == "stream"),
            supports_tool_call: capabilities.iter().any(|value| value == "tool_call"),
            supports_multimodal: raw_model.supports_multimodal
                || capabilities
                    .iter()
                    .any(|value| value == "multimodal" || value == "vision"),
            context_window: raw_model.context_window,
            max_output_tokens: raw_model.max_output_tokens,
            provider_metadata: raw_model.provider_metadata,
        });
    }

    models.sort_by(|left, right| {
        let left_order = order_lookup
            .get(&left.model_id)
            .copied()
            .unwrap_or(usize::MAX);
        let right_order = order_lookup
            .get(&right.model_id)
            .copied()
            .unwrap_or(usize::MAX);
        left_order
            .cmp(&right_order)
            .then_with(|| left.model_id.cmp(&right.model_id))
    });

    Ok(models)
}

fn load_i18n_catalog(i18n_dir: &Path) -> FrameworkResult<ProviderI18nCatalog> {
    if !i18n_dir.is_dir() {
        return Err(PluginFrameworkError::invalid_provider_package(format!(
            "missing i18n directory: {}",
            i18n_dir.display()
        )));
    }

    let mut bundles = BTreeMap::new();
    for entry in read_dir_sorted(i18n_dir)? {
        let path = entry.path();
        if !path.is_file() || path.extension().and_then(|value| value.to_str()) != Some("json") {
            continue;
        }

        let locale = path
            .file_stem()
            .and_then(|value| value.to_str())
            .ok_or_else(|| {
                PluginFrameworkError::invalid_provider_package(format!(
                    "invalid locale file name: {}",
                    path.display()
                ))
            })?
            .to_string();
        let content = fs::read_to_string(&path)
            .map_err(|error| PluginFrameworkError::io(Some(&path), error.to_string()))?;
        let bundle = serde_json::from_str::<Value>(&content)
            .map_err(|error| PluginFrameworkError::serialization(Some(&path), error.to_string()))?;
        bundles.insert(locale, bundle);
    }

    if !bundles.contains_key(DEFAULT_PROVIDER_LOCALE) {
        return Err(PluginFrameworkError::invalid_provider_package(format!(
            "provider package must include default locale bundle: {DEFAULT_PROVIDER_LOCALE}"
        )));
    }

    Ok(ProviderI18nCatalog {
        default_locale: DEFAULT_PROVIDER_LOCALE.to_string(),
        bundles,
    })
}

fn resolve_nested_string(value: &Value, key: &str) -> Option<String> {
    let mut cursor = value;
    for segment in key.split('.') {
        cursor = cursor.get(segment)?;
    }
    cursor.as_str().map(ToOwned::to_owned)
}

fn load_yaml<T>(path: &Path) -> FrameworkResult<T>
where
    T: for<'de> Deserialize<'de>,
{
    let content = fs::read_to_string(path)
        .map_err(|error| PluginFrameworkError::io(Some(path), error.to_string()))?;
    serde_yaml::from_str::<T>(&content)
        .map_err(|error| PluginFrameworkError::serialization(Some(path), error.to_string()))
}

fn read_dir_sorted(dir: &Path) -> FrameworkResult<Vec<fs::DirEntry>> {
    let mut entries = fs::read_dir(dir)
        .map_err(|error| PluginFrameworkError::io(Some(dir), error.to_string()))?
        .collect::<Result<Vec<_>, _>>()
        .map_err(|error| PluginFrameworkError::io(Some(dir), error.to_string()))?;
    entries.sort_by_key(|entry| entry.file_name());
    Ok(entries)
}
