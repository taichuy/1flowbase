//! A signed root service may seed disabled schedule applications. The package never
//! specifies an actor, trigger state, existing application ID or API publication.
use super::*;

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct ManagedApplicationContribution {
    pub code: String,
    pub name: String,
    pub description: String,
    pub cron: String,
    pub input_payload: Value,
    pub flow_document: Value,
}

impl ManagedServiceManifest {
    pub(crate) fn validate_applications(&self, owner: &str) -> FrameworkResult<()> {
        let mut codes = BTreeSet::new();
        for app in &self.application_contributions {
            if !self.root_workspace_only
                || !codes.insert(&app.code)
                || app.code.is_empty()
                || !app.code.bytes().all(|b| {
                    b.is_ascii_lowercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_')
                })
                || app.name.trim().is_empty()
                || !app.input_payload.is_object()
                || app.cron.split_whitespace().count() != 5
                || app.flow_document["schemaVersion"] != "1flowbase.flow/v2"
            {
                return Err(invalid("invalid managed schedule application"));
            }
            let paths = app.operation_paths()?;
            let prefix = format!("/api/console/managed-services/{owner}/");
            if paths.is_empty()
                || paths.iter().any(|path| {
                    !path.starts_with(&prefix)
                        || !self.operations.iter().any(|op| {
                            op.method == "POST" && op.path == *path && op.stream.is_none()
                        })
                })
            {
                return Err(invalid("managed schedule requires owned POST operations"));
            }
        }
        Ok(())
    }
}

impl ManagedApplicationContribution {
    /// Freeze the narrow grant on first import, never widen it on package upgrade.
    pub fn operation_paths(&self) -> FrameworkResult<Vec<String>> {
        let nodes = self
            .flow_document
            .pointer("/graph/nodes")
            .and_then(Value::as_array)
            .ok_or_else(|| invalid("missing schedule nodes"))?;
        let mut paths = BTreeSet::new();
        for node in nodes {
            match node["type"].as_str().unwrap_or_default() {
                "workflow_start" | "workflow_end" | "loop" | "container_start" | "if_else"
                | "code" | "variable_assigner" | "template_transform" => continue,
                "http_request" => {
                    let headers = &node["bindings"]["headers"]["value"];
                    if node["config"]["method"] != "POST"
                        || headers.as_array().map(Vec::len) != Some(1)
                        || headers[0]["name"] != "Authorization"
                        || headers[0]["value"]["kind"] != "templated_text"
                        || headers[0]["value"]["value"] != "Bearer {{ sys.executor_credential }}"
                    {
                        return Err(invalid(
                            "managed schedules require run-scoped executor delegation",
                        ));
                    }
                    paths.insert(
                        node["config"]["url"]
                            .as_str()
                            .unwrap_or_default()
                            .to_owned(),
                    );
                }
                _ => return Err(invalid("unsupported managed schedule node")),
            }
        }
        Ok(paths.into_iter().collect())
    }
}
