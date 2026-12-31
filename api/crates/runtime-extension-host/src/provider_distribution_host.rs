use std::{collections::HashMap, sync::Arc};

use extension_contracts::{
    PluginDataBinding, PluginDataPermission, PluginDataPort, PluginStorageBinding,
    ProviderDistributionDecision, ProviderDistributionInvocation,
    ProviderDistributionSelectionReceipt, RUNTIME_HOST_CALL_CAPABILITY_V1,
};
use extension_package_runtime::{
    error::{FrameworkResult, PluginFrameworkError},
    provider_contract::{ProviderStdioMethod, ProviderStdioRequest},
};
use runtime_core::runtime_backend::{LoadedRuntimeArtifactIdentity, RuntimeExecutionPrincipal};
use tokio::sync::Mutex;

use crate::{
    package_loader::{verify_package_activation, LoadedProviderDistributionPackage, PackageLoader},
    stdio_runtime::{
        multiplex_response_value, MultiplexProviderWorker, ProviderHostCallContext, ProviderWorker,
        ProviderWorkerCleanupReason, ProviderWorkerLifecycleState, StreamingCallContext,
    },
};

struct LoadedRule {
    package: LoadedProviderDistributionPackage,
    worker: DistributionWorker,
}

enum DistributionWorker {
    Serial(Box<Mutex<ProviderWorker>>),
    Multiplex(Mutex<Option<Arc<MultiplexProviderWorker>>>),
}

impl LoadedRule {
    async fn call(
        &self,
        request: &ProviderStdioRequest,
        host_calls: Option<ProviderHostCallContext>,
    ) -> FrameworkResult<serde_json::Value> {
        let limits = &self.package.manifest.runtime.limits;
        let slot = match &self.worker {
            DistributionWorker::Serial(worker) => {
                return worker
                    .lock()
                    .await
                    .call_with_host_calls(request, limits, host_calls)
                    .await
            }
            DistributionWorker::Multiplex(slot) => slot,
        };
        // Serialize activation only. Never replay a failed call: it may already have written affinity.
        let worker = {
            let mut current = slot.lock().await;
            match current.as_ref() {
                Some(worker) if !worker.is_failed() => worker.clone(),
                _ => {
                    let worker = Arc::new(MultiplexProviderWorker::activate(
                        self.package.runtime_executable.clone(),
                        limits.clone(),
                        1,
                    )?);
                    *current = Some(worker.clone());
                    worker
                }
            }
        };
        let context = StreamingCallContext {
            required_live_events: None,
            diagnostic_live_events: None,
            protocol_observation: None,
            event_observer: None,
            host_calls,
        };
        let (response, _) = worker.call(request, limits, Some(context), None).await?;
        multiplex_response_value(
            serde_json::from_value(response)
                .map_err(|error| PluginFrameworkError::serialization(None, error.to_string()))?,
        )
    }
}

impl Drop for LoadedRule {
    fn drop(&mut self) {
        // Synchronous package replacement can bypass explicit unload.
        if let DistributionWorker::Multiplex(slot) = &mut self.worker {
            if let (Some(worker), Ok(runtime)) =
                (slot.get_mut().take(), tokio::runtime::Handle::try_current())
            {
                runtime.spawn(async move {
                    worker.process_control().terminate().await;
                });
            }
        }
    }
}

#[derive(Default)]
pub(crate) struct ProviderDistributionHost {
    loaded: HashMap<String, Arc<LoadedRule>>,
}

impl ProviderDistributionHost {
    pub(crate) fn load(
        &mut self,
        package_root: &str,
        expected_plugin_id: &str,
        expected_fingerprint: Option<&str>,
    ) -> FrameworkResult<LoadedRuntimeArtifactIdentity> {
        let package = PackageLoader::load_provider_distribution(package_root)?;
        let plugin_id = package.manifest.versioned_plugin_id()?;
        verify_package_activation(
            &plugin_id,
            expected_plugin_id,
            &package.identity,
            expected_fingerprint,
        )?;
        let identity = package.identity.clone();
        let worker =
            if package.manifest.runtime.protocol == extension_contracts::STDIO_JSON_MULTIPLEX_V1 {
                DistributionWorker::Multiplex(Mutex::new(None))
            } else {
                DistributionWorker::Serial(Box::new(Mutex::new(ProviderWorker::new(
                    package.runtime_executable.clone(),
                    package.manifest.runtime.limits.clone(),
                ))))
            };
        self.loaded
            .insert(plugin_id, Arc::new(LoadedRule { package, worker }));
        Ok(identity)
    }

    pub(crate) async fn unload(&mut self, plugin_id: &str) -> FrameworkResult<()> {
        if let Some(loaded) = self.loaded.remove(plugin_id) {
            match &loaded.worker {
                DistributionWorker::Serial(worker) => {
                    worker.lock().await.stop().await;
                }
                DistributionWorker::Multiplex(slot) => {
                    let mut current = slot.lock().await;
                    if let Some(worker) = current.as_ref() {
                        worker
                            .stop(
                                1,
                                ProviderWorkerCleanupReason::Drained,
                                ProviderWorkerLifecycleState::Inactive,
                                None,
                            )
                            .await;
                        *current = None;
                    }
                }
            }
        }
        Ok(())
    }

    pub(crate) async fn select(
        &self,
        plugin_id: &str,
        invocation: ProviderDistributionInvocation,
        principal: RuntimeExecutionPrincipal,
        plugin_data: Arc<dyn PluginDataPort>,
    ) -> FrameworkResult<ProviderDistributionSelectionReceipt> {
        invocation
            .validate()
            .map_err(|error| PluginFrameworkError::invalid_provider_package(error.to_string()))?;
        let loaded = self.loaded.get(plugin_id).cloned().ok_or_else(|| {
            PluginFrameworkError::invalid_provider_package(format!(
                "distribution runtime is not loaded: {plugin_id}"
            ))
        })?;
        let request = ProviderStdioRequest {
            method: ProviderStdioMethod::SelectDistribution,
            input: serde_json::to_value(&invocation).map_err(|error| {
                PluginFrameworkError::invalid_provider_package(error.to_string())
            })?,
        };
        let host_calls =
            distribution_host_calls(&loaded.package, &invocation, principal, plugin_data)?;
        let value = loaded.call(&request, host_calls).await?;
        let decision: ProviderDistributionDecision =
            serde_json::from_value(value).map_err(|error| {
                PluginFrameworkError::invalid_provider_package(format!(
                    "invalid distribution decision: {error}"
                ))
            })?;
        if let ProviderDistributionDecision::Select { target_id } = &decision {
            if !invocation
                .candidates
                .iter()
                .any(|candidate| candidate.ready && candidate.target_id == *target_id)
            {
                return Err(PluginFrameworkError::invalid_provider_package(
                    "distribution runtime selected an ineligible target",
                ));
            }
        }
        Ok(ProviderDistributionSelectionReceipt {
            invocation_id: invocation.invocation_id,
            rule_id: invocation.rule_id,
            rule_version: invocation.rule_version,
            contract_version: invocation.contract_version,
            registry_fingerprint: invocation.registry_fingerprint,
            attempt: invocation.attempt,
            decision,
        })
    }
}

fn distribution_host_calls(
    package: &LoadedProviderDistributionPackage,
    invocation: &ProviderDistributionInvocation,
    principal: RuntimeExecutionPrincipal,
    plugin_data: Arc<dyn PluginDataPort>,
) -> FrameworkResult<Option<ProviderHostCallContext>> {
    let manifest = &package.manifest;
    if !manifest
        .runtime
        .capabilities
        .iter()
        .any(|capability| capability == RUNTIME_HOST_CALL_CAPABILITY_V1)
    {
        return Ok(None);
    }
    // PackageLoader validates that the distribution slot has exactly one rule.
    let rule = &manifest.provider_distribution_rules[0];
    if rule.rule_id != invocation.rule_id || rule.rule_version != invocation.rule_version {
        return Err(PluginFrameworkError::invalid_provider_package(
            "distribution invocation does not match the loaded rule",
        ));
    }
    let permissions: std::collections::BTreeSet<_> = [
        ("plugin_data.read", PluginDataPermission::Read),
        ("plugin_data.write", PluginDataPermission::Write),
    ]
    .into_iter()
    .filter_map(|(name, grant)| rule.required_permissions.contains(name).then_some(grant))
    .collect();
    if permissions.is_empty() {
        return Ok(None);
    }
    if manifest.data_models.len() != 1
        || manifest.data_models[0].storage_binding != PluginStorageBinding::Main
    {
        return Err(PluginFrameworkError::invalid_provider_package(
            "distribution runtime requires one main plugin data model binding",
        ));
    }
    Ok(Some(ProviderHostCallContext {
        authentication_exchange: None,
        binding: PluginDataBinding {
            record_permissions: None,
            managed_subject: None,
            publisher_namespace: manifest.publisher_namespace.clone(),
            plugin_code: manifest.plugin_code()?.to_string(),
            plugin_version: manifest.version.clone(),
            storage_binding: "main".to_string(),
            workspace_id: principal.workspace_id,
            actor_id: principal.actor_id,
            provider_instance_id: invocation.routing_policy_id.clone(),
            permissions,
            deadline_unix_ms: principal.deadline_unix_ms,
        },
        plugin_data,
        file_read: None,
        application_logs: None,
        http_egress: None,
        file_import: None,
        plugin_credentials: None,
        execution_gate: None,
        protocol_tap: None,
        workspace_governance: None,
        privacy_masking: None,
        plugin_ephemeral: None,
    }))
}

#[cfg(test)]
#[path = "_tests/distribution/mod.rs"]
mod tests;

#[cfg(all(test, unix))]
#[path = "provider_distribution_host/_tests/transport.rs"]
mod transport_tests;
