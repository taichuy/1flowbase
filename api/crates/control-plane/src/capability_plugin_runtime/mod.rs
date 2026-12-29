use async_trait::async_trait;
use serde_json::Value;

#[derive(Debug, Clone)]
pub struct ExecuteCapabilityNodeInput {
    pub installation: domain::LocalPluginInstallationRecord,
    pub contribution_code: String,
    pub config_payload: Value,
    pub input_payload: Value,
}

#[derive(Debug, Clone, PartialEq)]
pub struct CapabilityExecutionOutput {
    pub output_payload: Value,
}

#[async_trait]
pub trait CapabilityPluginRuntimePort: Send + Sync {
    async fn execute_node(
        &self,
        input: ExecuteCapabilityNodeInput,
    ) -> anyhow::Result<CapabilityExecutionOutput>;
}
