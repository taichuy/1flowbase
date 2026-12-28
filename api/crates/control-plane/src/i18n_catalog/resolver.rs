use crate::{
    errors::ControlPlaneError,
    ports::{CatalogResolutionCandidate, CatalogResolutionRepository},
};
use domain::{CatalogLocale, CatalogMessageIdentity};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CatalogResolutionOrigin {
    RequestedWorkspaceOverride,
    RequestedOfficial,
    EnglishWorkspaceOverride,
    EnglishOfficial,
    RawKey,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ResolvedCatalogMessage {
    pub value: String,
    pub origin: CatalogResolutionOrigin,
}

pub struct CatalogResolver<R> {
    repository: R,
    root_workspace_id: Uuid,
}

impl<R> CatalogResolver<R>
where
    R: CatalogResolutionRepository,
{
    pub fn new(repository: R, root_workspace_id: Uuid) -> Self {
        Self {
            repository,
            root_workspace_id,
        }
    }

    pub async fn resolve(
        &self,
        workspace_id: Uuid,
        identity: &CatalogMessageIdentity,
        locale: &CatalogLocale,
    ) -> anyhow::Result<ResolvedCatalogMessage> {
        self.check_workspace(workspace_id)?;
        let requested = self
            .repository
            .find_catalog_resolution_candidate(workspace_id, identity, locale)
            .await?;
        if let Some(message) = resolve_candidate(requested, false) {
            return Ok(message);
        }
        if !locale.is_source() {
            let english = self
                .repository
                .find_catalog_resolution_candidate(workspace_id, identity, &CatalogLocale::source())
                .await?;
            if let Some(message) = resolve_candidate(english, true) {
                return Ok(message);
            }
        }
        Ok(raw_key(workspace_id, identity, locale))
    }

    /// Resolve each distinct identity once per locale, fetching English only for misses.
    pub async fn resolve_many(
        &self,
        workspace_id: Uuid,
        identities: &[CatalogMessageIdentity],
        locale: &CatalogLocale,
    ) -> anyhow::Result<HashMap<CatalogMessageIdentity, ResolvedCatalogMessage>> {
        self.check_workspace(workspace_id)?;
        let mut seen = HashSet::new();
        let mut pending: Vec<_> = identities
            .iter()
            .filter(|id| seen.insert(*id))
            .cloned()
            .collect();
        let mut resolved = HashMap::with_capacity(pending.len());
        let source = CatalogLocale::source();
        for (language, fallback) in [(locale, false), (&source, true)] {
            if pending.is_empty() || (fallback && locale.is_source()) {
                break;
            }
            let rows = self
                .repository
                .find_catalog_resolution_candidates(workspace_id, &pending, language)
                .await?;
            anyhow::ensure!(
                rows.len() == pending.len(),
                "catalog candidate count mismatch"
            );
            let mut missing = Vec::new();
            for (id, row) in pending.into_iter().zip(rows) {
                if let Some(message) = resolve_candidate(row, fallback) {
                    resolved.insert(id, message);
                } else {
                    missing.push(id);
                }
            }
            pending = missing;
        }
        for id in pending {
            let message = raw_key(workspace_id, &id, locale);
            resolved.insert(id, message);
        }
        Ok(resolved)
    }

    fn check_workspace(&self, workspace_id: Uuid) -> anyhow::Result<()> {
        if workspace_id != self.root_workspace_id {
            return Err(ControlPlaneError::PermissionDenied("root_i18n_catalog_workspace").into());
        }
        Ok(())
    }
}

fn resolve_candidate(
    row: CatalogResolutionCandidate,
    fallback: bool,
) -> Option<ResolvedCatalogMessage> {
    use CatalogResolutionOrigin::*;
    let (custom, official) = if fallback {
        (EnglishWorkspaceOverride, EnglishOfficial)
    } else {
        (RequestedWorkspaceOverride, RequestedOfficial)
    };
    let (value, origin) = match row.root_override {
        Some(value) => (value, custom),
        None => (row.active_official?, official),
    };
    Some(ResolvedCatalogMessage { value, origin })
}

fn raw_key(
    workspace_id: Uuid,
    identity: &CatalogMessageIdentity,
    locale: &CatalogLocale,
) -> ResolvedCatalogMessage {
    tracing::warn!(
        workspace_id = %workspace_id,
        key = identity.key(),
        requested_locale = locale.as_str(),
        fallback_locale = domain::I18N_CATALOG_SOURCE_LOCALE,
        "i18n catalog resolution fell back to the raw key"
    );
    ResolvedCatalogMessage {
        value: identity.key().to_owned(),
        origin: CatalogResolutionOrigin::RawKey,
    }
}
