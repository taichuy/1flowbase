use super::{
    lock_managed_dependency_scope, lock_plugin_family, ControlPlaneError, PgControlPlaneStore,
};
use anyhow::Result;
use control_plane_contracts::notification_migration::compatible_notification_migration_types;
use serde_json::Value;
use sqlx::{PgConnection, Postgres, Transaction};
use std::collections::BTreeSet;
use uuid::Uuid;

pub(crate) type Family = (String, String, String);

/// This advisory lock precedes both the dependency and workspace fences.
pub(crate) async fn lock_family(
    tx: &mut Transaction<'_, Postgres>,
    target: Uuid,
) -> Result<Family> {
    try_lock_family(tx, target)
        .await?
        .ok_or_else(|| ControlPlaneError::NotFound("plugin_installation").into())
}

async fn try_lock_family(
    tx: &mut Transaction<'_, Postgres>,
    target: Uuid,
) -> Result<Option<Family>> {
    let key: Option<Family> = sqlx::query_as("select category,organization,artifact_id from extension_installations where id=$1 and plugin_id is not null")
        .bind(target).fetch_optional(&mut **tx).await?;
    if let Some((category, organization, code)) = &key {
        lock_plugin_family(tx, category, organization, code).await?;
    }
    Ok(key)
}

pub(crate) async fn members(
    tx: &mut PgConnection,
    key: &Family,
    target: Uuid,
) -> Result<Vec<Uuid>> {
    Ok(sqlx::query_scalar("select id from extension_installations where (category,organization,artifact_id)=($1,$2,$3) and contract_version=(select contract_version from extension_installations where id=$4) and plugin_id is not null order by id")
        .bind(&key.0).bind(&key.1).bind(&key.2).bind(target).fetch_all(tx).await?)
}

pub(crate) async fn adopt_channels(
    tx: &mut PgConnection,
    workspace: Uuid,
    target: Uuid,
    family: &[Uuid],
    current: Option<Uuid>,
) -> Result<u64> {
    // Compare each actual source declaration to the target, never to the previously selected version.
    let sources: Vec<(Uuid,Value,Value)> = sqlx::query_as("select s.id,s.metadata_json,t.metadata_json
        from extension_installations s join extension_installations t on t.id=$2 and t.contract_version=s.contract_version
        where s.id=any($3) and s.id<>$2 and s.id is distinct from $4
          and exists(select from notification_instances n where n.workspace_id=$1 and n.installation_id=s.id)
        order by s.id")
        .bind(workspace).bind(target).bind(family).bind(current).fetch_all(&mut *tx).await?;
    let mut pairs = BTreeSet::new();
    for (source, old, new) in sources {
        // A malformed historical declaration proves no compatible types; leave its rows alone.
        if let Ok(types) = compatible_notification_migration_types(&old, &new) {
            pairs.extend(types.into_iter().map(|code| (source, code)));
        }
    }
    if pairs.is_empty() {
        return Ok(0);
    }
    let (sources, codes): (Vec<_>, Vec<_>) = pairs.into_iter().unzip();
    Ok(sqlx::query(
        "update notification_instances n
         set installation_id=$2, authorization_revision=n.authorization_revision+1, updated_at=now()
         from unnest($3::uuid[], $4::text[]) as compatible(source_id, type_code)
         where n.workspace_id=$1 and n.installation_id=compatible.source_id and n.type_code=compatible.type_code",
    )
    .bind(workspace)
    .bind(target)
    .bind(sources)
    .bind(codes)
    .execute(tx)
    .await?
    .rows_affected())
}

pub(super) async fn adopt_sources(
    tx: &mut PgConnection,
    workspace: Uuid,
    target: Uuid,
    family: &[Uuid],
) -> Result<u64> {
    Ok(sqlx::query("update data_source_instances set installation_id=$2,updated_at=now() where workspace_id=$1 and installation_id=any($3) and installation_id<>$2")
        .bind(workspace).bind(target).bind(family).execute(tx).await?.rows_affected())
}

/// Only moved rows invalidate their catalogs. When reconciliation has no target declaration
/// for discovery mode, invalidate existing caches without inventing a mode for an absent cache.
pub(super) async fn adopt_models(
    tx: &mut PgConnection,
    workspace: Uuid,
    target: &domain::PluginInstallationRecord,
    family: &[Uuid],
    actor: Uuid,
    protocol: &str,
    catalog: Option<(&str, &str)>,
) -> Result<u64> {
    let moved: Vec<Uuid> = sqlx::query_scalar("update model_provider_instances
        set installation_id=$2, protocol=$3, updated_by=$4, updated_at=now()
        where workspace_id=$1 and installation_id=any($5) and installation_id<>$2 and provider_code=$6
        returning id")
        .bind(workspace).bind(target.id).bind(protocol).bind(actor).bind(family).bind(&target.provider_code).fetch_all(&mut *tx).await?;
    if moved.is_empty() {
        return Ok(0);
    }
    if let Some((mode, source)) = catalog {
        sqlx::query("insert into provider_instance_model_catalog_cache (id,provider_instance_id,scope_id,model_discovery_mode,refresh_status,source,models_json,created_by,updated_by)
            select gen_random_uuid(),id,scope_id,$2,'idle',$3,'[]'::jsonb,$4,$4 from model_provider_instances where id=any($1)
            on conflict(provider_instance_id) do update set scope_id=excluded.scope_id, model_discovery_mode=excluded.model_discovery_mode,
            refresh_status='idle', source=excluded.source, models_json='[]'::jsonb,last_error_message=null,refreshed_at=null,updated_by=$4,updated_at=now()")
            .bind(&moved).bind(mode).bind(source).bind(actor).execute(tx).await?;
    } else {
        sqlx::query("update provider_instance_model_catalog_cache set refresh_status='idle',models_json='[]'::jsonb,last_error_message=null,refreshed_at=null,updated_by=$2,updated_at=now() where provider_instance_id=any($1)")
            .bind(&moved).bind(actor).execute(tx).await?;
    }
    Ok(moved.len() as u64)
}

pub(super) async fn reconcile(
    store: &PgControlPlaneStore,
    workspace: Uuid,
    target: Uuid,
) -> Result<u64> {
    let mut tx = store.pool().begin().await?;
    let Some(key) = try_lock_family(&mut tx, target).await? else {
        return Ok(0);
    };
    lock_managed_dependency_scope(&mut tx).await?;
    crate::plugin_contribution_authority_repository::lock_managed_workspace(&mut tx, workspace)
        .await?;
    // Select and lock the entire family in one snapshot, then project only versions
    // sharing the target contract. Historical rows of another contract remain untouched.
    let locked: Vec<(Uuid,String)> = sqlx::query_as("select id,contract_version from extension_installations
        where (category,organization,artifact_id)=($1,$2,$3) and plugin_id is not null order by id for update")
        .bind(&key.0).bind(&key.1).bind(&key.2).fetch_all(&mut *tx).await?;
    let Some((_, contract)) = locked.iter().find(|(id, _)| *id == target) else {
        return Ok(0);
    };
    let family: Vec<_> = locked
        .iter()
        .filter_map(|(id, c)| (c == contract).then_some(*id))
        .collect();
    let installation = super::locked_artifact::lock_artifact_installation(&mut tx, target).await?;
    let assigned: Option<Uuid> = sqlx::query_scalar("select a.assigned_by from plugin_assignments a join extension_installations t on t.id=a.installation_id where a.workspace_id=$1 and t.id=$2 and a.provider_code=$3 and t.desired_state='active_requested' for update of a")
        .bind(workspace).bind(target).bind(&key.2).fetch_optional(&mut *tx).await?;
    let Some(actor) = assigned else { return Ok(0) };
    if family.len() < 2 {
        return Ok(0);
    }
    let mut count = adopt_channels(&mut tx, workspace, target, &family, None).await?;
    count += adopt_sources(&mut tx, workspace, target, &family).await?;
    let mode: Option<String> = sqlx::query_scalar("select catalog_snapshot_json #>> '{provider,model_discovery_mode}' from plugin_package_catalog_projection where installation_id=$1 and projection_status='ok'").bind(target).fetch_optional(&mut *tx).await?.flatten();
    let mode = mode
        .as_deref()
        .or_else(|| installation.metadata_json["model_discovery_mode"].as_str())
        .filter(|m| matches!(*m, "static" | "hybrid" | "dynamic"));
    count += adopt_models(
        &mut tx,
        workspace,
        &installation,
        &family,
        actor,
        &installation.protocol,
        mode.map(|m| (m, m)),
    )
    .await?;
    if count > 0 {
        sqlx::query("insert into audit_logs (id,workspace_id,scope_id,target_type,target_id,event_code,payload,created_by,updated_by) values ($1,$2,$2,'plugin_installation',$3,'plugin.family_instances_reconciled',$4,$5,$5)")
            .bind(Uuid::now_v7()).bind(workspace).bind(target).bind(serde_json::json!({"migrated_instance_count":count})).bind(actor).execute(&mut *tx).await?;
    }
    tx.commit().await?;
    Ok(count)
}
