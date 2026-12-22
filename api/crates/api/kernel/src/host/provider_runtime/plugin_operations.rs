//! Admission only: never cache a completed result or infer availability from a waiter.
//! A public install can span several durable plugin tasks (including activation).
use super::ApiRuntimeServices;
use control_plane::errors::ControlPlaneError;
use domain::PluginTaskKind;
use std::{
    collections::BTreeMap,
    sync::{Arc, Mutex},
};

#[derive(Default, Clone)]
pub(super) struct PluginOperations(Arc<Mutex<BTreeMap<String, PluginTaskKind>>>);

pub struct FamilyOperation {
    owner: PluginOperations,
    key: String,
}

impl PluginOperations {
    fn reserve(&self, key: String, kind: PluginTaskKind) -> anyhow::Result<FamilyOperation> {
        let mut active = self.0.lock().unwrap_or_else(|e| e.into_inner());
        if active.contains_key(&key) {
            return Err(ControlPlaneError::Conflict("extension_active_task").into());
        }
        active.insert(key.clone(), kind);
        Ok(FamilyOperation {
            owner: self.clone(),
            key,
        })
    }

    fn snapshot(&self) -> BTreeMap<String, String> {
        self.0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .iter()
            .map(|(key, kind)| (key.clone(), kind.as_str().to_owned()))
            .collect()
    }
}

impl Drop for FamilyOperation {
    fn drop(&mut self) {
        self.owner
            .0
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(&self.key);
    }
}

impl ApiRuntimeServices {
    pub fn reserve_plugin_operation(
        &self,
        catalog_id: String,
        kind: PluginTaskKind,
    ) -> anyhow::Result<impl Send + 'static> {
        self.plugin_operations.reserve(catalog_id, kind)
    }

    pub fn active_plugin_tasks(&self) -> BTreeMap<String, String> {
        self.plugin_operations.snapshot()
    }
}

#[cfg(test)]
#[path = "_tests/plugin_operations.rs"]
mod tests;
