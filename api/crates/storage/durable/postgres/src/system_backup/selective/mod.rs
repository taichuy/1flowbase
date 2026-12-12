//! Selectable row backups, deliberately separate from whole-database disaster recovery.
mod archive;
mod identity;
mod inventory;
mod key_index;
mod plugin_identity;
mod schema;
mod trace_manifest;
mod validation;

use anyhow::{ensure, Context, Result};
use archive::{Header, Record, Table};
use async_trait::async_trait;
use control_plane_contracts::{
    ports::{BackupComponentReader, BackupComponentWriter},
    system_backup::{
        selective::*, BackupComponentDescriptor, BackupComponentSource, BackupSourceError,
    },
};
use domain::{
    ArtifactRebuildability, BackupComponentDisposition, BackupComponentId, BackupComponentKind,
    BackupComponentRestoreTarget, BackupSourceIdentity,
};
use futures_util::TryStreamExt;
use sqlx::{PgPool, Postgres, Row, Transaction};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

// Upserts are generated from the archive table inventory, not from the CAS
// repository. Stage only keys on the server so the restore can still stream
// its payloads and retry FK dependencies in any order.
async fn prelock_archive_contents(
    tx: &mut Transaction<'_, Postgres>,
    scratch: &archive::Scratch,
) -> Result<()> {
    sqlx::query("create temporary table selective_canonical_keys(app uuid not null, hash text collate \"C\" not null, primary key(app,hash)) on commit drop").execute(&mut **tx).await?;
    let mut reader = scratch.reader().await?;
    archive::header(&mut reader).await?;
    while let Some(bytes) = archive::line(&mut reader).await? {
        let record: Record = serde_json::from_slice(&bytes)?;
        if record.table == "runtime_canonical_contents" {
            let app: uuid::Uuid = serde_json::from_value(record.row["application_id"].clone())?;
            let hash = record.row["content_hash"]
                .as_str()
                .context("missing canonical content hash")?;
            sqlx::query(
                "insert into pg_temp.selective_canonical_keys values($1,$2) on conflict do nothing",
            )
            .bind(app)
            .bind(hash)
            .execute(&mut **tx)
            .await?;
        }
    }
    sqlx::query("do $$ declare k record; begin for k in select app, hash from pg_temp.selective_canonical_keys order by app, hash loop perform lock_runtime_canonical_hashes(k.app,array[k.hash]); end loop; end $$").execute(&mut **tx).await?;
    Ok(())
}

#[derive(Clone)]
pub struct PgSelectiveBackupRepository {
    pool: PgPool,
}
impl PgSelectiveBackupRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }
    pub fn from_store(store: &crate::PgControlPlaneStore) -> Self {
        Self::new(store.pool().clone())
    }
    async fn export(
        &self,
        selection: &[SelectiveBackupSelection],
        destination: BackupComponentWriter,
    ) -> Result<()> {
        let mut tx = self.pool.begin().await?;
        sqlx::query("set transaction isolation level repeatable read read only")
            .execute(&mut *tx)
            .await?;
        let inv = inventory::inventory(&mut tx).await?;
        let mut names = inventory::selected(&inv, selection)?;
        let explicit_identity = names.contains("extension_installations");
        let mut identity_ids = BTreeSet::<uuid::Uuid>::new();
        let mut plugins = BTreeSet::new();
        for name in &names {
            plugins.extend(inv.plugins.get(name).into_iter().flatten().cloned());
            let references = sqlx::query_scalar::<_, String>("select a.attname::text from pg_constraint f join pg_class c on c.oid=f.conrelid join pg_namespace n on n.oid=c.relnamespace join pg_class p on p.oid=f.confrelid join pg_attribute a on a.attrelid=c.oid and a.attnum=f.conkey[1] where n.nspname=current_schema() and c.relname=$1 and p.relname='extension_installations' and f.contype='f' and cardinality(f.conkey)=1").bind(name).fetch_all(&mut *tx).await?;
            for column in references {
                let sql = format!(
                    "select distinct {} from {} where {} is not null",
                    schema::quote(&column)?,
                    schema::quote(name)?,
                    schema::quote(&column)?
                );
                identity_ids.extend(
                    // SQL safety: Schema names pass schema::quote; upsert_sql quotes schema metadata and row values remain bound as JSON.
                    sqlx::query_scalar::<_, uuid::Uuid>(sqlx::AssertSqlSafe(sql.as_str()))
                        .fetch_all(&mut *tx)
                        .await?,
                );
            }
        }
        // Only identity rows referenced by selected config/data or selected plugin-owned tables.
        if !plugins.is_empty() {
            identity_ids.extend(
                sqlx::query_scalar::<_, uuid::Uuid>(
                    "select id from extension_installations where plugin_id=any($1)",
                )
                .bind(plugins.iter().cloned().collect::<Vec<_>>())
                .fetch_all(&mut *tx)
                .await?,
            );
        }
        if explicit_identity {
            identity_ids.extend(
                sqlx::query_scalar::<_, uuid::Uuid>("select id from extension_installations")
                    .fetch_all(&mut *tx)
                    .await?,
            );
        }
        if !identity_ids.is_empty() {
            names.insert("extension_installations".into());
            plugins.extend(sqlx::query_scalar::<_,String>("select plugin_id from extension_installations where id=any($1) and plugin_id is not null").bind(identity_ids.iter().copied().collect::<Vec<_>>()).fetch_all(&mut *tx).await?);
        }
        let schema_dependencies = schema::dependencies(&mut tx, &names).await?;
        let mut tables = Vec::new();
        for name in names {
            let (feature_id, data) = inv
                .owners
                .get(&name)
                .context("missing table owner")?
                .clone();
            let primary_key = schema::primary_key(&mut tx, &name).await?;
            ensure!(!primary_key.is_empty(), "table {name} has no primary key");
            tables.push(Table {
                columns: {
                    let columns = schema::columns(&mut tx, &name).await?;
                    if name == "extension_installations" {
                        plugin_identity::columns(columns)
                    } else {
                        columns
                    }
                },
                primary_key,
                feature_id,
                data,
                prerequisite: name == "extension_installations" && !explicit_identity,
                plugin_owners: inv.plugins.get(&name).cloned().unwrap_or_default(),
                prerequisites: schema::prerequisites(&mut tx, &name).await?,
                name,
            });
        }
        let header = Header {
            declared_tables: BTreeMap::new(),
            legacy_notification_digest: false,
            legacy_trace_contents: false,
            format: archive::FORMAT.into(),
            selection: selection.to_vec(),
            tables: schema::order_for_export(tables),
            plugins: plugins.into_iter().collect(),
            schema_dependencies,
        };
        let mut encoder = archive::Encoder::new(destination);
        encoder.write(&header).await?;
        for table in &header.tables {
            let name = schema::quote(&table.name)?;
            let order = table
                .primary_key
                .iter()
                .map(|c| {
                    let quoted = schema::quote(c)?;
                    Ok(
                        if table.name == "lifecycle_outbox_deliveries" && c == "subscriber_id" {
                            format!("{quoted} collate \"C\"")
                        } else {
                            quoted
                        },
                    )
                })
                .collect::<Result<Vec<_>>>()?
                .join(",");
            let filter = if table.prerequisite {
                " where id=any($1)"
            } else {
                ""
            };
            let receipt_projection = if table.name == "lifecycle_outbox" {
                ",case when octet_length(t.canonical_payload)=0 then (select coalesce(jsonb_agg(jsonb_build_array(d.subscriber_id,d.handler_id,d.handler_version) order by d.subscriber_id collate \"C\",d.handler_id collate \"C\",d.handler_version collate \"C\"),'[]'::jsonb) from lifecycle_outbox_deliveries d where d.event_id=t.event_id) else null end as notification_receipt_targets"
            } else {
                ""
            };
            let sql = format!(
                "select to_jsonb(t) as row{receipt_projection} from {name} t{filter} order by {order}"
            );
            let mut query = sqlx::query(sqlx::AssertSqlSafe(sql.as_str()));
            if table.prerequisite {
                query = query.bind(identity_ids.iter().copied().collect::<Vec<_>>());
            }
            let mut stream = query.fetch(&mut *tx);
            while let Some(row) = stream.try_next().await? {
                encoder
                    .write(&Record {
                        notification_receipts: if table.name == "lifecycle_outbox" {
                            row.try_get::<Option<serde_json::Value>, _>(
                                "notification_receipt_targets",
                            )?
                            .map(|value| -> Result<_> {
                                let targets: Vec<(String, String, String)> =
                                    serde_json::from_value(value)?;
                                Ok(archive::receipt_manifest(&targets))
                            })
                            .transpose()?
                        } else {
                            None
                        },
                        table: table.name.clone(),
                        row: {
                            let value = row.try_get("row")?;
                            if table.name == "extension_installations" {
                                plugin_identity::row(value)?
                            } else {
                                value
                            }
                        },
                    })
                    .await?;
            }
        }
        encoder.finish().await?;
        tx.commit().await?;
        Ok(())
    }
}
struct Source {
    repository: PgSelectiveBackupRepository,
    selection: Vec<SelectiveBackupSelection>,
}
#[async_trait]
impl BackupComponentSource for Source {
    fn descriptor(&self) -> BackupComponentDescriptor {
        BackupComponentDescriptor {
            component_id: BackupComponentId::try_from("postgresql").expect("static id"),
            kind: BackupComponentKind::PostgreSql,
            source_identity: BackupSourceIdentity::try_from("postgresql/settings-rows")
                .expect("static source"),
            content_type: SELECTIVE_BACKUP_CONTENT_TYPE.into(),
            disposition: BackupComponentDisposition::Embedded,
            rebuildability: ArtifactRebuildability::NotApplicable,
            restore_target: BackupComponentRestoreTarget::PostgreSql,
        }
    }
    async fn write_to(
        &self,
        destination: BackupComponentWriter,
    ) -> std::result::Result<(), BackupSourceError> {
        self.repository
            .export(&self.selection, destination)
            .await
            .map_err(|_| BackupSourceError::Unavailable)
    }
}
struct Prepared {
    transaction: Transaction<'static, Postgres>,
    preview: SelectiveBackupPreview,
    storages: Vec<SelectiveObjectStorage>,
}
#[async_trait]
impl PreparedSelectiveRestore for Prepared {
    fn preview(&self) -> &SelectiveBackupPreview {
        &self.preview
    }
    fn object_storages(&self) -> &[SelectiveObjectStorage] {
        &self.storages
    }
    async fn commit(self: Box<Self>) -> Result<SelectiveBackupPreview> {
        self.transaction.commit().await?;
        Ok(self.preview)
    }
    async fn rollback(self: Box<Self>) -> Result<()> {
        self.transaction.rollback().await?;
        Ok(())
    }
}
#[async_trait]
impl SelectiveBackupRepository for PgSelectiveBackupRepository {
    async fn catalog(&self) -> Result<Vec<SelectiveBackupCategory>> {
        let mut connection = self.pool.acquire().await?;
        Ok(inventory::inventory(&mut connection).await?.categories)
    }
    async fn source(
        &self,
        mut selection: Vec<SelectiveBackupSelection>,
    ) -> Result<Arc<dyn BackupComponentSource>> {
        // Data mode includes its configuration; persist the effective scope in the archive.
        for item in &mut selection {
            item.structure |= item.data;
        }
        let mut connection = self.pool.acquire().await?;
        let tables =
            inventory::selected(&inventory::inventory(&mut connection).await?, &selection)?;
        let _ = schema::dependencies(&mut connection, &tables).await?;
        for table in tables {
            ensure!(
                !schema::primary_key(&mut connection, &table)
                    .await?
                    .is_empty(),
                "table {table} has no primary key"
            );
        }
        Ok(Arc::new(Source {
            repository: self.clone(),
            selection,
        }))
    }
    async fn object_scope(
        &self,
        selection: &[SelectiveBackupSelection],
    ) -> Result<SelectiveBackupObjectScope> {
        let mut connection = self.pool.acquire().await?;
        let tables = inventory::selected(&inventory::inventory(&mut connection).await?, selection)?;
        let file_table_ids=sqlx::query_scalar("select f.id from file_tables f join model_definitions d on d.id=f.model_definition_id where d.physical_table_name=any($1) order by f.id").bind(tables.iter().cloned().collect::<Vec<_>>()).fetch_all(&mut *connection).await?;
        Ok(SelectiveBackupObjectScope {
            file_table_ids,
            include_runtime_debug_artifacts: tables.contains("runtime_debug_artifacts"),
        })
    }
    async fn preflight(
        &self,
        reader: BackupComponentReader,
        source_master_key: &str,
        target_master_key: &str,
    ) -> Result<SelectiveBackupPreview> {
        let scratch = archive::unpack(reader).await?;
        let mut tx = self.pool.begin().await?;
        sqlx::query("set transaction isolation level repeatable read read only")
            .execute(&mut *tx)
            .await?;
        let (_, preview) =
            validation::validate(&mut tx, &scratch, source_master_key, target_master_key).await?;
        tx.rollback().await?;
        Ok(preview)
    }
    async fn prepare_restore(
        &self,
        reader: BackupComponentReader,
        source_master_key: &str,
        target_master_key: &str,
        confirm_missing_plugins: bool,
    ) -> Result<Box<dyn PreparedSelectiveRestore>> {
        let scratch = archive::unpack(reader).await?;
        let mut tx = self.pool.begin().await?;
        // Serializable protects the validation/write boundary against concurrent target changes.
        sqlx::query("set transaction isolation level serializable")
            .execute(&mut *tx)
            .await?;
        let (header, preview) =
            validation::validate(&mut tx, &scratch, source_master_key, target_master_key).await?;
        ensure!(
            preview.failures.is_empty(),
            "settings backup preflight failed: {}",
            preview.failures.join("; ")
        );
        ensure!(
            confirm_missing_plugins || preview.missing_plugins.is_empty(),
            "missing plugins require confirmation: {}",
            preview.missing_plugins.join(", ")
        );
        sqlx::query("set constraints all deferred")
            .execute(&mut *tx)
            .await?;
        if header
            .tables
            .iter()
            .any(|t| t.name == "runtime_canonical_contents")
        {
            prelock_archive_contents(&mut tx, &scratch).await?;
        }
        let identities = identity::prepare(&mut tx, &header.tables).await?;
        let tables: BTreeMap<_, _> = header.tables.iter().map(|t| (t.name.as_str(), t)).collect();
        let statements = tables
            .iter()
            .map(|(name, t)| Ok((*name, schema::upsert_sql(t)?)))
            .collect::<Result<BTreeMap<_, _>>>()?;
        // FK dependencies can include self references and cycles. Retry only FK failures using
        // savepoints and bounded disk spools; no constraint or trigger is disabled.
        let mut pending = scratch;
        let mut passes = 0u32;
        loop {
            passes += 1;
            ensure!(
                passes <= 256,
                "settings backup foreign key dependency depth exceeds 256 passes"
            );
            let (next, mut next_file) = archive::Scratch::new()?;
            use tokio::io::AsyncWriteExt;
            let mut reader = pending.reader().await?;
            let archive_header = archive::header(&mut reader).await?;
            let mut header_bytes = serde_json::to_vec(&header)?;
            header_bytes.push(b'\n');
            next_file.write_all(&header_bytes).await?;
            let mut progressed = 0u64;
            let mut deferred = 0u64;
            while let Some(bytes) = archive::line(&mut reader).await? {
                let mut record: Record = serde_json::from_slice(&bytes)?;
                archive::normalize_record(&mut record, &archive_header)?;
                archive::normalize_trace_contents(&mut record, &archive_header)?;
                archive::normalize_publication(&mut record, header.legacy_notification_digest)?;
                if record.table == "lifecycle_outbox" {
                    ensure!(
                        !validation::publication_conflict(&mut tx, &record.row).await?,
                        "immutable lifecycle publication conflict: lifecycle_outbox"
                    );
                }
                if record.table == "lifecycle_outbox_deliveries" {
                    ensure!(
                        !validation::delivery_conflict(&mut tx, &record.row).await?,
                        "immutable lifecycle target conflict: lifecycle_outbox_deliveries"
                    );
                }
                // Retry spools must retain source-key ciphertext; each pass rekeys once.
                let source_row = record.row.clone();
                validation::rekey(
                    &record.table,
                    &mut record.row,
                    source_master_key,
                    target_master_key,
                )?;
                sqlx::query("savepoint selective_row")
                    .execute(&mut *tx)
                    .await?;
                match sqlx::query(sqlx::AssertSqlSafe(
                    statements
                        .get(record.table.as_str())
                        .context("unknown archive table")?
                        .as_str(),
                ))
                .bind(&record.row)
                .execute(&mut *tx)
                .await
                {
                    Ok(_) => {
                        sqlx::query("release savepoint selective_row")
                            .execute(&mut *tx)
                            .await?;
                        progressed += 1;
                    }
                    Err(error)
                        if error.as_database_error().and_then(|e| e.code()).as_deref()
                            == Some("23503") =>
                    {
                        sqlx::query("rollback to savepoint selective_row")
                            .execute(&mut *tx)
                            .await?;
                        sqlx::query("release savepoint selective_row")
                            .execute(&mut *tx)
                            .await?;
                        record.row = source_row;
                        let mut canonical = serde_json::to_vec(&record)?;
                        canonical.push(b'\n');
                        next_file.write_all(&canonical).await?;
                        deferred += 1;
                    }
                    Err(error) => return Err(error.into()),
                }
            }
            next_file.flush().await?;
            if deferred == 0 {
                break;
            }
            ensure!(
                progressed > 0,
                "settings backup has unresolved foreign key dependencies ({deferred} rows)"
            );
            pending = next;
        }
        // Force deferred constraints while rollback remains possible for both database and files.
        sqlx::query("set constraints all immediate")
            .execute(&mut *tx)
            .await?;
        identity::finish(&mut tx, identities).await?;
        let storages =
            sqlx::query("select id,driver_type,config_json from file_storages order by id")
                .fetch_all(&mut *tx)
                .await?
                .into_iter()
                .map(|r| {
                    Ok(SelectiveObjectStorage {
                        storage_id: r.try_get("id")?,
                        driver_type: r.try_get("driver_type")?,
                        config_json: r.try_get("config_json")?,
                    })
                })
                .collect::<Result<Vec<_>>>()?;
        Ok(Box::new(Prepared {
            transaction: tx,
            preview,
            storages,
        }))
    }
    async fn restore(
        &self,
        reader: BackupComponentReader,
        source_master_key: &str,
        target_master_key: &str,
        confirm_missing_plugins: bool,
    ) -> Result<SelectiveBackupPreview> {
        self.prepare_restore(
            reader,
            source_master_key,
            target_master_key,
            confirm_missing_plugins,
        )
        .await?
        .commit()
        .await
    }
}

#[cfg(test)]
mod _tests;
