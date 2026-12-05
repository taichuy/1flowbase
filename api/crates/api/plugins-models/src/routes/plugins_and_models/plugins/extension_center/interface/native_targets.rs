use domain::{ExtensionCategory, ExtensionInstallationIdentity, NativePluginTarget};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

/// Indexes one ordered ListInstalled repository result; neither query filters on `enabled`.
/// Membership includes rows shadowed in the first-per-family projection.
pub(super) struct NativeTargetIndex<'a> {
    first: HashMap<(ExtensionCategory, &'a str, &'a str), &'a NativePluginTarget>,
    installations: HashSet<Uuid>,
}

impl<'a> NativeTargetIndex<'a> {
    pub(super) fn new(rows: &'a [NativePluginTarget]) -> Self {
        let mut first = HashMap::new();
        let mut installations = HashSet::new();
        for row in rows {
            first
                .entry((
                    row.category,
                    row.organization.as_str(),
                    row.artifact_id.as_str(),
                ))
                .or_insert(row);
            installations.insert(row.installation_id);
        }
        Self {
            first,
            installations,
        }
    }

    pub(super) fn first_for_family(
        &self,
        key: &ExtensionInstallationIdentity,
    ) -> Option<&'a NativePluginTarget> {
        self.first
            .get(&(
                key.category,
                key.organization.as_str(),
                key.artifact_id.as_str(),
            ))
            .copied()
    }

    pub(super) fn contains_installation(&self, id: Uuid) -> bool {
        self.installations.contains(&id)
    }
}

#[cfg(test)]
#[path = "_tests/native_targets.rs"]
mod tests;
