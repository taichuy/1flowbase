use std::slice;

use domain::{
    ActorContext, ApplicationRecord, ApplicationVisibilityPlan, ConsoleOperationId,
    ConsoleOperationRowScope, RoleApplicationScope, RoleConsolePolicy,
};

use super::{
    applications_console_group, ApplicationOperation, ApplicationRepository, ControlPlaneError,
    Result,
};

type RolePolicies = [(RoleConsolePolicy, RoleApplicationScope)];

fn layer_one_grants(policies: &RolePolicies, operation: ApplicationOperation) -> bool {
    let group = applications_console_group();
    let id = ConsoleOperationId::try_from(operation.operation_id()).expect("static operation ID");
    policies.iter().any(|(role, _)| {
        if operation.is_row() {
            domain::effective_console_row_scope(slice::from_ref(role), &group, &id)
                != ConsoleOperationRowScope::Disabled
        } else {
            domain::effective_console_simple_operation(slice::from_ref(role), &group, &id)
        }
    })
}

/// Distinguish a disabled endpoint (403) from a granted list with an empty scope (zero rows).
/// Only the paired evaluator computes which applications can be accessed.
pub(crate) async fn application_visibility_plan<R: ApplicationRepository + ?Sized>(
    repository: &R,
    actor: &ActorContext,
    operation: ApplicationOperation,
) -> Result<ApplicationVisibilityPlan> {
    if actor.is_root {
        return Ok(ApplicationVisibilityPlan::all());
    }
    Ok(access_snapshot(repository, actor, operation, None).await?.0)
}

pub(super) async fn access_snapshot<R: ApplicationRepository + ?Sized>(
    repository: &R,
    actor: &ActorContext,
    operation: ApplicationOperation,
    target: Option<uuid::Uuid>,
) -> Result<(
    ApplicationVisibilityPlan,
    std::collections::BTreeSet<uuid::Uuid>,
)> {
    use ApplicationOperation::*;
    // Sharing grants use only, never management, logs or orchestration. Enrich
    // the resource scope BEFORE intersecting with each role's operation grant.
    let (mut policies, shared) = if matches!(
        operation,
        ListApplications
            | GetApplication
            | CreateApplicationApiKey
            | ListApplicationApiKeys
            | RevokeApplicationApiKey
    ) {
        repository
            .load_application_use_access(actor, target)
            .await?
    } else {
        (
            repository
                .load_role_application_access_policies_for_user(actor)
                .await?,
            Default::default(),
        )
    };
    if actor.is_root {
        return Ok((ApplicationVisibilityPlan::all(), shared));
    }
    let plan = paired_access_plan(&mut policies, &shared, operation);
    if plan.is_none() && !layer_one_grants(&policies, operation) {
        return Err(ControlPlaneError::PermissionDenied("permission_denied").into());
    }
    Ok((plan, shared))
}

pub(crate) fn paired_access_plan(
    policies: &mut RolePolicies,
    shared: &std::collections::BTreeSet<uuid::Uuid>,
    operation: ApplicationOperation,
) -> ApplicationVisibilityPlan {
    for (_, scope) in policies.iter_mut() {
        use domain::RoleApplicationKindScope::*;
        for kind in &scope.shared_kinds {
            let Some(restriction) = scope.rules.get_mut(kind) else {
                continue;
            };
            if let Allowlist(ids) | OwnPlusAllowlist(ids) = restriction {
                ids.extend(shared);
            }
        }
    }
    let group = applications_console_group();
    let id = ConsoleOperationId::try_from(operation.operation_id()).expect("static operation ID");
    if operation.is_row() {
        domain::evaluate_application_row_access_plan(policies, &group, &id)
    } else {
        domain::evaluate_application_simple_access_plan(policies, &group, &id)
    }
}

/// Workspace operations such as create/import have no existing application to intersect.
pub(crate) async fn authorize_workspace_operation<R: ApplicationRepository + ?Sized>(
    repository: &R,
    actor: &ActorContext,
    operation: ApplicationOperation,
) -> Result<()> {
    if !actor.is_root
        && !layer_one_grants(
            &repository
                .load_role_application_access_policies_for_user(actor)
                .await?,
            operation,
        )
    {
        return Err(ControlPlaneError::PermissionDenied("permission_denied").into());
    }
    Ok(())
}

pub(super) fn authorize_with_plan(
    actor: &ActorContext,
    application: &ApplicationRecord,
    plan: &ApplicationVisibilityPlan,
) -> Result<()> {
    if actor.current_workspace_id != application.workspace_id {
        return Err(ControlPlaneError::NotFound("application").into());
    }
    if !application.kind().is_some_and(|kind| {
        plan.allows_application(actor.user_id, application.id, application.created_by, kind)
    }) {
        return Err(ControlPlaneError::PermissionDenied("permission_denied").into());
    }
    Ok(())
}

pub(crate) async fn authorize_application_operation<R: ApplicationRepository + ?Sized>(
    repository: &R,
    actor: &ActorContext,
    application: &ApplicationRecord,
    operation: ApplicationOperation,
) -> Result<()> {
    let plan = if actor.is_root {
        ApplicationVisibilityPlan::all()
    } else {
        access_snapshot(repository, actor, operation, Some(application.id))
            .await?
            .0
    };
    // The legacy Own-only read lookup concealed other owners. Keep that response for
    // unrestricted Own; an otherwise accessible row excluded by an allowlist is forbidden.
    if operation.is_view()
        && application.created_by != actor.user_id
        && application.kind().is_some_and(|kind| matches!(plan.for_kind(kind), domain::KindVisibilityPlan::Scoped { unrestricted_own: true, any_owner_ids, .. } if any_owner_ids.is_empty()))
    {
        return Err(ControlPlaneError::NotFound("application").into());
    }
    authorize_with_plan(actor, application, &plan)
}
