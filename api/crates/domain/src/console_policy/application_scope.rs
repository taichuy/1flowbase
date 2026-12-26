use std::{
    collections::{BTreeMap, BTreeSet},
    slice,
};

use crate::ApplicationKind;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    effective_console_row_scope, effective_console_simple_operation, ConsoleOperationId,
    ConsoleOperationRowScope, ConsolePolicyGroup, RoleConsolePolicy,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, utoipa::ToSchema)]
#[serde(rename_all = "snake_case")]
pub enum RoleApplicationScopeMode {
    Unrestricted,
    OwnPlusAllowlist,
    Allowlist,
}

impl RoleApplicationScopeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unrestricted => "unrestricted",
            Self::OwnPlusAllowlist => "own_plus_allowlist",
            Self::Allowlist => "allowlist",
        }
    }
}

/// Only the absence of an explicit restriction is unrestricted. In particular,
/// deleting the last application in an allowlist does not change its mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RoleApplicationKindScope {
    #[default]
    Unrestricted,
    OwnPlusAllowlist(BTreeSet<Uuid>),
    Allowlist(BTreeSet<Uuid>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KindVisibilityPlan {
    All,
    None,
    Scoped {
        unrestricted_own: bool,
        any_owner_ids: BTreeSet<Uuid>,
        own_only_ids: BTreeSet<Uuid>,
    },
}

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RoleApplicationScope {
    pub rules: BTreeMap<ApplicationKind, RoleApplicationKindScope>,
    pub shared_kinds: BTreeSet<ApplicationKind>,
}

impl RoleApplicationScope {
    pub fn new(rules: BTreeMap<ApplicationKind, RoleApplicationKindScope>) -> Self {
        Self {
            rules,
            shared_kinds: BTreeSet::new(),
        }
    }
    pub fn for_kind(&self, kind: ApplicationKind) -> &RoleApplicationKindScope {
        self.rules
            .get(&kind)
            .unwrap_or(&RoleApplicationKindScope::Unrestricted)
    }
}

/// Missing plan entries deny access (unlike missing role restrictions).
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct ApplicationVisibilityPlan(pub BTreeMap<ApplicationKind, KindVisibilityPlan>);

impl ApplicationVisibilityPlan {
    pub fn all() -> Self {
        Self(
            ApplicationKind::ALL
                .map(|k| (k, KindVisibilityPlan::All))
                .into(),
        )
    }
    pub fn is_all(&self) -> bool {
        ApplicationKind::ALL
            .into_iter()
            .all(|k| self.for_kind(k) == &KindVisibilityPlan::All)
    }
    pub fn is_none(&self) -> bool {
        self.0.values().all(|p| p == &KindVisibilityPlan::None)
    }
    pub fn for_kind(&self, kind: ApplicationKind) -> &KindVisibilityPlan {
        self.0.get(&kind).unwrap_or(&KindVisibilityPlan::None)
    }
    pub fn allows_application(
        &self,
        actor_user_id: Uuid,
        application_id: Uuid,
        created_by: Uuid,
        kind: ApplicationKind,
    ) -> bool {
        match self.for_kind(kind) {
            KindVisibilityPlan::All => true,
            KindVisibilityPlan::None => false,
            KindVisibilityPlan::Scoped {
                unrestricted_own,
                any_owner_ids,
                own_only_ids,
            } => {
                any_owner_ids.contains(&application_id)
                    || (created_by == actor_user_id
                        && (*unrestricted_own || own_only_ids.contains(&application_id)))
            }
        }
    }
}

fn evaluate(
    policies: &[(RoleConsolePolicy, RoleApplicationScope)],
    layer_one: impl Fn(&RoleConsolePolicy) -> ConsoleOperationRowScope,
) -> ApplicationVisibilityPlan {
    let grants: Vec<_> = policies
        .iter()
        .map(|(role, scope)| (layer_one(role), scope))
        .collect();
    ApplicationVisibilityPlan(
        ApplicationKind::ALL
            .into_iter()
            .map(|kind| (kind, evaluate_kind(&grants, kind)))
            .collect(),
    )
}

fn evaluate_kind(
    grants: &[(ConsoleOperationRowScope, &RoleApplicationScope)],
    kind: ApplicationKind,
) -> KindVisibilityPlan {
    use ConsoleOperationRowScope::{Disabled, Own, ScopeAll};
    use RoleApplicationKindScope::{Allowlist, OwnPlusAllowlist, Unrestricted};

    let mut unrestricted_own = false;
    let mut any_owner_ids = BTreeSet::new();
    let mut own_only_ids = BTreeSet::new();
    for (grant, scope) in grants {
        // Intersect *this role's* operation grant with *its own* scope before union.
        match (grant, scope.for_kind(kind)) {
            (Disabled, _) => (),
            (ScopeAll, Unrestricted) => return KindVisibilityPlan::All,
            (ScopeAll, OwnPlusAllowlist(ids)) => {
                unrestricted_own = true;
                any_owner_ids.extend(ids);
            }
            (Own, Unrestricted | OwnPlusAllowlist(_)) => unrestricted_own = true,
            (ScopeAll, Allowlist(ids)) => any_owner_ids.extend(ids),
            (Own, Allowlist(ids)) => own_only_ids.extend(ids),
        }
    }
    if unrestricted_own {
        own_only_ids.clear();
    } else {
        own_only_ids.retain(|id| !any_owner_ids.contains(id));
    }
    if !unrestricted_own && any_owner_ids.is_empty() && own_only_ids.is_empty() {
        KindVisibilityPlan::None
    } else {
        KindVisibilityPlan::Scoped {
            unrestricted_own,
            any_owner_ids,
            own_only_ids,
        }
    }
}

pub fn evaluate_application_row_access_plan(
    policies: &[(RoleConsolePolicy, RoleApplicationScope)],
    group: &ConsolePolicyGroup,
    operation_id: &ConsoleOperationId,
) -> ApplicationVisibilityPlan {
    evaluate(policies, |role| {
        effective_console_row_scope(slice::from_ref(role), group, operation_id)
    })
}

pub fn evaluate_application_simple_access_plan(
    policies: &[(RoleConsolePolicy, RoleApplicationScope)],
    group: &ConsolePolicyGroup,
    operation_id: &ConsoleOperationId,
) -> ApplicationVisibilityPlan {
    evaluate(policies, |role| {
        if effective_console_simple_operation(slice::from_ref(role), group, operation_id) {
            ConsoleOperationRowScope::ScopeAll
        } else {
            ConsoleOperationRowScope::Disabled
        }
    })
}
