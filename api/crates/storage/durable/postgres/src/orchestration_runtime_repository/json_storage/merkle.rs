use super::super::{canonical_runtime_json_identity, PgControlPlaneStore};
use super::lossless_json_value;
use anyhow::{ensure, Context, Result};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use sqlx::{Postgres, Transaction};
use std::collections::BTreeMap;
use uuid::Uuid;

// Before the lock phase, r holds a hash, not a speculative UUID. After lock
// acquisition existing (including legacy) UUIDs win; only new rows get new IDs.
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Literal,
    Tree,
    DescriptorPage,
    IndirectTree,
}
struct Candidate {
    tree: Value,
    bytes: i64,
    kind: Kind,
}
type Candidates = BTreeMap<String, Candidate>;

fn named_reference(
    tree: Value,
    size: usize,
    kind: Kind,
    candidates: &mut Candidates,
) -> Result<Value> {
    let hash = if kind == Kind::Literal && !tree.is_object() {
        canonical_runtime_json_identity(&tree)?.0
    } else {
        // Object order is observable. Hash ordered pairs and child identities,
        // not PostgreSQL's JSONB key order or randomly assigned database UUIDs.
        let domain = match kind {
            Kind::Literal => "nul-object",
            Kind::Tree => "tree",
            Kind::DescriptorPage => "descriptor-page",
            Kind::IndirectTree => "indirect-tree",
        };
        let mut h = Sha256::new();
        h.update(b"merkle-json-v1\0");
        h.update(domain);
        h.update([0]);
        h.update(serde_json::to_vec(&tree)?);
        format!("sha256:{:x}", base16ct::HexDisplay(&h.finalize()))
    };
    candidates.entry(hash.clone()).or_insert(Candidate {
        tree,
        bytes: i64::try_from(size)?,
        kind,
    });
    Ok(json!({"r":hash}))
}

fn reference(
    tree: Value,
    size: usize,
    literal: bool,
    candidates: &mut Candidates,
) -> Result<Value> {
    if literal {
        return named_reference(tree, size, Kind::Literal, candidates);
    }
    let syntax_bytes = serde_json::to_vec(&tree)?.len();
    // PostgreSQL adds whitespace to JSONB text; allow up to one extra byte
    // per syntax byte and reserve 256 bytes for the scoped envelope.
    if syntax_bytes > (4096 - 256) / 2 {
        let page = named_reference(tree, syntax_bytes, Kind::DescriptorPage, candidates)?;
        named_reference(page, size, Kind::IndirectTree, candidates)
    } else {
        named_reference(tree, size, Kind::Tree, candidates)
    }
}

fn plan(x: &Value, threshold: usize, candidates: &mut Candidates) -> Result<(Value, usize)> {
    let (tree, size) = match x {
        Value::Array(items) => {
            let mut nodes = Vec::with_capacity(items.len());
            let mut n = 2 + items.len().saturating_sub(1);
            for item in items {
                let (node, size) = plan(item, 256, candidates)?;
                n += size;
                nodes.push(node);
            }
            (json!({"a":nodes}), n)
        }
        Value::Object(obj) if !obj.keys().any(|k| k.contains('\0')) => {
            let mut pairs = Vec::with_capacity(obj.len());
            let mut n = 2 + obj.len().saturating_sub(1);
            for (k, v) in obj {
                let (node, size) = plan(v, 512, candidates)?;
                n += serde_json::to_vec(k)?.len() + 1 + size;
                pairs.push(json!([k, node]));
            }
            (json!({"o":pairs}), n)
        }
        _ => {
            let size = serde_json::to_vec(x)?.len();
            // jsonb_strip_nulls is used by legacy packet bind sites. A null
            // literal in an object would lose its l discriminator there.
            return Ok((
                if size >= threshold
                    || x.is_null()
                    || x.is_object()
                    || x.as_str().is_some_and(|s| s.contains('\0'))
                {
                    reference(x.clone(), size, true, candidates)?
                } else {
                    json!({"l":x})
                },
                size,
            ));
        }
    };
    // Once a child has become a reference, its decoded bytes no longer cost
    // space in the parent. Charging those bytes again creates a CAS row and
    // a per-run ownership edge for even a tiny wrapper around a shared leaf.
    let syntax = serde_json::to_vec(&tree)?.len();
    Ok((
        if (size >= threshold && syntax >= threshold) || syntax > 3800 {
            reference(tree, size, false, candidates)?
        } else {
            tree
        },
        size,
    ))
}

fn resolve(tree: &mut Value, ids: &BTreeMap<String, Uuid>) -> Result<()> {
    if let Some(hash) = tree.get("r").and_then(Value::as_str) {
        *tree = json!({"r":ids.get(hash).context("missing planned Merkle identity")?});
    } else if let Some(a) = tree.get_mut("a").and_then(Value::as_array_mut) {
        for item in a {
            resolve(item, ids)?;
        }
    } else if let Some(o) = tree.get_mut("o").and_then(Value::as_array_mut) {
        for pair in o {
            resolve(&mut pair[1], ids)?;
        }
    }
    Ok(())
}
fn descriptor(tree: Value, scope: Uuid, app: Uuid) -> Value {
    json!({"v":1,"scope_id":scope,"application_id":app,"tree":tree})
}

async fn put_canonical_runtime_contents_batch_in_transaction(
    tx: &mut Transaction<'_, Postgres>,
    scope: Uuid,
    app: Uuid,
    run: Uuid,
    candidates: Candidates,
) -> Result<BTreeMap<String, Uuid>> {
    // Lock the owner before content locks (native deletion locks the run first).
    sqlx::query_scalar::<_, Uuid>(
        "select id from flow_runs where id=$1 and application_id=$2 and scope_id=$3 for key share",
    )
    .bind(run)
    .bind(app)
    .bind(scope)
    .fetch_one(&mut **tx)
    .await?;
    let mut ids: BTreeMap<_, _> = candidates
        .keys()
        .map(|k| (k.clone(), Uuid::now_v7()))
        .collect();
    let hashes: Vec<_> = ids.keys().cloned().collect();
    sqlx::query("select lock_runtime_canonical_hashes($1,$2)")
        .bind(app)
        .bind(&hashes)
        .execute(&mut **tx)
        .await?;
    let existing = sqlx::query_as::<_, (String, Uuid, i64)>(
        "select content_hash,id,byte_size from runtime_canonical_contents
          where scope_id=$1 and application_id=$2 and content_hash=any($3)",
    )
    .bind(scope)
    .bind(app)
    .bind(&hashes)
    .fetch_all(&mut **tx)
    .await?;
    let mut present = BTreeMap::new();
    for (hash, id, bytes) in existing {
        ids.insert(hash.clone(), id);
        present.insert(hash, bytes);
    }
    let mut rows = Vec::new();
    for (hash, mut candidate) in candidates {
        if candidate.kind != Kind::Literal {
            resolve(&mut candidate.tree, &ids)?;
        }
        let packet = match candidate.kind {
            Kind::Literal => lossless_json_value(&candidate.tree),
            Kind::DescriptorPage => {
                candidate.bytes = i64::try_from(serde_json::to_vec(&candidate.tree)?.len())?;
                json!([candidate.tree, null])
            }
            Kind::Tree | Kind::IndirectTree => {
                json!([null, descriptor(candidate.tree, scope, app)])
            }
        };
        if let Some(bytes) = present.get(&hash) {
            ensure!(*bytes == candidate.bytes, "canonical hash collision");
            continue;
        }
        rows.push(
            json!({"id":ids.get(&hash).context("missing canonical insert identity")?,"hash":hash,
            "bytes":candidate.bytes,"packet":packet,"indirect":candidate.kind==Kind::IndirectTree}),
        );
    }
    sqlx::query(r#"with added as (
        insert into runtime_canonical_contents(id,scope_id,application_id,content_hash,byte_size,content,raw_json_payloads)
        select id,$1,$2,hash,bytes,packet->0,
            case when packet->1='null' then '{}'::jsonb else jsonb_build_object('content',packet->1) end
            || case when indirect then '{"_merkle_descriptor_page":true}'::jsonb else '{}'::jsonb end
        from jsonb_to_recordset($3) x(id uuid,hash text,bytes bigint,packet jsonb,indirect boolean)
        returning id
    ) insert into runtime_observation_body_ownership(content_id) select id from added"#)
        .bind(scope).bind(app).bind(Value::Array(rows)).execute(&mut **tx).await?;
    sqlx::query(
        "insert into flow_run_canonical_content_refs(flow_run_id,content_id)
        select $1,unnest($2::uuid[]) on conflict do nothing",
    )
    .bind(run)
    .bind(ids.values().copied().collect::<Vec<_>>())
    .execute(&mut **tx)
    .await?;
    Ok(ids)
}

impl PgControlPlaneStore {
    /// Adapter packet [query projection, original sidecar]. All references share
    /// the caller's transaction and are retained for the owner's run lifetime.
    pub async fn merkle_json_parameter_in_tx(
        tx: &mut Transaction<'_, Postgres>,
        scope: Uuid,
        app: Uuid,
        run: Uuid,
        value: &Value,
        retained_projection_keys: &[&str],
    ) -> Result<Value> {
        if serde_json::to_vec(value)?.len() < 1024 {
            return Ok(lossless_json_value(value));
        }
        let mut candidates = Candidates::new();
        let (mut tree, bytes) = plan(value, 512, &mut candidates)?;
        // Published sidecars keep one stable root ID. Inline small wrappers
        // only within that root; the read and reachability contracts stay fixed.
        if tree.get("r").is_none() {
            tree = reference(tree, bytes, false, &mut candidates)?;
        }
        let ids =
            put_canonical_runtime_contents_batch_in_transaction(tx, scope, app, run, candidates)
                .await?;
        resolve(&mut tree, &ids)?;
        let mut projection = match value {
            Value::Object(o) => Value::Object(
                o.iter()
                    .map(|(k, v)| {
                        let projected = if retained_projection_keys.contains(&k.as_str()) {
                            let mut v = v.clone();
                            super::project(&mut v);
                            v
                        } else {
                            match v {
                                Value::Array(_) => json!([]),
                                Value::Object(_) => json!({}),
                                Value::String(_) => Value::Null,
                                scalar => scalar.clone(),
                            }
                        };
                        (k.clone(), projected)
                    })
                    .collect(),
            ),
            Value::Array(_) => json!([]),
            _ => Value::Null,
        };
        // SQL JSONB cannot represent NUL in a key. plan() retained this
        // exceptional object as one lossless canonical literal; project its
        // query keys with exactly the inline codec's collision-free spelling.
        if value
            .as_object()
            .is_some_and(|o| o.keys().any(|k| k.contains('\0')))
        {
            super::project(&mut projection);
        }
        Ok(json!([projection, descriptor(tree, scope, app)]))
    }
}

#[cfg(test)]
#[path = "_tests/merkle.rs"]
mod tests;
