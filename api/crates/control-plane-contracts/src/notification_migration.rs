use crate::ControlPlaneContractError as Error;
use anyhow::Result;
use extension_contracts::NotificationTypeDescriptor;
use serde_json::Value;
use std::collections::{BTreeSet, HashMap};

/// Conservative, declaration-based compatibility for preserving a channel's durable state.
/// Presentation and receive-tool descriptions may evolve; stored configuration, credentials,
/// send payloads and the receiving contribution must keep their existing contract.
pub fn compatible_notification_migration_types(
    current_metadata: &Value,
    target_metadata: &Value,
) -> Result<Vec<String>> {
    let current = descriptors(current_metadata)?;
    let target = descriptors(target_metadata)?;
    let target_by_code: HashMap<_, _> = target
        .iter()
        .map(|new| (new.type_code.as_str(), new))
        .collect();
    Ok(current
        .into_iter()
        .filter(|old| {
            target_by_code
                .get(old.type_code.as_str())
                .is_some_and(|new| compatible(old, new))
        })
        .map(|old| old.type_code)
        .collect())
}

fn descriptors(metadata: &Value) -> Result<Vec<NotificationTypeDescriptor>> {
    let Some(raw) = metadata.get("notification_types") else {
        return Ok(Vec::new());
    };
    let descriptors: Vec<NotificationTypeDescriptor> = serde_json::from_value(raw.clone())
        .map_err(|_| Error::Conflict("notification_type_metadata"))?;
    let mut codes = BTreeSet::new();
    for descriptor in &descriptors {
        descriptor
            .validate()
            .map_err(|_| Error::Conflict("notification_type_metadata"))?;
        if !codes.insert(&descriptor.type_code) {
            return Err(Error::Conflict("notification_type_metadata").into());
        }
    }
    Ok(descriptors)
}

fn compatible(old: &NotificationTypeDescriptor, new: &NotificationTypeDescriptor) -> bool {
    old.type_code == new.type_code
        && old.contribution_id == new.contribution_id
        && old.config_schema == new.config_schema
        && old.input_schema == new.input_schema
        && old.output_schema == new.output_schema
        && old.secret_config_fields().collect::<BTreeSet<_>>()
            == new.secret_config_fields().collect::<BTreeSet<_>>()
        && match (&old.authorization, &new.authorization) {
            (None, None) => true,
            (Some(old), Some(new)) => {
                old.supports_delivery_window == new.supports_delivery_window
                    // New private cache fields may be added without dropping existing credentials.
                    && old.managed_secret_keys.iter().collect::<BTreeSet<_>>()
                        .is_subset(&new.managed_secret_keys.iter().collect::<BTreeSet<_>>())
                    && old.actions.len() == new.actions.len()
                    && old.actions.iter().all(|action| {
                        new.actions.iter().any(|candidate| {
                            action.code == candidate.code && action.kind == candidate.kind
                        })
                    })
            }
            _ => false,
        }
        && match (&old.receive, &new.receive) {
            (None, _) => true,
            (Some(old), Some(new)) => old.contribution_id == new.contribution_id,
            (Some(_), None) => false,
        }
}
