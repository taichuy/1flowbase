use anyhow::{anyhow, Result};
use control_plane_contracts::{
    ports::{
        ReplaceRoleApplicationKindScopeRule, ReplaceRoleApplicationScopeInput,
        RoleApplicationScopeApplicationsPage, RoleApplicationScopeItem, RoleApplicationScopeKind,
        RoleApplicationScopePageQuery, RoleApplicationScopeView,
    },
    ControlPlaneContractError as Error,
};
use domain::{
    ApplicationKind, RoleApplicationKindScope, RoleApplicationScope,
    RoleApplicationScopeMode as Mode,
};
use sqlx::{Executor, PgPool, Postgres, Row};
use std::collections::{BTreeMap, BTreeSet};
use uuid::Uuid;

fn stored_mode(value: &str) -> Result<Mode> {
    match value {
        "unrestricted" => Ok(Mode::Unrestricted),
        "own_plus_allowlist" => Ok(Mode::OwnPlusAllowlist),
        "allowlist" => Ok(Mode::Allowlist),
        _ => Err(anyhow!(
            "invalid stored role application scope mode: {value}"
        )),
    }
}
fn stored_kind(value: &str) -> Result<ApplicationKind> {
    ApplicationKind::parse(value).ok_or_else(|| anyhow!("invalid stored application kind: {value}"))
}

/// Anchor on the workspace role so a missing role differs from an unconfigured one.
pub(super) async fn read_view<'e>(
    executor: impl Executor<'e, Database = Postgres>,
    workspace_id: Uuid,
    role_code: &str,
    locale: &str,
) -> Result<RoleApplicationScopeView> {
    let rows = sqlx::query(
        r#"
        select k.kind, coalesce(s.mode, 'unrestricted') as mode, coalesce(s.include_shared, false) as include_shared, array(
            select i.application_id from role_application_scope_items i
            where i.role_id = s.role_id and i.application_kind = k.kind and s.mode <> 'unrestricted'
            order by i.application_id
        ) as ids
        from roles r cross join unnest($3::text[]) with ordinality k(kind, ord)
        left join role_application_scopes s on s.role_id = r.id and s.application_kind = k.kind
        where r.scope_kind = 'workspace' and r.workspace_id = $1 and r.code = $2 order by k.ord
    "#,
    )
    .bind(workspace_id)
    .bind(role_code)
    .bind(ApplicationKind::ALL.map(ApplicationKind::as_str).to_vec())
    .fetch_all(executor)
    .await?;
    if rows.is_empty() {
        return Err(Error::NotFound("role").into());
    }
    let rules = rows
        .iter()
        .map(|row| {
            Ok(ReplaceRoleApplicationKindScopeRule {
                kind: stored_kind(row.try_get("kind")?)?,
                mode: stored_mode(row.try_get("mode")?)?,
                include_shared: row.try_get("include_shared")?,
                application_ids: row.try_get("ids")?,
            })
        })
        .collect::<Result<_>>()?;
    Ok(RoleApplicationScopeView {
        role_code: role_code.into(),
        kind_tree: RoleApplicationScopeKind::for_locale(locale),
        rules,
    })
}

pub(super) async fn list_applications(
    pool: &PgPool,
    workspace_id: Uuid,
    role_code: &str,
    query: &RoleApplicationScopePageQuery,
) -> Result<RoleApplicationScopeApplicationsPage> {
    let kind = query.kind;
    let page = query.page();
    let page_size = query.page_size();
    let req = domain::PageRequest::new(page, page_size, u32::MAX)?;
    let offset = req.offset_i64()?;
    // A left lateral page preserves the role even for an empty or out-of-range page.
    let rows = sqlx::query(
        r#"
        select page.* from roles r
        left join lateral (
            select a.id, a.name, a.description, a.api_enabled, a.updated_at, a.shared,
                   i.application_id is not null as selected,
                   p.mapping_snapshot #>> '{extension,method}' as extension_method, p.extension_slug
            from applications a
            left join role_application_scopes s on s.role_id = r.id
                and s.application_kind = $3 and s.mode <> 'unrestricted'
            left join role_application_scope_items i on i.role_id = s.role_id
                and i.application_kind = s.application_kind and i.application_id = a.id
            left join application_publication_versions p on $3 = 'workflow_extension'
                and p.application_id = a.id and p.active
            where a.lifecycle_state = 'active' and a.workspace_id = r.workspace_id and a.application_type = $4
              and a.workflow_trigger_type is not distinct from $5
              -- One application row even when both sources apply. Filter before pagination.
              and (not $6 or i.application_id is not null or ($10 and a.shared))
              and ($7::text is null
                   or strpos(lower(a.name), lower($7)) > 0
                   or strpos(lower(a.description), lower($7)) > 0
                   or strpos(lower(p.extension_slug), lower($7)) > 0)
            order by a.updated_at desc, a.name asc, a.id asc limit $8 offset $9
        ) page on true
        where r.scope_kind = 'workspace' and r.workspace_id = $1 and r.code = $2
        order by page.updated_at desc, page.name asc, page.id asc
        "#,
    )
    .bind(workspace_id)
    .bind(role_code)
    .bind(kind.as_str())
    .bind(kind.application_type().as_str())
    .bind(
        kind.workflow_trigger_type()
            .map(domain::WorkflowTriggerType::as_str),
    )
    .bind(query.selected_only.unwrap_or(false))
    .bind(query.q.as_deref().map(str::trim).filter(|q| !q.is_empty()))
    .bind(req.lookahead_limit_i64()?)
    .bind(offset)
    .bind(query.include_shared.unwrap_or(false))
    .fetch_all(pool)
    .await?;
    if rows.is_empty() {
        return Err(Error::NotFound("role").into());
    }
    let slice = domain::PageSlice::from_lookahead(rows, req);
    let mut items = Vec::new();
    for row in slice.items {
        if let Some(id) = row.try_get::<Option<Uuid>, _>("id")? {
            items.push(RoleApplicationScopeItem {
                id,
                kind,
                application_type: kind.application_type(),
                workflow_trigger_type: kind.workflow_trigger_type(),
                name: row.try_get("name")?,
                description: row.try_get("description")?,
                api_enabled: row.try_get("api_enabled")?,
                extension_method: row.try_get("extension_method")?,
                extension_slug: row.try_get("extension_slug")?,
                updated_at: row.try_get("updated_at")?,
                selected: row.try_get("selected")?,
                shared: row.try_get("shared")?,
            });
        }
    }
    Ok(RoleApplicationScopeApplicationsPage {
        role_code: role_code.into(),
        kind,
        page,
        page_size,
        has_more: slice.has_more,
        items,
    })
}

#[cfg(test)]
pub(crate) async fn role_application_scope_by_id<'e>(
    executor: impl Executor<'e, Database = Postgres>,
    workspace_id: Uuid,
    role_id: Uuid,
) -> Result<RoleApplicationScope> {
    Ok(
        role_application_scopes_by_ids(executor, workspace_id, &[role_id], None)
            .await?
            .remove(&role_id)
            .unwrap_or_default(),
    )
}

/// Filter items, never headers: a nonmatching allowlist must remain restrictive.
pub(crate) async fn role_application_scopes_by_ids<'e>(
    executor: impl Executor<'e, Database = Postgres>,
    workspace_id: Uuid,
    role_ids: &[Uuid],
    target: Option<Uuid>,
) -> Result<BTreeMap<Uuid, RoleApplicationScope>> {
    let headers = sqlx::query(
        r#"select s.role_id, s.application_kind, s.mode, s.include_shared, array(
        select item.application_id from role_application_scope_items item
        join applications a on a.lifecycle_state = 'active' and a.id = item.application_id and a.workspace_id = r.workspace_id
        where item.role_id = s.role_id and item.application_kind = s.application_kind
          and ($3::uuid is null or item.application_id = $3)
        ) as ids from role_application_scopes s join roles r on r.id = s.role_id
        where r.scope_kind = 'workspace' and r.workspace_id = $1 and r.id = any($2)"#,
    )
    .bind(workspace_id)
    .bind(role_ids)
    .bind(target)
    .fetch_all(executor)
    .await?;
    let mut scopes = BTreeMap::<Uuid, RoleApplicationScope>::new();
    for row in headers {
        let scope = scopes.entry(row.try_get("role_id")?).or_default();
        let kind = stored_kind(row.try_get("application_kind")?)?;
        if row.try_get("include_shared")? {
            scope.shared_kinds.insert(kind);
        }
        let ids = row.try_get::<Vec<Uuid>, _>("ids")?.into_iter().collect();
        scope.rules.insert(
            kind,
            match stored_mode(row.try_get("mode")?)? {
                Mode::Unrestricted => RoleApplicationKindScope::Unrestricted,
                Mode::Allowlist => RoleApplicationKindScope::Allowlist(ids),
                Mode::OwnPlusAllowlist => RoleApplicationKindScope::OwnPlusAllowlist(ids),
            },
        );
    }
    Ok(scopes)
}

pub(super) async fn replace(
    pool: &PgPool,
    input: &ReplaceRoleApplicationScopeInput,
) -> Result<RoleApplicationScopeView> {
    if input.role_code == "root" {
        return Err(Error::PermissionDenied("root_role_immutable").into());
    }
    let mut tx = pool.begin().await?;
    // The header may not exist. Serialize replacements (and role deletion) on the role itself.
    let (role_id, editable): (Uuid, bool) = sqlx::query_as(
        "select id, is_editable from roles \
         where scope_kind = 'workspace' and workspace_id = $1 and code = $2 for update",
    )
    .bind(input.workspace_id)
    .bind(&input.role_code)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::NotFound("role"))?;
    if !editable {
        return Err(Error::PermissionDenied("root_role_immutable").into());
    }

    // Validate even IDs supplied with unrestricted mode before removing any prior rule.
    let mut seen = BTreeSet::new();
    let mut expected = BTreeMap::new();
    for rule in &input.rules {
        if !seen.insert(rule.kind) {
            return Err(Error::InvalidInput("kind").into());
        }
        for id in &rule.application_ids {
            if expected
                .insert(*id, rule.kind)
                .is_some_and(|prior| prior != rule.kind)
            {
                return Err(Error::InvalidInput("application_ids").into());
            }
        }
    }
    if !expected.is_empty() {
        // Stable lock order keeps a target from changing kind/workspace before commit.
        let targets: Vec<(Uuid, String, Option<String>)> = sqlx::query_as(
            "select id, application_type, workflow_trigger_type from applications \
             where lifecycle_state = 'active' and workspace_id = $1 and id = any($2) order by id for share",
        )
        .bind(input.workspace_id)
        .bind(expected.keys().copied().collect::<Vec<_>>())
        .fetch_all(&mut *tx)
        .await?;
        if targets.len() != expected.len()
            || targets.iter().any(|(id, ty, trigger)| {
                let kind = expected[id];
                ty != kind.application_type().as_str()
                    || trigger.as_deref()
                        != kind
                            .workflow_trigger_type()
                            .map(domain::WorkflowTriggerType::as_str)
            })
        {
            return Err(Error::InvalidInput("application_ids").into());
        }
    }
    let restricted = input.rules.iter().filter(|r| r.mode != Mode::Unrestricted);
    let kinds: Vec<_> = restricted.clone().map(|r| r.kind.as_str()).collect();
    sqlx::query(
        "delete from role_application_scopes where role_id = $1 and not (application_kind = any($2))",
    )
    .bind(role_id)
    .bind(&kinds)
    .execute(&mut *tx)
    .await?;
    for rule in restricted {
        let kind = rule.kind.as_str();
        sqlx::query(
            r#"insert into role_application_scopes (role_id, application_kind, mode, created_by, updated_by, include_shared)
               values ($1, $2, $3, $4, $4, $5)
               on conflict (role_id, application_kind) do update
               set mode = excluded.mode, include_shared = excluded.include_shared, updated_by = excluded.updated_by, updated_at = now()"#,
        )
        .bind(role_id)
        .bind(kind)
        .bind(rule.mode.as_str())
        .bind(input.actor_user_id)
        .bind(rule.include_shared)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            "delete from role_application_scope_items where role_id = $1 and application_kind = $2 \
             and not (application_id = any($3))",
        )
        .bind(role_id)
        .bind(kind)
        .bind(&rule.application_ids)
        .execute(&mut *tx)
        .await?;
        sqlx::query(
            r#"insert into role_application_scope_items (role_id, application_kind, application_id, created_by, updated_by)
               select $1, $2, id, $4, $4 from unnest($3::uuid[]) as ids(id)
               on conflict (role_id, application_kind, application_id) do nothing"#,
        )
        .bind(role_id)
        .bind(kind)
        .bind(&rule.application_ids)
        .bind(input.actor_user_id)
        .execute(&mut *tx)
        .await?;
    }
    let view = read_view(
        &mut *tx,
        input.workspace_id,
        &input.role_code,
        &input.locale,
    )
    .await?;
    tx.commit().await?;
    Ok(view)
}
