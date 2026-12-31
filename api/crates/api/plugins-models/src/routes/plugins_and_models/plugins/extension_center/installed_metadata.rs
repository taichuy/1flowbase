use super::{LocalExtensionInventoryEntryResponse, OfficialExtensionCatalogEntry};

fn clean_display_text(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_matches('"').trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn normalize_host_requirement(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with(">=") || trimmed == "*" {
        Some(trimmed.to_string())
    } else {
        Some(format!(">={trimmed}"))
    }
}

const CANONICAL_PACKAGE_ICON_PATH: &str = "_assets/icon.svg";
const MAX_PACKAGE_ICON_BYTES: u64 = 128 * 1024;

fn encode_svg_bytes_as_data_uri(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_PACKAGE_ICON_BYTES {
        return None;
    }
    let svg_text = std::str::from_utf8(bytes).ok()?;
    if !svg_text.contains("<svg") {
        return None;
    }
    use base64::Engine as _;
    Some(format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

async fn read_canonical_package_icon_data_uri(
    dir: &str,
    declared_icon: Option<&str>,
) -> Option<String> {
    if declared_icon.and_then(clean_display_text).as_deref() != Some(CANONICAL_PACKAGE_ICON_PATH) {
        return None;
    }
    let icon_path = std::path::Path::new(dir).join(CANONICAL_PACKAGE_ICON_PATH);
    let metadata = tokio::fs::symlink_metadata(&icon_path).await.ok()?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_PACKAGE_ICON_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(&icon_path).await.ok()?;
    encode_svg_bytes_as_data_uri(&bytes)
}

async fn read_installed_collector_icon_data_uri(
    current: &domain::ExtensionInstallationRecord,
) -> Option<String> {
    if let Some(cached) = current
        .receipt
        .get("client_collector_icon")
        .and_then(serde_json::Value::as_str)
        .and_then(clean_display_text)
        .filter(|value| value.starts_with("data:image/svg+xml;base64,"))
    {
        return Some(cached);
    }
    let manifest = serde_json::from_value::<domain::ClientCollectorManifest>(
        current.receipt.get("client_collector")?.clone(),
    )
    .ok()?;
    if manifest.icon.as_deref() != Some("icon.svg") {
        return None;
    }
    let archive_path = current.local_path.clone()?;
    tokio::task::spawn_blocking(move || {
        if !std::fs::symlink_metadata(&archive_path).ok()?.is_file() {
            return None;
        }
        let file = std::fs::File::open(archive_path).ok()?;
        control_plane::plugin_management::extract_client_collector_icon_data_uri(file, &manifest)
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten()
}

pub(super) async fn populate_installed_entry_metadata(
    response: &mut LocalExtensionInventoryEntryResponse,
    current: &domain::ExtensionInstallationRecord,
    plugin: Option<&domain::PluginInstallationRecord>,
    artifact_local_path: Option<&str>,
    catalog_fallback: Option<&OfficialExtensionCatalogEntry>,
    locale: &str,
) {
    if let Some(plugin) = plugin {
        let package_dir = artifact_local_path.or(current.local_path.as_deref());
        let mut declared_icon = plugin
            .metadata_json
            .get("icon")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text);
        response.display_name = clean_display_text(&plugin.display_name);
        response.protocol = clean_display_text(&plugin.protocol);
        response.plugin_type = plugin
            .metadata_json
            .get("plugin_type")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text);
        response.description = plugin
            .metadata_json
            .get("description")
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                plugin
                    .metadata_json
                    .pointer("/managed_service/feature/description")
                    .and_then(serde_json::Value::as_str)
            })
            .and_then(clean_display_text);
        if let Some(slots) = plugin
            .metadata_json
            .get("slot_codes")
            .and_then(serde_json::Value::as_array)
        {
            response.slot_codes = slots
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter_map(clean_display_text)
                .collect();
        } else if let Some(slot) = plugin
            .metadata_json
            .get("slot_code")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text)
        {
            response.slot_codes = vec![slot];
        } else if response.plugin_type.as_deref() == Some("model_provider") {
            response.slot_codes = vec!["model_provider".to_string()];
        }
        response.host_version_requirement = plugin
            .metadata_json
            .get("minimum_host_version")
            .and_then(serde_json::Value::as_str)
            .and_then(normalize_host_requirement);
        response.settings_path = plugin
            .metadata_json
            .pointer("/managed_service/feature/path")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text)
            .or_else(|| {
                (response.plugin_type.as_deref() == Some("network_egress_provider"))
                    .then(|| "/settings/network-center/proxy-types".to_string())
            });

        if declared_icon.is_none()
            || response.description.is_none()
            || response.host_version_requirement.is_none()
            || (response.slot_codes.is_empty()
                && response.plugin_type.as_deref() != Some("model_provider"))
        {
            if let Some(dir) = package_dir {
                let manifest_path = std::path::Path::new(dir).join("manifest.yaml");
                if let Ok(raw) = tokio::fs::read_to_string(manifest_path).await {
                    if let Ok(manifest) = plugin_framework::parse_plugin_manifest(&raw) {
                        if response.display_name.is_none() {
                            response.display_name = clean_display_text(&manifest.display_name);
                        }
                        if response.description.is_none() {
                            response.description = clean_display_text(&manifest.description);
                        }
                        if declared_icon.is_none() {
                            declared_icon = manifest.icon.as_deref().and_then(clean_display_text);
                        }
                        if response.slot_codes.is_empty() && !manifest.slot_codes.is_empty() {
                            response.slot_codes = manifest.slot_codes.clone();
                        }
                        if response.host_version_requirement.is_none() {
                            response.host_version_requirement =
                                normalize_host_requirement(&manifest.minimum_host_version);
                        }
                        if response.settings_path.is_none() {
                            response.settings_path = manifest
                                .managed_service
                                .as_ref()
                                .and_then(|ms| ms.feature.as_ref())
                                .and_then(|feature| clean_display_text(&feature.path));
                        }
                    }
                }
            }
        }
        if let Some(dir) = package_dir {
            response.icon =
                read_canonical_package_icon_data_uri(dir, declared_icon.as_deref()).await;
        } else {
            response.icon = None;
        }
    } else if domain::is_client_collector_receipt(&current.receipt) {
        if let Some(collector) = current.receipt.get("client_collector") {
            response.display_name = collector
                .get("display_name")
                .and_then(serde_json::Value::as_str)
                .and_then(clean_display_text);
            response.description = collector.get("description").and_then(|descriptions| {
                [locale, runtime_profile::FALLBACK_LOCALE]
                    .into_iter()
                    .find_map(|key| descriptions.get(key)?.as_str().and_then(clean_display_text))
            });
            response.protocol = collector
                .get("protocol_version")
                .and_then(serde_json::Value::as_str)
                .and_then(clean_display_text);
        }
        response.icon = read_installed_collector_icon_data_uri(current).await;
        response.plugin_type = Some("client_collector".to_string());
        if response.slot_codes.is_empty() {
            response.slot_codes = vec!["client_collector".to_string()];
        }
    }

    if let Some(catalog) = catalog_fallback {
        if response.display_name.is_none() {
            response.display_name = clean_display_text(&catalog.name);
        }
        if response.description.is_none() {
            response.description = clean_display_text(&catalog.description);
        }
        if response.host_version_requirement.is_none() {
            response.host_version_requirement =
                clean_display_text(&catalog.host_version_requirement);
        }
        if response.slot_codes.is_empty() && !catalog.slot_codes.is_empty() {
            response.slot_codes = catalog.slot_codes.clone();
        }
    }

    let bindings = plugin
        .and_then(|p| p.metadata_json.pointer("/managed/execution_bindings"))
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten();
    let declared = bindings
        .clone()
        .any(|binding| binding.pointer("/runtime/capabilities").is_some());
    let fallback = plugin
        .filter(|_| !declared)
        .and_then(|p| p.metadata_json.pointer("/managed/module/contributions"))
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|c| c["required_permissions"].as_array())
        .flatten()
        .filter_map(|v| {
            crate::official_extension_catalog::legacy_permission_capability(v.as_str()?)
        });
    let capabilities = bindings
        .filter_map(|binding| binding.pointer("/runtime/capabilities")?.as_array())
        .flatten()
        .filter_map(serde_json::Value::as_str);
    response.slot_group = crate::official_extension_catalog::plugin_slot_group(
        &response.category,
        &response.slot_codes,
        response.plugin_type.as_deref(),
        capabilities.chain(fallback),
    )
    .map(str::to_owned);

    // Translate only the bundled manifest copy, not custom text or another installation.
    if current.is_system_reserved
        && current.source_kind == "builtin"
        && current.identity.category == domain::ExtensionCategory::CapabilityPlugins
        && current.identity.organization == "1flowbase"
        && current.identity.artifact_id == "1flowbase"
    {
        static COPY: std::sync::LazyLock<serde_json::Value> = std::sync::LazyLock::new(|| {
            serde_json::json!({
                "en_US": serde_json::from_str::<serde_json::Value>(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plugins/capability-plugins/1flowbase/i18n/en_US.json"))).expect("builtin en_US catalog"),
                "zh_Hans": serde_json::from_str::<serde_json::Value>(include_str!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../../plugins/capability-plugins/1flowbase/i18n/zh_Hans.json"))).expect("builtin zh_Hans catalog"),
            })
        });
        for (field, value) in [
            ("display_name", &mut response.display_name),
            ("description", &mut response.description),
        ] {
            if value.as_deref() == COPY["en_US"][field].as_str() {
                if let Some(localized) = COPY[locale][field].as_str() {
                    *value = Some(localized.to_owned());
                }
            }
        }
    }
}
