use super::*;

// Preserve the domain API without granting execution authority to legacy packages.
#[async_trait]
impl CapabilityPluginRuntimePort for ApiProviderRuntime {
    async fn execute_node(
        &self,
        _input: ExecuteCapabilityNodeInput,
    ) -> anyhow::Result<CapabilityExecutionOutput> {
        Err(ControlPlaneError::PluginUnavailable.into())
    }
}
