use super::*;
use crate::role::{
    CreateRoleCommand, ReplaceRoleApplicationScopeCommand, RoleService, UpdateRoleCommand,
};
use domain::RoleApplicationScopeMode::{Allowlist, OwnPlusAllowlist};
#[cfg(test)]
mod _tests;
mod grants;
pub use grants::validate_portable_roles;

pub(super) fn authorize_roles(
    actor: &domain::ActorContext,
    package: &PortableTemplatePackage,
) -> Result<()> {
    anyhow::ensure!(
        package.roles.is_empty() || actor.is_root,
        "portable_template_role_install_requires_root"
    );
    validate_portable_roles(package)
}

fn scope_rules(
    role: &PortableRole,
    previous: &[ReplaceRoleApplicationKindScopeRule],
) -> Vec<ReplaceRoleApplicationKindScopeRule> {
    domain::ApplicationKind::ALL
        .into_iter()
        .map(|kind| {
            let local = previous.iter().find(|rule| rule.kind == kind);
            ReplaceRoleApplicationKindScopeRule {
                kind,
                mode: if role.own_application_kinds.contains(&kind) {
                    OwnPlusAllowlist
                } else {
                    Allowlist
                },
                include_shared: role.shared_application_kinds.as_ref().map_or_else(
                    || local.is_some_and(|r| r.include_shared),
                    |kinds| kinds.contains(&kind),
                ),
                application_ids: local.map(|r| r.application_ids.clone()).unwrap_or_default(),
            }
        })
        .collect()
}

// Fingerprint only template-managed fields. Application IDs and user bindings are always local.
fn fingerprint(
    name: &str,
    introduction: &str,
    groups: &[domain::RoleConsoleGroupPolicy],
    rules: &[ReplaceRoleApplicationKindScopeRule],
) -> Result<String> {
    let mut groups = groups.to_vec();
    groups.sort_by(|a, b| a.group().cmp(b.group()));
    for group in &mut groups {
        *group = domain::RoleConsoleGroupPolicy::new(
            group.group().clone(),
            group.enabled(),
            group.strategy(),
            group.operations().to_vec(),
        );
    }
    let modes: BTreeMap<_, _> = rules
        .iter()
        .map(|r| (r.kind.as_str(), r.mode.as_str()))
        .collect();
    // Keep the v24 four-element projection byte-for-byte when no sharing is enabled.
    let shared: std::collections::BTreeSet<_> = rules
        .iter()
        .filter(|r| r.include_shared)
        .map(|r| r.kind.as_str())
        .collect();
    let mut fields = vec![
        serde_json::json!(name),
        serde_json::json!(introduction),
        serde_json::json!(groups),
        serde_json::json!(modes),
    ];
    if !shared.is_empty() {
        fields.push(serde_json::json!(shared));
    }
    template_resource_fingerprint(&serde_json::Value::Array(fields))
}

struct RolePlan<'a> {
    role: &'a PortableRole,
    target: Option<Uuid>,
    rules: Vec<ReplaceRoleApplicationKindScopeRule>,
    item: PlannedTemplateResource,
}

fn ensure_owned_role(
    code: &str,
    id: Uuid,
    baseline: Option<&TemplateResourceBaseline>,
) -> Result<()> {
    anyhow::ensure!(
        baseline.is_some_and(|b| b.key.kind == "role"
            && b.key.source_id == code
            && b.target_id == id.to_string()
            && b.applied_fingerprint.is_some()),
        "portable_template_local_role_collision:{code}"
    );
    Ok(())
}

// Ownership is the (workspace, template, role code) baseline bound to the native UUID.
// Never authorize an update by code alone, even if a recreated role has identical content.
async fn plan_roles<'a>(
    repository: &impl RoleRepository,
    actor: &domain::ActorContext,
    package: &'a PortableTemplatePackage,
    baselines: &[TemplateResourceBaseline],
) -> Result<Vec<RolePlan<'a>>> {
    authorize_roles(actor, package)?;
    if package.roles.is_empty() {
        return Ok(Vec::new());
    }
    let workspace = actor.current_workspace_id;
    let existing = repository.list_roles(workspace).await?;
    let mut plan = Vec::new();
    for role in &package.roles {
        let code = &role.code;
        let key = TemplateResourceKey {
            kind: "role".into(),
            source_id: code.clone(),
        };
        let baseline = baselines.iter().find(|b| b.key == key);
        let mut previous = Vec::new();
        let mut current = None;
        let mut target = None;
        if let Some(local) = existing.iter().find(|r| r.code.eq_ignore_ascii_case(code)) {
            anyhow::ensure!(
                local.code == *code
                    && local.scope_kind == domain::RoleScopeKind::Workspace
                    && !local.is_builtin
                    && local.is_editable
                    && !local.is_default_member_role
                    && !local.auto_grant_new_permissions,
                "portable_template_protected_role:{code}"
            );
            let policy = repository.get_role_console_policy(workspace, code).await?;
            let id = policy.role_id();
            ensure_owned_role(code, id, baseline)?;
            target = Some(id);
            previous = repository
                .get_role_application_scope(workspace, code, "en_US")
                .await?
                .rules;
            current = Some(fingerprint(
                &local.name,
                &local.introduction,
                policy.groups(),
                &previous,
            )?);
        }
        let rules = scope_rules(role, &previous);
        let desired = fingerprint(&role.name, &role.introduction, &role.groups, &rules)?;
        let decision = decide_template_resource(current.as_deref(), &desired, baseline, false);
        anyhow::ensure!(
            decision.reason().is_none() && decision != TemplateMergeDecision::RecoverCommitted,
            "portable_template_role_conflict:{code}:{}",
            decision.reason().unwrap_or("pending_write")
        );
        plan.push(RolePlan {
            role,
            target,
            rules,
            item: PlannedTemplateResource {
                desired: ProjectedTemplateResource {
                    key,
                    target_id: target.map(|id| id.to_string()).unwrap_or_default(),
                    value: serde_json::Value::Null,
                    fingerprint: desired,
                },
                current_fingerprint: current,
                baseline_generation: baseline.map(|b| b.generation),
                decision,
            },
        });
    }
    Ok(plan)
}

pub async fn preview_portable_roles(
    repository: &impl RoleRepository,
    actor: &domain::ActorContext,
    package: &PortableTemplatePackage,
    baselines: &[TemplateResourceBaseline],
    preview: &mut PortableTemplatePreview,
) -> Result<()> {
    if !preview.valid {
        return Ok(());
    }
    match plan_roles(repository, actor, package, baselines).await {
        Ok(plan) => {
            for entry in plan {
                let mut effect = entry.item.effect();
                effect.target_id = entry.target.map(|id| id.to_string());
                preview.effects.push(effect);
            }
        }
        Err(error) => {
            preview.valid = false;
            preview.failures.push(error.to_string());
        }
    }
    Ok(())
}

impl<R: PortableTemplateInstallRepository> PortableTemplateInstallService<R> {
    pub(super) async fn install_roles(
        &self,
        actor: &domain::ActorContext,
        package: &PortableTemplatePackage,
        scope: &TemplateBaselineScope,
        baselines: &[TemplateResourceBaseline],
        result: &mut PortableTemplateInstallResult,
    ) -> Result<()> {
        if package.roles.is_empty() {
            return Ok(());
        }
        let fresh =
            RoleRepository::load_actor_context_for_user(&self.repository, actor.user_id).await?;
        anyhow::ensure!(
            fresh.user_id == actor.user_id && fresh.current_workspace_id == scope.workspace_id,
            "portable_template_role_actor_changed"
        );
        let owner = RoleService::new(self.repository.clone());
        for RolePlan {
            role,
            target,
            rules,
            mut item,
        } in plan_roles(&self.repository, &fresh, package, baselines).await?
        {
            if item.decision == TemplateMergeDecision::Unchanged {
                continue;
            }
            let actor_user_id = fresh.user_id;
            let workspace_id = fresh.current_workspace_id;
            let code = &role.code;
            if target.is_some() {
                owner
                    .update_role(UpdateRoleCommand {
                        actor_user_id,
                        role_code: code.clone(),
                        name: role.name.clone(),
                        introduction: role.introduction.clone(),
                        auto_grant_new_permissions: Some(false),
                        is_default_member_role: Some(false),
                    })
                    .await?;
            } else {
                owner
                    .create_role(CreateRoleCommand {
                        actor_user_id,
                        code: code.clone(),
                        name: role.name.clone(),
                        introduction: role.introduction.clone(),
                        auto_grant_new_permissions: false,
                        is_default_member_role: false,
                    })
                    .await?;
            }
            // Native typed policy owner; no synthetic inventory or implicit group grants.
            let policy = self
                .repository
                .replace_role_console_policy(&ReplaceRoleConsolePolicyInput {
                    actor_user_id,
                    workspace_id,
                    role_code: code.clone(),
                    groups: role.groups.clone(),
                })
                .await?;
            anyhow::ensure!(
                target.is_none_or(|id| id == policy.role_id()),
                "portable_template_role_identity_changed:{code}"
            );
            RoleRepository::append_audit_log(
                &self.repository,
                &crate::audit::audit_log(
                    Some(workspace_id),
                    Some(actor_user_id),
                    "role",
                    Some(policy.role_id()),
                    "role.console_policy_replaced",
                    serde_json::json!({"code":code,"template_id":scope.template_id}),
                ),
            )
            .await?;
            let saved = owner
                .replace_role_application_scope(ReplaceRoleApplicationScopeCommand {
                    actor_user_id,
                    role_code: code.clone(),
                    locale: "en_US".into(),
                    rules,
                })
                .await?;
            let actual = fingerprint(
                &role.name,
                &role.introduction,
                policy.groups(),
                &saved.rules,
            )?;
            anyhow::ensure!(
                actual == item.desired.fingerprint,
                "portable_template_role_write_mismatch:{code}"
            );
            item.desired.target_id = policy.role_id().to_string();
            self.record_applied(scope, &item, &item.desired, &actual, result)
                .await?;
        }
        Ok(())
    }
}
