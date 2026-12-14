use std::collections::BTreeSet;

use access_control::{
    ConsoleAuthorization, ConsolePolicyGroup, ConsoleRouteAssemblyBinding, ConsoleRouteBinding,
    ConsoleRouteOwnership, SYSTEM_ROLES_SETTINGS_FEATURE_ID,
};
use api_server::{
    app,
    app_state::compile_core_settings_feature_registry,
    routes::console_route_assembly::{
        compile_migrated_core_console_operation_registry, migrated_core_console_contract_bindings,
        migrated_core_console_route_assembly,
    },
};
use axum::{
    body::Body,
    http::{Request, StatusCode},
};
use tower::ServiceExt;

fn assembled_route(
    method: &str,
    path: &str,
    ownership: ConsoleRouteOwnership,
) -> ConsoleRouteAssemblyBinding {
    ConsoleRouteAssemblyBinding {
        route: ConsoleRouteBinding {
            method: method.to_string(),
            path: path.to_string(),
        },
        ownership,
    }
}

#[tokio::test]
async fn ac_002_console_health_is_compiled_and_not_exposed_by_the_base_router() {
    let base_router = app();
    let public_health = base_router
        .clone()
        .oneshot(
            Request::builder()
                .uri("/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let console_health = base_router
        .oneshot(
            Request::builder()
                .uri("/api/console/health")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(public_health.status(), StatusCode::OK);
    assert_eq!(console_health.status(), StatusCode::NOT_FOUND);
    assert!(migrated_core_console_route_assembly()
        .bindings()
        .iter()
        .any(|binding| {
            binding.route.method == "GET"
                && binding.route.path == "/api/console/health"
                && binding.ownership == ConsoleRouteOwnership::Authenticated
        }));
}

#[test]
fn ac_003_unknown_core_operation_metadata_fails_instead_of_becoming_other() {
    let settings = compile_core_settings_feature_registry().unwrap();
    let mut bindings = migrated_core_console_contract_bindings();
    bindings.push(assembled_route(
        "GET",
        "/api/console/unknown-core-operation",
        ConsoleRouteOwnership::ConsoleOperation("core.unknown".to_string()),
    ));

    let error = compile_migrated_core_console_operation_registry(&settings, &bindings)
        .expect_err("an operation without an explicit Core specification must fail closed");

    assert!(error
        .to_string()
        .contains("no explicit Core or HostExtension operation specification for core.unknown"));
}

#[test]
fn ac_003_every_console_route_is_owned_by_a_compiled_authorization_operation() {
    let settings = compile_core_settings_feature_registry().unwrap();
    let bindings = migrated_core_console_contract_bindings();
    let registry = compile_migrated_core_console_operation_registry(&settings, &bindings).unwrap();
    let mut expected_profile_ids = BTreeSet::new();

    for binding in &bindings {
        match &binding.ownership {
            ConsoleRouteOwnership::Authenticated => {
                expected_profile_ids.insert("core.authenticated");
            }
            ConsoleRouteOwnership::ConsoleOperation(operation_id) => {
                // The two controls own separate routes but reuse the delete grant.
                let profile = match operation_id.as_str() {
                    "stop_application_deletion" | "resume_application_deletion" => {
                        let operation = registry
                            .inventory()
                            .operations
                            .iter()
                            .find(|op| op.operation_id == *operation_id)
                            .expect("deletion control must own a compiled operation");
                        assert_eq!(
                            operation.routes.as_slice(),
                            std::slice::from_ref(&binding.route)
                        );
                        assert_eq!(
                            operation.authorization_profile_id,
                            access_control::APPLICATIONS_DELETE_OPERATION_ID
                        );
                        access_control::APPLICATIONS_DELETE_OPERATION_ID
                    }
                    id => id,
                };
                expected_profile_ids.insert(profile);
            }
        }
    }

    expected_profile_ids.insert(access_control::WorkflowExtensionTarget::ID);
    let compiled_profile_ids = registry
        .inventory()
        .operations
        .iter()
        .map(|operation| operation.authorization_profile_id.as_str())
        .collect::<BTreeSet<_>>();
    assert_eq!(compiled_profile_ids, expected_profile_ids);
}

#[test]
fn ac_003_005_all_console_routes_have_distinct_static_english_interface_metadata() {
    let settings = compile_core_settings_feature_registry().unwrap();
    let bindings = migrated_core_console_contract_bindings();
    let registry = compile_migrated_core_console_operation_registry(&settings, &bindings).unwrap();

    assert_eq!(
        registry.inventory().interfaces.len(),
        bindings.len(),
        "every assembled /api/console route must have one interface metadata entry"
    );
    assert!(registry.inventory().interfaces.iter().all(|interface| {
        !interface.summary.trim().is_empty()
            && !interface.description.trim().is_empty()
            && interface.summary.is_ascii()
            && interface.description.is_ascii()
            && !interface.description.ends_with(" in the system backend.")
            && domain::CatalogMessageIdentity::new(interface.description.as_str()).is_ok()
    }));

    let user_api_key_interfaces = registry
        .inventory()
        .interfaces
        .iter()
        .filter(|interface| {
            interface
                .route
                .path
                .starts_with("/api/console/user-api-keys")
        })
        .collect::<Vec<_>>();
    assert_eq!(user_api_key_interfaces.len(), 4);
    assert_eq!(
        user_api_key_interfaces
            .iter()
            .map(|interface| interface.summary.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        4
    );
    assert_eq!(
        user_api_key_interfaces
            .iter()
            .map(|interface| interface.description.as_str())
            .collect::<BTreeSet<_>>()
            .len(),
        4
    );
}

#[test]
fn valid_operation_summary_does_not_document_an_unknown_method_and_path() {
    let settings = compile_core_settings_feature_registry().unwrap();
    let mut bindings = migrated_core_console_contract_bindings();
    let binding = bindings
        .iter_mut()
        .find(|binding| {
            binding.ownership
                == ConsoleRouteOwnership::ConsoleOperation("billing.pricing_rules.delete".into())
        })
        .expect("registered pricing rule deletion");
    // Keep the registered operation ID, hence its valid English summary, unchanged.
    binding.route.path.push_str("/undocumented");
    let error = compile_migrated_core_console_operation_registry(&settings, &bindings)
        .expect_err("an operation summary cannot substitute for its route description");
    assert!(
        error.to_string().contains("interface description"),
        "{error}"
    );
}

#[test]
fn ac_009_core_compiled_catalog_resolves_every_active_display_reference_in_both_locales() {
    let settings = compile_core_settings_feature_registry().unwrap();
    let bindings = migrated_core_console_contract_bindings();
    let registry = compile_migrated_core_console_operation_registry(&settings, &bindings).unwrap();
    let catalog = registry
        .inventory()
        .locale_catalog
        .as_ref()
        .expect("Core registry must compile its locale catalog");

    for locale in ["en_US", "zh_Hans"] {
        for operation in &registry.inventory().operations {
            assert!(catalog
                .policy_group_display(&operation.policy_group, locale)
                .is_ok());
        }
        for resource in &registry.inventory().resources {
            assert!(catalog
                .text(locale, &resource.label_ref)
                .is_some_and(|text| !text.trim().is_empty()));
            let description_ref = resource
                .description_ref
                .as_deref()
                .expect("Core resource descriptions are compiled");
            assert!(catalog
                .text(locale, description_ref)
                .is_some_and(|text| !text.trim().is_empty()));
            for action in &resource.actions {
                assert!(catalog
                    .text(locale, &action.label_ref)
                    .is_some_and(|text| !text.trim().is_empty()));
                let description_ref = action
                    .description_ref
                    .as_deref()
                    .expect("Core resource action descriptions are compiled");
                assert!(catalog
                    .text(locale, description_ref)
                    .is_some_and(|text| !text.trim().is_empty()));
            }
        }
        assert_eq!(
            catalog
                .group_strategy_options(locale)
                .unwrap()
                .into_iter()
                .map(|option| option.value)
                .collect::<Vec<_>>(),
            vec!["full", "custom"]
        );
        assert_eq!(
            catalog
                .row_scope_options(locale)
                .unwrap()
                .into_iter()
                .map(|option| option.value)
                .collect::<Vec<_>>(),
            vec!["disabled", "own", "scope_all"]
        );
    }
}

// AC-002 / AC-009: routes with distinct authorization meanings must not be collapsed before
// legacy grants are mapped. The compiled inventory, rather than a URL heuristic, is the source
// of truth for these classifications.
#[test]
fn ac_002_009_operation_semantics_are_explicit_before_legacy_mapping() {
    let settings = compile_core_settings_feature_registry().unwrap();
    let bindings = migrated_core_console_contract_bindings();
    let registry = compile_migrated_core_console_operation_registry(&settings, &bindings).unwrap();

    for (method, path) in [
        ("GET", "/api/console/workspace"),
        ("GET", "/api/console/workspaces"),
        ("POST", "/api/console/files/upload"),
        (
            "GET",
            "/api/console/files/:file_table_id/records/:record_id/content",
        ),
    ] {
        let access = registry.access_for_console_route(method, path).unwrap();
        assert_eq!(access.operation_id, "core.authenticated", "{method} {path}");
        assert_eq!(access.authorization, &ConsoleAuthorization::Authenticated);
    }

    for (method, path) in [
        ("GET", "/api/console/user-api-keys"),
        ("POST", "/api/console/user-api-keys"),
        ("GET", "/api/console/user-api-keys/role-options"),
        ("POST", "/api/console/user-api-keys/:api_key_id/revoke"),
    ] {
        let access = registry.access_for_console_route(method, path).unwrap();
        let operation = registry
            .inventory()
            .operations
            .iter()
            .find(|operation| operation.operation_id == access.operation_id)
            .unwrap();
        assert_eq!(operation.authorization_profile_id, "user_api_keys.manage");
        assert_eq!(access.authorization, &ConsoleAuthorization::Simple);
        assert_eq!(
            access.policy_group,
            &ConsolePolicyGroup::SettingsFeature("system.api-key-authentication".to_string())
        );
    }

    for (method, path, operation_id) in [
        (
            "GET",
            "/api/console/settings/data-models/model-definitions",
            "model_definitions.list",
        ),
        (
            "GET",
            "/api/console/models/agent-flow-options",
            "agent_flow.data_model_options.list",
        ),
        (
            "GET",
            "/api/console/settings/model-providers/options",
            "model_providers.settings_options.view",
        ),
        (
            "GET",
            "/api/console/model-providers/options",
            "model_providers.options.view",
        ),
    ] {
        assert_eq!(
            registry
                .access_for_console_route(method, path)
                .unwrap()
                .operation_id,
            operation_id,
            "{method} {path}"
        );
    }
    assert_eq!(
        registry
            .access_for_console_route("GET", "/api/console/settings/data-models/model-definitions",)
            .unwrap()
            .policy_group,
        &ConsolePolicyGroup::SettingsFeature("system.data-models".to_string())
    );
    assert_eq!(
        registry
            .access_for_console_route("GET", "/api/console/models/agent-flow-options")
            .unwrap()
            .policy_group,
        &ConsolePolicyGroup::Other("other.agent-flow".to_string())
    );
    assert_eq!(
        registry
            .access_for_console_route("GET", "/api/console/settings/model-providers/options",)
            .unwrap()
            .policy_group,
        &ConsolePolicyGroup::SettingsFeature("system.model-providers".to_string())
    );
    assert_eq!(
        registry
            .access_for_console_route("GET", "/api/console/model-providers/options")
            .unwrap()
            .policy_group,
        &ConsolePolicyGroup::Other("other.model-providers".to_string())
    );

    for removed_operation_id in [
        "workspace.view",
        "workspaces.list",
        "files.upload",
        "files.content.download",
    ] {
        assert!(registry
            .inventory()
            .operations
            .iter()
            .all(|operation| operation.operation_id != removed_operation_id));
    }
}

#[test]
fn ac_013_role_console_policy_workers_have_explicit_interface_metadata() {
    let settings = compile_core_settings_feature_registry().unwrap();
    let bindings = migrated_core_console_contract_bindings();
    let registry = compile_migrated_core_console_operation_registry(&settings, &bindings).unwrap();

    for (operation_id, method, path) in [
        (
            "roles.console_policy_catalog.view",
            "GET",
            "/api/console/settings/roles/console-policy-catalog",
        ),
        (
            "roles.console_policy.view",
            "GET",
            "/api/console/settings/roles/:id/console-policy",
        ),
        (
            "roles.console_policy.replace",
            "PUT",
            "/api/console/settings/roles/:id/console-policy",
        ),
    ] {
        let operation = registry
            .inventory()
            .operations
            .iter()
            .find(|operation| operation.operation_id == operation_id)
            .expect("role console policy worker must be registered");
        let interface = registry
            .inventory()
            .interfaces
            .iter()
            .find(|interface| {
                interface.authorization_operation_id.as_deref() == Some(operation_id)
                    && interface.route.method == method
                    && interface.route.path == path
            })
            .expect("role console policy worker must have interface metadata");

        assert_eq!(
            operation.policy_group,
            ConsolePolicyGroup::SettingsFeature(SYSTEM_ROLES_SETTINGS_FEATURE_ID.to_string())
        );
        assert_eq!(operation.authorization, ConsoleAuthorization::Simple);
        assert!(!interface.summary.trim().is_empty());
        assert!(!interface.description.trim().is_empty());
        assert!(operation
            .routes
            .iter()
            .any(|route| route.method == method && route.path == path));
    }
}

// Preserve native test identities while linking the ordinary api_server library.
mod routes {
    mod console_route_assembly {
        mod tests {
            use api_server::test_support::console_route_assembly as assertions;

            #[test]
            fn migrated_assembly_contains_every_console_router_owner_assembly() {
                assertions::migrated_assembly_contains_every_console_router_owner_assembly();
            }

            #[test]
            fn complete_operation_specifications_match_the_production_route_set() {
                assertions::complete_operation_specifications_match_the_production_route_set();
            }

            #[test]
            fn operation_specification_exact_set_reports_every_difference() {
                assertions::operation_specification_exact_set_reports_every_difference();
            }
        }
    }
    mod _tests {
        mod console_route_assembly_tests {
            use api_server::test_support::console_route_assembly as assertions;

            #[test]
            fn console_route_assembly_unclassified_route_fails_coverage() {
                assertions::console_route_assembly_unclassified_route_fails_coverage();
            }

            #[test]
            fn console_route_assembly_duplicate_ownership_fails_coverage() {
                assertions::console_route_assembly_duplicate_ownership_fails_coverage();
            }

            #[test]
            fn migrated_real_core_console_route_assembly_has_compiled_coverage() {
                assertions::migrated_real_core_console_route_assembly_has_compiled_coverage();
            }

            #[test]
            fn applications_routes_compile_exact_operations_and_resource_metadata() {
                assertions::applications_routes_compile_exact_operations_and_resource_metadata();
            }

            #[test]
            fn applications_closed_set_rejects_duplicate_or_missing_binding() {
                assertions::applications_closed_set_rejects_duplicate_or_missing_binding();
            }

            #[test]
            fn application_api_orchestration_runtime_routes_compile_exact_operations() {
                assertions::application_api_orchestration_runtime_routes_compile_exact_operations();
            }

            mod data_model_and_docs {
                use api_server::test_support::console_route_assembly as assertions;

                #[test]
                fn data_model_docs_and_data_source_routes_compile_exact_operations() {
                    assertions::data_model_docs_and_data_source_routes_compile_exact_operations();
                }
            }
            mod infrastructure_and_mcp {
                use api_server::test_support::console_route_assembly as assertions;

                #[test]
                fn infrastructure_mcp_and_user_api_key_routes_compile_exact_operations() {
                    assertions::infrastructure_mcp_and_user_api_key_routes_compile_exact_operations(
                    );
                }
            }
            mod plugins_and_models {
                use api_server::test_support::console_route_assembly as assertions;

                #[test]
                fn ac_002_ac_013_plugins_and_models_owner_routes_have_explicit_assembly_ownership()
                {
                    assertions::ac_002_ac_013_plugins_and_models_owner_routes_have_explicit_assembly_ownership();
                }
            }
        }
        mod file_console_route_assembly_tests {
            use api_server::test_support::console_route_assembly as assertions;

            #[test]
            fn file_owner_routes_compile_from_exact_assemblies() {
                assertions::file_owner_routes_compile_from_exact_assemblies();
            }

            #[test]
            fn file_owner_routes_preserve_authenticated_data_acl_and_settings_operations() {
                assertions::file_owner_routes_preserve_authenticated_data_acl_and_settings_operations();
            }

            #[test]
            fn temporary_file_contracts_compile_without_projecting_credentials() {
                assertions::temporary_file_contracts_compile_without_projecting_credentials();
            }
        }
        mod settings_owner_console_route_assembly_tests {
            use api_server::test_support::console_route_assembly as assertions;

            #[test]
            fn ac_002_013_members_route_bindings_are_explicit_and_stable() {
                assertions::ac_002_013_members_route_bindings_are_explicit_and_stable();
            }

            #[test]
            fn ac_002_013_permissions_route_binding_is_explicit_and_stable() {
                assertions::ac_002_013_permissions_route_binding_is_explicit_and_stable();
            }

            #[test]
            fn ac_001_ui_management_route_bindings_are_explicit_and_granular() {
                assertions::ac_001_ui_management_route_bindings_are_explicit_and_granular();
            }

            #[test]
            fn ac_002_013_roles_route_bindings_are_explicit_and_stable() {
                assertions::ac_002_013_roles_route_bindings_are_explicit_and_stable();
            }

            #[test]
            fn ac_002_013_workspace_route_bindings_are_explicit_and_stable() {
                assertions::ac_002_013_workspace_route_bindings_are_explicit_and_stable();
            }

            #[test]
            fn ac_002_013_workspaces_route_binding_is_explicit_and_stable() {
                assertions::ac_002_013_workspaces_route_binding_is_explicit_and_stable();
            }

            #[test]
            fn ac_002_013_auth_center_route_bindings_are_explicit_and_stable() {
                assertions::ac_002_013_auth_center_route_bindings_are_explicit_and_stable();
            }

            #[test]
            fn ac_002_013_system_route_bindings_are_explicit_and_stable() {
                assertions::ac_002_013_system_route_bindings_are_explicit_and_stable();
            }

            #[test]
            fn organization_console_route_assembly_keeps_each_operation_independent() {
                assertions::organization_console_route_assembly_keeps_each_operation_independent();
            }
        }
    }
}
