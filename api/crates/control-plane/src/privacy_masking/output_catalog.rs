use super::{PrivacyMaskingKernel, PrivacyPolicyCompileError, PrivacyPolicySyncError};
use extension_contracts::{
    PrivacyMaskingOutputTargetDto, PrivacyMaskingOutputTargetKind as Kind,
    PrivacyMaskingPathStep as Step, PrivacyMaskingWorkspacePolicyDto,
};
use std::{future::Future, pin::Pin, sync::Arc};
use uuid::Uuid;

pub trait PrivacyOutputCatalog: Send + Sync {
    fn list(
        &self,
        workspace_id: Uuid,
    ) -> Pin<Box<dyn Future<Output = anyhow::Result<Vec<PrivacyMaskingOutputTargetDto>>> + Send + '_>>;
}

impl PrivacyMaskingKernel {
    pub fn set_output_catalog(&self, catalog: Arc<dyn PrivacyOutputCatalog>) -> anyhow::Result<()> {
        self.output_catalog
            .set(catalog)
            .map_err(|_| anyhow::anyhow!("privacy_output_catalog_already_set"))
    }
    pub async fn output_targets(
        &self,
        workspace_id: Uuid,
    ) -> anyhow::Result<Vec<PrivacyMaskingOutputTargetDto>> {
        self.output_catalog
            .get()
            .ok_or_else(|| anyhow::anyhow!("privacy_output_catalog_unavailable"))?
            .list(workspace_id)
            .await
    }
    pub(super) async fn validate_output_targets(
        &self,
        workspace_id: Uuid,
        policy: &PrivacyMaskingWorkspacePolicyDto,
    ) -> Result<(), PrivacyPolicySyncError> {
        if policy.output_bindings.is_empty() {
            return Ok(());
        }
        let catalog = self.output_targets(workspace_id).await?;
        for binding in &policy.output_bindings {
            if !catalog.iter().any(|t| {
                t.target_kind == binding.target_kind
                    && t.target_id == binding.target_id
                    && binding.fields.iter().all(|f| t.paths.contains(&f.path))
            }) {
                return Err(PrivacyPolicyCompileError::InvalidOutput.into());
            }
        }
        Ok(())
    }
    /// Called on the owned response after cache lookup. Never write it back to source records.
    pub async fn redact_output(
        &self,
        workspace_id: Uuid,
        interface_id: &str,
        table: Option<(&str, &[Step])>,
        data: &mut serde_json::Value,
    ) -> anyhow::Result<usize> {
        let policies = self.load_workspace_policies(workspace_id).await?;
        let mut selections: Vec<(&[Step], &super::CompiledOutputFields)> = Vec::new();
        for policy in policies.iter() {
            if let Some(fields) = policy
                .outputs
                .get(&Kind::Interface)
                .and_then(|targets| targets.get(interface_id))
            {
                selections.push((&[], fields));
            }
            if let Some((id, prefix)) = table {
                if let Some(fields) = policy
                    .outputs
                    .get(&Kind::Table)
                    .and_then(|targets| targets.get(id))
                {
                    selections.push((prefix, fields));
                }
            }
        }
        Ok(super::CompiledOutputFields::redact_all(data, &selections)?)
    }
}
