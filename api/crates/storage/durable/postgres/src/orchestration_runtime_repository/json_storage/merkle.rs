use super::super::{canonical_runtime_json_identity, PendingProjection, PgControlPlaneStore};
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
    height: usize,
    tree: Value,
    bytes: i64,
    kind: Kind,
}
type Candidates = BTreeMap<String, Candidate>;

fn named_reference(
    mut tree: Value,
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
    let mut height = 0;
    if kind != Kind::Literal {
        visit_refs(&mut tree, &mut |slot| {
            let child = slot.as_str().context("invalid planned reference")?;
            height = height.max(
                candidates
                    .get(child)
                    .context("missing planned child")?
                    .height
                    + 1,
            );
            Ok(())
        })?;
    }
    candidates.entry(hash.clone()).or_insert(Candidate {
        height,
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

fn array_size(nodes: &[(Value, usize)]) -> usize {
    2 + nodes.len().saturating_sub(1) + nodes.iter().map(|(_, bytes)| bytes).sum::<usize>()
}

// Sealed blocks and equal-height merges never change. The left fold of all
// but the last peak already existed at q & (q-1); each prefix adds at most
// one fold node. Keep the unsealed tail inline, not on a copied right spine.
fn array_tree(
    nodes: &[(Value, usize)],
    bytes: usize,
    threshold: usize,
    candidates: &mut Candidates,
) -> Result<Value> {
    fn array(slice: &[(Value, usize)]) -> Value {
        json!({"a": slice.iter().map(|(node,_)|node).collect::<Vec<_>>()})
    }
    if nodes.len() <= 8 || (bytes < threshold && serde_json::to_vec(&array(nodes))?.len() <= 3800) {
        return Ok(array(nodes));
    }
    let (blocks, tail) = nodes.as_chunks::<8>();
    let mut peaks = Vec::new();
    for block in blocks {
        let mut size = array_size(block);
        let mut tree = reference(array(block), size, false, candidates)?;
        let mut height = 0;
        while peaks.last().is_some_and(|(h, _, _)| *h == height) {
            let (_, left, left_size) = peaks.pop().context("missing equal-height peak")?;
            size += left_size - 1; // [x] concatenated with [y] becomes [x,y]
            tree = reference(json!({"c":[left, tree]}), size, false, candidates)?;
            height += 1;
        }
        peaks.push((height, tree, size));
    }
    let mut peaks = peaks.into_iter();
    let (_, mut acc, mut size) = peaks.next().context("missing complete array block")?;
    for (_, right, right_size) in peaks {
        size += right_size - 1;
        acc = reference(json!({"c":[acc,right]}), size, false, candidates)?;
    }
    Ok(if tail.is_empty() {
        acc
    } else {
        json!({"c":[acc,array(tail)]})
    })
}

fn plan(x: &Value, threshold: usize, candidates: &mut Candidates) -> Result<(Value, usize)> {
    plan_node(x, threshold, 512, candidates)
}

fn plan_node(
    x: &Value,
    threshold: usize,
    child_threshold: usize,
    candidates: &mut Candidates,
) -> Result<(Value, usize)> {
    let (tree, size) = match x {
        Value::Array(items) => {
            let nodes = items
                .iter()
                .map(|item| plan(item, 256, candidates))
                .collect::<Result<Vec<_>>>()?;
            let bytes = array_size(&nodes);
            let tree = array_tree(&nodes, bytes, threshold, candidates)?;
            if tree.get("r").is_some() {
                return Ok((tree, bytes));
            }
            (tree, bytes)
        }
        Value::Object(obj) if !obj.keys().any(|k| k.contains('\0')) => {
            let mut pairs = Vec::with_capacity(obj.len());
            let mut n = 2 + obj.len().saturating_sub(1);
            for (k, v) in obj {
                let (node, size) = plan(v, child_threshold, candidates)?;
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
    let syntax = serde_json::to_vec(&tree)?.len();
    Ok((
        if size >= threshold || syntax > 3800 {
            reference(tree, size, false, candidates)?
        } else {
            tree
        },
        size,
    ))
}

fn resolve(tree: &mut Value, ids: &BTreeMap<String, Uuid>, refs: &mut Vec<Uuid>) -> Result<()> {
    visit_refs(tree, &mut |slot| {
        let hash = slot.as_str().context("invalid planned reference")?;
        let id = *ids.get(hash).context("missing planned Merkle identity")?;
        refs.push(id);
        *slot = json!(id);
        Ok(())
    })
}

fn visit_refs(tree: &mut Value, visit: &mut impl FnMut(&mut Value) -> Result<()>) -> Result<()> {
    if let Some(slot) = tree.get_mut("r") {
        visit(slot)?;
    } else if tree.get("a").is_some() || tree.get("c").is_some() {
        let tag = if tree.get("a").is_some() { "a" } else { "c" };
        let a = tree[tag].as_array_mut().context("invalid array node")?;
        for item in a {
            visit_refs(item, visit)?;
        }
    } else if let Some(o) = tree.get_mut("o").and_then(Value::as_array_mut) {
        for pair in o {
            visit_refs(&mut pair[1], visit)?;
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
    let mut ids = BTreeMap::new();
    let hashes: Vec<_> = candidates.keys().collect();
    sqlx::query("select lock_runtime_canonical_hashes($1,$2)")
        .bind(app)
        .bind(&hashes)
        .execute(&mut **tx)
        .await?;
    const LOOKUP: &str = "select content_hash,id,byte_size from runtime_canonical_contents
          where scope_id=$1 and application_id=$2 and content_hash=any($3)";
    let existing = sqlx::query_as::<_, (String, Uuid, i64)>(LOOKUP)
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
    let mut levels = BTreeMap::<usize, Vec<_>>::new();
    for (hash, candidate) in candidates {
        levels
            .entry(candidate.height)
            .or_default()
            .push((hash, candidate));
    }
    let mut parents = Vec::new();
    let mut children = Vec::new();
    for level in levels.into_values() {
        let mut rows = Vec::new();
        let mut missing = BTreeMap::new();
        for (hash, mut candidate) in level {
            let existing = present.get(&hash);
            if existing.is_none() || candidate.kind == Kind::DescriptorPage {
                let start = children.len();
                if candidate.kind != Kind::Literal {
                    resolve(&mut candidate.tree, &ids, &mut children)?;
                }
                if existing.is_some() {
                    children.truncate(start);
                } else {
                    parents.resize_with(children.len(), || hash.clone());
                }
            }
            if candidate.kind == Kind::DescriptorPage {
                candidate.bytes = i64::try_from(serde_json::to_vec(&candidate.tree)?.len())?;
            }
            if let Some(bytes) = existing {
                ensure!(*bytes == candidate.bytes, "canonical hash collision");
                continue;
            }
            let packet = match candidate.kind {
                Kind::Literal => lossless_json_value(&candidate.tree),
                Kind::DescriptorPage => json!([candidate.tree, null]),
                Kind::Tree | Kind::IndirectTree => {
                    // Only canonical interiors use this slot. Keep the exact v1
                    // AST (including ordered pairs) but pay JSONB container
                    // overhead once, not for every node in the tree.
                    let tag = if candidate.kind == Kind::IndirectTree {
                        "p2"
                    } else {
                        "m2"
                    };
                    json!([
                        null,
                        [tag, scope, app, serde_json::to_string(&candidate.tree)?]
                    ])
                }
            };
            rows.push(
                json!({"id":Uuid::now_v7(), "hash":hash, "bytes":candidate.bytes,
                "packet":packet}),
            );
            missing.insert(hash, candidate.bytes);
        }
        if rows.is_empty() {
            continue;
        }
        let added=sqlx::query_as::<_,(String,Uuid)>(r#"with added as (
        insert into runtime_canonical_contents(id,scope_id,application_id,content_hash,byte_size,content,raw_json_payloads)
        select id,$1,$2,hash,bytes,packet->0,
            case when packet->1='null' then '{}'::jsonb else jsonb_build_object('content',packet->1) end
        from jsonb_to_recordset($3) x(id uuid,hash text,bytes bigint,packet jsonb)
        order by hash collate "C" on conflict(application_id,content_hash) do nothing returning content_hash,id
    ), owned as (insert into runtime_observation_body_ownership(content_id) select id from added on conflict do nothing)
    select content_hash,id from added"#).bind(scope).bind(app).bind(Value::Array(rows)).fetch_all(&mut **tx).await?;
        for (hash, id) in added {
            missing.remove(&hash);
            ids.insert(hash, id);
        }
        if !missing.is_empty() {
            // READ COMMITTED takes a new snapshot after the unique-index wait.
            let winners = sqlx::query_as::<_, (String, Uuid, i64)>(LOOKUP)
                .bind(scope)
                .bind(app)
                .bind(missing.keys().collect::<Vec<_>>())
                .fetch_all(&mut **tx)
                .await?;
            ensure!(
                winners.len() == missing.len(),
                "missing concurrent Merkle winner"
            );
            for (hash, id, size) in winners {
                ensure!(
                    missing.get(&hash) == Some(&size),
                    "canonical hash collision"
                );
                ids.insert(hash, id);
            }
        }
    }
    if !parents.is_empty() {
        let parents = parents
            .iter()
            .map(|h| ids.get(h).copied().context("missing parent identity"))
            .collect::<Result<Vec<_>>>()?;
        sqlx::query("insert into runtime_canonical_content_edges(parent_content_id,child_content_id) select * from unnest($1::uuid[], $2::uuid[]) on conflict do nothing").bind(parents).bind(children).execute(&mut **tx).await?;
    }
    Ok(ids)
}

fn plan_root(value: &Value) -> Result<(Value, Candidates)> {
    let mut candidates = Candidates::new();
    let (mut tree, bytes) = plan(value, 512, &mut candidates)?;
    // Published sidecars keep one stable root ID. Inline small wrappers
    // only within that root; the read and reachability contracts stay fixed.
    if tree.get("r").is_none() {
        tree = reference(tree, bytes, false, &mut candidates)?;
    }
    Ok((tree, candidates))
}

fn plan_native(value: &Value) -> Result<(Value, Candidates)> {
    let mut candidates = Candidates::new();
    let (tree, _) = plan_node(value, usize::MAX, 128, &mut candidates)?;
    // A small escaped or null child needs a lossless packet, not a CAS owner.
    if tree.get("r").is_none() && !candidates.is_empty() {
        if let Some(fields) = value.as_object() {
            let mut inline = true;
            for child in fields.values() {
                if serde_json::to_vec(child)?.len() >= 128 {
                    inline = false;
                    break;
                }
            }
            if inline {
                candidates.clear();
            }
        }
    }
    Ok((tree, candidates))
}

impl PgControlPlaneStore {
    pub(crate) fn plan_native_message_hashes(
        value: &Value,
        hashes: &mut std::collections::BTreeSet<String>,
    ) -> Result<()> {
        hashes.extend(plan_native(value)?.1.into_keys());
        Ok(())
    }
    pub(crate) fn plan_merkle_hashes(
        value: &Value,
        hashes: &mut std::collections::BTreeSet<String>,
    ) -> Result<()> {
        if serde_json::to_vec(value)?.len() >= 1024 {
            hashes.extend(plan_root(value)?.1.into_keys());
        }
        Ok(())
    }

    pub(crate) async fn lock_merkle_hashes(
        tx: &mut Transaction<'_, Postgres>,
        app: Uuid,
        hashes: std::collections::BTreeSet<String>,
    ) -> Result<()> {
        Self::lock_merkle_hashes_in_mode(tx, app, hashes, false).await
    }

    pub(in super::super) async fn lock_merkle_hashes_in_mode(
        tx: &mut Transaction<'_, Postgres>,
        app: Uuid,
        hashes: std::collections::BTreeSet<String>,
        exclusive: bool,
    ) -> Result<()> {
        if !hashes.is_empty() {
            sqlx::query(if exclusive {
                "select lock_runtime_canonical_hashes_exclusive($1,$2)"
            } else {
                "select lock_runtime_canonical_hashes($1,$2)"
            })
            .bind(app)
            .bind(hashes.into_iter().collect::<Vec<_>>())
            .execute(&mut **tx)
            .await?;
        }
        Ok(())
    }

    pub(in super::super) async fn prelock_projecting_run_values(
        tx: &mut Transaction<'_, Postgres>,
        run: Uuid,
        output: Option<&Value>,
        values: &[&(dyn super::JsonParameter + Sync)],
    ) -> Result<()> {
        let mut hashes = std::collections::BTreeSet::new();
        for v in values.iter().filter_map(|v| v.json_value()) {
            Self::plan_merkle_hashes(v, &mut hashes)?;
        }
        Self::prelock_run_and_native_projection_in_tx(
            tx,
            run,
            PendingProjection {
                output,
                ..Default::default()
            },
            &[],
            hashes,
            false,
        )
        .await?;
        Ok(())
    }
    pub(crate) async fn prelock_run_json_values(
        tx: &mut Transaction<'_, Postgres>,
        run: Uuid,
        values: &[&(dyn super::JsonParameter + Sync)],
    ) -> Result<()> {
        let mut hashes = std::collections::BTreeSet::new();
        for value in values.iter().filter_map(|v| v.json_value()) {
            Self::plan_merkle_hashes(value, &mut hashes)?;
        }
        Self::lock_run_json_hashes(tx, run, hashes).await
    }

    pub(in super::super) async fn lock_run_json_hashes(
        tx: &mut Transaction<'_, Postgres>,
        run: Uuid,
        hashes: std::collections::BTreeSet<String>,
    ) -> Result<()> {
        if !hashes.is_empty() {
            let app = sqlx::query_scalar("select application_id from flow_runs where id=$1")
                .bind(run)
                .fetch_one(&mut **tx)
                .await?;
            Self::lock_merkle_hashes(tx, app, hashes).await?;
        }
        Ok(())
    }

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
        let projection = Self::merkle_query_projection(value, retained_projection_keys);
        let original = Self::write_merkle_original(tx, scope, app, run, value, false).await?;
        Ok(json!([projection, original]))
    }

    pub(super) async fn write_merkle_original(
        tx: &mut Transaction<'_, Postgres>,
        scope: Uuid,
        app: Uuid,
        run: Uuid,
        value: &Value,
        native: bool,
    ) -> Result<Value> {
        let (mut tree, candidates) = if native {
            plan_native(value)?
        } else {
            plan_root(value)?
        };
        if candidates.is_empty() {
            return Ok(Value::Null);
        }
        let ids =
            put_canonical_runtime_contents_batch_in_transaction(tx, scope, app, run, candidates)
                .await?;
        let mut roots = Vec::new();
        resolve(&mut tree, &ids, &mut roots)?;
        sqlx::query(
            "insert into flow_run_canonical_content_refs(flow_run_id,content_id)
        select $1,unnest($2::uuid[]) on conflict do nothing",
        )
        .bind(run)
        .bind(roots)
        .execute(&mut **tx)
        .await?;

        Ok(descriptor(tree, scope, app))
    }

    pub(super) fn merkle_query_projection(
        value: &Value,
        retained_projection_keys: &[&str],
    ) -> Value {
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
        projection
    }
}

#[cfg(test)]
#[path = "_tests/merkle.rs"]
mod tests;
