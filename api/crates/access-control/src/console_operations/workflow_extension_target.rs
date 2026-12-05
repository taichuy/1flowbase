use super::*;

/// A configurable policy target for published HTTP methods, not a mounted console route.
/// Keeping its routes empty prevents a permission setting from creating a console proxy.
pub struct WorkflowExtensionTarget;
impl WorkflowExtensionTarget {
    pub const ID: &'static str = "invoke_workflow_extension";
    pub const SUMMARY: &'static str = "Invoke a workflow extension";
    pub const DESCRIPTION: &'static str =
        "Invoke a published workflow HTTP extension within the role's workflow extension scope.";
    pub const TEXTS: [(&'static str, &'static str); 2] = [
        (Self::SUMMARY, "调用工作流扩展"),
        (
            Self::DESCRIPTION,
            "在角色的工作流扩展范围内调用已发布的 HTTP 扩展。",
        ),
    ];
    pub fn route() -> ConsoleRouteBinding {
        ConsoleRouteBinding {
            method: "*".into(),
            path: "/api/ex/{slug}".into(),
        }
    }
    pub(super) fn registration(
        owner: ConsoleOperationOwner,
        order: i32,
    ) -> ConsoleOperationRegistration {
        ConsoleOperationRegistration {
            root_workspace_only: false,
            operation_id: Self::ID.into(),
            authorization_profile_id: None,
            owner,
            lifecycle: SettingsFeatureLifecycle::Active,
            policy_group: ConsolePolicyGroup::SettingsFeature(
                crate::SYSTEM_APPLICATIONS_SETTINGS_FEATURE_ID.into(),
            ),
            order,
            routes: Vec::new(),
            authorization: ConsoleAuthorization::Simple,
        }
    }
}
