use super::*;
use sha2::{Digest, Sha256};
use std::collections::BTreeSet;

/// Existing mappings (including a deleted target) always win. For a first install,
/// a colliding global preset is someone else's resource, not evidence of ownership.
pub(super) fn map_theme_identities(
    package: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
    identities: &mut BTreeMap<String, String>,
) {
    if package.theme_presets.is_empty() {
        return;
    }
    let occupied: BTreeSet<_> = target.theme_presets.iter().map(|t| t.id).collect();
    let mut reserved = occupied.clone();
    reserved.extend(package.theme_presets.iter().map(|t| t.id));
    reserved.extend(identities.values().filter_map(|id| id.parse::<Uuid>().ok()));
    for theme in &package.theme_presets {
        let source = theme.id;
        if identities.contains_key(&source.to_string()) || !occupied.contains(&source) {
            continue;
        }
        // Derive the same fresh target in preview and install for the same snapshot.
        for attempt in 0u64.. {
            let digest = Sha256::new()
                .chain_update(b"portable-template/theme-preset/")
                .chain_update(source.as_bytes())
                .chain_update(attempt.to_be_bytes())
                .finalize();
            let mut bytes = [0u8; 16];
            bytes.copy_from_slice(&digest[..16]);
            let candidate = uuid::Builder::from_custom_bytes(bytes).into_uuid();
            if reserved.insert(candidate) {
                identities.insert(source.to_string(), candidate.to_string());
                break;
            }
        }
    }
}

/// Compare desired theme content as the owner would store it. Leave invalid input
/// untouched so ordinary preflight can report it alongside other package errors.
pub(super) fn project_desired_resources(
    package: &PortableTemplatePackage,
    identities: &BTreeMap<String, String>,
) -> Result<Vec<ProjectedTemplateResource>> {
    let mut resources = project_template_resources(package, identities)?;
    if !package.theme_presets.is_empty() {
        let themes: BTreeMap<_, _> = package
            .theme_presets
            .iter()
            .map(|t| (t.id.to_string(), t))
            .collect();
        for resource in resources
            .iter_mut()
            .filter(|r| r.key.kind == "theme_preset")
        {
            if let Ok(input) = crate::system_theme::normalize_portable_theme_preset(
                themes[&resource.key.source_id],
            ) {
                resource.value = serde_json::to_value(input)?;
                resource.fingerprint = template_resource_fingerprint(&resource.value)?;
            }
        }
    }
    Ok(resources)
}

impl<R: PortableTemplateInstallRepository> PortableTemplateInstallService<R> {
    pub(super) async fn install_themes(
        &self,
        actor: &domain::ActorContext,
        package: &PortableTemplatePackage,
        target: &PortableTemplatePackage,
        result: &mut PortableTemplateInstallResult,
    ) -> Result<()> {
        let existing: BTreeSet<_> = target.theme_presets.iter().map(|theme| theme.id).collect();
        for theme in &package.theme_presets {
            if !self.can_apply("theme_preset", theme.id) {
                continue;
            }
            let input = crate::system_theme::normalize_portable_theme_preset(theme)?;
            let id = match result.id_map.get(&theme.id.to_string()) {
                Some(mapped) => mapped.parse()?,
                None => theme.id,
            };
            if existing.contains(&id) {
                self.repository
                    .update_system_theme_preset(id, &input)
                    .await?
                    .context("portable template theme missing during update")?;
                result.updated("theme_preset", theme.id, id);
            } else {
                self.repository
                    .create_system_theme_preset(id, &input)
                    .await?;
                self.record_created(actor, result, "theme_preset", theme.id, id)
                    .await?;
            }
        }
        Ok(())
    }
}
