use crate::{
    ConsoleAuthorization, ConsoleInterfaceRegistration, ConsoleLocaleCatalogContribution,
    ConsoleLocaleText, ConsoleOperationOwner, ConsoleOperationRegistration,
    ConsoleOperationRegistry, ConsolePolicyGroup, ConsoleRouteAssemblyBinding, ConsoleRouteBinding,
    ConsoleRouteOwnership, ResourceAccessAction, ResourceAccessRegistration,
    ResourceAccessScopeKind, SettingsApiRoute, SettingsFeatureConsoleSurface,
    SettingsFeatureLifecycle, SettingsFeatureOwner, SettingsFeatureOwnerKind,
    SettingsFeatureRegistration, SettingsFeatureRegistry,
};

fn owner(kind: SettingsFeatureOwnerKind, owner_id: &str) -> ConsoleOperationOwner {
    ConsoleOperationOwner {
        kind,
        owner_id: owner_id.to_string(),
        version: "1.0.0".to_string(),
    }
}

fn settings_feature(feature_id: &str, method: &str, path: &str) -> SettingsFeatureRegistration {
    SettingsFeatureRegistration {
        root_workspace_only: false,
        feature_id: feature_id.to_string(),
        owner: SettingsFeatureOwner {
            kind: SettingsFeatureOwnerKind::Core,
            owner_id: "boot-core".to_string(),
            version: "1.0.0".to_string(),
        },
        lifecycle: SettingsFeatureLifecycle::Active,
        console_surface: SettingsFeatureConsoleSurface {
            route_id: format!("settings.{feature_id}"),
            surface_key: feature_id.to_string(),
            path: format!("/settings/{feature_id}"),
            label_key: format!("settings.{feature_id}.label"),
            description_key: format!("settings.{feature_id}.description"),
            order: 100,
        },
        api_routes: vec![SettingsApiRoute {
            method: method.to_string(),
            path: path.to_string(),
        }],
    }
}

fn route(method: &str, path: &str) -> ConsoleRouteBinding {
    ConsoleRouteBinding {
        method: method.to_string(),
        path: path.to_string(),
    }
}

fn interface(
    interface_id: &str,
    method: &str,
    path: &str,
    summary: &str,
    description: &str,
) -> ConsoleInterfaceRegistration {
    ConsoleInterfaceRegistration {
        interface_id: interface_id.to_string(),
        route: route(method, path),
        summary: summary.to_string(),
        description: description.to_string(),
    }
}

fn assembled_route(
    method: &str,
    path: &str,
    ownership: ConsoleRouteOwnership,
) -> ConsoleRouteAssemblyBinding {
    ConsoleRouteAssemblyBinding {
        route: route(method, path),
        ownership,
    }
}

fn operation(
    operation_id: &str,
    policy_group: ConsolePolicyGroup,
    authorization: ConsoleAuthorization,
    routes: Vec<ConsoleRouteBinding>,
) -> ConsoleOperationRegistration {
    ConsoleOperationRegistration {
        root_workspace_only: false,
        operation_id: operation_id.to_string(),
        authorization_profile_id: None,
        owner: owner(SettingsFeatureOwnerKind::Core, "boot-core"),
        lifecycle: SettingsFeatureLifecycle::Active,
        policy_group,
        order: 100,
        routes,
        authorization,
    }
}

fn locale_text(reference: &str, en_us: &str, zh_hans: &str) -> ConsoleLocaleText {
    ConsoleLocaleText {
        reference: reference.to_string(),
        en_us: en_us.to_string(),
        zh_hans: zh_hans.to_string(),
    }
}

fn complete_locale_catalog() -> ConsoleLocaleCatalogContribution {
    ConsoleLocaleCatalogContribution {
        owner: owner(SettingsFeatureOwnerKind::Core, "boot-core"),
        lifecycle: SettingsFeatureLifecycle::Active,
        texts: vec![
            locale_text(
                "settings.system.applications.label",
                "Application management",
                "应用管理",
            ),
            locale_text(
                "settings.system.applications.description",
                "Application management operations",
                "应用管理操作",
            ),
            locale_text("Full access", "Full access", "完全开放"),
            locale_text(
                "Grant every operation in this group",
                "Grant every operation in this group",
                "授予此组中的全部操作",
            ),
            locale_text("Custom access", "Custom access", "自定义"),
            locale_text(
                "Choose operations and row scopes individually",
                "Choose operations and row scopes individually",
                "逐项选择操作和行范围",
            ),
            locale_text("Disabled", "Disabled", "关闭"),
            locale_text(
                "Do not grant this operation",
                "Do not grant this operation",
                "不授予此操作",
            ),
            locale_text("Own records", "Own records", "仅自己"),
            locale_text(
                "Allow records created by the current user",
                "Allow records created by the current user",
                "允许当前用户创建的记录",
            ),
            locale_text("Current workspace", "Current workspace", "当前空间"),
            locale_text(
                "Allow records in the current workspace",
                "Allow records in the current workspace",
                "允许当前工作区中的记录",
            ),
        ],
        plugin_groups: vec![],
        policy_groups: vec![],
    }
}

fn applications_settings_registry() -> SettingsFeatureRegistry {
    SettingsFeatureRegistry::compile([settings_feature(
        "system.applications",
        "GET",
        "/api/console/settings/applications",
    )])
    .expect("settings fixture must compile")
}

fn applications_settings_access_operation() -> ConsoleOperationRegistration {
    operation(
        "settings.applications.view",
        ConsolePolicyGroup::SettingsFeature("system.applications".to_string()),
        ConsoleAuthorization::Simple,
        vec![route("GET", "/api/console/settings/applications")],
    )
}

// AC-009: all display references must be compiled before a catalog can serve either locale.
#[test]
fn ac_009_compiled_locale_catalog_rejects_missing_empty_duplicate_and_unreferenced_references() {
    let settings_registry = applications_settings_registry();
    let registration = operation(
        "applications.create",
        ConsolePolicyGroup::SettingsFeature("system.applications".to_string()),
        ConsoleAuthorization::Simple,
        vec![route("POST", "/api/console/applications")],
    );

    let missing = ConsoleOperationRegistry::compile_with_locale_catalog(
        &settings_registry,
        [
            applications_settings_access_operation(),
            registration.clone(),
        ],
        [],
        [],
    )
    .expect_err("missing locale references must fail registry compilation");
    assert!(missing.to_string().contains("missing locale reference"));

    let mut empty = complete_locale_catalog();
    empty.texts[0].zh_hans.clear();
    let empty = ConsoleOperationRegistry::compile_with_locale_catalog(
        &settings_registry,
        [
            applications_settings_access_operation(),
            registration.clone(),
        ],
        [],
        [empty],
    )
    .expect_err("empty locale text must fail registry compilation");
    assert!(empty.to_string().contains("empty locale text"));

    let mut duplicate = complete_locale_catalog();
    duplicate.texts.push(locale_text(
        "settings.system.applications.label",
        "Application management again",
        "再次管理应用",
    ));
    let duplicate = ConsoleOperationRegistry::compile_with_locale_catalog(
        &settings_registry,
        [
            applications_settings_access_operation(),
            registration.clone(),
        ],
        [],
        [duplicate],
    )
    .expect_err("duplicate locale references must fail registry compilation");
    assert!(duplicate.to_string().contains("duplicate locale reference"));

    let mut unreferenced = complete_locale_catalog();
    unreferenced.texts.push(locale_text(
        "console.unused.label",
        "Unused text",
        "未使用文案",
    ));
    let unreferenced = ConsoleOperationRegistry::compile_with_locale_catalog(
        &settings_registry,
        [applications_settings_access_operation(), registration],
        [],
        [unreferenced],
    )
    .expect_err("unreferenced locale text must fail registry compilation");
    let message = unreferenced.to_string();
    assert!(
        message.contains("unreferenced locale reference"),
        "{message}"
    );
}

#[test]
fn settings_feature_routes_require_explicit_single_interface_operations() {
    let mut feature = settings_feature(
        "system.files",
        "GET",
        "/api/console/settings/files/storages",
    );
    feature.api_routes.push(SettingsApiRoute {
        method: "POST".to_string(),
        path: "/api/console/settings/files/storages".to_string(),
    });
    let settings_registry =
        SettingsFeatureRegistry::compile([feature]).expect("settings fixture must compile");

    let error = ConsoleOperationRegistry::compile(
        &settings_registry,
        [operation(
            "file_storages.create",
            ConsolePolicyGroup::SettingsFeature("system.files".to_string()),
            ConsoleAuthorization::Simple,
            vec![route("POST", "/api/console/settings/files/storages")],
        )],
        [],
    )
    .expect_err("an unclaimed Settings API route must fail closed");
    let message = error.to_string();
    assert!(
        message.contains("system.files") && message.contains("route"),
        "{message}"
    );
}

// Issue #1485 AC-006: one role-facing permission switch must never control multiple routes.
#[test]
fn ac_006_configurable_operation_requires_exactly_one_route() {
    let settings_registry = applications_settings_registry();
    let error = ConsoleOperationRegistry::compile(
        &settings_registry,
        [operation(
            "applications.view",
            ConsolePolicyGroup::SettingsFeature("system.applications".to_string()),
            ConsoleAuthorization::Simple,
            vec![
                route("GET", "/api/console/applications"),
                route("GET", "/api/console/applications/{application_id}"),
            ],
        )],
        [],
    )
    .expect_err("configurable operation with multiple routes must fail compilation");

    assert!(error
        .to_string()
        .contains("must bind exactly one console route"));
}

#[test]
fn ac_001_core_and_host_extension_compile_one_operation_resource_route_inventory() {
    let settings_registry = applications_settings_registry();
    let mut host_scan = operation(
        "file-security.scan",
        ConsolePolicyGroup::Other("other.general".to_string()),
        ConsoleAuthorization::ResourceAction {
            resource_code: "file-security.secured-files".to_string(),
            action_code: "scan".to_string(),
        },
        vec![route("POST", "/api/console/secured-files/{file_id}/scan")],
    );
    host_scan.owner = owner(SettingsFeatureOwnerKind::HostExtension, "file-security");

    let resources = [ResourceAccessRegistration {
        resource_code: "file-security.secured-files".to_string(),
        owner: owner(SettingsFeatureOwnerKind::HostExtension, "file-security"),
        lifecycle: SettingsFeatureLifecycle::Active,
        scope_kind: ResourceAccessScopeKind::Workspace,
        identity_field: "id".to_string(),
        scope_field: Some("scope_id".to_string()),
        owner_field: Some("created_by".to_string()),
        label_ref: "resources.secured_files.label".to_string(),
        description_ref: Some("resources.secured_files.description".to_string()),
        actions: vec![ResourceAccessAction {
            action_code: "scan".to_string(),
            label_ref: "resources.secured_files.actions.scan.label".to_string(),
            description_ref: None,
        }],
    }];

    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "applications.publish",
                ConsolePolicyGroup::SettingsFeature("system.applications".to_string()),
                ConsoleAuthorization::Simple,
                vec![route(
                    "POST",
                    "/api/console/applications/{application_id}/publish",
                )],
            ),
            host_scan,
        ],
        resources,
    )
    .expect("shared Core/HostExtension registry must compile");

    let operation_ids = registry
        .inventory()
        .operations
        .iter()
        .map(|operation| operation.operation_id.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        operation_ids,
        vec![
            "applications.publish",
            "file-security.scan",
            "settings.applications.view",
        ]
    );
    assert_eq!(registry.inventory().resources[0].identity_field, "id");
    assert_eq!(
        registry.inventory().resources[0].scope_field.as_deref(),
        Some("scope_id")
    );
    assert_eq!(
        registry.inventory().resources[0].owner_field.as_deref(),
        Some("created_by")
    );

    let settings_access = registry
        .access_for_console_route("GET", "/api/console/settings/applications")
        .expect("#1256 Settings API ownership must be projected, not copied");
    assert_eq!(settings_access.operation_id, "settings.applications.view");
    assert_eq!(
        settings_access.policy_group,
        &ConsolePolicyGroup::SettingsFeature("system.applications".to_string())
    );
}

#[test]
fn ac_002_console_route_assembly_literal_specificity_resolves_before_parameter_route() {
    let settings_registry = applications_settings_registry();
    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "applications.read",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Authenticated,
                vec![route("GET", "/api/console/applications/{id}")],
            ),
            operation(
                "applications.create",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Simple,
                vec![route("GET", "/api/console/applications/catalog")],
            ),
        ],
        [],
    )
    .expect("a literal route must be allowed to specialize a parameter route");

    assert_eq!(
        registry
            .access_for_console_route("GET", "/api/console/applications/catalog")
            .unwrap()
            .operation_id,
        "applications.create"
    );
    assert_eq!(
        registry
            .access_for_console_route(
                "GET",
                "/api/console/applications/00000000-0000-0000-0000-000000000001",
            )
            .unwrap()
            .operation_id,
        "applications.read"
    );
}

#[test]
fn ac_002_console_route_assembly_fails_closed_for_ambiguous_or_unregistered_routes() {
    let settings_registry = applications_settings_registry();
    let duplicate_templates = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "applications.read",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Authenticated,
                vec![route("GET", "/api/console/applications/{id}")],
            ),
            operation(
                "applications.inspect",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Simple,
                vec![route("GET", "/api/console/applications/{application_id}")],
            ),
        ],
        [],
    )
    .unwrap_err();
    assert!(duplicate_templates
        .to_string()
        .contains("duplicate console route ownership"));

    let crossing_specificity = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "applications.read-catalog",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Authenticated,
                vec![route("GET", "/api/console/applications/{id}/catalog")],
            ),
            operation(
                "applications.inspect-section",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Simple,
                vec![route("GET", "/api/console/applications/special/{section}")],
            ),
        ],
        [],
    )
    .unwrap_err();
    assert!(crossing_specificity
        .to_string()
        .contains("duplicate console route ownership"));

    let dangling_feature = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "missing-feature.operation",
                ConsolePolicyGroup::SettingsFeature("system.missing".to_string()),
                ConsoleAuthorization::Simple,
                vec![route("POST", "/api/console/missing-feature/run")],
            ),
        ],
        [],
    )
    .unwrap_err();
    assert!(dangling_feature
        .to_string()
        .contains("unknown settings feature"));

    let dangling_action = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "applications.update",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::ResourceAction {
                    resource_code: "applications".to_string(),
                    action_code: "update".to_string(),
                },
                vec![route("PATCH", "/api/console/applications/{id}")],
            ),
        ],
        [],
    )
    .unwrap_err();
    assert!(dangling_action
        .to_string()
        .contains("unknown resource action"));

    let mut inactive = operation(
        "inactive.operation",
        ConsolePolicyGroup::Other("other.general".to_string()),
        ConsoleAuthorization::Simple,
        vec![route("POST", "/api/console/inactive/run")],
    );
    inactive.lifecycle = SettingsFeatureLifecycle::Inactive;
    let inactive_owner = ConsoleOperationRegistry::compile(
        &settings_registry,
        [applications_settings_access_operation(), inactive],
        [],
    )
    .unwrap_err();
    assert!(inactive_owner
        .to_string()
        .contains("inactive operation inactive.operation"));

    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [applications_settings_access_operation()],
        [],
    )
    .unwrap();
    assert!(registry
        .access_for_console_route("GET", "/api/console/unregistered")
        .unwrap_err()
        .to_string()
        .contains("unregistered console route"));
    assert!(registry
        .validate_console_route_coverage([assembled_route(
            "GET",
            "/api/console/unregistered",
            ConsoleRouteOwnership::Authenticated,
        )])
        .unwrap_err()
        .to_string()
        .contains("missing compiled ownership"));
}

#[test]
fn ac_002_console_route_assembly_rejects_duplicate_ownership() {
    let settings_registry = applications_settings_registry();
    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [applications_settings_access_operation()],
        [],
    )
    .unwrap();
    let duplicate = registry
        .validate_console_route_coverage([
            assembled_route(
                "GET",
                "/api/console/settings/applications",
                ConsoleRouteOwnership::ConsoleOperation("settings.applications.view".to_string()),
            ),
            assembled_route(
                "GET",
                "/api/console/settings/applications",
                ConsoleRouteOwnership::Authenticated,
            ),
        ])
        .unwrap_err();

    assert!(duplicate
        .to_string()
        .contains("duplicate assembled console route ownership"));
}

#[test]
fn explicit_console_operation_can_retain_authenticated_authorization() {
    let settings_registry = applications_settings_registry();
    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "frontstage.pages.view",
                ConsolePolicyGroup::Other("other.frontstage".to_string()),
                ConsoleAuthorization::Authenticated,
                vec![route("GET", "/api/console/frontstage/pages")],
            ),
        ],
        [],
    )
    .unwrap();

    registry
        .validate_console_route_coverage([
            assembled_route(
                "GET",
                "/api/console/settings/applications",
                ConsoleRouteOwnership::ConsoleOperation("settings.applications.view".to_string()),
            ),
            assembled_route(
                "GET",
                "/api/console/frontstage/pages",
                ConsoleRouteOwnership::ConsoleOperation("frontstage.pages.view".to_string()),
            ),
        ])
        .unwrap();
    let access = registry
        .access_for_console_route("GET", "/api/console/frontstage/pages")
        .unwrap();
    assert_eq!(access.operation_id, "frontstage.pages.view");
    assert_eq!(access.authorization, &ConsoleAuthorization::Authenticated);
}

#[test]
fn ac_002_console_route_assembly_rejects_unmounted_compiled_route() {
    let settings_registry = applications_settings_registry();
    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [applications_settings_access_operation()],
        [],
    )
    .unwrap();
    let unmounted = registry.validate_console_route_coverage([]).unwrap_err();

    assert!(unmounted
        .to_string()
        .contains("compiled console route ownership is not mounted"));
    assert!(unmounted
        .to_string()
        .contains("GET /api/console/settings/applications"));
}

#[test]
fn ac_003_other_to_settings_feature_changes_only_compiled_grouping() {
    let settings_registry = applications_settings_registry();
    let other = operation(
        "applications.publish",
        ConsolePolicyGroup::Other("other.general".to_string()),
        ConsoleAuthorization::Simple,
        vec![route(
            "POST",
            "/api/console/applications/{application_id}/publish",
        )],
    );
    let baseline = ConsoleOperationRegistry::compile(
        &settings_registry,
        [applications_settings_access_operation(), other.clone()],
        [],
    )
    .expect("Other registration must compile");
    let mut grouped = other;
    grouped.policy_group = ConsolePolicyGroup::SettingsFeature("system.applications".to_string());
    let current = ConsoleOperationRegistry::compile(
        &settings_registry,
        [applications_settings_access_operation(), grouped],
        [],
    )
    .expect("SettingsFeature registration must compile");

    let before = baseline
        .access_for_console_route(
            "POST",
            "/api/console/applications/01J00000000000000000000000/publish",
        )
        .unwrap();
    let after = current
        .access_for_console_route(
            "POST",
            "/api/console/applications/01J00000000000000000000000/publish",
        )
        .unwrap();
    assert_eq!(before.operation_id, after.operation_id);
    assert_eq!(before.authorization, after.authorization);

    let diff = current.diff(&baseline);
    assert!(diff.added_operations.is_empty());
    assert!(diff.removed_operations.is_empty());
    assert!(diff.changed_operations.is_empty());
    assert_eq!(diff.policy_group_changes.len(), 1);
    assert_eq!(
        diff.policy_group_changes[0].operation_id,
        "applications.publish"
    );
}

#[test]
fn ac_007_non_crud_simple_operation_and_authenticated_route_are_explicit() {
    let settings_registry = applications_settings_registry();
    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [
            applications_settings_access_operation(),
            operation(
                "applications.publish",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Simple,
                vec![route(
                    "POST",
                    "/api/console/applications/{application_id}/publish",
                )],
            ),
            operation(
                "session.profile.read",
                ConsolePolicyGroup::Other("other.general".to_string()),
                ConsoleAuthorization::Authenticated,
                vec![route("GET", "/api/console/session/profile")],
            ),
        ],
        [],
    )
    .unwrap();

    assert_eq!(
        registry
            .access_for_console_route(
                "POST",
                "/api/console/applications/01J00000000000000000000000/publish",
            )
            .unwrap()
            .authorization,
        &ConsoleAuthorization::Simple
    );
    assert_eq!(
        registry
            .access_for_console_route("GET", "/api/console/session/profile")
            .unwrap()
            .authorization,
        &ConsoleAuthorization::Authenticated
    );
}

#[test]
fn ac_003_interface_metadata_rejects_missing_duplicate_blank_and_non_english_entries() {
    let compile_registry = || {
        let settings_registry = applications_settings_registry();
        ConsoleOperationRegistry::compile(
            &settings_registry,
            [operation(
                "settings.applications.view",
                ConsolePolicyGroup::SettingsFeature("system.applications".to_string()),
                ConsoleAuthorization::Simple,
                vec![route("GET", "/api/console/settings/applications")],
            )],
            [],
        )
        .unwrap()
    };

    let missing = compile_registry()
        .with_interface_metadata([])
        .expect_err("every compiled Console route requires interface metadata");
    assert!(missing.to_string().contains("missing interface metadata"));

    let duplicate_id = compile_registry()
        .with_interface_metadata([
            interface(
                "get_settings_applications",
                "GET",
                "/api/console/settings/applications",
                "Get application settings",
                "Get application settings in the system backend.",
            ),
            interface(
                "get_settings_applications",
                "GET",
                "/api/console/settings/applications",
                "Get application settings again",
                "Get application settings again in the system backend.",
            ),
        ])
        .expect_err("interface IDs must be unique");
    assert!(duplicate_id.to_string().contains("duplicate interface_id"));

    let duplicate_route = compile_registry()
        .with_interface_metadata([
            interface(
                "get_settings_applications",
                "GET",
                "/api/console/settings/applications",
                "Get application settings",
                "Get application settings in the system backend.",
            ),
            interface(
                "read_settings_applications",
                "GET",
                "/api/console/settings/applications",
                "Read application settings",
                "Read application settings in the system backend.",
            ),
        ])
        .expect_err("each Console route has exactly one interface entry");
    assert!(duplicate_route
        .to_string()
        .contains("duplicate interface metadata route"));

    for (summary, description, expected) in [
        ("", "Description", "interface summary must not be empty"),
        (
            "Get application settings",
            "",
            "interface description must not be empty",
        ),
        (
            "获取应用设置",
            "Description",
            "metadata must be static English ASCII",
        ),
    ] {
        let error = compile_registry()
            .with_interface_metadata([interface(
                "get_settings_applications",
                "GET",
                "/api/console/settings/applications",
                summary,
                description,
            )])
            .expect_err("invalid interface metadata must fail closed");
        assert!(error.to_string().contains(expected), "{error}");
    }
}

#[test]
fn plugin_groups_cover_only_their_managed_service_settings_routes() {
    let mut feature = settings_feature(
        "acme.calendar.settings",
        "GET",
        "/api/console/acme/calendar",
    );
    feature.owner = owner(SettingsFeatureOwnerKind::ManagedService, "acme.calendar");
    let settings = SettingsFeatureRegistry::compile([feature]).unwrap();
    let mut op = operation(
        "acme.calendar.list",
        ConsolePolicyGroup::Plugin("acme.calendar".into()),
        ConsoleAuthorization::Simple,
        vec![route("GET", "/api/console/acme/calendar")],
    );
    op.owner = owner(SettingsFeatureOwnerKind::ManagedService, "acme.calendar");
    assert!(ConsoleOperationRegistry::compile(&settings, [op.clone()], []).is_ok());

    let mut wrong_owner = op.clone();
    wrong_owner.policy_group = ConsolePolicyGroup::Plugin("other.calendar".into());
    assert!(ConsoleOperationRegistry::compile(&settings, [wrong_owner], []).is_err());
    let mut cross_owner = op.clone();
    cross_owner.owner.owner_id = "other.calendar".into();
    cross_owner.operation_id = "other.calendar.list".into();
    cross_owner.policy_group = ConsolePolicyGroup::Plugin("other.calendar".into());
    assert!(ConsoleOperationRegistry::compile(&settings, [cross_owner], []).is_err());
    let mut wrong_version = op.clone();
    wrong_version.owner.version = "2.0.0".into();
    assert!(ConsoleOperationRegistry::compile(&settings, [wrong_version], []).is_err());
    let mut wrong_kind = op.clone();
    wrong_kind.owner.kind = SettingsFeatureOwnerKind::Core;
    assert!(ConsoleOperationRegistry::compile(&settings, [wrong_kind], []).is_err());
    let mut legacy_group = op.clone();
    legacy_group.policy_group =
        ConsolePolicyGroup::SettingsFeature("acme.calendar.settings".into());
    assert!(ConsoleOperationRegistry::compile(&settings, [legacy_group], []).is_err());
    let mut multi_route = op;
    multi_route
        .routes
        .push(route("POST", "/api/console/acme/calendar"));
    assert!(ConsoleOperationRegistry::compile(&settings, [multi_route], []).is_err());
}

#[test]
fn plugin_group_without_settings_page_is_configurable() {
    let settings = SettingsFeatureRegistry::compile([]).unwrap();
    let mut op = operation(
        "acme.calendar.list",
        ConsolePolicyGroup::Plugin("acme.calendar".into()),
        ConsoleAuthorization::Simple,
        vec![route("GET", "/api/console/acme/calendar")],
    );
    op.owner = owner(SettingsFeatureOwnerKind::ManagedService, "acme.calendar");
    assert!(ConsoleOperationRegistry::compile(&settings, [op], []).is_ok());
}

#[test]
fn plugin_locale_display_requires_the_matching_managed_service_owner() {
    let settings = SettingsFeatureRegistry::compile([]).unwrap();
    let plugin_owner = owner(SettingsFeatureOwnerKind::ManagedService, "acme.calendar");
    let mut op = operation(
        "acme.calendar.list",
        ConsolePolicyGroup::Plugin("acme.calendar".into()),
        ConsoleAuthorization::Simple,
        vec![route("GET", "/api/console/acme/calendar")],
    );
    op.owner = plugin_owner.clone();
    let mut common = complete_locale_catalog();
    common
        .texts
        .retain(|text| !text.reference.starts_with("settings."));
    let contribution = ConsoleLocaleCatalogContribution {
        owner: plugin_owner,
        lifecycle: SettingsFeatureLifecycle::Active,
        texts: vec![
            locale_text("acme.calendar.label", "Calendar", "日历"),
            locale_text(
                "acme.calendar.description",
                "Calendar operations",
                "日历操作",
            ),
        ],
        policy_groups: vec![],
        plugin_groups: vec![crate::ConsoleOtherPolicyGroupDisplay {
            group_id: "acme.calendar".into(),
            label_ref: "acme.calendar.label".into(),
            description_ref: "acme.calendar.description".into(),
        }],
    };
    let registry = ConsoleOperationRegistry::compile_with_locale_catalog(
        &settings,
        [op.clone()],
        [],
        [common.clone(), contribution.clone()],
    )
    .unwrap();
    assert_eq!(
        registry
            .inventory()
            .locale_catalog
            .as_ref()
            .unwrap()
            .policy_group_display(&op.policy_group, "en_US")
            .unwrap()
            .label,
        "Calendar"
    );
    let mut wrong_owner = contribution.clone();
    wrong_owner.owner.owner_id = "other.calendar".into();
    assert!(ConsoleOperationRegistry::compile_with_locale_catalog(
        &settings,
        [op.clone()],
        [],
        [common.clone(), wrong_owner]
    )
    .is_err());
    let mut wrong_kind = contribution;
    wrong_kind.owner.kind = SettingsFeatureOwnerKind::Core;
    assert!(ConsoleOperationRegistry::compile_with_locale_catalog(
        &settings,
        [op],
        [],
        [common, wrong_kind]
    )
    .is_err());
}

#[test]
fn shared_inventory_reuses_same_arc_allocation_within_registry() {
    let settings_registry = applications_settings_registry();
    let registry = ConsoleOperationRegistry::compile(
        &settings_registry,
        [operation(
            "settings.applications.view",
            ConsolePolicyGroup::SettingsFeature("system.applications".to_string()),
            ConsoleAuthorization::Simple,
            vec![route("GET", "/api/console/settings/applications")],
        )],
        [],
    )
    .unwrap()
    .with_interface_metadata([interface(
        "get_settings_applications",
        "GET",
        "/api/console/settings/applications",
        "List applications",
        "List settings applications",
    )])
    .unwrap();
    let first = registry.shared_inventory();
    let second = registry.shared_inventory();
    assert!(std::sync::Arc::ptr_eq(&first, &second));
    assert!(std::ptr::eq(first.as_ref(), registry.inventory()));
    assert_eq!(first.interfaces.len(), 1);
}

#[test]
fn a_route_registration_cannot_impersonate_the_published_workflow_policy_target() {
    let forged = operation(
        crate::WorkflowExtensionTarget::ID,
        ConsolePolicyGroup::SettingsFeature("system.applications".into()),
        ConsoleAuthorization::Simple,
        Vec::new(),
    );
    let error = ConsoleOperationRegistry::compile(
        &applications_settings_registry(),
        [applications_settings_access_operation(), forged],
        [],
    )
    .unwrap_err();
    assert!(error
        .to_string()
        .contains("must own at least one console route"));
}

#[test]
fn console_routes_cannot_claim_the_published_target_id_or_profile() {
    for claim_id in [true, false] {
        let mut registration = applications_settings_access_operation();
        if claim_id {
            registration.operation_id = crate::WorkflowExtensionTarget::ID.into();
        } else {
            registration.authorization_profile_id = Some(crate::WorkflowExtensionTarget::ID.into());
        }
        let error = ConsoleOperationRegistry::compile(
            &applications_settings_registry(),
            [registration],
            [],
        )
        .unwrap_err();
        assert!(error
            .to_string()
            .contains("cannot bind the published workflow policy"));
    }
}
