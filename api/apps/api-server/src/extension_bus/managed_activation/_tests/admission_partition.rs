use super::*;

#[test]
fn projection_does_not_hide_scope_drift_or_repeat_an_installation() {
    let (p, q) = (Uuid::from_u128(1), Uuid::from_u128(2));
    let (a, b) = (Uuid::from_u128(3), Uuid::from_u128(4));
    let error = fault(Node, Reason::ArtifactMissing, "fixture");
    let mut plan = Partition::default();
    plan.admitted.insert((p, a));
    plan.faults.insert((p, b), error.clone());
    plan.faults.insert((q, b), error.clone());
    let mut locked = BTreeSet::from([(p, a), (p, b), (q, b)]);
    assert!(plan.check_partition(&locked).is_ok());
    assert_eq!(
        plan.node_outcomes(),
        (BTreeSet::from([p]), BTreeMap::from([(q, error.clone())]))
    );
    locked.insert((q, a));
    assert!(plan.check_partition(&locked).is_err());
    // Cardinality matches, but there is an overlap and an uncovered scope.
    plan.faults.insert((p, a), error);
    assert!(plan.check_partition(&locked).is_err());
}

#[test]
fn sealed_policy_slot_is_exclusive_but_trusted_override_resolution_is_not_rewritten() {
    let mut point = workspace_policy_extension_point(ModuleId::new("host").unwrap()).unwrap();
    let key = ScopeExclusiveKey::OverridePoint(point.point_id.as_str().into());
    assert_eq!(sealed_slot(&point), Some(key.clone()));
    let claims = (1..=2)
        .map(|n| {
            let mut c = ScopeCandidate::family(Uuid::from_u128(n), "org", &n.to_string());
            c.claimed_keys.insert(key.clone());
            c
        })
        .collect::<Vec<_>>();
    let solution = solve_scope_composition(&Default::default(), &Default::default(), &claims);
    assert!(solution.admitted_order.is_empty());
    assert!(solution
        .quarantined
        .values()
        .all(|f| f.reason_code == Reason::ResourceConflict));
    assert!(
        solve_scope_composition(&BTreeSet::from([key]), &Default::default(), &claims[..1])
            .admitted_order
            .is_empty()
    );
    point.override_policy = OverridePolicy::TrustedHost;
    assert_eq!(sealed_slot(&point), None);
    point.override_policy = OverridePolicy::Sealed;
    point.cardinality = Cardinality::Many;
    assert_eq!(sealed_slot(&point), None);
}
