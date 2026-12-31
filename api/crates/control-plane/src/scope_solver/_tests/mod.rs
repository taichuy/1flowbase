use super::*;
fn node(n: u128, deps: &[u128]) -> ScopeCandidate {
    let mut c = ScopeCandidate::family(Uuid::from_u128(n), "org", &n.to_string());
    c.requirements.extend(
        deps.iter()
            .map(|d| ScopeRequirement::Symbol(Symbol::Family("org".into(), d.to_string()))),
    );
    c
}
fn solve(c: &[ScopeCandidate]) -> ScopeSolution {
    solve_scope_composition(&Default::default(), &Default::default(), c)
}
#[test]
fn dead_claimants_do_not_poison_grounded_claimants() {
    let mut nodes = [node(1, &[]), node(2, &[99]), node(3, &[1])];
    for c in &mut nodes[..2] {
        c.claimed_keys
            .insert(ScopeExclusiveKey::Interface("shared".into()));
    }
    assert_eq!(solve(&nodes).admitted_order, [nodes[0].id, nodes[2].id]);
    nodes[1].requirements.clear();
    assert!(solve(&nodes).admitted_order.is_empty());
}
// Independent reference: enumerate all feasible installation sequences, not a graph walk.
fn oracle(
    nodes: &[ScopeCandidate],
    denied: &BTreeSet<Uuid>,
    used: &mut BTreeSet<Uuid>,
    union: &mut BTreeSet<Uuid>,
) {
    union.extend(used.iter().copied());
    for c in nodes {
        if used.contains(&c.id) || denied.contains(&c.id) {
            continue;
        }
        if c.requirements.iter().all(|r| {
            nodes
                .iter()
                .any(|p| used.contains(&p.id) && p.provided_symbols.iter().any(|s| r.matches(s)))
        }) {
            used.insert(c.id);
            oracle(nodes, denied, used, union);
            used.remove(&c.id);
        }
    }
}
#[test]
fn differential_small_graphs_and_permutation() {
    let mut seed = 1234567u32;
    let mut next = || {
        seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
        seed >> 16
    };
    for n in 0..=5 {
        for _ in 0..128 {
            let mut nodes: Vec<_> = (0..n)
                .map(|i| {
                    let deps = (0..=n).filter(|_| next() % 7 == 0).collect::<Vec<_>>();
                    let mut c = node(i, &deps);
                    if next() % 3 == 0 {
                        c.claimed_keys
                            .insert(ScopeExclusiveKey::Module("shared".into()));
                    }
                    c
                })
                .collect();
            let mut grounded = BTreeSet::new();
            oracle(
                &nodes,
                &Default::default(),
                &mut Default::default(),
                &mut grounded,
            );
            let bad = nodes
                .iter()
                .filter(|c| {
                    grounded.contains(&c.id)
                        && nodes.iter().any(|p| {
                            c.id != p.id
                                && grounded.contains(&p.id)
                                && !c.claimed_keys.is_disjoint(&p.claimed_keys)
                        })
                })
                .map(|c| c.id)
                .collect();
            let mut expected = BTreeSet::new();
            oracle(&nodes, &bad, &mut Default::default(), &mut expected);
            let s = solve(&nodes);
            assert_eq!(
                s.admitted_order.iter().copied().collect::<BTreeSet<_>>(),
                expected
            );
            nodes.reverse();
            let reversed = solve(&nodes);
            assert_eq!(reversed.admitted_order, s.admitted_order);
            assert_eq!(reversed.quarantined, s.quarantined);
        }
    }
}
#[test]
fn grounded_cycle_and_symmetric_conflict_partitions() {
    let mut nodes = [node(1, &[2]), node(2, &[1]), node(3, &[]), node(4, &[1])];
    let s = solve(&nodes);
    assert_eq!(s.admitted_order, [nodes[2].id]);
    assert_eq!(
        s.quarantined[&nodes[0].id].reason_code,
        Reason::DependencyCycle
    );
    assert_eq!(
        s.quarantined[&nodes[1].id].reason_code,
        Reason::DependencyCycle
    );
    nodes[0].requirements.clear();
    nodes[1].requirements.clear();
    for c in &mut nodes[..2] {
        c.claimed_keys
            .insert(ScopeExclusiveKey::http_route("get", "/:id"));
    }
    let s = solve(&nodes);
    assert_eq!(s.admitted_order, [nodes[2].id]);
    for c in &nodes[..2] {
        assert_eq!(s.quarantined[&c.id].reason_code, Reason::ResourceConflict);
    }
    assert_eq!(
        s.quarantined[&nodes[3].id].reason_code,
        Reason::DependencyQuarantined
    );
    let host = BTreeSet::from([ScopeExclusiveKey::http_route("GET", "/{name}")]);
    let s = solve_scope_composition(&host, &Default::default(), &nodes[1..]);
    assert_eq!(
        s.quarantined[&nodes[1].id].reason_code,
        Reason::ResourceConflict
    );
    assert_eq!(
        s.quarantined[&nodes[3].id].reason_code,
        Reason::DependencyMissing
    );
}
#[test]
fn unary_and_runtime_failures_prune_transitively_and_idempotently() {
    let mut nodes = [node(4, &[]), node(3, &[4]), node(2, &[3]), node(1, &[])];
    let fault = PluginFaultDiagnosis {
        fault_domain: PluginFaultDomain::Node,
        reason_code: Reason::RuntimeActivationFailed,
        detail: Some("spawn".into()),
    };
    let failed = BTreeMap::from([(nodes[0].id, fault.clone())]);
    let s = solve(&nodes);
    assert_eq!(
        s.admitted_order,
        [nodes[3].id, nodes[0].id, nodes[1].id, nodes[2].id]
    );
    let s = prune_runtime_failures(prune_runtime_failures(s, &failed), &failed);
    nodes[0].unary_fault = Some(fault.clone());
    let initial = solve(&nodes);
    assert_eq!(s.admitted_order, [nodes[3].id]);
    assert_eq!(s.quarantined, initial.quarantined);
    assert_eq!(s.quarantined[&nodes[0].id], fault);
    for c in &nodes[1..3] {
        assert_eq!(
            s.quarantined[&c.id].reason_code,
            Reason::DependencyQuarantined
        );
    }
}
#[test]
fn manifest_projects_real_module_and_keeps_intra_package_order_local() {
    let m = plugin_framework::parse_plugin_manifest(include_str!(
        "../../../../../plugins/fixtures/acme.composition-a/manifest.yaml"
    ))
    .unwrap();
    let c = ScopeCandidate::from_manifest(Uuid::nil(), &m, None, None).unwrap();
    assert!(c.claimed_keys.contains(&ScopeExclusiveKey::Contribution(
        "acme.composition-a.second".into()
    )));
    let base = [
        "1flowbase.interface.model_definitions.create.admission",
        "1flowbase.plugin-data.owned-collection",
    ]
    .map(|s| Symbol::ExtensionPoint(s.into()).into())
    .into_iter()
    .collect();
    assert_eq!(
        solve_scope_composition(&Default::default(), &base, &[c]).admitted_order,
        [Uuid::nil()]
    );
}
#[test]
fn export_rights_and_acl_bindings_are_matched_as_one_offer() {
    let symbol = Symbol::Resource("org".into(), "other".into(), "export".into());
    let binding = RecordBinding {
        collection_code: "rows".into(),
        id_field: "key".into(),
    };
    let requirement = ScopeRequirement::Resource {
        symbol: symbol.clone(),
        collections: BTreeMap::from([("rows".into(), true)]),
        records: BTreeMap::from([("acl".into(), binding.clone())]),
        credentials: Some(true),
    };
    let grant = ResourceGrant {
        collections: BTreeMap::from([("rows".into(), true)]),
        records: BTreeMap::from([("acl".into(), binding.clone())]),
        credentials: Some(true),
    };
    for i in 0..6 {
        let mut g = grant.clone();
        match i {
            1 => {
                g.collections.insert("rows".into(), false);
            }
            2 => {
                g.records.get_mut("acl").unwrap().collection_code = "other".into();
            }
            3 => {
                g.records.insert("hidden".into(), binding.clone());
            }
            4 => g.credentials = Some(false),
            5 => g.records.get_mut("acl").unwrap().id_field = "different".into(),
            _ => {}
        }
        assert_eq!(
            requirement.matches(&ProviderKey {
                symbol: symbol.clone(),
                export: Some(g)
            }),
            i == 0
        );
    }
}

#[test]
fn alternate_providers_base_versions_and_self_imports() {
    let mut nodes = [node(1, &[]), node(2, &[]), node(3, &[]), node(4, &[4])];
    let module = Symbol::Module("external".into(), "2".into());
    for c in &mut nodes[..2] {
        c.provided_symbols.insert(module.clone().into());
    }
    nodes[2]
        .requirements
        .push(ScopeRequirement::Symbol(module.clone()));
    let s = solve(&nodes);
    let failure = PluginFaultDiagnosis {
        fault_domain: PluginFaultDomain::Node,
        reason_code: Reason::RuntimeActivationFailed,
        detail: None,
    };
    let s = prune_runtime_failures(s, &BTreeMap::from([(nodes[0].id, failure.clone())]));
    assert_eq!(s.admitted_order, [nodes[1].id, nodes[2].id]);
    let s = prune_runtime_failures(s, &BTreeMap::from([(nodes[1].id, failure)]));
    assert_eq!(
        s.quarantined[&nodes[2].id].reason_code,
        Reason::DependencyQuarantined
    );
    let base = BTreeSet::from([
        Symbol::Family("org".into(), "4".into()).into(),
        Symbol::Module("external".into(), "1".into()).into(),
    ]);
    let s = solve_scope_composition(&Default::default(), &base, &nodes[2..]);
    assert!(s.admitted_order.is_empty());
    assert!(s
        .quarantined
        .values()
        .all(|d| d.reason_code == Reason::DependencyMissing));
    let base = BTreeSet::from([module.into()]);
    assert_eq!(
        solve_scope_composition(&Default::default(), &base, &nodes[2..]).admitted_order,
        [nodes[2].id]
    );
}
