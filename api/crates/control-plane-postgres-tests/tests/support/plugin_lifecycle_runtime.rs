//! PG fixture runtime: verifies managed artifacts and commits switches through the real lease.
use anyhow::{bail, Result};
use control_plane::{
    plugin_management::validate_installed_managed_manifest,
    ports::{ProviderRuntimeInvocationOutput, ProviderRuntimePort},
};
use control_plane_contracts::ports::*;
use domain::{LocalPluginInstallationRecord, PluginInstallationRecord};
use plugin_framework::provider_contract::{ProviderInvocationInput, ProviderModelDescriptor};
use serde_json::Value;
use std::{
    fs,
    sync::{Arc, Mutex},
};
use storage_durable_postgres::PgControlPlaneStore;
use uuid::Uuid;

pub(super) const NODE: &str = "version-reconciliation";
pub(super) type LoadHook =
    Box<dyn FnOnce(Uuid) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>> + Send>;

#[derive(Clone, Default)]
pub(super) struct Runtime {
    managed_store: Option<PgControlPlaneStore>,
    pub(super) activated: Arc<Mutex<Vec<Uuid>>>,
    pub(super) retired: Arc<Mutex<Vec<Uuid>>>,
    pub(super) on_ensure_loaded: Arc<Mutex<Option<(Uuid, LoadHook)>>>,
}

impl Runtime {
    pub(super) fn managed(store: PgControlPlaneStore) -> Self {
        Self {
            managed_store: Some(store),
            ..Self::default()
        }
    }
}

#[async_trait::async_trait]
impl ProviderRuntimePort for Runtime {
    async fn reconcile_provider_worker_demand(
        &self,
        _: &PluginInstallationRecord,
        _: u64,
        _: Option<bool>,
    ) -> Result<()> {
        Ok(())
    }
    async fn switch_managed_installation(
        &self,
        workspace_id: Uuid,
        current: Uuid,
        target: Uuid,
        audit: domain::AuditLogRecord,
        task: domain::PluginTaskRecord,
    ) -> Result<domain::PluginTaskRecord> {
        let store = self
            .managed_store
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("managed switch fixture not configured"))?;
        let result = async {
            let lease = store
                .lock_managed_installation_switch(&ManagedInstallationSwitch {
                    workspace_id,
                    current_installation_id: current,
                    target_installation_id: target,
                    installation_ids: vec![current, target],
                    node_id: NODE.into(),
                    quarantined_installations: Default::default(),
                    validate_manifest: validate_installed_managed_manifest,
                })
                .await?;
            let types = control_plane::notifications::compatible_notification_migration_types(
                &lease
                    .authority()
                    .installation(current)
                    .expect("locked current")
                    .metadata_json,
                &lease
                    .authority()
                    .installation(target)
                    .expect("locked target")
                    .metadata_json,
            )?;
            lease.commit_with_catalog(audit, None, types, None).await
        }
        .await;
        let completed = store
            .update_task_status(&UpdatePluginTaskStatusInput {
                task_id: task.id,
                status: if result.is_ok() {
                    domain::PluginTaskStatus::Succeeded
                } else {
                    domain::PluginTaskStatus::Failed
                },
                status_message: result.as_ref().err().map(ToString::to_string),
                detail_json: task.detail_json,
            })
            .await?;
        result.map(|_| completed)
    }
    async fn ensure_loaded(
        &self,
        local: &LocalPluginInstallationRecord,
    ) -> Result<Option<domain::LoadedRuntimeArtifactIdentity>> {
        if self.managed_store.is_some() && local.contract_version == "1flowbase.extension-bus/v1" {
            let raw = fs::read_to_string(
                std::path::Path::new(local.local_path().expect("managed artifact"))
                    .join("manifest.yaml"),
            )?;
            anyhow::ensure!(
                validate_installed_managed_manifest(&local.installation, &raw).is_some(),
                "invalid managed fixture"
            );
            return Ok(None);
        }
        plugin_framework::provider_package::ProviderPackage::load_from_dir(
            local.local_path().expect("ready local package"),
        )?;
        self.activated.lock().unwrap().push(local.id);
        let hook = {
            let mut guard = self.on_ensure_loaded.lock().unwrap();
            if guard
                .as_ref()
                .is_some_and(|(target_id, _)| *target_id == local.id)
            {
                guard.take().map(|(_, hook)| hook)
            } else {
                None
            }
        };
        if let Some(hook) = hook {
            hook(local.id).await;
        }
        Ok(None)
    }
    async fn deactivate_plugin(&self, installation: &PluginInstallationRecord) -> Result<()> {
        self.retired.lock().unwrap().push(installation.id);
        Ok(())
    }
    async fn validate_provider(
        &self,
        _: &LocalPluginInstallationRecord,
        _: Value,
    ) -> Result<Value> {
        bail!("unexpected validation")
    }
    async fn list_models(
        &self,
        _: &LocalPluginInstallationRecord,
        _: Value,
    ) -> Result<Vec<ProviderModelDescriptor>> {
        bail!("unexpected discovery")
    }
    async fn invoke_stream(
        &self,
        _: &LocalPluginInstallationRecord,
        _: ProviderInvocationInput,
    ) -> Result<ProviderRuntimeInvocationOutput> {
        bail!("unexpected invocation")
    }
}
