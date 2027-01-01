use super::*;

impl ManagedDependencyFacts {
    // All providers in one switch see the same survivors. Keep original order for diagnostics.
    fn after_removal(&self, removed: &[Uuid], replacement: Option<Uuid>) -> Self {
        let mut projected = self.clone();
        // A quarantined sibling cannot stand in for the removed provider. The
        // explicit replacement's readiness is fenced by the switch transaction.
        projected.selected_contexts.retain(|id, contexts| {
            if Some(*id) != replacement {
                contexts.retain(|c| {
                    self.healthy_selections
                        .get(id)
                        .is_some_and(|set| set.contains(c))
                });
            }
            !contexts.is_empty()
        });
        for id in removed {
            projected.installations.remove(id);
        }
        if let Some(candidate) = replacement.and_then(|id| projected.installations.get_mut(&id)) {
            candidate.desired_state = domain::PluginDesiredState::ActiveRequested;
        }
        projected
    }

    pub(crate) fn guard_removal(
        &self,
        removed: &[Uuid],
        replacement: Option<Uuid>,
        context: Option<(&str, Uuid)>,
    ) -> Result<()> {
        let mut projection = None;
        for provider_id in removed {
            let Some(provider) = self.installations.get(provider_id) else {
                continue;
            };
            if provider.desired_state != domain::PluginDesiredState::ActiveRequested {
                continue;
            }
            let Some(provider_contexts) = self.healthy_selections.get(provider_id) else {
                continue;
            };
            let projected =
                projection.get_or_insert_with(|| self.after_removal(removed, replacement));
            let mut blocked = Vec::new();
            let mut resource = None;
            for consumer in projected.installations.values().filter(|i| {
                Some(i.id) != replacement
                    && i.desired_state == domain::PluginDesiredState::ActiveRequested
            }) {
                let mut affected = self
                    .healthy_selections
                    .get(&consumer.id)
                    .into_iter()
                    .flatten()
                    .filter(|(node, workspace)| {
                        context.is_none_or(|(n, w)| {
                            node == n && (w == domain::SYSTEM_SCOPE_ID || *workspace == w)
                        }) && (provider_contexts.contains(&(node.clone(), *workspace))
                            || provider_contexts.contains(&(node.clone(), domain::SYSTEM_SCOPE_ID)))
                    })
                    .peekable();
                if affected.peek().is_none() || !self.references(consumer, provider)? {
                    continue;
                }
                let validation = affected.try_for_each(|(node, workspace)| {
                    projected.validate(consumer, Some((node, *workspace)))
                });
                let binding_changed = if let Some(candidate) =
                    replacement.and_then(|id| projected.installations.get(&id))
                {
                    let old = dependency_metadata::<extension_contracts::PluginResourceExport>(
                        provider,
                        "resource_exports",
                    )?;
                    let new = dependency_metadata::<extension_contracts::PluginResourceExport>(
                        candidate,
                        "resource_exports",
                    )?;
                    extension_contracts::PluginResourceImport::external_imports(
                        &consumer.metadata_json,
                    )?
                    .iter()
                    .filter(|i| dependency_matches(provider, &i.provider))
                    .any(|import| {
                        import.record_resources.iter().any(|code| {
                            old.iter()
                                .find(|e| e.resource_code == import.resource_code)
                                .and_then(|e| {
                                    e.record_resources.iter().find(|r| &r.resource_code == code)
                                })
                                != new
                                    .iter()
                                    .find(|e| e.resource_code == import.resource_code)
                                    .and_then(|e| {
                                        e.record_resources.iter().find(|r| &r.resource_code == code)
                                    })
                        })
                    })
                } else {
                    false
                };
                if let Err(error) = &validation {
                    if let Some(ControlPlaneError::PluginDependency { resource_code, .. }) =
                        error.downcast_ref::<ControlPlaneError>()
                    {
                        resource = resource_code.clone();
                    }
                }
                if validation.is_err() || binding_changed {
                    blocked.push(dependency_identity(consumer));
                }
            }
            if !blocked.is_empty() {
                blocked.sort();
                blocked.dedup();
                return Err(dependency_failure(
                    "plugin_dependency_in_use",
                    &installation_dependency(provider),
                    resource.as_deref(),
                    blocked,
                ));
            }
        }
        Ok(())
    }
}
