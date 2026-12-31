use anyhow::Result;
use async_trait::async_trait;
use control_plane_contracts::ports::{
    ApplicationArchiveRelease, ApplicationArchiveReleaseDigest, ApplicationManagementPage,
    ApplicationManagementQuery, ApplicationManagementRecord, ApplicationManagementRepository,
    ApplicationManagementSortDirection, ApplicationManagementSortField, ApplicationRepository,
    AuthRepository, CreateApplicationInput, CreateApplicationTagInput, CreateWorkflowTriggerConfig,
    DeleteApplicationInput, ReplaceApplicationEnvironmentVariablesInput, UpdateApplicationInput,
};
use control_plane_contracts::ControlPlaneContractError as ControlPlaneError;
use serde_json::Value;
use sqlx::{Postgres, QueryBuilder, Row};
use uuid::Uuid;

use crate::{
    mappers::application_mapper::{
        parse_application_type, parse_workflow_trigger_type, PgApplicationMapper,
        StoredApplicationRow,
    },
    repositories::{tenant_id_for_workspace, workspace_id_for_user, PgControlPlaneStore},
};

fn map_application_record(row: sqlx::postgres::PgRow) -> Result<domain::ApplicationRecord> {
    PgApplicationMapper::to_application_record(StoredApplicationRow {
        id: row.get("id"),
        workspace_id: row.get("workspace_id"),
        application_type: row.get("application_type"),
        workflow_trigger_type: row.get("workflow_trigger_type"),
        name: row.get("name"),
        description: row.get("description"),
        icon: row.get("icon"),
        icon_type: row.get("icon_type"),
        icon_background: row.get("icon_background"),
        created_by: row.get("created_by"),
        updated_at: row.get("updated_at"),
        release_version: row.get("release_version"),
        release_digest: row.get("release_digest"),
        current_flow_id: row.get("current_flow_id"),
        current_draft_id: row.get("current_draft_id"),
        api_enabled: row.get("api_enabled"),
        has_application_api_keys: row.get("has_application_api_keys"),
        has_application_api_mapping: row.get("has_application_api_mapping"),
        active_publication_id: row.get("active_publication_id"),
        tags: row.get("tags"),
    })
}

/// SQL equivalent of `ApplicationVisibilityPlan::allows_application`. All list,
/// management, tag-count and log queries alias their candidate application as `a`.
pub(crate) fn append_application_visibility(
    sql: &mut QueryBuilder<Postgres>,
    actor_user_id: Uuid,
    visibility: &domain::ApplicationVisibilityPlan,
) {
    use domain::{ApplicationKind, KindVisibilityPlan};
    if visibility.is_all() {
        return;
    }
    if visibility.is_none() {
        sql.push(" and false");
        return;
    }
    sql.push(" and (");
    let mut separator = "";
    for kind in ApplicationKind::ALL {
        let predicate = visibility.for_kind(kind);
        if predicate == &KindVisibilityPlan::None {
            continue;
        }
        sql.push(separator)
            .push("(a.application_type = ")
            .push_bind(kind.application_type().as_str());
        separator = " or ";
        if let Some(trigger) = kind.workflow_trigger_type() {
            sql.push(" and a.workflow_trigger_type = ")
                .push_bind(trigger.as_str());
        } else {
            sql.push(" and a.workflow_trigger_type is null");
        }
        if let KindVisibilityPlan::Scoped {
            unrestricted_own,
            any_owner_ids,
            own_only_ids,
        } = predicate
        {
            sql.push(" and (a.id = any(")
                .push_bind(any_owner_ids.iter().copied().collect::<Vec<_>>())
                .push(") or (a.created_by = ")
                .push_bind(actor_user_id)
                .push(" and (")
                .push_bind(*unrestricted_own)
                .push(" or a.id = any(")
                .push_bind(own_only_ids.iter().copied().collect::<Vec<_>>())
                .push("))))");
        }
        sql.push(")");
    }
    sql.push(")");
}

async fn find_application(
    pool: &sqlx::PgPool,
    workspace_id: Uuid,
    application_id: Uuid,
    api_key_tenant_id: Option<Uuid>,
) -> Result<Option<domain::ApplicationRecord>> {
    let row = sqlx::query(
        r#"
        select
            t.status as tenant_status,
            w.status as workspace_status,
            a.id,
            a.workspace_id,
            a.application_type,
            a.workflow_trigger_type,
            a.name,
            a.description,
            a.icon_type,
            a.icon,
            a.icon_background,
            a.created_by,
            a.updated_at,
            a.release_version,
            a.release_digest,
            f.id as current_flow_id,
            fd.id as current_draft_id,
            a.api_enabled,
            exists(
                select 1
                from api_keys key
                where key.application_id = a.id
                  and key.key_kind = 'application_api_key'
                  and key.enabled = true
            ) as has_application_api_keys,
            exists(
                select 1
                from application_api_mappings mapping
                where mapping.application_id = a.id
            ) as has_application_api_mapping,
            active_publication.id as active_publication_id,
            coalesce(tags.tags, '[]'::jsonb) as tags
        from applications a
        join workspaces w on w.id = a.workspace_id
        join tenants t on t.id = w.tenant_id
        left join flows f on f.application_id = a.id
        left join flow_drafts fd on fd.flow_id = f.id
        left join lateral (
            select publication.id
            from application_publication_versions publication
            where publication.application_id = a.id
              and publication.active = true
            limit 1
        ) active_publication on true
        left join lateral (
            select jsonb_agg(
                jsonb_build_object('id', tag.id, 'name', tag.name)
                order by tag.name asc, tag.id asc
            ) as tags
            from application_tag_bindings binding
            join application_tags tag on tag.id = binding.tag_id
            where binding.application_id = a.id
        ) tags on true
        where a.lifecycle_state = 'active' and a.workspace_id = $1
          and a.id = $2
          and ($3::uuid is null or t.id = $3)
        "#,
    )
    .bind(workspace_id)
    .bind(application_id)
    .bind(api_key_tenant_id)
    .fetch_optional(pool)
    .await?;

    row.map(|row| {
        if api_key_tenant_id.is_some() && row.try_get::<String, _>("tenant_status")? != "active" {
            return Err(ControlPlaneError::PermissionDenied("tenant_suspended").into());
        }
        if api_key_tenant_id.is_some() && row.try_get::<String, _>("workspace_status")? != "active"
        {
            return Err(ControlPlaneError::PermissionDenied("workspace_suspended").into());
        }
        map_application_record(row)
    })
    .transpose()
}

enum ApplicationAccessRead {
    Policies,
    Use(Option<Uuid>),
    PersonalKey(Uuid),
}

impl PgControlPlaneStore {
    /// Best-effort snapshots for the system request log; never join names at read time.
    pub async fn request_source_names(&self, ids: &[Uuid]) -> Result<Vec<(Uuid, String)>> {
        Ok(
            sqlx::query_as("select id, name from applications where id = any($1)")
                .bind(ids)
                .fetch_all(self.pool())
                .await?,
        )
    }
    async fn application_access_snapshot(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
        role_codes: &[&str],
        read: ApplicationAccessRead,
    ) -> Result<(
        Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
        std::collections::BTreeSet<Uuid>,
    )> {
        let mut tx = self.pool().begin().await?;
        // Membership, console grants and the application scope are one decision.
        // READ COMMITTED could combine grants and a scope that never coexisted.
        sqlx::query("set transaction isolation level repeatable read read only")
            .execute(&mut *tx)
            .await?;
        let role_ids = crate::auth_repository::effective_roles::bound_role_ids_for_codes(
            &mut tx,
            user_id,
            workspace_id,
            role_codes,
        )
        .await?;
        let grants =
            crate::role_repository::role_console_policies_by_ids(&mut *tx, &role_ids).await?;
        // Console view denials inspect the complete plan (403 vs concealed 404).
        let (scope_target, include_shared, target) = match read {
            ApplicationAccessRead::Policies => (None, false, None),
            ApplicationAccessRead::Use(target) => (None, true, target),
            ApplicationAccessRead::PersonalKey(id) => (Some(id), true, Some(id)),
        };
        let mut scopes = crate::role_repository::role_application_scopes_by_ids(
            &mut *tx,
            workspace_id,
            &role_ids,
            scope_target,
        )
        .await?;
        let policies = grants
            .into_iter()
            .map(|policy| {
                let scope = scopes.remove(&policy.role_id()).unwrap_or_default();
                (policy, scope)
            })
            .collect();
        let mut shared = std::collections::BTreeSet::new();
        if include_shared {
            let mut sql = QueryBuilder::new("SELECT id FROM applications WHERE shared AND lifecycle_state = 'active' AND workspace_id = ");
            sql.push_bind(workspace_id);
            if let Some(id) = target {
                sql.push(" AND id = ").push_bind(id);
            }
            shared.extend(sql.build_query_scalar::<Uuid>().fetch_all(&mut *tx).await?);
        }
        tx.commit().await?;
        Ok((policies, shared))
    }
}

#[async_trait]
impl ApplicationRepository for PgControlPlaneStore {
    async fn settle_application_archive_releases(
        &self,
        workspace_id: Uuid,
        digests: &[ApplicationArchiveReleaseDigest],
    ) -> Result<Vec<ApplicationArchiveRelease>> {
        let mut tx = self.pool().begin().await?;
        let mut ordered = digests.to_vec();
        ordered.sort_by_key(|digest| digest.application_id);
        let mut releases = Vec::with_capacity(ordered.len());

        for digest in ordered {
            let row = sqlx::query(
                r#"
                select release_version, release_digest
                from applications
                where lifecycle_state = 'active' and workspace_id = $1 and id = $2
                for update
                "#,
            )
            .bind(workspace_id)
            .bind(digest.application_id)
            .fetch_optional(&mut *tx)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
            let current_version: i64 = row.get("release_version");
            let current_digest: Option<String> = row.get("release_digest");
            let release_version = if current_digest.as_deref() == Some(&digest.release_digest) {
                current_version
            } else {
                current_version + 1
            };

            if current_digest.as_deref() != Some(&digest.release_digest) {
                sqlx::query(
                    r#"
                    update applications
                    set release_version = $3, release_digest = $4
                    where lifecycle_state = 'active' and workspace_id = $1 and id = $2
                    "#,
                )
                .bind(workspace_id)
                .bind(digest.application_id)
                .bind(release_version)
                .bind(&digest.release_digest)
                .execute(&mut *tx)
                .await?;
            }
            releases.push(ApplicationArchiveRelease {
                application_id: digest.application_id,
                release_version,
                release_digest: digest.release_digest,
            });
        }
        tx.commit().await?;
        releases.sort_by_key(|release| {
            digests
                .iter()
                .position(|digest| digest.application_id == release.application_id)
                .unwrap_or(usize::MAX)
        });
        Ok(releases)
    }

    async fn record_application_extension_source(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        extension_installation_id: Uuid,
        actor_user_id: Uuid,
    ) -> Result<()> {
        sqlx::query(
            r#"
            insert into application_extension_sources (
                application_id, workspace_id, extension_installation_id, imported_by
            ) values ($1, $2, $3, $4)
            on conflict (application_id) do nothing
            "#,
        )
        .bind(application_id)
        .bind(workspace_id)
        .bind(extension_installation_id)
        .bind(actor_user_id)
        .execute(self.pool())
        .await?;
        Ok(())
    }

    async fn has_application_extension_source(
        &self,
        workspace_id: Uuid,
        extension_installation_id: Uuid,
    ) -> Result<bool> {
        Ok(sqlx::query_scalar(
            r#"
            select exists(
                select 1
                from application_extension_sources
                where workspace_id = $1 and extension_installation_id = $2
            )
            "#,
        )
        .bind(workspace_id)
        .bind(extension_installation_id)
        .fetch_one(self.pool())
        .await?)
    }

    async fn load_actor_context_for_user(
        &self,
        actor_user_id: Uuid,
    ) -> Result<domain::ActorContext> {
        if let Some(actor) = self.request_actor_for_user(actor_user_id)? {
            return Ok(actor);
        }
        let workspace_id = workspace_id_for_user(self.pool(), actor_user_id).await?;
        let tenant_id = tenant_id_for_workspace(self.pool(), workspace_id).await?;

        AuthRepository::load_actor_context(self, actor_user_id, tenant_id, workspace_id, None).await
    }

    async fn load_role_application_access_policies_for_user(
        &self,
        actor: &domain::ActorContext,
    ) -> Result<Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>> {
        Ok(self
            .application_access_snapshot(
                actor.user_id,
                actor.current_workspace_id,
                &[actor.effective_display_role.as_str()],
                ApplicationAccessRead::Policies,
            )
            .await?
            .0)
    }

    async fn load_personal_key_access(
        &self,
        user_id: Uuid,
        workspace_id: Uuid,
        role_codes: &[&str],
        target: Uuid,
    ) -> Result<(
        Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
        std::collections::BTreeSet<Uuid>,
    )> {
        self.application_access_snapshot(
            user_id,
            workspace_id,
            role_codes,
            ApplicationAccessRead::PersonalKey(target),
        )
        .await
    }

    async fn load_application_use_access(
        &self,
        actor: &domain::ActorContext,
        target: Option<Uuid>,
    ) -> Result<(
        Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
        std::collections::BTreeSet<Uuid>,
    )> {
        self.application_access_snapshot(
            actor.user_id,
            actor.current_workspace_id,
            &[actor.effective_display_role.as_str()],
            ApplicationAccessRead::Use(target),
        )
        .await
    }

    async fn set_application_sharing(
        &self,
        workspace_id: Uuid,
        id: Uuid,
        shared: bool,
        audit: &domain::AuditLogRecord,
    ) -> Result<()> {
        anyhow::ensure!(
            audit.workspace_id == Some(workspace_id) && audit.target_id == Some(id),
            "sharing audit target mismatch"
        );
        let mut tx = self.pool().begin().await?;
        let result = sqlx::query("UPDATE applications SET shared = $3 WHERE workspace_id = $1 AND id = $2 AND lifecycle_state = 'active'")
            .bind(workspace_id).bind(id).bind(shared).execute(&mut *tx).await?;
        if result.rows_affected() == 0 {
            return Err(ControlPlaneError::NotFound("application").into());
        }
        crate::auth_repository::lifecycle::write_audit(&mut tx, audit, id, &audit.payload).await?;
        tx.commit().await?;
        Ok(())
    }

    async fn list_applications(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        visibility: domain::ApplicationVisibilityPlan,
    ) -> Result<Vec<domain::ApplicationRecord>> {
        let mut query = QueryBuilder::<Postgres>::new(
            r#"
            select
                a.id,
                a.workspace_id,
                a.application_type,
                a.workflow_trigger_type,
                a.name,
                a.description,
                a.icon_type,
                a.icon,
                a.icon_background,
                a.created_by,
                a.updated_at,
                a.release_version,
                a.release_digest,
                null::uuid as current_flow_id,
                null::uuid as current_draft_id,
                a.api_enabled,
                exists(
                    select 1
                    from api_keys key
                    where key.application_id = a.id
                      and key.key_kind = 'application_api_key'
                      and key.enabled = true
                ) as has_application_api_keys,
                exists(
                    select 1
                    from application_api_mappings mapping
                    where mapping.application_id = a.id
                ) as has_application_api_mapping,
                active_publication.id as active_publication_id,
                coalesce(tags.tags, '[]'::jsonb) as tags
            from applications a
            left join lateral (
                select publication.id
                from application_publication_versions publication
                where publication.application_id = a.id
                  and publication.active = true
                limit 1
            ) active_publication on true
            left join lateral (
                select jsonb_agg(
                    jsonb_build_object('id', tag.id, 'name', tag.name)
                    order by tag.name asc, tag.id asc
                ) as tags
                from application_tag_bindings binding
                join application_tags tag on tag.id = binding.tag_id
                where binding.application_id = a.id
            ) tags on true
            where a.lifecycle_state = 'active' and a.workspace_id =
            "#,
        );
        query.push_bind(workspace_id);
        append_application_visibility(&mut query, actor_user_id, &visibility);
        query.push(" order by a.updated_at desc, a.id desc");
        let rows = query.build().fetch_all(self.pool()).await?;

        rows.into_iter().map(map_application_record).collect()
    }

    async fn create_application(
        &self,
        input: &CreateApplicationInput,
    ) -> Result<domain::ApplicationRecord> {
        let mut tx = self.pool().begin().await?;
        let application_id = Uuid::now_v7();
        let row = sqlx::query(
            r#"
            insert into applications (
                id,
                workspace_id,
                application_type,
                workflow_trigger_type,
                name,
                description,
                icon_type,
                icon,
                icon_background,
                created_by,
                updated_by,
                api_enabled
            ) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $10, $11)
            returning
                id,
                workspace_id,
                application_type,
                workflow_trigger_type,
                name,
                description,
                icon_type,
                icon,
                icon_background,
                created_by,
                updated_at,
                release_version,
                release_digest,
                null::uuid as current_flow_id,
                null::uuid as current_draft_id,
                api_enabled,
                false as has_application_api_keys,
                false as has_application_api_mapping,
                null::uuid as active_publication_id,
                '[]'::jsonb as tags
            "#,
        )
        .bind(application_id)
        .bind(input.workspace_id)
        .bind(input.application_type.as_str())
        .bind(input.workflow_trigger_type.map(|value| value.as_str()))
        .bind(&input.name)
        .bind(&input.description)
        .bind(input.icon_type.as_deref())
        .bind(input.icon.as_deref())
        .bind(input.icon_background.as_deref())
        .bind(input.actor_user_id)
        .bind(input.application_type.initial_api_enabled())
        .fetch_one(&mut *tx)
        .await?;

        if let Some(trigger_config) = &input.workflow_trigger_config {
            match trigger_config {
                CreateWorkflowTriggerConfig::Event { configuration } => {
                    let phase = match configuration.trigger_phase {
                        domain::event_center::EventTriggerPhase::Subscribed => "subscribed",
                        domain::event_center::EventTriggerPhase::Published => "published",
                        domain::event_center::EventTriggerPhase::Consumed => "consumed",
                    };
                    sqlx::query(
                        r#"
                        insert into workflow_event_triggers (
                            id, workspace_id, application_id, enabled, contract_id,
                            trigger_phase, input_mapping, updated_by, updated_at
                        ) values ($1, $2, $3, false, $4, $5, $6, $7, now())
                        "#,
                    )
                    .bind(Uuid::now_v7())
                    .bind(input.workspace_id)
                    .bind(application_id)
                    .bind(&configuration.contract_id)
                    .bind(phase)
                    .bind(serde_json::to_value(&configuration.input_mapping)?)
                    .bind(input.actor_user_id)
                    .execute(&mut *tx)
                    .await?;
                }
                CreateWorkflowTriggerConfig::Schedule {
                    cron,
                    timezone,
                    input_payload,
                } => {
                    sqlx::query(
                        r#"
                        insert into workflow_schedule_triggers (
                            id,
                            application_id,
                            scope_id,
                            enabled,
                            cron,
                            timezone,
                            input_payload,
                            created_by,
                            updated_by
                        ) values ($1, $2, $3, false, $4, $5, $6, $7, $7)
                        "#,
                    )
                    .bind(Uuid::now_v7())
                    .bind(application_id)
                    .bind(input.workspace_id)
                    .bind(cron)
                    .bind(timezone)
                    .bind(input_payload)
                    .bind(input.actor_user_id)
                    .execute(&mut *tx)
                    .await?;
                }
                CreateWorkflowTriggerConfig::Extension {
                    subpath,
                    http_method,
                    response_mode,
                } => {
                    sqlx::query(
                        r#"
                        insert into workflow_extension_triggers (
                            id,
                            application_id,
                            scope_id,
                            subpath,
                            http_method,
                            response_mode,
                            created_by,
                            updated_by
                        ) values ($1, $2, $3, $4, $5, $6, $7, $7)
                        "#,
                    )
                    .bind(Uuid::now_v7())
                    .bind(application_id)
                    .bind(input.workspace_id)
                    .bind(subpath)
                    .bind(http_method)
                    .bind(response_mode)
                    .bind(input.actor_user_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(
                        crate::application_public_api_repository::map_extension_slug_sqlx_error,
                    )?;

                    let mapping_config = serde_json::json!({
                        "input": {
                            "query_target": "node-start.query",
                            "model_target": "node-start.model",
                            "inputs_target": "node-start",
                            "history_target": "node-start.history",
                            "attachments_target": "node-start.files"
                        },
                        "output": {
                            "answer_selector": null,
                            "usage_selector": null,
                            "files_selector": null,
                            "error_selector": null
                        },
                        "extension": {
                            "slug": subpath,
                            "method": http_method,
                            "response_mode": response_mode,
                        }
                    });
                    sqlx::query(
                        r#"
                        insert into application_api_mappings (
                            id,
                            application_id,
                            scope_id,
                            mapping_config,
                            extension_slug,
                            created_by,
                            updated_by
                        ) values ($1, $2, $3, $4, $5, $6, $6)
                        "#,
                    )
                    .bind(Uuid::now_v7())
                    .bind(application_id)
                    .bind(input.workspace_id)
                    .bind(mapping_config)
                    .bind(subpath)
                    .bind(input.actor_user_id)
                    .execute(&mut *tx)
                    .await
                    .map_err(
                        crate::application_public_api_repository::map_extension_slug_sqlx_error,
                    )?;
                }
            }
        }

        tx.commit().await?;
        map_application_record(row)
    }

    async fn update_application(
        &self,
        input: &UpdateApplicationInput,
    ) -> Result<domain::ApplicationRecord> {
        let mut tx = self.pool().begin().await?;
        let tag_count = sqlx::query_scalar::<_, i64>(
            r#"
            select count(*)::bigint
            from application_tags
            where workspace_id = $1
              and id = any($2)
            "#,
        )
        .bind(input.workspace_id)
        .bind(&input.tag_ids)
        .fetch_one(&mut *tx)
        .await?;

        if tag_count != input.tag_ids.len() as i64 {
            anyhow::bail!(ControlPlaneError::InvalidInput("tag_ids"));
        }

        let updated_rows = sqlx::query(
            r#"
            update applications
            set
                name = $3,
                description = $4,
                updated_by = $5,
                icon = case when $6 then $7 else icon end,
                icon_type = case when $8 then $9 else icon_type end,
                icon_background = case when $10 then $11 else icon_background end,
                updated_at = now()
            where lifecycle_state = 'active' and workspace_id = $1
              and id = $2
            "#,
        )
        .bind(input.workspace_id)
        .bind(input.application_id)
        .bind(&input.name)
        .bind(&input.description)
        .bind(input.actor_user_id)
        .bind(input.icon.is_some())
        .bind(input.icon.as_ref().and_then(|value| value.as_deref()))
        .bind(input.icon_type.is_some())
        .bind(input.icon_type.as_ref().and_then(|value| value.as_deref()))
        .bind(input.icon_background.is_some())
        .bind(
            input
                .icon_background
                .as_ref()
                .and_then(|value| value.as_deref()),
        )
        .execute(&mut *tx)
        .await?
        .rows_affected();

        if updated_rows == 0 {
            anyhow::bail!(ControlPlaneError::NotFound("application"));
        }

        sqlx::query("delete from application_tag_bindings where application_id = $1")
            .bind(input.application_id)
            .execute(&mut *tx)
            .await?;

        for tag_id in &input.tag_ids {
            sqlx::query(
                r#"
                insert into application_tag_bindings (
                    id,
                    scope_id,
                    application_id,
                    tag_id,
                    created_by,
                    updated_by
                ) values ($1, (select scope_id from applications where lifecycle_state = 'active' and id = $2), $2, $3, $4, $4)
                "#,
            )
            .bind(Uuid::now_v7())
            .bind(input.application_id)
            .bind(tag_id)
            .bind(input.actor_user_id)
            .execute(&mut *tx)
            .await?;
        }

        let row = sqlx::query(
            r#"
            select
                a.id,
                a.workspace_id,
                a.application_type,
                a.workflow_trigger_type,
                a.name,
                a.description,
                a.icon_type,
                a.icon,
                a.icon_background,
                a.created_by,
                a.updated_at,
                a.release_version,
                a.release_digest,
                null::uuid as current_flow_id,
                null::uuid as current_draft_id,
                a.api_enabled,
                exists(
                    select 1
                    from api_keys key
                    where key.application_id = a.id
                      and key.key_kind = 'application_api_key'
                      and key.enabled = true
                ) as has_application_api_keys,
                exists(
                    select 1
                    from application_api_mappings mapping
                    where mapping.application_id = a.id
                ) as has_application_api_mapping,
                active_publication.id as active_publication_id,
                coalesce(tags.tags, '[]'::jsonb) as tags
            from applications a
            left join lateral (
                select publication.id
                from application_publication_versions publication
                where publication.application_id = a.id
                  and publication.active = true
                limit 1
            ) active_publication on true
            left join lateral (
                select jsonb_agg(
                    jsonb_build_object('id', tag.id, 'name', tag.name)
                    order by tag.name asc, tag.id asc
                ) as tags
                from application_tag_bindings binding
                join application_tags tag on tag.id = binding.tag_id
                where binding.application_id = a.id
            ) tags on true
            where a.lifecycle_state = 'active' and a.workspace_id = $1
              and a.id = $2
            "#,
        )
        .bind(input.workspace_id)
        .bind(input.application_id)
        .fetch_one(&mut *tx)
        .await?;

        tx.commit().await?;

        map_application_record(row)
    }

    async fn set_scoped_application_deletion_paused(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
        paused: bool,
        actor_user_id: Uuid,
        visibility: domain::ApplicationVisibilityPlan,
    ) -> Result<(String, i64, i64)> {
        if !visibility.is_all() {
            let mut query = QueryBuilder::<Postgres>::new(
                "select a.id from applications a where a.workspace_id = ",
            );
            query
                .push_bind(workspace_id)
                .push(" and a.id = ")
                .push_bind(application_id);
            append_application_visibility(&mut query, actor_user_id, &visibility);
            query
                .build()
                .fetch_optional(self.pool())
                .await?
                .ok_or(ControlPlaneError::NotFound("application"))?;
        }
        PgControlPlaneStore::set_application_deletion_paused(
            self,
            workspace_id,
            application_id,
            paused,
        )
        .await
    }

    async fn delete_application(&self, input: &DeleteApplicationInput) -> Result<()> {
        deletion::request(self, input).await
    }

    async fn get_application(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Option<domain::ApplicationRecord>> {
        find_application(self.pool(), workspace_id, application_id, None).await
    }

    async fn get_application_for_api_key(
        &self,
        tenant_id: Uuid,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Option<domain::ApplicationRecord>> {
        find_application(self.pool(), workspace_id, application_id, Some(tenant_id)).await
    }

    async fn list_application_tags(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        visibility: domain::ApplicationVisibilityPlan,
    ) -> Result<Vec<domain::ApplicationTagCatalogEntry>> {
        let mut query = QueryBuilder::<Postgres>::new(
            r#"
            select tag.id, tag.name, count(a.id)::bigint as application_count
            from application_tags tag
            left join application_tag_bindings binding on binding.tag_id = tag.id
            left join applications a on a.lifecycle_state = 'active' and a.id = binding.application_id and a.workspace_id = tag.workspace_id
            "#,
        );
        // Filter the joined applications, not the tag rows: an unused or wholly
        // invisible tag still belongs to the workspace catalog with count zero.
        append_application_visibility(&mut query, actor_user_id, &visibility);
        query
            .push(" where tag.workspace_id = ")
            .push_bind(workspace_id);
        query.push(" group by tag.id, tag.name order by tag.name asc, tag.id asc");
        let rows = query.build().fetch_all(self.pool()).await?;

        Ok(rows
            .into_iter()
            .map(|row| domain::ApplicationTagCatalogEntry {
                id: row.get("id"),
                name: row.get("name"),
                application_count: row.get("application_count"),
            })
            .collect())
    }

    async fn create_application_tag(
        &self,
        input: &CreateApplicationTagInput,
    ) -> Result<domain::ApplicationTagCatalogEntry> {
        let normalized_name = input.name.to_lowercase();
        let row = sqlx::query(
            r#"
            insert into application_tags (
                id,
                workspace_id,
                name,
                normalized_name,
                created_by,
                updated_by
            ) values ($1, $2, $3, $4, $5, $5)
            on conflict (workspace_id, normalized_name) do update
                set name = excluded.name,
                    updated_by = excluded.updated_by,
                    updated_at = now()
            returning
                id,
                name,
                0::bigint as application_count
            "#,
        )
        .bind(Uuid::now_v7())
        .bind(input.workspace_id)
        .bind(&input.name)
        .bind(&normalized_name)
        .bind(input.actor_user_id)
        .fetch_one(self.pool())
        .await?;

        Ok(domain::ApplicationTagCatalogEntry {
            id: row.get("id"),
            name: row.get("name"),
            application_count: row.get("application_count"),
        })
    }

    async fn list_application_environment_variables(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<domain::ApplicationEnvironmentVariable>> {
        let rows = sqlx::query(
            r#"
            select
                env.application_id,
                env.name,
                env.value_type,
                env.value_json,
                env.description,
                env.updated_at
            from application_environment_variables env
            join applications app on app.lifecycle_state = 'active' and app.id = env.application_id
            where app.workspace_id = $1
              and env.application_id = $2
            order by env.name asc
            "#,
        )
        .bind(workspace_id)
        .bind(application_id)
        .fetch_all(self.pool())
        .await?;

        Ok(rows
            .into_iter()
            .map(|row| domain::ApplicationEnvironmentVariable {
                application_id: row.get("application_id"),
                name: row.get("name"),
                value_type: row.get("value_type"),
                value: row.get("value_json"),
                description: row.get("description"),
                updated_at: row.get("updated_at"),
            })
            .collect())
    }

    async fn replace_application_environment_variables(
        &self,
        input: &ReplaceApplicationEnvironmentVariablesInput,
    ) -> Result<Vec<domain::ApplicationEnvironmentVariable>> {
        let mut tx = self.pool().begin().await?;
        let exists = sqlx::query_scalar::<_, bool>(
            r#"
            select exists(
                select 1
                from applications
                where lifecycle_state = 'active' and workspace_id = $1
                  and id = $2 for share
            )
            "#,
        )
        .bind(input.workspace_id)
        .bind(input.application_id)
        .fetch_one(&mut *tx)
        .await?;

        if !exists {
            anyhow::bail!(ControlPlaneError::NotFound("application"));
        }

        sqlx::query("delete from application_environment_variables where application_id = $1")
            .bind(input.application_id)
            .execute(&mut *tx)
            .await?;

        for variable in &input.variables {
            sqlx::query(
                r#"
                insert into application_environment_variables (
                    id,
                    scope_id,
                    application_id,
                    name,
                    value_type,
                    value_json,
                    description,
                    created_by,
                    updated_by
                ) values ($1, (select scope_id from applications where lifecycle_state = 'active' and id = $2), $2, $3, $4, $5, $6, $7, $7)
                "#,
            )
            .bind(Uuid::now_v7())
            .bind(input.application_id)
            .bind(&variable.name)
            .bind(&variable.value_type)
            .bind(&variable.value)
            .bind(&variable.description)
            .bind(input.actor_user_id)
            .execute(&mut *tx)
            .await?;
        }

        let rows = sqlx::query(
            r#"
            select
                application_id,
                name,
                value_type,
                value_json,
                description,
                updated_at
            from application_environment_variables
            where application_id = $1
            order by name asc
            "#,
        )
        .bind(input.application_id)
        .fetch_all(&mut *tx)
        .await?;

        tx.commit().await?;

        Ok(rows
            .into_iter()
            .map(|row| domain::ApplicationEnvironmentVariable {
                application_id: row.get("application_id"),
                name: row.get("name"),
                value_type: row.get("value_type"),
                value: row.get("value_json"),
                description: row.get("description"),
                updated_at: row.get("updated_at"),
            })
            .collect())
    }

    async fn append_audit_log(&self, event: &domain::AuditLogRecord) -> Result<()> {
        AuthRepository::append_audit_log(self, event).await
    }
}

mod deletion;
mod management_queries;
