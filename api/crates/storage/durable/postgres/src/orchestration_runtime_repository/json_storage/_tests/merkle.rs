use super::*;

#[test]
fn merkle_plan_uses_encoded_byte_boundaries_and_deduplicates_occurrences() -> Result<()> {
    for (threshold, element) in [(256, true), (512, false)] {
        let small = json!("x".repeat(threshold - 3));
        let large = json!("x".repeat(threshold - 2));
        let value = if element {
            json!([small, large, large])
        } else {
            json!({"z":small,"a":large,"b":large})
        };
        let mut candidates = Candidates::new();
        let (plan, bytes) = plan(&value, usize::MAX, &mut candidates)?;
        assert_eq!(bytes, serde_json::to_vec(&value)?.len());
        let nodes = if element {
            plan["a"].as_array().unwrap().iter().collect::<Vec<_>>()
        } else {
            plan["o"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| &p[1])
                .collect()
        };
        assert!(nodes[0].get("l").is_some());
        assert!(nodes[1].get("r").is_some());
        assert_eq!(nodes[1], nodes[2]);
        assert_eq!(candidates.len(), 1);
    }
    Ok(())
}

#[test]
fn a_large_decoded_wrapper_has_a_shareable_identity() -> Result<()> {
    let mut candidates = Candidates::new();
    let value = json!({"content":"a".repeat(4096),"role":"tool"});
    let (node, bytes) = plan(&value, 256, &mut candidates)?;
    assert_eq!(bytes, serde_json::to_vec(&value)?.len());
    assert!(node.get("r").is_some());
    assert_eq!(candidates.len(), 2);
    Ok(())
}

#[test]
fn merkle_retained_prefixes_cross_seven_heights() -> Result<()> {
    fn children(tree: &Value, refs: &mut std::collections::BTreeSet<String>) {
        if let Some(hash) = tree.get("r").and_then(Value::as_str) {
            refs.insert(hash.to_owned());
        } else if let Some(v) = tree.as_object() {
            for child in v.values() {
                children(child, refs);
            }
        } else if let Some(a) = tree.as_array() {
            for child in a {
                children(child, refs);
            }
        }
    }
    let mut seen = std::collections::BTreeSet::new();
    let mut edges = 0;
    let mut history = Vec::new();
    let mut counts = Vec::new();
    for turn in 1..=256 {
        history.extend([
            json!(format!("q{turn}")),
            json!(format!("call{turn}")),
            json!({"tool":format!("{turn}{}", "x".repeat(2048))}),
        ]);
        let (_, candidates) = plan_root(&json!(history))?;
        for (hash, candidate) in candidates {
            if candidate.kind != Kind::Literal && seen.insert(hash) {
                let mut refs = std::collections::BTreeSet::new();
                children(&candidate.tree, &mut refs);
                edges += refs.len();
            }
        }
        assert!(
            2 * edges <= 13 * turn,
            "turn {turn}: {edges} retained edges"
        );
        if [16, 32, 64, 128, 256].contains(&turn) {
            counts.push(edges);
        }
        history.push(json!(format!("answer{turn}")));
    }
    assert!(counts[4] <= 16 * counts[0] + 2 * 256, "{counts:?}");
    // At interval endpoints 4t-1, the last sealed block index is one
    // short of a power of two. A bounded endpoint correction is shared by
    // both intervals (one missing merge and one missing fold, two edges each).
    assert!(
        counts[4] - counts[3] + 4 <= 8 * (counts[1] - counts[0] + 4),
        "{counts:?}"
    );
    Ok(())
}

#[test]
fn native_merkle_keys_only_depend_on_shareable_children() -> Result<()> {
    let message = |length, revision| json!({"role":"user","content":"x".repeat(length),"_log_source_revision":revision});
    assert!(plan_native(&message(125, "v15:1"))?.1.is_empty());
    let (tree, keys) = plan_native(&message(126, "v15:1"))?;
    assert!(tree.get("o").is_some());
    assert_eq!(keys.len(), 1);
    assert!(keys
        .keys()
        .eq(plan_native(&message(126, "v15:999"))?.1.keys()));
    Ok(())
}
