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
fn a_small_wrapper_around_a_shared_leaf_does_not_cost_another_run_reference() -> Result<()> {
    let mut candidates = Candidates::new();
    let value = json!({"content":"a".repeat(4096),"role":"tool"});
    let (node, bytes) = plan(&value, 256, &mut candidates)?;
    assert_eq!(bytes, serde_json::to_vec(&value)?.len());
    assert!(node.get("o").is_some());
    assert_eq!(candidates.len(), 1);
    Ok(())
}
