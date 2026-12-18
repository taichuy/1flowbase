use super::{map_artifact_instance, Result, UpsertPluginArtifactInstanceInput, Uuid};

pub(crate) async fn lock_node_artifact_slot(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    node_id: &str,
    installation_id: Uuid,
) -> Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock(hashtextextended('node-artifact:' || $1 || ':' || $2::text, 201406))",
    )
    .bind(node_id)
    .bind(installation_id.to_string())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

pub(crate) async fn lock_node_artifact_slot_shared(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    node_id: &str,
    installation_id: Uuid,
) -> Result<()> {
    sqlx::query(
        "select pg_advisory_xact_lock_shared(hashtextextended('node-artifact:' || $1 || ':' || $2::text, 201406))",
    )
    .bind(node_id)
    .bind(installation_id.to_string())
    .execute(&mut **transaction)
    .await?;
    Ok(())
}

// UPDATE is only valid after reading an existing row FOR UPDATE. Only the first
// INSERT can return None, indicating a writer bypassed the advisory slot lock.
pub(super) async fn write_derived_node_artifact(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    input: &UpsertPluginArtifactInstanceInput,
    updating: bool,
) -> Result<Option<domain::PluginArtifactInstanceRecord>> {
    let statement = if updating {
        r#"
        update extension_artifact_instances set
            local_version = $3, local_checksum = $4, local_path = $5, package_path = $6,
            manifest_fingerprint = $7, artifact_status = $8, runtime_status = $9,
            availability_status = $10, checked_at = greatest($11, checked_at + interval '1 microsecond'),
            last_error = $12, is_current = $13
        where node_id = $1 and installation_id = $2 returning *
        "#
    } else {
        r#"
        insert into extension_artifact_instances (
            node_id, installation_id, local_version, local_checksum, local_path,
            package_path, manifest_fingerprint, artifact_status, runtime_status,
            availability_status, checked_at, last_error, is_current
        ) values ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)
        on conflict (node_id, installation_id) do nothing returning *
        "#
    };
    let query = sqlx::query(statement)
        .bind(&input.node_id)
        .bind(input.installation_id)
        .bind(input.local_version.as_deref())
        .bind(input.local_checksum.as_deref())
        .bind(input.local_path.as_deref())
        .bind(input.package_path.as_deref())
        .bind(input.manifest_fingerprint.as_deref())
        .bind(input.artifact_status.as_str())
        .bind(input.runtime_status.as_str())
        .bind(input.availability_status.as_str())
        .bind(input.checked_at)
        .bind(input.last_error.as_deref())
        .bind(input.is_current);
    if updating {
        Ok(Some(map_artifact_instance(
            query.fetch_one(&mut **transaction).await?,
        )?))
    } else {
        query
            .fetch_optional(&mut **transaction)
            .await?
            .map(map_artifact_instance)
            .transpose()
    }
}

pub(super) async fn lock_node_artifact(
    transaction: &mut sqlx::Transaction<'_, sqlx::Postgres>,
    node_id: &str,
    installation_id: Uuid,
) -> Result<Option<domain::PluginArtifactInstanceRecord>> {
    lock_node_artifact_slot(transaction, node_id, installation_id).await?;
    let existing_row = sqlx::query(
        r#"
            select
                node_id, installation_id, local_version, local_checksum, local_path,
                package_path, manifest_fingerprint, artifact_status, runtime_status,
                availability_status, checked_at, last_error, is_current
            from extension_artifact_instances
            where node_id = $1 and installation_id = $2
            for update
            "#,
    )
    .bind(node_id)
    .bind(installation_id)
    .fetch_optional(&mut **transaction)
    .await?;
    existing_row.map(map_artifact_instance).transpose()
}
