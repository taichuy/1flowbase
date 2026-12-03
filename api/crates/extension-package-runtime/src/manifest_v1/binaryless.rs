use super::*;
use serde_yaml::Value;

/// Keep existing declarations byte-for-byte for signing and fingerprints. Only when a
/// required wire field is absent, materialize the declarative binding's inert descriptor.
/// Never infer identities, contributions, payloads, or defaults for a runnable binding.
pub(super) fn parse_with_declarative_defaults(
    raw: &str,
    original: serde_yaml::Error,
) -> Result<PluginManifestV1, serde_yaml::Error> {
    let mut doc: Value = serde_yaml::from_str(raw)?;
    let Some(bindings) = doc["managed"]["execution_bindings"].as_sequence() else {
        return Err(original);
    };
    if doc["manifest_version"].as_u64() != Some(2)
        || doc["execution_mode"].as_str() != Some("declarative_only")
        || doc["consumption_kind"].as_str() != Some("runtime_extension")
        || bindings.is_empty()
        || !bindings
            .iter()
            .all(|b| b["execution_mode"].as_str() == Some("declarative_only"))
    {
        return Err(original);
    }
    let runtime = serde_yaml::to_value(
        serde_json::json!({"protocol":"stdio_json", "entry":"manifest.yaml"}),
    )?;
    let mut changed = false;
    if doc.get("runtime").is_none() {
        doc["runtime"] = runtime.clone();
        changed = true;
    }
    let Some(bindings) = doc["managed"]["execution_bindings"].as_sequence_mut() else {
        return Err(original);
    };
    for binding in bindings {
        if binding.get("runtime").is_none() {
            binding["runtime"] = runtime.clone();
            changed = true;
        }
        if binding.get("handler").is_none() {
            binding["handler"] = binding["contribution_id"].clone();
            changed = true;
        }
    }
    if !changed {
        return Err(original);
    }
    serde_yaml::from_value(doc)
}
