use super::*;

#[async_trait]
pub trait DataSourceRuntimePort: Send + Sync {
    async fn compatible_data_model_templates(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        source: &DataModelTemplateSource,
        capabilities: &DataSourceCrudCapabilities,
    ) -> anyhow::Result<Vec<DataModelTemplateDescriptor>>;
    async fn validate_config(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        config_json: serde_json::Value,
        secret_json: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value>;
    async fn test_connection(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        config_json: serde_json::Value,
        secret_json: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value>;
    async fn discover_catalog(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        config_json: serde_json::Value,
        secret_json: serde_json::Value,
    ) -> anyhow::Result<serde_json::Value>;
    async fn describe_resource(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        input: DataSourceDescribeResourceInput,
    ) -> anyhow::Result<DataSourceResourceDescriptor>;
    async fn preview_read(
        &self,
        installation: &domain::LocalPluginInstallationRecord,
        input: DataSourcePreviewReadInput,
    ) -> anyhow::Result<DataSourcePreviewReadOutput>;
}
