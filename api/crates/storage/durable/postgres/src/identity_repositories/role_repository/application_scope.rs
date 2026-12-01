use anyhow::{anyhow, Result};
use control_plane_contracts::{
    ports::{
        ReplaceRoleApplicationKindScopeRule, ReplaceRoleApplicationScopeInput,
        RoleApplicationScopeItem, RoleApplicationScopeKind, RoleApplicationScopeView,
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

/// The role anchors one statement snapshot, including empty kinds, empty workspaces,
/// and applications without a publication. Only the *active* mapping supplies routing data.
pub(super) async fn read_view<'e>(
    executor: impl Executor<'e, Database = Postgres>,
    workspace_id: Uuid,
    role_code: &str,
    locale: &str,
) -> Result<RoleApplicationScopeView> {
    let rows = sqlx::query(r#"
        select k.kind, coalesce(s.mode, 'unrestricted') as mode,
            a.id, a.name, a.description, a.api_enabled, (item.application_id is not null) as selected,
            p.mapping_snapshot #>> '{extension,method}' as extension_method, p.extension_slug
        from roles r cross join unnest($3::text[]) k(kind)
        left join role_application_scopes s on s.role_id = r.id and s.application_kind = k.kind
        left join applications a on a.workspace_id = r.workspace_id and k.kind =
            case when a.application_type = 'workflow' then 'workflow_' || a.workflow_trigger_type else a.application_type end
        left join role_application_scope_items item on item.role_id = s.role_id
            and item.application_kind = s.application_kind and item.application_id = a.id and s.mode <> 'unrestricted'
        left join application_publication_versions p on k.kind = 'workflow_extension' and p.application_id = a.id and p.active
        where r.scope_kind = 'workspace' and r.workspace_id = $1 and r.code = $2
        order by a.name, a.id
        "#).bind(workspace_id).bind(role_code).bind(ApplicationKind::ALL.map(ApplicationKind::as_str).to_vec()).fetch_all(executor).await?;
    if rows.is_empty() {
        return Err(Error::NotFound("role").into());
    }
    let mut rules = BTreeMap::new();
    let mut applications = Vec::new();
    for row in rows {
        let kind = stored_kind(row.try_get("kind")?)?;
        let mode = stored_mode(row.try_get("mode")?)?;
        let rule = rules
            .entry(kind)
            .or_insert_with(|| ReplaceRoleApplicationKindScopeRule {
                kind,
                mode,
                application_ids: Vec::new(),
            });
        if let Some(id) = row.try_get::<Option<Uuid>, _>("id")? {
            if row.try_get::<bool, _>("selected")? {
                rule.application_ids.push(id);
            }
            applications.push(RoleApplicationScopeItem {
                id,
                kind,
                application_type: kind.application_type(),
                workflow_trigger_type: kind.workflow_trigger_type(),
                name: row.try_get("name")?,
                description: row.try_get("description")?,
                api_enabled: row.try_get("api_enabled")?,
                extension_method: row.try_get("extension_method")?,
                extension_slug: row.try_get("extension_slug")?,
            });
        }
    }
    for rule in rules.values_mut() {
        rule.application_ids.sort_unstable();
    }
    Ok(RoleApplicationScopeView {
        role_code: role_code.into(),
        kinds: RoleApplicationScopeKind::for_locale(locale),
        rules: rules.into_values().collect(),
        applications,
    })
}

/// Authorization reads IDs only, once per role, including its explicitly empty headers.
pub(crate) async fn role_application_scope_by_id<'e>(
    executor: impl Executor<'e, Database = Postgres>,
    workspace_id: Uuid,
    role_id: Uuid,
) -> Result<RoleApplicationScope> {
    let headers = sqlx::query(
        r#"select s.application_kind, s.mode, array(
        select item.application_id from role_application_scope_items item
        join applications a on a.id = item.application_id and a.workspace_id = r.workspace_id
        where item.role_id = s.role_id and item.application_kind = s.application_kind
        ) as ids from role_application_scopes s join roles r on r.id = s.role_id
        where r.scope_kind = 'workspace' and r.workspace_id = $1 and r.id = $2"#,
    )
    .bind(workspace_id)
    .bind(role_id)
    .fetch_all(executor)
    .await?;
    let mut rules = BTreeMap::new();
    for row in headers {
        let kind = stored_kind(row.try_get("application_kind")?)?;
        let ids = row.try_get::<Vec<Uuid>, _>("ids")?.into_iter().collect();
        rules.insert(
            kind,
            match stored_mode(row.try_get("mode")?)? {
                Mode::Unrestricted => RoleApplicationKindScope::Unrestricted,
                Mode::Allowlist => RoleApplicationKindScope::Allowlist(ids),
                Mode::OwnPlusAllowlist => RoleApplicationKindScope::OwnPlusAllowlist(ids),
            },
        );
    }
    Ok(RoleApplicationScope(rules))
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
             where workspace_id = $1 and id = any($2) order by id for share",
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
            r#"insert into role_application_scopes (role_id, application_kind, mode, created_by, updated_by)
               values ($1, $2, $3, $4, $4)
               on conflict (role_id, application_kind) do update
               set mode = excluded.mode, updated_by = excluded.updated_by, updated_at = now()"#,
        )
        .bind(role_id)
        .bind(kind)
        .bind(rule.mode.as_str())
        .bind(input.actor_user_id)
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
