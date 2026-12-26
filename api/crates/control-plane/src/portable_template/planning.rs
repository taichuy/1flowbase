use super::references::{route_references, string_values};
use super::*;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use uuid::Uuid;

pub fn validate_portable_template(package: &PortableTemplatePackage) -> Vec<String> {
    let mut failures = super::identity::validate_identity_namespace(package);
    if let Err(error) = validate_portable_roles(package) {
        failures.push(error.to_string());
    }
    if package.schema_version != PORTABLE_TEMPLATE_SCHEMA_VERSION
        && package.schema_version != PORTABLE_TEMPLATE_ROLE_SCHEMA_VERSION
        && package.schema_version != PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION
        && package.schema_version != PORTABLE_TEMPLATE_I18N_SCHEMA_VERSION
    {
        failures.push("portable_template_schema_version".into());
    }
    if package.roles.len()
        + package.pages.len()
        + package.applications.len()
        + package.data_models.len()
        + package.i18n_entries.len()
        + package.theme_presets.len()
        == 0
        && package
            .mcp_bundle
            .as_ref()
            .is_none_or(|bundle| bundle.instances.is_empty())
    {
        failures.push("portable_template_empty".into());
    }
    if !package.i18n_entries.is_empty()
        && package.schema_version != PORTABLE_TEMPLATE_ROLE_SCHEMA_VERSION
        && package.schema_version != PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION
        && package.schema_version != PORTABLE_TEMPLATE_I18N_SCHEMA_VERSION
    {
        failures.push("portable_template_i18n_requires_v2".into());
    }
    if !package.theme_presets.is_empty()
        && package.schema_version != PORTABLE_TEMPLATE_ROLE_SCHEMA_VERSION
        && package.schema_version != PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION
    {
        failures.push("portable_template_theme_presets_require_v3".into());
    }
    for theme in &package.theme_presets {
        if let Err(error) = crate::system_theme::normalize_portable_theme_preset(theme) {
            failures.push(format!(
                "portable_template_invalid_theme_preset:{}:{error}",
                theme.id
            ));
        }
    }
    let mut translation_ids = BTreeSet::new();
    for entry in &package.i18n_entries {
        if entry.key.trim().is_empty()
            || entry.locale.trim().is_empty()
            || !translation_ids.insert((&entry.key, &entry.locale))
        {
            failures.push("portable_template_invalid_i18n_identity".into());
        }
    }
    let mut ids = BTreeSet::new();
    for id in package
        .pages
        .iter()
        .map(|p| p.id)
        .chain(package.applications.iter().map(|a| a.id))
        .chain(package.data_models.iter().map(|m| m.id))
        .chain(package.theme_presets.iter().map(|t| t.id))
    {
        if id.is_nil() || !ids.insert(id) {
            failures.push(format!("portable_template_duplicate_or_nil_id:{id}"));
        }
    }
    let mut model_codes = BTreeSet::new();
    for m in &package.data_models {
        if !m.builtin && m.template_provider != domain::CORE_DATA_MODEL_TEMPLATE_PROVIDER {
            failures.push(format!(
                "portable_template_unsupported_model_template_provider:{}",
                m.template_provider
            ));
        }

        if !model_codes.insert(&m.code) || m.code.trim().is_empty() {
            failures.push(format!("portable_template_model_code:{}", m.code));
        }
        let mut fields = BTreeSet::new();
        for f in &m.fields {
            if !fields.insert(&f.code) || !ids.insert(f.id) {
                failures.push(format!(
                    "portable_template_duplicate_field:{}:{}",
                    m.code, f.code
                ));
            }
            if !f.is_system && !m.builtin {
                if let Some(id) = f.relation_target_model_id {
                    if !package.data_models.iter().any(|m| m.id == id) {
                        failures.push(format!("portable_template_unresolved_relation:{id}"));
                    }
                }
                inspect_credentials(&f.default_value.clone().unwrap_or_default(), &mut failures);
            }
        }
    }
    let mut slugs = BTreeSet::new();
    let mut global_block_ids = BTreeSet::new();
    for page in &package.pages {
        if let Err(error) =
            crate::frontstage::root_slug_for(page.parent_id, page.placement, page.slug.clone())
        {
            failures.push(format!("portable_template_page_route:{}:{error}", page.id));
        }
        if let Some(slug) = &page.slug {
            if !slugs.insert(slug) {
                failures.push(format!("portable_template_duplicate_page_slug:{slug}"));
            }
        }
        let mut visited = BTreeSet::new();
        let mut parent = Some(page.id);
        while let Some(id) = parent {
            if !visited.insert(id) {
                failures.push(format!("portable_template_page_cycle:{}", page.id));
                break;
            }
            match package.pages.iter().find(|p| p.id == id) {
                Some(p) => parent = p.parent_id,
                None => {
                    failures.push(format!("portable_template_missing_page_parent:{id}"));
                    break;
                }
            }
        }
        if page.kind == domain::FrontstagePageKind::Page
            && page.tabs.iter().filter(|t| t.is_default).count() != 1
        {
            failures.push(format!("portable_template_default_tab:{}", page.id));
        }
        if page.kind == domain::FrontstagePageKind::Group && !page.tabs.is_empty() {
            failures.push(format!("portable_template_group_tabs:{}", page.id));
        }
        for rule in &page.visibility_rules {
            if rule.role_code == "root"
                || rule.visibility == domain::frontstage::FrontstagePageVisibility::Hidden
            {
                failures.push(format!(
                    "portable_template_unsupported_visibility:{}",
                    rule.role_code
                ));
            }
            if rule.role_code.trim().is_empty()
                || rule
                    .tab_id
                    .is_some_and(|id| !page.tabs.iter().any(|tab| tab.id == id))
            {
                failures.push(format!(
                    "portable_template_invalid_visibility_rule:{}",
                    page.id
                ));
            }
        }
        for tab in &page.tabs {
            if !ids.insert(tab.id) {
                failures.push(format!("portable_template_duplicate_tab:{}", tab.id));
            }
            let mut block_ids = BTreeSet::new();
            for block in &tab.blocks {
                if !block_ids.insert(&block.block_id) || !global_block_ids.insert(&block.block_id) {
                    failures.push(format!(
                        "portable_template_duplicate_block:{}",
                        block.block_id
                    ));
                }
                let mut visited = BTreeSet::new();
                let mut parent = Some(block.block_id.as_str());
                while let Some(id) = parent {
                    if !visited.insert(id) {
                        failures.push(format!("portable_template_block_cycle:{id}"));
                        break;
                    }
                    match tab.blocks.iter().find(|b| b.block_id == id) {
                        Some(b) => parent = b.parent_block_id.as_deref(),
                        None => {
                            failures.push(format!("portable_template_missing_block_parent:{id}"));
                            break;
                        }
                    }
                }
            }
        }
    }
    let mut extension_slugs = BTreeSet::new();
    for app in &package.applications {
        failures.extend(
            app.dependency_issues
                .iter()
                .map(|issue| format!("{issue}:{}", app.id)),
        );
        if let Err(error) = crate::flow::validate_flow_draft_document(&app.flow_document) {
            failures.push(format!("portable_template_flow:{}:{error}", app.id));
        }
        inspect_credentials(&app.flow_document, &mut failures);
        if app.workflow_trigger_type == Some(domain::WorkflowTriggerType::Schedule)
            && app.schedule.is_none()
        {
            failures.push(format!("portable_template_missing_schedule:{}", app.id));
        }
        if let Some(configuration) = &app.event_trigger {
            if app.workflow_trigger_type != Some(domain::WorkflowTriggerType::Event)
                || configuration.contract_id.trim().is_empty()
                || configuration
                    .input_mapping
                    .values()
                    .any(|pointer| !domain::event_center::is_json_pointer(pointer))
            {
                failures.push(format!(
                    "portable_template_invalid_event_trigger:{}",
                    app.id
                ));
            }
            match crate::application_public_api::workflow_start_http_inputs::parse_workflow_start_event_inputs(&app.flow_document) {
                Ok(contract) => if crate::application_public_api::workflow_event::validate_event_input_mapping(&contract, configuration).is_err() {
                    failures.push(format!("portable_template_invalid_event_mapping:{}", app.id));
                },
                Err(_) => failures.push(format!("portable_template_invalid_event_inputs:{}", app.id)),
            }
        }
        let own_slugs: BTreeSet<&str> = app
            .mapping
            .as_ref()
            .and_then(|m| m.extension_slug())
            .into_iter()
            .chain(
                app.published
                    .as_ref()
                    .and_then(|p| p.mapping.extension_slug()),
            )
            .collect();
        for slug in own_slugs {
            if !extension_slugs.insert(slug) {
                failures.push(format!("portable_template_duplicate_extension:{slug}"));
            }
        }
        if let Some(p) = &app.published {
            if let Err(error) = crate::flow::validate_flow_draft_document(&p.flow_document) {
                failures.push(format!(
                    "portable_template_published_flow:{}:{error}",
                    app.id
                ));
            }
            inspect_credentials(&p.flow_document, &mut failures);
        }
    }
    // Recognized typed UUID references must resolve; arbitrary UUID text remains user content.
    fn typed_refs(v: &serde_json::Value, known: &BTreeSet<uuid::Uuid>, failures: &mut Vec<String>) {
        match v {
            serde_json::Value::Object(o) => {
                for (key, value) in o {
                    if matches!(
                        key.as_str(),
                        "data_model_id"
                            | "model_definition_id"
                            | "application_id"
                            | "page_id"
                            | "tab_id"
                            | "field_id"
                    ) {
                        if let Some(id) = value.as_str().and_then(|s| uuid::Uuid::parse_str(s).ok())
                        {
                            if !known.contains(&id) {
                                failures.push(format!(
                                    "portable_template_unresolved_reference:{key}:{id}"
                                ));
                            }
                        }
                    }
                    typed_refs(value, known, failures);
                }
            }
            serde_json::Value::Array(a) => {
                for value in a {
                    typed_refs(value, known, failures);
                }
            }
            _ => {}
        }
    }
    for app in &package.applications {
        typed_refs(&app.flow_document, &ids, &mut failures);
        if let Some(p) = &app.published {
            typed_refs(&p.flow_document, &ids, &mut failures);
        }
    }
    for page in &package.pages {
        for tab in &page.tabs {
            typed_refs(&tab.document_payload, &ids, &mut failures);
            for block in &tab.blocks {
                typed_refs(&block.runtime_descriptor, &ids, &mut failures);
            }
        }
    }
    fn frontend_providers(value: &serde_json::Value, failures: &mut Vec<String>) {
        match value {
            serde_json::Value::Object(object) => {
                if let Some(provider) = value
                    .pointer("/catalog/providerCode")
                    .and_then(|v| v.as_str())
                {
                    let pinned = value
                        .pointer("/contribution/pluginId")
                        .and_then(|v| v.as_str())
                        .is_some()
                        && value
                            .pointer("/contribution/pluginVersion")
                            .and_then(|v| v.as_str())
                            .is_some();
                    if !pinned
                        && provider != crate::ui_management::DEFAULT_UI_TEMPLATE_PROVIDER_CODE
                    {
                        failures.push(format!(
                            "portable_template_unsupported_frontend_provider:{provider}"
                        ));
                    }
                }
                if let Some(provider) = object.get("provider_code").and_then(|v| v.as_str()) {
                    if object.contains_key("contribution_code")
                        && !object.contains_key("plugin_id")
                        && provider != crate::ui_management::DEFAULT_UI_TEMPLATE_PROVIDER_CODE
                    {
                        failures.push(format!(
                            "portable_template_unsupported_frontend_provider:{provider}"
                        ));
                    }
                }
                for value in object.values() {
                    frontend_providers(value, failures);
                }
            }
            serde_json::Value::Array(items) => {
                for value in items {
                    frontend_providers(value, failures);
                }
            }
            _ => {}
        }
    }
    for page in &package.pages {
        for tab in &page.tabs {
            frontend_providers(&tab.document_payload, &mut failures);
            for block in &tab.blocks {
                frontend_providers(&block.runtime_descriptor, &mut failures);
            }
        }
    }
    let mut strings = Vec::new();
    if let Ok(serde_json::Value::Object(mut fields)) = serde_json::to_value(package) {
        // A theme's name and description are display text, not executable references.
        fields.remove("theme_presets");
        for value in fields.values() {
            string_values(value, &mut strings);
        }
    }
    for text in strings {
        for code in route_references(&text, "/api/runtime/models/") {
            if !package.data_models.iter().any(|m| m.code == code) {
                failures.push(format!("portable_template_unresolved_model:{code}"));
            }
        }
        for slug in route_references(&text, "/api/ex/") {
            if !extension_slugs.contains(slug.as_str()) {
                failures.push(format!("portable_template_unresolved_extension:{slug}"));
            }
        }
    }
    for dep in super::export::collect_portable_plugin_dependencies(package, &package.plugins) {
        if !package
            .plugins
            .iter()
            .any(|p| p.plugin_id == dep.plugin_id && p.plugin_version == dep.plugin_version)
        {
            failures.push(format!(
                "portable_template_undeclared_plugin:{}@{}",
                dep.plugin_id, dep.plugin_version
            ));
        }
    }
    failures.sort();
    failures.dedup();
    failures
}
/// Only credential value slots are blocked. Parameter names and API mapping declarations remain intact.
fn inspect_credentials(v: &serde_json::Value, failures: &mut Vec<String>) {
    match v {
        serde_json::Value::Object(o) => {
            for (key, v) in o {
                let normalized = key.to_ascii_lowercase().replace('-', "_");
                if matches!(
                    normalized.as_str(),
                    "password"
                        | "secret"
                        | "api_key"
                        | "access_token"
                        | "refresh_token"
                        | "authorization"
                        | "credentials"
                ) && v
                    .as_str()
                    .is_some_and(|s| !s.is_empty() && !s.starts_with("{{") && !s.starts_with("${"))
                {
                    failures.push(format!("portable_template_inline_credential:{key}"));
                }
                inspect_credentials(v, failures);
            }
        }
        serde_json::Value::Array(a) => {
            for v in a {
                inspect_credentials(v, failures);
            }
        }
        _ => {}
    }
}

pub(super) fn same_model_template(source: &PortableDataModel, target: &PortableDataModel) -> bool {
    source.scope_kind == target.scope_kind
        && source.template_provider == target.template_provider
        && source.template_code == target.template_code
        && source.template_version == target.template_version
}

pub fn preview_portable_template(
    package: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
) -> PortableTemplatePreview {
    preview_portable_template_with_map(package, target, &BTreeMap::new())
}

pub fn preview_portable_template_with_map(
    package: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
    identities: &BTreeMap<String, String>,
) -> PortableTemplatePreview {
    let mut preview =
        preview_portable_template_skipping(package, target, identities, &BTreeSet::new());
    // A standalone snapshot has no scoped ownership receipts. Only the repository
    // preview can prove that a same-code role is eligible for an upgrade.
    for role in &package.roles {
        if target
            .roles
            .iter()
            .any(|local| local.code.eq_ignore_ascii_case(&role.code))
        {
            preview.failures.push(format!(
                "portable_template_local_role_collision:{}",
                role.code
            ));
            preview.valid = false;
        } else {
            preview.effects.push(PortableTemplateEffect {
                kind: "role".into(),
                source_id: role.code.clone(),
                target_id: None,
                action: "create".into(),
                reason: None,
            });
        }
    }
    preview
}

pub fn preview_portable_template_with_merge_plan(
    package: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
    identities: &BTreeMap<String, String>,
    plan: &[PlannedTemplateResource],
) -> PortableTemplatePreview {
    let skipped = plan
        .iter()
        .filter(|item| item.decision.reason().is_some())
        .map(|item| item.desired.key.clone())
        .collect();
    let mut preview = preview_portable_template_skipping(package, target, identities, &skipped);
    preview.effects = plan.iter().map(PlannedTemplateResource::effect).collect();
    preview
}

fn preview_portable_template_skipping(
    package: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
    identities: &BTreeMap<String, String>,
    skipped: &BTreeSet<TemplateResourceKey>,
) -> PortableTemplatePreview {
    let skip = |kind: &str, id: String| {
        skipped.contains(&TemplateResourceKey {
            kind: kind.into(),
            source_id: id,
        })
    };
    let mut failures = validate_portable_template(package);
    let mut warnings = Vec::new();
    let mut effects = Vec::new();
    let mapped = |source: Uuid| {
        identities
            .get(&source.to_string())
            .and_then(|id| Uuid::parse_str(id).ok())
            .unwrap_or(source)
    };
    for theme in &package.theme_presets {
        let source_id = theme.id.to_string();
        if skip("theme_preset", source_id.clone()) {
            continue;
        }
        let target_id = mapped(theme.id);
        let matched = target.theme_presets.iter().any(|item| item.id == target_id);
        effects.push(PortableTemplateEffect {
            kind: "theme_preset".into(),
            source_id,
            target_id: matched.then(|| target_id.to_string()),
            action: if matched { "update" } else { "create" }.into(),
            reason: None,
        });
    }
    for m in &package.data_models {
        if !m.builtin && skip("data_model", m.id.to_string()) {
            continue;
        }
        let target_id = mapped(m.id);
        let matched = target.data_models.iter().find(|item| item.id == target_id);
        if !m.builtin {
            effects.push(PortableTemplateEffect {
                reason: None,
                kind: "data_model".into(),
                source_id: m.id.to_string(),
                target_id: matched.map(|item| item.id.to_string()),
                action: if matched.is_some() {
                    "update"
                } else {
                    "create"
                }
                .into(),
            });
        }
        let existing = target.data_models.iter().find(|t| t.code == m.code);
        if m.builtin {
            match existing {
                None => failures.push(format!("portable_template_builtin_missing:{}", m.code)),
                Some(t) if !t.builtin => failures.push(format!(
                    "portable_template_builtin_identity_conflict:{}",
                    m.code
                )),
                Some(t) => {
                    for f in &m.fields {
                        if !t
                            .fields
                            .iter()
                            .any(|tf| tf.code == f.code && tf.field_kind == f.field_kind)
                        {
                            failures.push(format!(
                                "portable_template_builtin_field_missing:{}:{}",
                                m.code, f.code
                            ));
                        }
                    }
                }
            }
        } else if matched.is_some_and(|item| item.code != m.code || item.builtin) {
            failures.push(format!(
                "portable_template_model_identity_conflict:{}",
                m.id
            ));
        } else if existing.is_some_and(|item| item.id != target_id) {
            failures.push(format!("portable_template_model_code_conflict:{}", m.code));
        }
        if let Some(matched) = matched {
            if !m.builtin && !same_model_template(m, matched) {
                failures.push(format!(
                    "portable_template_model_definition_conflict:{}",
                    m.id
                ));
            }
            for field in &m.fields {
                if skip("model_field", field.id.to_string()) {
                    continue;
                }
                let target_field_id = mapped(field.id);
                if let Some(existing_field) = matched
                    .fields
                    .iter()
                    .find(|item| item.id == target_field_id || item.code == field.code)
                {
                    if existing_field.code != field.code
                        || existing_field.field_kind != field.field_kind
                    {
                        failures.push(format!(
                            "portable_template_field_identity_conflict:{}:{}",
                            m.code, field.code
                        ));
                    }
                } else if target
                    .data_models
                    .iter()
                    .any(|other| other.fields.iter().any(|item| item.id == target_field_id))
                {
                    failures.push(format!(
                        "portable_template_field_owner_conflict:{}",
                        field.id
                    ));
                }
            }
        }
    }
    for page in &package.pages {
        let target_id = mapped(page.id);
        let matched = target.pages.iter().find(|item| item.id == target_id);
        effects.push(PortableTemplateEffect {
            reason: None,
            kind: "page".into(),
            source_id: page.id.to_string(),
            target_id: matched.map(|item| item.id.to_string()),
            action: if matched.is_some() {
                "update"
            } else {
                "create"
            }
            .into(),
        });
        if matched.is_some_and(|item| item.kind != page.kind) {
            failures.push(format!("portable_template_page_kind_conflict:{}", page.id));
        }
        if let Some(matched) = matched {
            for tab in &page.tabs {
                let target_tab_id = mapped(tab.id);
                if let Some(existing_tab) =
                    matched.tabs.iter().find(|item| item.id == target_tab_id)
                {
                    if !skip("tab", tab.id.to_string())
                        && (existing_tab.route_segment != tab.route_segment
                            || existing_tab.is_default != tab.is_default)
                    {
                        failures.push(format!("portable_template_tab_route_conflict:{}", tab.id));
                    }
                }
                if !matched.tabs.iter().any(|item| item.id == target_tab_id)
                    && target
                        .pages
                        .iter()
                        .any(|other| other.tabs.iter().any(|item| item.id == target_tab_id))
                {
                    failures.push(format!("portable_template_tab_owner_conflict:{}", tab.id));
                }
                for block in &tab.blocks {
                    if skip("block", block.block_id.clone()) {
                        continue;
                    }
                    let target_block_id = identities
                        .get(&block.block_id)
                        .map(String::as_str)
                        .unwrap_or(&block.block_id);
                    if !matched.tabs.iter().any(|item| {
                        item.blocks
                            .iter()
                            .any(|candidate| candidate.block_id == target_block_id)
                    }) && target.pages.iter().any(|other| {
                        other.tabs.iter().any(|item| {
                            item.blocks
                                .iter()
                                .any(|candidate| candidate.block_id == target_block_id)
                        })
                    }) {
                        failures.push(format!(
                            "portable_template_block_owner_conflict:{}",
                            block.block_id
                        ));
                    }
                }
            }
        }
        if let Some(slug) = &page.slug {
            if !skip("page", page.id.to_string())
                && target
                    .pages
                    .iter()
                    .any(|p| p.slug.as_ref() == Some(slug) && p.id != target_id)
            {
                failures.push(format!("portable_template_page_slug_conflict:{slug}"));
            }
        }
    }
    for app in &package.applications {
        if skip("application", app.id.to_string()) {
            continue;
        }
        let target_id = mapped(app.id);
        let matched = target.applications.iter().find(|item| item.id == target_id);
        effects.push(PortableTemplateEffect {
            reason: None,
            kind: "application".into(),
            source_id: app.id.to_string(),
            target_id: matched.map(|item| item.id.to_string()),
            action: if matched.is_some() {
                "update"
            } else {
                "create"
            }
            .into(),
        });
        if matched.is_some_and(|item| {
            item.application_type != app.application_type
                || item.workflow_trigger_type != app.workflow_trigger_type
        }) {
            failures.push(format!(
                "portable_template_application_type_conflict:{}",
                app.id
            ));
        }
        for slug in app
            .mapping
            .as_ref()
            .and_then(|m| m.extension_slug())
            .into_iter()
            .chain(
                app.published
                    .as_ref()
                    .and_then(|p| p.mapping.extension_slug()),
            )
        {
            if target.applications.iter().any(|a| {
                a.id != target_id && {
                    a.mapping.as_ref().and_then(|m| m.extension_slug()) == Some(slug)
                        || a.published
                            .as_ref()
                            .and_then(|p| p.mapping.extension_slug())
                            == Some(slug)
                }
            }) {
                failures.push(format!("portable_template_extension_slug_conflict:{slug}"));
            }
        }
        if app.application_type == domain::ApplicationType::AgentFlow {
            warnings.push(format!(
                "portable_template_provider_credentials_not_included:{}",
                app.id
            ));
        }
    }
    for dep in &package.plugins {
        if !target
            .plugins
            .iter()
            .any(|p| p.plugin_id == dep.plugin_id && p.plugin_version == dep.plugin_version)
        {
            warnings.push(format!(
                "portable_template_plugin_download_required:{}@{}",
                dep.plugin_id, dep.plugin_version
            ));
        }
    }
    for app in &package.applications {
        if skip("application", app.id.to_string()) {
            continue;
        }
        let target_id = mapped(app.id);
        for extension in app
            .mapping
            .as_ref()
            .and_then(|m| m.extension.as_ref())
            .into_iter()
            .chain(
                app.published
                    .as_ref()
                    .and_then(|p| p.mapping.extension.as_ref()),
            )
        {
            for other in target
                .applications
                .iter()
                .filter(|other| other.id != target_id)
                .chain(package.applications.iter().filter(|a| a.id != app.id))
            {
                for other_extension in other
                    .mapping
                    .as_ref()
                    .and_then(|m| m.extension.as_ref())
                    .into_iter()
                    .chain(
                        other
                            .published
                            .as_ref()
                            .and_then(|p| p.mapping.extension.as_ref()),
                    )
                {
                    if extension.method==other_extension.method && crate::application_public_api::published_workflow_operation::workflow_route_shapes_conflict(&extension.slug,&other_extension.slug) {
                        failures.push(format!("portable_template_workflow_route_conflict:{}",extension.slug));
                    }
                }
            }
        }
    }
    failures.sort();
    failures.dedup();
    PortableTemplatePreview {
        valid: failures.is_empty(),
        counts: PortableTemplateCounts {
            theme_presets: package.theme_presets.len(),
            i18n_entries: package.i18n_entries.len(),
            pages: package.pages.len(),
            applications: package.applications.len(),
            data_models: package.data_models.len(),
            mcp_instances: package
                .mcp_bundle
                .as_ref()
                .map_or(0, |bundle| bundle.instances.len()),
        },
        failures,
        warnings,
        dependencies: package.plugins.clone(),
        effects,
        mcp_shared_tool_impacts: Vec::new(),
    }
}
