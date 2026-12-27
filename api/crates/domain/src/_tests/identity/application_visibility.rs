use std::collections::BTreeSet;

use crate::{
    evaluate_application_row_access_plan, evaluate_application_simple_access_plan,
    ApplicationKind as K, ConsoleOperationId, ConsoleOperationPolicy,
    ConsoleOperationRowScope as Row, ConsolePolicyGroup, KindVisibilityPlan as Plan,
    RoleApplicationKindScope as Rule, RoleApplicationScope as Scope, RoleConsoleGroupPolicy,
    RoleConsolePolicy,
};
use uuid::Uuid;

fn group() -> ConsolePolicyGroup {
    ConsolePolicyGroup::settings_feature("system.applications").unwrap()
}
fn op() -> ConsoleOperationId {
    ConsoleOperationId::try_from("test_operation").unwrap()
}
fn policy(ops: Vec<ConsoleOperationPolicy>) -> RoleConsolePolicy {
    RoleConsolePolicy::new(
        Uuid::now_v7(),
        vec![RoleConsoleGroupPolicy::custom(group(), ops)],
    )
}
fn ids(values: &[u128]) -> BTreeSet<Uuid> {
    values.iter().copied().map(Uuid::from_u128).collect()
}
fn scope(kind: K, rule: Rule) -> Scope {
    Scope::new([(kind, rule)].into())
}

#[test]
fn kind_round_trip_accepts_only_the_five_valid_pairs() {
    use crate::{ApplicationType as A, WorkflowTriggerType as T};
    for k in K::ALL {
        assert_eq!(K::parse(k.as_str()), Some(k));
        assert_eq!(
            K::from_parts(k.application_type(), k.workflow_trigger_type()),
            Some(k)
        );
        assert_eq!(serde_json::to_value(k).unwrap(), k.as_str());
    }
    assert_eq!(K::from_parts(A::Workflow, None), None);
    for t in [T::Extension, T::Schedule, T::Event] {
        for a in [A::AgentLogs, A::AgentFlow] {
            assert_eq!(K::from_parts(a, Some(t)), None);
        }
    }
    assert_eq!(K::parse("workflow"), None);
}

#[test]
fn per_kind_row_plan_equals_union_of_role_local_intersections() {
    let rows = [Row::Disabled, Row::Own, Row::ScopeAll];
    let rules = [
        Rule::Unrestricted,
        Rule::OwnPlusAllowlist(ids(&[])),
        Rule::OwnPlusAllowlist(ids(&[1, 2])),
        Rule::Allowlist(ids(&[])),
        Rule::Allowlist(ids(&[2, 3])),
    ];
    let user = Uuid::from_u128(10);
    for left in rows {
        for right in rows {
            for s in &rules {
                for t in &rules {
                    // Opposite rules across two kinds expose both role lending and early exit on All.
                    let pairs = [(left, s, t), (right, t, s)].map(|(row, a, b)| {
                        (
                            policy(vec![ConsoleOperationPolicy::row(op(), row)]),
                            Scope::new(
                                [(K::AgentFlow, a.clone()), (K::WorkflowExtension, b.clone())]
                                    .into(),
                            ),
                        )
                    });
                    let plan = evaluate_application_row_access_plan(&pairs, &group(), &op());
                    let repeated = [pairs[1].clone(), pairs[0].clone(), pairs[1].clone()];
                    assert_eq!(
                        plan,
                        evaluate_application_row_access_plan(&repeated, &group(), &op())
                    );
                    for (kind, a, b) in [
                        (K::AgentFlow, s, t),
                        (K::WorkflowExtension, t, s),
                        (K::AgentLogs, &Rule::Unrestricted, &Rule::Unrestricted),
                    ] {
                        if let Plan::Scoped {
                            unrestricted_own,
                            any_owner_ids,
                            own_only_ids,
                        } = plan.for_kind(kind)
                        {
                            assert!(any_owner_ids.is_disjoint(own_only_ids));
                            assert!(!unrestricted_own || own_only_ids.is_empty());
                            assert!(
                                *unrestricted_own
                                    || !any_owner_ids.is_empty()
                                    || !own_only_ids.is_empty()
                            );
                        }
                        for app in (1..=4).map(Uuid::from_u128) {
                            for creator in [user, Uuid::nil()] {
                                let own = creator == user;
                                let expected = [(left, a), (right, b)].iter().any(|(row, rule)| {
                                    (*row == Row::ScopeAll || (*row == Row::Own && own))
                                        && match rule {
                                            Rule::Unrestricted => true,
                                            Rule::OwnPlusAllowlist(s) => own || s.contains(&app),
                                            Rule::Allowlist(s) => s.contains(&app),
                                        }
                                });
                                assert_eq!(
                                    plan.allows_application(user, app, creator, kind),
                                    expected
                                );
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn simple_and_full_grants_preserve_kind_boundaries_and_empty_headers() {
    let k = K::WorkflowExtension;
    let full = RoleConsolePolicy::new(Uuid::nil(), vec![RoleConsoleGroupPolicy::full(group())]);
    let custom = policy(vec![ConsoleOperationPolicy::simple(op(), true)]);
    let disabled = policy(vec![ConsoleOperationPolicy::simple(op(), false)]);
    for granted in [full, custom] {
        for rule in [
            Rule::OwnPlusAllowlist(ids(&[1])),
            Rule::OwnPlusAllowlist(ids(&[])),
            Rule::Allowlist(ids(&[])),
        ] {
            let pairs = [
                (granted.clone(), scope(k, rule.clone())),
                (disabled.clone(), Scope::default()),
            ];
            let plan = evaluate_application_simple_access_plan(&pairs, &group(), &op());
            assert_eq!(plan.for_kind(K::AgentFlow), &Plan::All);
            let expected = match rule {
                Rule::OwnPlusAllowlist(any_owner_ids) => Plan::Scoped {
                    unrestricted_own: true,
                    any_owner_ids,
                    own_only_ids: ids(&[]),
                },
                _ => Plan::None,
            };
            assert_eq!(plan.for_kind(k), &expected);
        }
    }
}

#[test]
fn operations_and_allowlists_cannot_be_borrowed_from_different_roles() {
    let invoke = ConsoleOperationId::try_from("invoke_workflow_extension").unwrap();
    let read = ConsoleOperationId::try_from("get_application").unwrap();
    let k = K::WorkflowExtension;
    let pairs = [
        (
            policy(vec![ConsoleOperationPolicy::simple(invoke.clone(), true)]),
            scope(k, Rule::Allowlist(ids(&[1]))),
        ),
        (
            policy(vec![ConsoleOperationPolicy::row(
                read.clone(),
                Row::ScopeAll,
            )]),
            scope(k, Rule::Allowlist(ids(&[2]))),
        ),
    ];
    let reader = evaluate_application_row_access_plan(&pairs, &group(), &read);
    let invoker = evaluate_application_simple_access_plan(&pairs, &group(), &invoke);
    for (plan, allowed, denied) in [(reader, 2, 1), (invoker, 1, 2)] {
        assert_eq!(plan.for_kind(K::AgentFlow), &Plan::All);
        assert!(plan.allows_application(Uuid::nil(), Uuid::from_u128(allowed), Uuid::nil(), k));
        assert!(!plan.allows_application(Uuid::nil(), Uuid::from_u128(denied), Uuid::nil(), k));
    }
}

#[test]
fn application_registry_partitions_all_kinds() {
    let tree = crate::APPLICATION_KIND_TREE;
    assert_eq!(
        tree.iter().map(|n| n.key).collect::<Vec<_>>(),
        ["agent_flow", "agent_logs", "workflow"]
    );
    assert_eq!(
        tree[2]
            .children
            .iter()
            .map(|n| n.kind.unwrap())
            .collect::<Vec<_>>(),
        [K::WorkflowExtension, K::WorkflowEvent, K::WorkflowSchedule]
    );
    let mut kinds = BTreeSet::new();
    for root in tree {
        assert_eq!(root.kind.is_some(), root.children.is_empty());
        assert!(root.workflow_trigger_type.is_none());
        for leaf in std::iter::once(root)
            .chain(root.children)
            .filter(|node| node.kind.is_some())
        {
            let kind = leaf.kind.unwrap();
            assert!(kinds.insert(kind));
            assert!(leaf.children.is_empty());
            assert_eq!(leaf.application_type, root.application_type);
            assert_eq!(leaf.key, kind.as_str());
            assert_eq!(
                K::from_parts(leaf.application_type, leaf.workflow_trigger_type),
                Some(kind)
            );
        }
    }
    assert_eq!(kinds, K::ALL.into());
}
