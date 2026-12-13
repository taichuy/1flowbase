use super::OfficialExtensionCatalogEntrySource;

/// Presentation only: this never adds runtime slots or grants host permissions.
pub fn plugin_slot_group(
    category: &str,
    slots: &[String],
    plugin_type: Option<&str>,
    masks_content: bool,
) -> Option<&'static str> {
    if !matches!(
        category,
        "runtime-extensions" | "capability-plugins" | "host-extensions"
    ) {
        return None;
    }
    let has = |key: &str| plugin_type == Some(key) || slots.iter().any(|s| s == key);
    Some(if has("other") {
        "other"
    } else if has("client_collector") {
        "client_collector"
    } else if has("model_provider") {
        "model_provider"
    } else if masks_content
        || has("privacy_masking")
        || has("network_egress_provider")
        || has("provider_distribution_rule")
        || has("gateway_network")
    {
        "gateway_network"
    } else {
        "managed_service"
    })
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
    let masks_content = match metadata.get("required_permissions") {
        Some(value) => value.as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| item == extension_contracts::PRIVACY_POLICY_SYNC_PERMISSION)
        }),
        // Legacy v1 indexes publish only tags for slotless services. Never infer from a name.
        None => {
            slots.is_empty()
                && ["privacy", "masking"]
                    .iter()
                    .all(|tag| keywords.iter().any(|key| key == tag))
        }
    };
    plugin_slot_group(category, slots, kind, masks_content)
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
