use super::*;

#[async_trait]
impl CapabilityPluginRuntimePort for ApiProviderRuntime {
    async fn validate_config(&self, input: ValidateCapabilityConfigInput) -> anyhow::Result<Value> {
        self.ensure_capability_loaded(&input.installation).await?;
        self.services
            .runtime_backend
            .capability_validate(
                &input.installation.plugin_id,
                &input.contribution_code,
                input.config_payload,
            )
            .await
            .map_err(map_runtime_backend_error)
    }

    async fn resolve_dynamic_options(
        &self,
        input: ResolveCapabilityOptionsInput,
    ) -> anyhow::Result<Value> {
        self.ensure_capability_loaded(&input.installation).await?;
        self.services
            .runtime_backend
            .capability_resolve_dynamic_options(
                &input.installation.plugin_id,
                &input.contribution_code,
                input.config_payload,
            )
            .await
            .map_err(map_runtime_backend_error)
    }

    async fn resolve_output_schema(
        &self,
        input: ResolveCapabilityOutputSchemaInput,
    ) -> anyhow::Result<Value> {
        self.ensure_capability_loaded(&input.installation).await?;
        self.services
            .runtime_backend
            .capability_resolve_output_schema(
                &input.installation.plugin_id,
                &input.contribution_code,
                input.config_payload,
            )
            .await
            .map_err(map_runtime_backend_error)
    }

    async fn execute_node(
        &self,
        input: ExecuteCapabilityNodeInput,
    ) -> anyhow::Result<CapabilityExecutionOutput> {
        let activity = self.start_runtime_activity(ApplicationActivityKind::ToolCall);
        self.ensure_capability_loaded(&input.installation).await?;
        let result = self
            .services
            .runtime_backend
            .capability_execute(
                &input.installation.plugin_id,
                &input.contribution_code,
                input.config_payload,
                input.input_payload,
            )
            .await
            .map(|output| CapabilityExecutionOutput {
                output_payload: output.output_payload,
                granted_credit_permissions: output.granted_credit_permissions,
            })
            .map_err(map_runtime_backend_error);
        finish_runtime_activity(activity, &result);
        result
    }
}

// Older installations predate the durable mode projection. Never infer mode from
// publisher, slot, or the absence of an executable. Executables still go through
// PackageLoader and the activation fingerprint gate.
pub(super) async fn capability_is_declarative(
    installation: &domain::LocalPluginInstallationRecord,
) -> anyhow::Result<bool> {
    if let Some(mode) = installation
        .metadata_json
        .get("execution_mode")
        .and_then(Value::as_str)
    {
        return Ok(mode == plugin_framework::PluginExecutionMode::DeclarativeOnly.as_str());
    }
    let root = installation
        .local_path()
        .ok_or(ControlPlaneError::Conflict("plugin_artifact_path_missing"))?;
    let raw = tokio::fs::read_to_string(std::path::Path::new(root).join("manifest.yaml")).await?;
    if installation
        .artifact
        .manifest_fingerprint
        .as_ref()
        .is_some_and(|expected| {
            *expected != plugin_framework::canonical_manifest_fingerprint(raw.as_bytes())
        })
    {
        return Err(ControlPlaneError::Conflict("plugin_manifest_fingerprint_mismatch").into());
    }
    let manifest = match legacy_manifest_eligibility(installation)? {
        Some(eligibility) => {
            plugin_framework::parse_legacy_installed_plugin_manifest(&raw, &eligibility)?
        }
        None => plugin_framework::parse_plugin_manifest(&raw)?,
    };
    if manifest.versioned_plugin_id()? != installation.plugin_id
        || manifest.contract_version != installation.contract_version
        || manifest.consumption_kind != plugin_framework::PluginConsumptionKind::CapabilityPlugin
    {
        return Err(ControlPlaneError::Conflict("plugin_manifest_mismatch").into());
    }
    Ok(manifest.execution_mode == plugin_framework::PluginExecutionMode::DeclarativeOnly)
}
