use super::*;
use std::cell::OnceCell;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

pub(crate) fn native_kind(kind: &str) -> bool {
    matches!(
        kind,
        "theme_preset"
            | "page"
            | "tab"
            | "tab_document"
            | "block"
            | "application"
            | "data_model"
            | "model_field"
            | "page_visibility"
    )
}

pub fn template_baseline_scope(
    workspace_id: Uuid,
    package: &PortableTemplatePackage,
) -> TemplateBaselineScope {
    TemplateBaselineScope {
        workspace_id,
        template_id: package
            .release
            .as_ref()
            .map(|release| release.template_id.clone())
            .unwrap_or_else(|| "@legacy/portable".into()),
    }
}

// Ordinals preserve the original first-match rule, including ID-or-code lookups.
fn first_ordinals<'a, T, K: Ord>(items: &'a [T], key: impl Fn(&'a T) -> K) -> BTreeMap<K, usize> {
    let mut index = BTreeMap::new();
    for (ordinal, item) in items.iter().enumerate() {
        index.entry(key(item)).or_insert(ordinal);
    }
    index
}

/// Reconstruct references to generated roots, code artifacts and flow IDs from the
/// authenticated snapshot. Return fields bound by code only, not by template ownership.
pub fn map_existing_template_identities(
    package: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
    identities: &mut BTreeMap<String, String>,
) -> BTreeSet<String> {
    let mapped = |ids: &BTreeMap<String, String>, id: Uuid| {
        ids.get(&id.to_string())
            .and_then(|v| v.parse().ok())
            .unwrap_or(id)
    };
    themes::map_theme_identities(package, target, identities);
    let model_ids = OnceCell::new();
    let builtin_codes = OnceCell::new();
    let page_ids = OnceCell::new();
    let application_ids = OnceCell::new();
    let mut fields = BTreeMap::new();
    let mut tabs = BTreeMap::new();
    let mut blocks = BTreeMap::new();
    for model in &package.data_models {
        let ordinal = if model.builtin {
            builtin_codes
                .get_or_init(|| {
                    let mut index = BTreeMap::new();
                    for (ordinal, model) in target.data_models.iter().enumerate() {
                        if model.builtin {
                            index.entry(model.code.as_str()).or_insert(ordinal);
                        }
                    }
                    index
                })
                .get(model.code.as_str())
        } else {
            model_ids
                .get_or_init(|| first_ordinals(&target.data_models, |m| m.id))
                .get(&mapped(identities, model.id))
        };
        if let Some(&ordinal) = ordinal {
            let existing = &target.data_models[ordinal];
            identities.insert(model.id.to_string(), existing.id.to_string());
            for field in &model.fields {
                let (field_ids, field_codes) = fields.entry(ordinal).or_insert_with(|| {
                    (
                        first_ordinals(&existing.fields, |f| f.id),
                        first_ordinals(&existing.fields, |f| f.code.as_str()),
                    )
                });
                let ordinal = field_ids
                    .get(&mapped(identities, field.id))
                    .into_iter()
                    .chain(field_codes.get(field.code.as_str()))
                    .min();
                if let Some(&ordinal) = ordinal {
                    let current = &existing.fields[ordinal];
                    identities.insert(field.id.to_string(), current.id.to_string());
                }
            }
        }
    }
    // Reserve all explicit model targets before considering code matches, regardless of source order.
    let mut occupied: BTreeSet<_> = package
        .data_models
        .iter()
        .map(|model| mapped(identities, model.id))
        .collect();
    let model_codes = OnceCell::new();
    let mut reference_only_fields = BTreeSet::new();
    for model in &package.data_models {
        let source_id = model.id.to_string();
        if model.builtin || identities.contains_key(&source_id) {
            continue;
        }
        let Some(&ordinal) = model_codes
            .get_or_init(|| first_ordinals(&target.data_models, |m| m.code.as_str()))
            .get(model.code.as_str())
        else {
            continue;
        };
        let existing = &target.data_models[ordinal];
        if existing.builtin
            || occupied.contains(&existing.id)
            || !same_model_template(model, existing)
        {
            continue;
        }
        let field_keys = first_ordinals(&existing.fields, |f| {
            (f.code.as_str(), f.field_kind.as_str())
        });
        let matches: Option<Vec<_>> = model
            .fields
            .iter()
            .map(|field| {
                let ordinal = *field_keys.get(&(field.code.as_str(), field.field_kind.as_str()))?;
                Some((
                    field.id.to_string(),
                    existing.fields[ordinal].id.to_string(),
                ))
            })
            .collect();
        if let Some(matches) = matches {
            // Reference binding only: neither a durable identity nor a baseline is written.
            occupied.insert(existing.id);
            identities.insert(source_id, existing.id.to_string());
            reference_only_fields.extend(matches.iter().map(|(id, _)| id.clone()));
            identities.extend(matches);
        }
    }
    for page in &package.pages {
        if let Some(&page_ordinal) = page_ids
            .get_or_init(|| first_ordinals(&target.pages, |p| p.id))
            .get(&mapped(identities, page.id))
        {
            let existing = &target.pages[page_ordinal];
            identities.insert(page.id.to_string(), existing.id.to_string());
            for tab in &page.tabs {
                let (tab_ids, default_tab) = tabs.entry(page_ordinal).or_insert_with(|| {
                    (
                        first_ordinals(&existing.tabs, |t| t.id),
                        existing.tabs.iter().position(|t| t.is_default),
                    )
                });
                let ordinal = tab_ids
                    .get(&mapped(identities, tab.id))
                    .copied()
                    .or_else(|| {
                        (tab.is_default && !identities.contains_key(&tab.id.to_string()))
                            .then_some(*default_tab)
                            .flatten()
                    });
                if let Some(ordinal) = ordinal {
                    let current = &existing.tabs[ordinal];
                    identities.insert(tab.id.to_string(), current.id.to_string());
                    identities.insert(
                        tab.document_root_uid.clone(),
                        current.document_root_uid.clone(),
                    );
                    for block in &tab.blocks {
                        let block_ids =
                            blocks.entry((page_ordinal, ordinal)).or_insert_with(|| {
                                first_ordinals(&current.blocks, |b| b.block_id.as_str())
                            });
                        let id = identities.get(&block.block_id).unwrap_or(&block.block_id);
                        if let Some(&ordinal) = block_ids.get(id.as_str()) {
                            let current_block = &current.blocks[ordinal];
                            identities
                                .insert(block.block_id.clone(), current_block.block_id.clone());
                            identities
                                .insert(block.code_ref.clone(), current_block.code_ref.clone());
                            let source = &block.runtime_descriptor;
                            let current = &current_block.runtime_descriptor;
                            if [
                                "/contribution/pluginId",
                                "/contribution/pluginVersion",
                                "/contribution/code",
                            ]
                            .iter()
                            .all(|path| source.pointer(path) == current.pointer(path))
                            {
                                if let (Some(source_id), Some(target_id)) = (
                                    source
                                        .pointer("/catalog/installationId")
                                        .and_then(serde_json::Value::as_str),
                                    current
                                        .pointer("/catalog/installationId")
                                        .and_then(serde_json::Value::as_str),
                                ) {
                                    identities.insert(source_id.into(), target_id.into());
                                }
                            }
                        }
                    }
                }
            }
        }
    }
    for app in &package.applications {
        if let Some(&ordinal) = application_ids
            .get_or_init(|| first_ordinals(&target.applications, |a| a.id))
            .get(&mapped(identities, app.id))
        {
            let existing = &target.applications[ordinal];
            identities.insert(app.id.to_string(), existing.id.to_string());
            if let Some(target_flow) = existing
                .flow_document
                .pointer("/meta/flowId")
                .and_then(serde_json::Value::as_str)
            {
                for document in std::iter::once(&app.flow_document)
                    .chain(app.published.iter().map(|p| &p.flow_document))
                {
                    if let Some(source) = document
                        .pointer("/meta/flowId")
                        .and_then(serde_json::Value::as_str)
                    {
                        identities.insert(source.into(), target_flow.into());
                    }
                }
            }
        }
    }
    reference_only_fields
}

pub fn plan_native_template(
    package: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
    identities: &BTreeMap<String, String>,
    baselines: &[TemplateResourceBaseline],
    historical_identities: &BTreeMap<String, String>,
    reference_only_fields: &BTreeSet<String>,
) -> Result<Vec<PlannedTemplateResource>> {
    // Field history cannot authorize writes through a model matched only by code.
    let owned = |key: &TemplateResourceKey| {
        key.kind != "model_field" || !reference_only_fields.contains(&key.source_id)
    };
    let desired: Vec<_> = themes::project_desired_resources(package, identities)?
        .into_iter()
        .filter(|r| native_kind(&r.key.kind))
        .collect();
    let tracked: BTreeSet<_> = desired
        .iter()
        .filter(|r| owned(&r.key) && historical_identities.contains_key(&r.key.source_id))
        .map(|r| r.key.clone())
        .collect();
    let current = project_current_template_resources(target)?;
    // Preview simulates only proven owner receipts; install finalizes the same receipts
    // durably before planning. Mere equality with desired content never repairs history.
    let effective: Vec<_> =
        baselines
            .iter()
            .filter(|baseline| owned(&baseline.key))
            .cloned()
            .map(|mut baseline| {
                if baseline.pending.as_ref().is_some_and(|intent| {
                    baseline.committed_operation_id == Some(intent.operation_id)
                }) && baseline.committed_fingerprint.is_some()
                {
                    baseline.applied_fingerprint = baseline.committed_fingerprint.take();
                    baseline.committed_operation_id = None;
                    baseline.pending = None;
                    baseline.generation += 1;
                }
                baseline
            })
            .collect();
    let mut plan = plan_template_resources(desired, &current, &effective, &tracked)?;
    // Missing preserved parents are not recreated. Existing locally modified parents
    // remain valid containers and do not block independently editable children.
    let mut unavailable: BTreeSet<String> = plan
        .iter()
        .filter(|p| {
            p.current_fingerprint.is_none() && p.decision != TemplateMergeDecision::Initialize
        })
        .map(|p| p.desired.key.source_id.clone())
        .collect();
    // Keep plan ordinals stable; dependencies are source identities across kinds.
    let mut dependents: BTreeMap<String, Vec<usize>> = BTreeMap::new();
    {
        let ordinals: BTreeMap<_, _> = plan
            .iter()
            .enumerate()
            .map(|(i, item)| {
                (
                    (
                        item.desired.key.kind.as_str(),
                        item.desired.key.source_id.as_str(),
                    ),
                    i,
                )
            })
            .collect();
        let mut link = |kind: &str, source: &str, parent: String| {
            if let Some(&ordinal) = ordinals.get(&(kind, source)) {
                dependents.entry(parent).or_default().push(ordinal);
            }
        };
        let mut pages_seen = BTreeSet::new();
        for page in &package.pages {
            let page_id = page.id.to_string();
            // Page lookup historically uses the first match, unlike the any-match
            // relations below, which retain every enclosing parent.
            if pages_seen.insert(page.id) {
                if let Some(parent) = page.parent_id {
                    link("page", &page_id, parent.to_string());
                }
            }
            for tab in &page.tabs {
                let tab_id = tab.id.to_string();
                link("tab", &tab_id, page_id.clone());
                link("tab_document", &tab_id, page_id.clone());
                for block in &tab.blocks {
                    link("block", &block.block_id, page_id.clone());
                    link("block", &block.block_id, tab_id.clone());
                    if let Some(parent) = &block.parent_block_id {
                        link("block", &block.block_id, parent.clone());
                    }
                }
            }
        }
        for model in &package.data_models {
            for field in &model.fields {
                link("model_field", &field.id.to_string(), model.id.to_string());
            }
        }
    }
    for (ordinal, item) in plan.iter().enumerate() {
        if item.desired.key.kind == "page_visibility" {
            if let Ok(parts) = serde_json::from_str::<Vec<String>>(&item.desired.key.source_id) {
                for parent in parts.into_iter().take(2) {
                    dependents.entry(parent).or_default().push(ordinal);
                }
            }
        }
    }
    let mut pending: VecDeque<_> = unavailable.iter().cloned().collect();
    while let Some(parent) = pending.pop_front() {
        if let Some(children) = dependents.remove(&parent) {
            for ordinal in children {
                let item = &mut plan[ordinal];
                if item.decision.reason().is_some() {
                    continue;
                }
                item.decision = TemplateMergeDecision::SkipUserDeleted;
                if unavailable.insert(item.desired.key.source_id.clone()) {
                    pending.push_back(item.desired.key.source_id.clone());
                }
            }
        }
    }
    Ok(plan)
}

impl<R: PortableTemplateInstallRepository> PortableTemplateInstallService<R> {
    pub(super) fn can_apply(&self, kind: &str, source: impl ToString) -> bool {
        self.allowed.as_ref().is_some_and(|allowed| {
            allowed.contains(&TemplateResourceKey {
                kind: kind.into(),
                source_id: source.to_string(),
            })
        })
    }
    pub(super) async fn safe_install(
        &self,
        actor_user_id: Uuid,
        package: PortableTemplatePackage,
    ) -> Result<PortableTemplateInstallResult> {
        let actor =
            ApplicationRepository::load_actor_context_for_user(&self.repository, actor_user_id)
                .await?;
        roles::authorize_roles(&actor, &package)?;
        let preview = PortableTemplateService::new(self.repository.clone())
            .preview(actor_user_id, &package)
            .await?;
        anyhow::ensure!(
            preview.valid,
            "portable template preflight: {}",
            preview.failures.join("; ")
        );
        self.preflight_visibility(&actor, &package).await?;
        let mut transaction = self
            .repository
            .begin_portable_template_transaction()
            .await?;
        let mut owner = Self::new(transaction.repository.clone());
        owner.node_id = self.node_id.clone();
        let mut result = PortableTemplateInstallResult::default();
        let outcome = owner
            .install_in_transaction(&actor, &package, &mut result)
            .await;
        match outcome {
            Ok(()) => {
                transaction.guard.commit().await?;
                result.complete = true;
            }
            Err(error) => {
                transaction.guard.rollback().await?;
                result.created.clear();
                result.updated.clear();
                result.id_map.clear();
                result.failures.push(format!(
                    "{error:#}; native template resources and baselines rolled back"
                ));
            }
        }
        Ok(result)
    }
    async fn install_in_transaction(
        &mut self,
        actor: &domain::ActorContext,
        package: &PortableTemplatePackage,
        result: &mut PortableTemplateInstallResult,
    ) -> Result<()> {
        let target = self
            .repository
            .portable_template_snapshot(actor.user_id, actor.current_workspace_id)
            .await?;
        let historical = self
            .repository
            .load_portable_template_identity_map(actor.current_workspace_id)
            .await?;
        result.id_map = historical.clone();
        let scope = template_baseline_scope(actor.current_workspace_id, package);
        let mut baselines = self.repository.load_template_baselines(&scope).await?;
        for baseline in &baselines {
            if let Some(intent) = &baseline.pending {
                if baseline.committed_operation_id == Some(intent.operation_id) {
                    anyhow::ensure!(
                        self.repository
                            .finalize_template_write(&scope, &baseline.key, intent.operation_id)
                            .await?,
                        "portable_template_receipt_recovery_failed"
                    );
                }
            }
        }
        baselines = self.repository.load_template_baselines(&scope).await?;
        for baseline in &baselines {
            if native_kind(&baseline.key.kind) && baseline.key.kind != "page_visibility" {
                result
                    .id_map
                    .insert(baseline.key.source_id.clone(), baseline.target_id.clone());
            }
        }
        let reference_only_fields =
            map_existing_template_identities(package, &target, &mut result.id_map);
        self.map_frontend_installations(actor, package, result)
            .await?;
        let plan = plan_native_template(
            package,
            &target,
            &result.id_map,
            &baselines,
            &historical,
            &reference_only_fields,
        )?;
        self.available = plan
            .iter()
            .filter(|p| {
                p.current_fingerprint.is_some() || p.decision == TemplateMergeDecision::Initialize
            })
            .map(|p| p.desired.key.clone())
            .collect();
        self.allowed = Some(
            plan.iter()
                .filter(|p| {
                    matches!(
                        p.decision,
                        TemplateMergeDecision::Initialize | TemplateMergeDecision::Update
                    )
                })
                .map(|p| p.desired.key.clone())
                .collect(),
        );
        let preview =
            preview_portable_template_with_merge_plan(package, &target, &result.id_map, &plan);
        anyhow::ensure!(
            preview.valid,
            "portable template preflight: {}",
            preview.failures.join("; ")
        );
        self.preflight_visibility(actor, package).await?;
        for item in &plan {
            if let Some(reason) = item.decision.reason() {
                result.skipped.push(PortableTemplateSkippedResource {
                    kind: item.desired.key.kind.clone(),
                    source_id: item.desired.key.source_id.clone(),
                    target_id: Some(item.desired.target_id.clone()),
                    reason: reason.into(),
                });
            }
        }
        self.install_themes(actor, package, &target, result)
            .await
            .context("themes")?;
        self.install_models(actor, package, &target, result)
            .await
            .context("data models")?;
        self.create_applications(actor, package, &target, result)
            .await
            .context("applications")?;
        self.create_pages(actor, package, &target, result)
            .await
            .context("pages")?;
        self.fill_model_fields(actor, package, result)
            .await
            .context("model fields")?;
        self.fill_applications(actor, package, result)
            .await
            .context("application contents")?;
        self.fill_pages(actor, package, result)
            .await
            .context("page contents")?;
        result.created.clear();
        result.updated.clear();
        self.install_roles(actor, package, &scope, &baselines, result)
            .await?;
        self.install_visibility(actor, package, result)
            .await
            .context("visibility")?;
        let final_target = self
            .repository
            .portable_template_snapshot(actor.user_id, actor.current_workspace_id)
            .await?;
        let current = project_template_resources(&final_target, &BTreeMap::new())?;
        let desired = themes::project_desired_resources(package, &result.id_map)?;
        for item in plan
            .iter()
            .filter(|p| self.can_apply(&p.desired.key.kind, &p.desired.key.source_id))
        {
            let desired = desired
                .iter()
                .find(|r| r.key == item.desired.key)
                .context("portable_template_final_projection_missing")?;
            let actual = current
                .iter()
                .find(|r| r.key.kind == desired.key.kind && r.target_id == desired.target_id)
                .context("portable_template_applied_resource_missing")?;
            self.record_applied(&scope, item, desired, &actual.fingerprint, result)
                .await?;
        }
        Ok(())
    }
    pub(super) async fn record_applied(
        &self,
        scope: &TemplateBaselineScope,
        item: &PlannedTemplateResource,
        desired: &ProjectedTemplateResource,
        actual: &str,
        result: &mut PortableTemplateInstallResult,
    ) -> Result<()> {
        let intent = TemplateWriteIntent {
            operation_id: Uuid::now_v7(),
            target_id: desired.target_id.clone(),
            expected_fingerprint: item.current_fingerprint.clone(),
            desired_fingerprint: desired.fingerprint.clone(),
        };
        anyhow::ensure!(
            self.repository
                .prepare_template_write(scope, &desired.key, item.baseline_generation, &intent)
                .await?,
            "portable_template_baseline_concurrent_change"
        );
        anyhow::ensure!(
            self.repository
                .acknowledge_portable_template_write(scope, &desired.key, &intent, actual)
                .await?,
            "portable_template_owner_receipt_failed"
        );
        anyhow::ensure!(
            self.repository
                .finalize_template_write(scope, &desired.key, intent.operation_id)
                .await?,
            "portable_template_baseline_finalize_failed"
        );
        let resource = PortableTemplateCreatedResource {
            kind: desired.key.kind.clone(),
            source_id: desired.key.source_id.clone(),
            target_id: desired.target_id.clone(),
        };
        if item.decision == TemplateMergeDecision::Initialize {
            result.created.push(resource);
        } else {
            result.updated.push(resource);
        }
        Ok(())
    }
}
