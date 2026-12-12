//! Proof for incoming pages. The deferred SQL trigger protects *outgoing*
//! pages, but cannot detect an orphan restored over previously inline rows.
//! Reuse the two existing archive passes and disk index, never hold all pages.
use super::{archive::Record, key_index::KeyIndex, validation::bytea};
use crate::orchestration_runtime_repository::trace_pages;
use anyhow::{ensure, Context, Result};
use serde_json::Value;
use sqlx::PgConnection;
use uuid::Uuid;

pub(super) const CONTENTS: &str = "application_run_trace_node_contents";
const NODES: &str = "application_run_trace_nodes";

#[derive(Default)]
pub(super) struct Manifest {
    members: u64,
    decoded: u64,
}

fn uuid(field: &Value) -> Result<Uuid> {
    Ok(field.as_str().context("missing trace identity")?.parse()?)
}

impl Manifest {
    pub(super) fn index(&mut self, keys: &mut KeyIndex, record: &Record) -> Result<()> {
        let row = &record.row;
        let table = record.table.as_str();
        match table {
            "flow_runs" => {
                let run = uuid(&row["id"])?;
                keys.record_identity((table, run))?;
                keys.record_identity((table, run, uuid(&row["scope_id"])?))
            }
            NODES | CONTENTS => {
                let id = uuid(&row["trace_node_id"])?;
                keys.record_identity((table, id))?;
                if table == CONTENTS && row["trace_anchor"].is_null() {
                    ensure!(
                        row["trace_digest"].is_null() && row["trace_page"].is_null(),
                        "orphan data"
                    );
                    return Ok(());
                }
                let run = uuid(&row["flow_run_id"])?;
                let scope = uuid(&row["scope_id"])?;
                if table == NODES {
                    return keys.record_identity((table, id, run, scope));
                }
                let anchor = uuid(&row["trace_anchor"])?;
                let digest = bytea(&row["trace_digest"])?;
                ensure!(
                    digest.len() == 32
                        && (id == anchor) == !row["trace_page"].is_null()
                        && row["payload"].as_object().is_some_and(|o| o.is_empty())
                        && row["raw_json_payloads"]
                            .as_object()
                            .is_some_and(|o| o.is_empty()),
                    "invalid member shape"
                );
                self.members += 1;
                keys.record_identity((table, id, run, scope, anchor, digest))
            }
            _ => Ok(()),
        }
    }

    pub(super) async fn check(
        &mut self,
        db: &mut PgConnection,
        keys: &mut KeyIndex,
        record: &Record,
    ) -> Result<()> {
        let row = &record.row;
        if record.table != CONTENTS || row["trace_page"].is_null() {
            return Ok(());
        }
        let run = uuid(&row["flow_run_id"])?;
        let scope = uuid(&row["scope_id"])?;
        let anchor = uuid(&row["trace_node_id"])?;
        let digest = bytea(&row["trace_digest"])?;
        let entries =
            trace_pages::decode(&bytea(&row["trace_page"])?, &digest, run, scope, anchor)?;
        ensure!(
            keys.occurs_once(("flow_runs", run))? && keys.occurs_once(("flow_runs", run, scope))?,
            "wrong run owner"
        );
        for (id, _) in &entries {
            ensure!(
                keys.occurs_once((NODES, id))?
                    && keys.occurs_once((NODES, id, run, scope))?
                    && keys.occurs_once((CONTENTS, id))?
                    && keys.occurs_once((CONTENTS, id, run, scope, anchor, &digest))?,
                "missing, duplicate or foreign member"
            );
        }
        // Check that expansion by the privacy/refresh path can reproduce the
        // exact PostgreSQL JSONB text. Never overwrite a different target owner.
        let (ids, bodies): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let valid: bool = sqlx::query_scalar(
            "select not exists (select from unnest($1::text[]) b(body) where body::jsonb::text <> body)
              and not exists (select from application_run_trace_node_contents where trace_node_id=any($2) and (flow_run_id,scope_id)<>($3,$4))
              and not exists (select from application_run_trace_nodes where trace_node_id=any($2) and (flow_run_id,scope_id)<>($3,$4))
              and not exists (select from flow_runs where id=$3 and scope_id<>$4)")
            .bind(&bodies).bind(&ids).bind(run).bind(scope).fetch_one(db).await?;
        ensure!(valid, "invalid original or target ownership conflict");
        self.decoded += ids.len() as u64;
        Ok(())
    }

    pub(super) fn complete(&self) -> bool {
        // Each decoded member was proven unique above. Equal cardinality
        // therefore excludes unreferenced members and missing anchors.
        self.members == self.decoded
    }
}
