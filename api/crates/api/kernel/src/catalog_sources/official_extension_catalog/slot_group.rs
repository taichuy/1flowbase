use super::OfficialExtensionCatalogEntrySource;

/// Presentation only: this never adds runtime slots or grants host permissions.
pub fn plugin_slot_group<'a>(
    category: &str,
    slots: &[String],
    plugin_type: Option<&str>,
    capabilities: impl IntoIterator<Item = &'a str>,
) -> Option<&'static str> {
    if !matches!(
        category,
        "runtime-extensions" | "capability-plugins" | "host-extensions"
    ) {
        return None;
    }
    let is_gateway = |code: &str| {
        matches!(
            code,
            "privacy_masking"
                | "network_egress_provider"
                | "provider_distribution_rule"
                | "gateway_network"
        )
    };
    let has = |key: &str| plugin_type == Some(key) || slots.iter().any(|s| s == key);
    Some(if has("other") {
        "other"
    } else if has("client_collector") {
        "client_collector"
    } else if has("model_provider") {
        "model_provider"
    } else if plugin_type
        .into_iter()
        .chain(slots.iter().map(String::as_str))
        .any(is_gateway)
        || capabilities.into_iter().any(is_gateway)
    {
        "gateway_network"
    } else {
        "managed_service"
    })
}

/// Presentation-only fallback for manifests predating capability declarations.
pub fn legacy_permission_capability(permission: &str) -> Option<&'static str> {
    matches!(
        permission,
        extension_contracts::PRIVACY_POLICY_SYNC_PERMISSION
            | extension_contracts::PRIVACY_SUBJECTS_READ_PERMISSION
            | extension_contracts::PRIVACY_LOGS_READ_PERMISSION
    )
    .then_some("privacy_masking")
}

pub fn catalog_slot_group(
    category: &str,
    slots: &[String],
    source: &OfficialExtensionCatalogEntrySource,
    keywords: &[String],
) -> Option<&'static str> {
    let metadata = &source.metadata;
    let kind =
        if metadata.get("distribution_kind").and_then(|v| v.as_str()) == Some("client_collector") {
            Some("client_collector")
        } else {
            metadata.get("plugin_type").and_then(|v| v.as_str())
        };
    let capabilities = metadata
        .get("runtime_capabilities")
        .and_then(serde_json::Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(serde_json::Value::as_str);
    let legacy = metadata
        .get("required_permissions")
        .filter(|_| !metadata.contains_key("runtime_capabilities"))
        .and_then(|v| v.as_array())
        .into_iter()
        .flatten()
        .filter_map(|v| legacy_permission_capability(v.as_str()?));
    // Slotless v1 indexes could publish only tags. Never infer permissions from them.
    let tags_only = slots.is_empty()
        && !metadata.contains_key("runtime_capabilities")
        && !metadata.contains_key("required_permissions")
        && ["privacy", "masking"]
            .iter()
            .all(|tag| keywords.iter().any(|key| key == tag));
    plugin_slot_group(
        category,
        slots,
        kind,
        capabilities
            .chain(legacy)
            .chain(tags_only.then_some("privacy_masking")),
    )
}

pub fn matches_slot_group(
    group: Option<&str>,
    slots: &[String],
    plugin_type: Option<&str>,
    filter: &str,
) -> bool {
    match filter {
        "other" | "model_provider" | "client_collector" | "gateway_network" | "managed_service" => {
            group == Some(filter)
        }
        _ => plugin_type == Some(filter) || slots.iter().any(|s| s == filter),
    }
}
