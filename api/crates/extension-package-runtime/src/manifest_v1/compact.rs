//! Compile optional v2 operation shorthand before the ordinary typed validation.
//! No profile, fragment or implicit permission survives in the runtime descriptor.
use super::{FrameworkResult, PluginFrameworkError, PluginManifestV1};
use serde_json::{json, Value};
use std::collections::HashSet;

fn invalid(field: &str) -> PluginFrameworkError {
    PluginFrameworkError::invalid_provider_package(format!("invalid compact manifest: {field}"))
}

fn text<'a>(value: &'a Value, field: &str) -> FrameworkResult<&'a str> {
    value
        .as_str()
        .filter(|s| !s.is_empty() && s.trim() == *s)
        .ok_or_else(|| invalid(field))
}

fn unique_strings(value: &Value, field: &str) -> FrameworkResult<()> {
    let mut seen = HashSet::new();
    for item in value.as_array().ok_or_else(|| invalid(field))? {
        if !seen.insert(text(item, field)?) {
            return Err(invalid(field));
        }
    }
    Ok(())
}

// References advance one layer, never sideways or backwards. Charge each
// materialized occurrence (not just each dictionary entry) against the input.
struct Schemas {
    keys: Vec<Vec<String>>,
    layers: Vec<Vec<Value>>,
    remaining: usize,
}

impl Schemas {
    fn read(doc: &mut Value, bytes: usize) -> FrameworkResult<Self> {
        let fields = doc.as_object_mut().ok_or_else(|| invalid("manifest"))?;
        let keys = fields.remove("schema_keys").unwrap_or_else(|| json!([]));
        for row in keys.as_array().ok_or_else(|| invalid("schema_keys"))? {
            unique_strings(row, "schema_keys")?;
        }
        let layers = fields
            .remove("schema_fragments")
            .unwrap_or_else(|| json!([]));
        Ok(Self {
            keys: serde_json::from_value(keys).map_err(|_| invalid("schema_keys"))?,
            layers: serde_json::from_value(layers).map_err(|_| invalid("schema_fragments"))?,
            remaining: bytes.saturating_mul(bytes.max(1).ilog2() as usize + 1),
        })
    }

    fn expand(&mut self, value: &mut Value, level: usize, depth: usize) -> FrameworkResult<()> {
        // Match serde_json's nesting guard even across dictionary boundaries.
        if depth >= 128 {
            return Err(invalid("schema nesting"));
        }
        let charge = match &*value {
            Value::String(s) => s.len(),
            Value::Object(map) => map.keys().map(String::len).sum(),
            _ => 0,
        };
        self.remaining = self
            .remaining
            .checked_sub(charge + 1)
            .ok_or_else(|| invalid("schema expansion"))?;
        if let Some(index) = value.get("$s") {
            let index = index
                .as_u64()
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| invalid("$s"))?;
            if value.as_object().map(|m| m.len()) != Some(1) {
                return Err(invalid("$s"));
            }
            *value = self
                .layers
                .get(level)
                .and_then(|row| row.get(index))
                .ok_or_else(|| invalid("$s"))?
                .clone();
            return self.expand(value, level + 1, depth + 1);
        }
        if value.get("$k").is_some() {
            if value.as_object().map(|m| m.len()) != Some(1) {
                return Err(invalid("$k"));
            }
            let tuple = value["$k"].as_array_mut().ok_or_else(|| invalid("$k"))?;
            let index = tuple
                .first()
                .and_then(Value::as_u64)
                .and_then(|n| usize::try_from(n).ok())
                .ok_or_else(|| invalid("$k"))?;
            let keys = self
                .keys
                .get(index)
                .filter(|keys| keys.len() + 1 == tuple.len())
                .ok_or_else(|| invalid("$k"))?;
            self.remaining = self
                .remaining
                .checked_sub(keys.iter().map(String::len).sum())
                .ok_or_else(|| invalid("schema expansion"))?;
            let object = keys.iter().cloned().zip(tuple.drain(1..)).collect();
            *value = Value::Object(object);
        }
        match value {
            Value::Object(map) => {
                for child in map.values_mut() {
                    self.expand(child, level, depth + 1)?;
                }
            }
            Value::Array(items) => {
                for child in items {
                    self.expand(child, level, depth + 1)?;
                }
            }
            _ => (),
        }
        Ok(())
    }
}

pub(super) fn parse(raw: &str) -> FrameworkResult<PluginManifestV1> {
    // YAML Value rejects duplicate mapping keys before conversion to JSON.
    let yaml: serde_yaml::Value = serde_yaml::from_str(raw)
        .map_err(|e| PluginFrameworkError::invalid_provider_package(e.to_string()))?;
    let mut doc = serde_json::to_value(yaml).map_err(|_| invalid("manifest"))?;
    if doc["manifest_version"] != 2 {
        return Err(invalid("manifest_version"));
    }
    let mut schemas = Schemas::read(&mut doc, raw.len())?;
    let profiles = doc
        .as_object_mut()
        .and_then(|m| m.remove("permission_profiles"))
        .ok_or_else(|| invalid("permission_profiles"))?;
    let profiles = profiles
        .as_object()
        .ok_or_else(|| invalid("permission_profiles"))?;
    for (name, grants) in profiles {
        unique_strings(grants, "permission_profiles")?;
        if name.is_empty()
            || name.trim() != name.as_str()
            || !grants
                .as_array()
                .is_some_and(|a| a.iter().any(|p| p == "service.execute"))
        {
            return Err(invalid("permission_profiles"));
        }
    }
    let owner = text(&doc["plugin_id"], "plugin_id")?.to_owned();
    let module = text(&doc["managed"]["module"]["module_id"], "module_id")?.to_owned();
    let runtime = doc["runtime"].clone();
    let mode = doc["execution_mode"].clone();
    let mut contributions = Vec::new();
    let mut bindings = Vec::new();
    let operations = doc
        .pointer_mut("/managed_service/operations")
        .and_then(Value::as_array_mut)
        .filter(|ops| !ops.is_empty())
        .ok_or_else(|| invalid("operations"))?;
    for op in operations {
        let fields = op.as_object_mut().ok_or_else(|| invalid("operation"))?;
        let handler = fields.remove("handler").ok_or_else(|| invalid("handler"))?;
        text(&handler, "handler")?;
        let profile = fields
            .remove("permission_profile")
            .ok_or_else(|| invalid("permission_profile"))?;
        let grants = profiles
            .get(text(&profile, "permission_profile")?)
            .ok_or_else(|| invalid("permission_profile"))?;
        let id = text(&op["interface_id"], "interface_id")?.to_owned();
        let path = text(&op["path"], "path")?;
        if op.get("contribution_id").is_some()
            || !path.starts_with('/')
            || path.starts_with("//")
            || path.starts_with("/api/console/managed-services/")
        {
            return Err(invalid("operation identity or path"));
        }
        op["path"] = json!(format!("/api/console/managed-services/{owner}{path}"));
        op["contribution_id"] = json!(id);
        for key in ["input_schema", "output_schema"] {
            schemas.expand(op.get_mut(key).ok_or_else(|| invalid(key))?, 0, 0)?;
        }
        contributions.push(json!({"contribution_id":id, "contributor_module_id":module,
            "point_id":crate::managed_service::MANAGED_SERVICE_POINT,"contract_version":"1",
            "required_permissions":grants,"mode":"append"}));
        bindings.push(
            json!({"contribution_id":id,"execution_mode":mode,"runtime":runtime,"handler":handler}),
        );
    }
    for (pointer, mut generated) in [
        ("/managed/module/contributions", contributions),
        ("/managed/execution_bindings", bindings),
    ] {
        let explicit = doc
            .pointer_mut(pointer)
            .and_then(Value::as_array_mut)
            .ok_or_else(|| invalid(pointer))?;
        generated.append(explicit);
        *explicit = generated;
    }
    serde_json::from_value(doc)
        .map_err(|e| PluginFrameworkError::invalid_provider_package(e.to_string()))
}
