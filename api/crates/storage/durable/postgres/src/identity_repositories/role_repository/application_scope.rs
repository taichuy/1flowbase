use anyhow::{anyhow, Result};
use control_plane_contracts::{
    ports::{ReplaceRoleApplicationScopeInput, RoleApplicationScopeItem, RoleApplicationScopeView},
    ControlPlaneContractError as Error,
};
use domain::{RoleApplicationScope, RoleApplicationScopeMode};
use sqlx::{Executor, PgPool, Postgres, Row};
use uuid::Uuid;

use crate::mappers::application_mapper::{parse_application_type, parse_workflow_trigger_type};

fn stored_mode(value: &str) -> Result<RoleApplicationScopeMode> {
    match value {
        "unrestricted" => Ok(RoleApplicationScopeMode::Unrestricted),
        "allowlist" => Ok(RoleApplicationScopeMode::Allowlist),
        _ => Err(anyhow!(
            "unknown stored role application scope mode: {value}"
        )),
    }
}

/// Resolve the workspace role, its selected allowlist IDs, and all workspace candidate applications.
/// A missing *role* is not the same as an existing role with no scope row.
pub(super) async fn read_view<'e>(
    executor: impl Executor<'e, Database = Postgres>,
    workspace_id: Uuid,
    role_code: &str,
) -> Result<RoleApplicationScopeView> {
    let rows = sqlx::query(
        r#"
        select
            r.code,
            coalesce(s.mode, 'unrestricted') as mode,
            a.id,
            a.name,
            a.description,
            a.application_type,
            a.workflow_trigger_type,
            (item.application_id is not null) as selected
        from roles r
        left join role_application_scopes s on s.role_id = r.id
        left join applications a on a.workspace_id = r.workspace_id
        left join role_application_scope_items item
            on item.role_id = s.role_id
           and s.mode = 'allowlist'
           and item.application_id = a.id
        where r.scope_kind = 'workspace' and r.workspace_id = $1 and r.code = $2
        order by a.name, a.id
        "#,
    )
    .bind(workspace_id)
    .bind(role_code)
    .fetch_all(executor)
    .await?;
    let header = rows.first().ok_or(Error::NotFound("role"))?;
    let role_code = header.try_get("code")?;
    let mode = stored_mode(header.try_get("mode")?)?;
    let mut applications = Vec::with_capacity(rows.len());
    let mut application_ids = Vec::new();
    for row in rows {
        if let Some(id) = row.try_get::<Option<Uuid>, _>("id")? {
            if row.try_get::<bool, _>("selected")? {
                application_ids.push(id);
            }
            applications.push(RoleApplicationScopeItem {
                id,
                name: row.try_get("name")?,
                description: row.try_get("description")?,
                application_type: parse_application_type(row.try_get("application_type")?)?,
                workflow_trigger_type: row
                    .try_get::<Option<&str>, _>("workflow_trigger_type")?
                    .map(parse_workflow_trigger_type)
                    .transpose()?,
            });
        }
    }
    Ok(RoleApplicationScopeView {
        role_code,
        mode,
        application_ids,
        applications,
    })
}

/// Authorization needs only IDs, not the management view's product metadata.
pub(crate) async fn role_application_scope_by_id<'e>(
    executor: impl Executor<'e, Database = Postgres>,
    workspace_id: Uuid,
    role_id: Uuid,
) -> Result<RoleApplicationScope> {
    let header = sqlx::query(
        r#"
        select s.mode, array(
            select item.application_id from role_application_scope_items item
            join applications a on a.id = item.application_id and a.workspace_id = r.workspace_id
            where item.role_id = s.role_id
        ) as ids
        from role_application_scopes s join roles r on r.id = s.role_id
        where r.scope_kind = 'workspace' and r.workspace_id = $1 and r.id = $2
        "#,
    )
    .bind(workspace_id)
    .bind(role_id)
    .fetch_optional(executor)
    .await?;
    let Some(header) = header else {
        return Ok(RoleApplicationScope::Unrestricted);
    };
    Ok(match stored_mode(header.try_get("mode")?)? {
        RoleApplicationScopeMode::Unrestricted => RoleApplicationScope::Unrestricted,
        RoleApplicationScopeMode::Allowlist => RoleApplicationScope::Allowlist(
            header.try_get::<Vec<Uuid>, _>("ids")?.into_iter().collect(),
        ),
    })
}

pub(super) async fn replace(
    pool: &PgPool,
    input: &ReplaceRoleApplicationScopeInput,
) -> Result<RoleApplicationScopeView> {
    if input.role_code == "root" {
        return Err(Error::PermissionDenied("root_role_immutable").into());
    }
    let mut tx = pool.begin().await?;
    // Lock the role, not just the optional header: two first-time replacements
    // must serialize too. A concurrent delete/rename cannot retarget this write.
    let (role_id, editable): (Uuid, bool) = sqlx::query_as(
        "select id, is_editable from roles where scope_kind = 'workspace' and workspace_id = $1 and code = $2 for update",
    )
    .bind(input.workspace_id)
    .bind(&input.role_code)
    .fetch_optional(&mut *tx)
    .await?
    .ok_or(Error::NotFound("role"))?;
    if !editable {
        return Err(Error::PermissionDenied("root_role_immutable").into());
    }

    let mut ids = input.application_ids.clone();
    ids.sort_unstable();
    ids.dedup();
    // Validate before discarding IDs in unrestricted mode. Lock the targets
    // in key order so none can change workspace or be deleted before commit.
    if !ids.is_empty() {
        let valid: Vec<Uuid> = sqlx::query_scalar(
            "select id from applications where workspace_id = $1 and id = any($2) order by id for share",
        )
        .bind(input.workspace_id)
        .bind(&ids)
        .fetch_all(&mut *tx)
        .await?;
        if valid != ids {
            return Err(Error::InvalidInput("application_ids").into());
        }
    }

    sqlx::query(
        r#"
        insert into role_application_scopes (role_id, mode, created_by, updated_by)
        values ($1, $2, $3, $3)
        on conflict (role_id) do update
        set mode = excluded.mode, updated_by = excluded.updated_by, updated_at = now()
        "#,
    )
    .bind(role_id)
    .bind(input.mode.as_str())
    .bind(input.actor_user_id)
    .execute(&mut *tx)
    .await?;
    if input.mode == RoleApplicationScopeMode::Unrestricted {
        ids.clear();
    }
    sqlx::query(
        "delete from role_application_scope_items where role_id = $1 and not (application_id = any($2))",
    )
    .bind(role_id)
    .bind(&ids)
    .execute(&mut *tx)
    .await?;
    if !ids.is_empty() {
        sqlx::query(
            r#"
            insert into role_application_scope_items (role_id, application_id, created_by, updated_by)
            select $1, selected.application_id, $3, $3 from unnest($2::uuid[]) as selected(application_id)
            on conflict (role_id, application_id) do nothing
            "#,
        )
        .bind(role_id)
        .bind(&ids)
        .bind(input.actor_user_id)
        .execute(&mut *tx)
        .await?;
    }
    let view = read_view(&mut *tx, input.workspace_id, &input.role_code).await?;
    tx.commit().await?;
    Ok(view)
}
