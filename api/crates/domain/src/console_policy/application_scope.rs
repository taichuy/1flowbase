use std::{collections::BTreeSet, slice};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

use super::{
    effective_console_row_scope, effective_console_simple_operation, ConsoleOperationId,
    ConsoleOperationRowScope, ConsolePolicyGroup, RoleConsolePolicy,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoleApplicationScopeMode {
    Unrestricted,
    Allowlist,
}

impl RoleApplicationScopeMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Unrestricted => "unrestricted",
            Self::Allowlist => "allowlist",
        }
    }
}

/// Only the absence of an explicit restriction is unrestricted. In particular,
/// deleting the last application in an allowlist does not change its mode.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum RoleApplicationScope {
    #[default]
    Unrestricted,
    Allowlist(BTreeSet<Uuid>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ApplicationVisibilityPlan {
    All,
    None,
    Scoped {
        unrestricted_own: bool,
        any_owner_ids: BTreeSet<Uuid>,
        own_only_ids: BTreeSet<Uuid>,
    },
}

impl ApplicationVisibilityPlan {
    pub fn allows_application(
        &self,
        actor_user_id: Uuid,
        application_id: Uuid,
        created_by: Uuid,
    ) -> bool {
        match self {
            Self::All => true,
            Self::None => false,
            Self::Scoped {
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
    use ConsoleOperationRowScope::{Disabled, Own, ScopeAll};
    use RoleApplicationScope::{Allowlist, Unrestricted};

    let mut unrestricted_own = false;
    let mut any_owner_ids = BTreeSet::new();
    let mut own_only_ids = BTreeSet::new();
    for (role, scope) in policies {
        // Intersect *this role's* operation grant with *its own* scope before union.
        match (layer_one(role), scope) {
            (Disabled, _) => (),
            (ScopeAll, Unrestricted) => return ApplicationVisibilityPlan::All,
            (Own, Unrestricted) => unrestricted_own = true,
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
        ApplicationVisibilityPlan::None
    } else {
        ApplicationVisibilityPlan::Scoped {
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
