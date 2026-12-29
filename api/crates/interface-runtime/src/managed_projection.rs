//! Typed interface owners project safe values; the composition root validates their wire schema.
//! This port carries no Host/worker identity and does not grant access to the original value.
use serde_json::Value;

use crate::{ContractIdentity, InterfaceContract};

#[derive(Debug, Clone)]
pub struct ManagedInterfaceProjection {
    legacy: Option<Value>,
    workspace_hooks: bool,
    contract: ContractIdentity,
    schema: Value,
    value: Value,
}

impl ManagedInterfaceProjection {
    pub fn from_contract<T: InterfaceContract>(value: &T) -> Option<Self> {
        Some(Self {
            legacy: value.legacy_hook_projection(),
            workspace_hooks: value.allows_workspace_hooks(),
            contract: ContractIdentity::new(T::CONTRACT_ID, T::CONTRACT_VERSION).ok()?,
            schema: T::managed_projection_schema()?,
            value: value.project_for_managed_hook()?,
        })
    }

    pub fn allows_workspace_hooks(&self) -> bool {
        self.workspace_hooks
    }

    pub fn contract(&self) -> &ContractIdentity {
        &self.contract
    }

    pub fn schema(&self) -> &Value {
        &self.schema
    }

    pub fn legacy(&self) -> Option<&Value> {
        self.legacy.as_ref()
    }
    pub fn value(&self) -> &Value {
        &self.value
    }
}
