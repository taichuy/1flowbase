//! Read-only workspace projections for portable definitions; never bootstraps draft state.
use crate::PgControlPlaneStore;
use anyhow::{Context, Result};
use async_trait::async_trait;
use control_plane_contracts::{portable_template::*, ports::*};
use sqlx::{Connection, Row};
use std::collections::BTreeMap;
use uuid::Uuid;

struct PgApplicationTemplateInstallGuard {
    _connection: sqlx::PgConnection,
}
impl ApplicationTemplateInstallGuard for PgApplicationTemplateInstallGuard {}

#[async_trait]
impl PortableTemplateIdentityRepository for PgControlPlaneStore {
    async fn lock_application_template_install(
        &self,
        workspace_id: Uuid,
    ) -> Result<Box<dyn ApplicationTemplateInstallGuard>> {
        let mut connection =
            sqlx::PgConnection::connect_with(&self.pool().connect_options()).await?;
        sqlx::query("SELECT pg_advisory_lock(hashtextextended($1, 0))")
            .bind(format!("application-template:{workspace_id}"))
            .execute(&mut connection)
            .await?;
        Ok(Box::new(PgApplicationTemplateInstallGuard {
            _connection: connection,
        }))
    }

    async fn load_application_template_releases(
        &self,
        workspace_id: Uuid,
        template_id: &str,
    ) -> Result<Vec<ApplicationTemplateReleaseRecord>> {
        let rows: Vec<(i64, String, bool)> = sqlx::query_as(
            "SELECT release_version, checksum, successful FROM application_template_releases WHERE workspace_id=$1 AND template_id=$2 ORDER BY release_version DESC"
        ).bind(workspace_id).bind(template_id).fetch_all(self.pool()).await?;
        Ok(rows
            .into_iter()
            .map(
                |(version, checksum, successful)| ApplicationTemplateReleaseRecord {
                    release_version: version as u64,
                    checksum,
                    successful,
                },
            )
            .collect())
    }
    async fn record_application_template_release(
        &self,
        workspace_id: Uuid,
        template_id: &str,
        release_version: u64,
        checksum: &str,
        successful: bool,
    ) -> Result<()> {
        let version = i64::try_from(release_version)?;
        let result = sqlx::query("INSERT INTO application_template_releases (workspace_id, template_id, release_version, checksum, successful, id) VALUES ($1,$2,$3,$4,$5,$6) ON CONFLICT (workspace_id,template_id,release_version) DO UPDATE SET successful = application_template_releases.successful OR excluded.successful, updated_at=now() WHERE application_template_releases.checksum = excluded.checksum")
            .bind(workspace_id).bind(template_id).bind(version).bind(checksum).bind(successful)
            .bind(Uuid::now_v7())
            .execute(self.pool()).await?;
        anyhow::ensure!(
            result.rows_affected() == 1,
            "application_template_immutable_release"
        );
        Ok(())
    }

    async fn load_portable_template_identity_map(
        &self,
        workspace_id: Uuid,
    ) -> Result<BTreeMap<String, String>> {
        let rows: Vec<(String, String)> = sqlx::query_as(
            "select source_id, target_id from portable_template_identities where workspace_id = $1",
        )
        .bind(workspace_id)
        .fetch_all(self.pool())
        .await?;
        Ok(rows.into_iter().collect())
    }

    async fn record_portable_template_identity(
        &self,
        workspace_id: Uuid,
        kind: &str,
        source_id: &str,
        target_id: &str,
    ) -> Result<()> {
        let written = sqlx::query("insert into portable_template_identities (id, workspace_id, scope_id, kind, source_id, target_id) values ($1, $2, $2, $3, $4, $5) on conflict (workspace_id, source_id) do update set target_id = excluded.target_id, updated_at = now() where portable_template_identities.kind = excluded.kind")
            .bind(Uuid::now_v7()).bind(workspace_id).bind(kind).bind(source_id).bind(target_id).execute(self.pool()).await?;
        anyhow::ensure!(
            written.rows_affected() == 1,
            "portable_template_identity_kind_conflict:{source_id}"
        );
        Ok(())
    }
}

#[async_trait]
impl PortableTemplateReadRepository for PgControlPlaneStore {
    async fn portable_template_snapshot(
        &self,
        actor_user_id: Uuid,
        workspace_id: Uuid,
    ) -> Result<PortableTemplatePackage> {
        // Scope validation is retained even though callers already resolved their principal.
        FrontstagePageRepository::load_actor_context_for_workspace(
            self,
            actor_user_id,
            workspace_id,
        )
        .await?;
        let mut package = PortableTemplatePackage {
            roles: vec![],
            theme_presets: Vec::new(),
            i18n_entries: Vec::new(),
            release: None,
            schema_version: PORTABLE_TEMPLATE_SCHEMA_VERSION.into(),
            pages: Vec::new(),
            applications: Vec::new(),
            data_models: Vec::new(),
            plugins: Vec::new(),
            mcp_bundle: None,
        };
        for model in ModelDefinitionRepository::list_model_definitions(self, workspace_id).await? {
            if model.source_kind != domain::DataModelSourceKind::MainSource {
                continue;
            }
            package.data_models.push(PortableDataModel {
                id: model.id,
                code: model.code,
                title: model.title,
                description: model.description,
                scope_kind: model.scope_kind,
                template_provider: model.template_provider,
                template_code: model.template_code,
                template_version: model.template_version,
                status: model.status,
                builtin: model.protection.is_protected,
                fields: model
                    .fields
                    .into_iter()
                    .map(|f| PortableModelField {
                        id: f.id,
                        code: f.code,
                        title: f.title,
                        description: f.description,
                        field_kind: f.field_kind,
                        is_system: f.is_system,
                        is_required: f.is_required,
                        api_required: f.api_required,
                        is_unique: f.is_unique,
                        default_value: f.default_value,
                        display_interface: f.display_interface,
                        display_options: f.display_options,
                        relation_target_model_id: f.relation_target_model_id,
                        relation_options: f.relation_options,
                    })
                    .collect(),
            });
        }
        for app in ApplicationRepository::list_applications(
            self,
            workspace_id,
            actor_user_id,
            domain::ApplicationVisibilityPlan::all(),
        )
        .await?
        {
            let flow_document: Option<serde_json::Value> = sqlx::query_scalar(
                "select d.document from flow_drafts d join flows f on f.id = d.flow_id where f.application_id = $1 and f.scope_id = $2"
            ).bind(app.id).bind(workspace_id).fetch_optional(self.pool()).await?;
            let mapping =
                ApplicationApiMappingRepository::get_application_api_mapping(self, app.id)
                    .await?
                    .map(|m| m.mapping);
            let publication =
                ApplicationPublicationRepository::load_active_application_publication(self, app.id)
                    .await?;
            let published_js_dependencies = publication
                .as_ref()
                .is_some_and(|p| !p.dependency_snapshot.is_empty());
            let published = publication.map(|p| PortablePublication {
                flow_document: p.document_snapshot,
                mapping: p.mapping_snapshot,
                api_enabled: p.api_enabled,
            });
            let schedule =
                WorkflowScheduleTriggerRepository::get_workflow_schedule_trigger(self, app.id)
                    .await?
                    .map(|s| PortableSchedule {
                        enabled: s.enabled,
                        cron: s.cron,
                        timezone: s.timezone,
                        input_payload: s.input_payload,
                    });
            let dependency_issues = if ApplicationJsDependencySelectionRepository::list_application_js_dependency_selections(self, workspace_id, app.id).await?.is_empty() && !published_js_dependencies { Vec::new() } else { vec!["application_js_dependencies_not_portable".into()] };
            package.applications.push(PortableApplication {
                id: app.id,
                application_type: app.application_type,
                workflow_trigger_type: app.workflow_trigger_type,
                name: app.name,
                description: app.description,
                icon: app.icon,
                icon_type: app.icon_type,
                icon_background: app.icon_background,
                flow_document: flow_document.unwrap_or(serde_json::Value::Null),
                mapping,
                published,
                schedule,
                event_trigger: control_plane_contracts::ports::EventCenterRepository::get_workflow_event_trigger(self, workspace_id, app.id).await?.map(|trigger| trigger.configuration),
                dependency_issues,
            });
        }
        for page in FrontstagePageRepository::list_frontstage_pages(self, workspace_id).await? {
            let mut tabs = Vec::new();
            for tab in
                FrontstagePageRepository::list_frontstage_page_tabs(self, workspace_id, page.id)
                    .await?
            {
                let detail = FrontstagePageRepository::get_frontstage_page_tab_detail(
                    self,
                    workspace_id,
                    page.id,
                    &tab.id.to_string(),
                )
                .await?
                .context("portable template tab document missing")?;
                let block_ids: Vec<String> = sqlx::query_scalar(
                    "select block_id from frontstage_block_nodes where scope_id = $1 and tree_partition_id = $2 and tab_id = $3 order by sibling_rank, block_id"
                ).bind(workspace_id).bind(page.id).bind(tab.id).fetch_all(self.pool()).await?;
                let mut blocks = Vec::new();
                for block_id in block_ids {
                    let block = FrontstageBlockTreeRepository::get_frontstage_block_node(
                        self,
                        workspace_id,
                        page.id,
                        &block_id,
                    )
                    .await?
                    .context("portable template block missing")?;
                    let code = FrontstagePageRepository::get_frontstage_block_code(
                        self,
                        workspace_id,
                        page.id,
                        &block.code_ref,
                    )
                    .await?
                    .context("portable template source code missing")?;
                    blocks.push(PortableBlock {
                        block_id: block.block_id,
                        parent_block_id: block.parent_block_id,
                        rank: block.rank,
                        presentation: block.presentation,
                        title: block.title,
                        description: block.description,
                        code_ref: block.code_ref,
                        schema_version: block.schema_version,
                        input_mapping: block.input_mapping,
                        output_mapping: block.output_mapping,
                        runtime_descriptor: block.runtime_descriptor,
                        source_code: code.source_code,
                    });
                }
                tabs.push(PortableTab {
                    id: tab.id,
                    title: tab.title,
                    rank: tab.rank,
                    is_default: tab.is_default,
                    route_segment: tab.route_segment,
                    document_root_uid: tab.document_root_uid,
                    document_payload: detail.document.payload,
                    blocks,
                });
            }
            let visibility_rows = sqlx::query("select roles.code as role_code, rules.tab_id, rules.visibility from frontstage_page_visibility_rules rules join roles on roles.id = rules.role_id left join frontstage_page_tabs tabs on tabs.id = rules.tab_id where rules.workspace_id = $1 and (rules.page_id = $2 or tabs.page_id = $2)")
                .bind(workspace_id).bind(page.id).fetch_all(self.pool()).await?;
            let visibility_rules = visibility_rows
                .into_iter()
                .map(|row| {
                    let visibility: String = row.get("visibility");
                    Ok(PortablePageVisibilityRule {
                        role_code: row.get("role_code"),
                        tab_id: row.get("tab_id"),
                        visibility: domain::frontstage::FrontstagePageVisibility::from_db(
                            &visibility,
                        )
                        .context("unknown page visibility")?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
            package.pages.push(PortablePage {
                id: page.id,
                parent_id: page.parent_id,
                kind: page.kind,
                title: page.title,
                icon: page.icon,
                tooltip: page.tooltip,
                is_hidden: page.is_hidden,
                placement: page.placement,
                content_presentation: page.content_presentation,
                slug: page.slug,
                rank: page.rank,
                tabs,
                visibility_rules,
            });
        }
        for plugin in PluginRepository::list_installations(self).await? {
            package.plugins.push(PortablePluginDependency {
                plugin_id: plugin.plugin_id,
                plugin_version: plugin.plugin_version,
                checksum: plugin.expected_checksum,
                contribution_code: None,
            });
        }
        for preset in SystemThemeRepository::list_system_theme_presets(self).await? {
            package.theme_presets.push(PortableThemePreset {
                id: preset.id.parse()?,
                name: preset.name,
                description: preset.description,
                primary_color: preset.primary_color,
                accent_color: preset.accent_color,
                surface_tint_mode: preset.surface_tint_mode,
                bg_page: preset.bg_page,
                button_style: preset.button_style,
            });
        }
        if !package.theme_presets.is_empty() {
            package.schema_version = PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION.into();
        }
        Ok(package)
    }
}

mod baselines;
pub(crate) use baselines::acknowledge_template_write;
mod transaction;

mod mcp_retarget;
