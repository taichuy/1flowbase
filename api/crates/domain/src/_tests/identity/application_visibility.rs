use std::collections::BTreeSet;

use uuid::Uuid;

use crate::{
    effective_console_row_scope, evaluate_application_row_access_plan,
    evaluate_application_simple_access_plan, ApplicationVisibilityPlan, ConsoleOperationId,
    ConsoleOperationPolicy, ConsoleOperationRowScope as Row, ConsolePolicyGroup,
    RoleApplicationScope as Scope, RoleConsoleGroupPolicy, RoleConsolePolicy,
};

fn group() -> ConsolePolicyGroup {
    ConsolePolicyGroup::settings_feature("system.applications").unwrap()
}
fn operation(id: &str) -> ConsoleOperationId {
    ConsoleOperationId::try_from(id).unwrap()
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

#[test]
fn different_roles_cannot_lend_each_other_operations_or_applications() {
    let save = operation("save_draft");
    let key = operation("create_application_api_key");
    let pairs = [
        (
            policy(vec![ConsoleOperationPolicy::row(
                save.clone(),
                Row::ScopeAll,
            )]),
            Scope::Allowlist(ids(&[1])),
        ),
        (
            policy(vec![ConsoleOperationPolicy::row(
                key.clone(),
                Row::ScopeAll,
            )]),
            Scope::Allowlist(ids(&[2])),
        ),
    ];
    for (op, allowed, denied) in [(save, 1, 2), (key, 2, 1)] {
        let plan = evaluate_application_row_access_plan(&pairs, &group(), &op);
        assert!(plan.allows_application(Uuid::nil(), Uuid::from_u128(allowed), Uuid::nil()));
        assert!(!plan.allows_application(Uuid::nil(), Uuid::from_u128(denied), Uuid::nil()));
    }
}

#[test]
fn row_normal_form_equals_union_of_role_local_intersections_and_only_narrows() {
    let op = operation("list_applications");
    let scopes = [
        Scope::Unrestricted,
        Scope::Allowlist(ids(&[])),
        Scope::Allowlist(ids(&[1, 2])),
        Scope::Allowlist(ids(&[2, 3])),
    ];
    let rows = [Row::Disabled, Row::Own, Row::ScopeAll];
    let user = Uuid::from_u128(10);
    for left in rows {
        for right in rows {
            for s in &scopes {
                for t in &scopes {
                    let pairs = [(left, s), (right, t)].map(|(r, a)| {
                        (
                            policy(vec![ConsoleOperationPolicy::row(op.clone(), r)]),
                            a.clone(),
                        )
                    });
                    let plan = evaluate_application_row_access_plan(&pairs, &group(), &op);
                    let legacy =
                        effective_console_row_scope(&pairs.clone().map(|(p, _)| p), &group(), &op);
                    if let ApplicationVisibilityPlan::Scoped {
                        unrestricted_own,
                        any_owner_ids,
                        own_only_ids,
                    } = &plan
                    {
                        assert!(
                            !any_owner_ids.is_empty()
                                || !own_only_ids.is_empty()
                                || *unrestricted_own
                        );
                        assert!(any_owner_ids.is_disjoint(own_only_ids));
                        assert!(!unrestricted_own || own_only_ids.is_empty());
                    }
                    for app in (1..=4).map(Uuid::from_u128) {
                        for creator in [user, Uuid::nil()] {
                            let layer1 =
                                |r: Row| r == Row::ScopeAll || (r == Row::Own && user == creator);
                            let expected = [(left, s), (right, t)].iter().any(|(r, scope)| {
                                layer1(*r)
                                    && match scope {
                                        Scope::Unrestricted => true,
                                        Scope::Allowlist(set) => set.contains(&app),
                                    }
                            });
                            let allowed = plan.allows_application(user, app, creator);
                            assert_eq!(allowed, expected);
                            assert!(!allowed || layer1(legacy));
                            if s == &Scope::Unrestricted && t == &Scope::Unrestricted {
                                assert_eq!(allowed, layer1(legacy));
                            }
                        }
                    }
                }
            }
        }
    }
}

#[test]
fn empty_allowlist_is_bottom_even_for_full_groups_and_simple_operations() {
    let op = operation("publish_application_api");
    let full = RoleConsolePolicy::new(Uuid::nil(), vec![RoleConsoleGroupPolicy::full(group())]);
    let pairs = [(full.clone(), Scope::Allowlist(ids(&[])))];
    assert_eq!(
        evaluate_application_simple_access_plan(&pairs, &group(), &op),
        ApplicationVisibilityPlan::None
    );
    assert_eq!(
        evaluate_application_row_access_plan(&pairs, &group(), &op),
        ApplicationVisibilityPlan::None
    );
    let pairs = [
        (
            policy(vec![ConsoleOperationPolicy::simple(op.clone(), false)]),
            Scope::Unrestricted,
        ),
        (full.clone(), Scope::Allowlist(ids(&[1]))),
    ];
    assert_eq!(
        evaluate_application_simple_access_plan(&pairs, &group(), &op),
        ApplicationVisibilityPlan::Scoped {
            unrestricted_own: false,
            any_owner_ids: ids(&[1]),
            own_only_ids: ids(&[])
        }
    );
    assert_eq!(
        evaluate_application_simple_access_plan(&[(full, Scope::Unrestricted)], &group(), &op),
        ApplicationVisibilityPlan::All
    );
}
