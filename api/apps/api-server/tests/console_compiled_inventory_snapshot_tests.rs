use api_server::app_state::compile_core_console_operation_inventory_snapshot;

#[test]
fn ac_009_013_compiled_snapshot_uses_boot_registry_routes_and_locales_deterministically() {
    let first = compile_core_console_operation_inventory_snapshot()
        .expect("Core console inventory snapshot should compile from the boot registry");
    let second = compile_core_console_operation_inventory_snapshot()
        .expect("Core console inventory snapshot should be deterministic");

    assert_eq!(
        serde_json::to_value(&first).unwrap(),
        serde_json::to_value(&second).unwrap()
    );
    assert!(!first.compiled_inventory.operations.is_empty());
    assert!(!first.compiled_inventory.resources.is_empty());
    assert!(!first.route_assembly.is_empty());
    for locale in ["zh_Hans", "en_US"] {
        assert!(
            first
                .locales
                .get(locale)
                .is_some_and(|references| !references.is_empty()),
            "compiled snapshot must carry non-empty {locale} locale evidence"
        );
    }
}

#[test]
fn every_application_service_operation_matches_the_compiled_endpoint_and_policy_kind() {
    use access_control::{
        ConsoleAuthorization, ConsolePolicyGroup, SYSTEM_APPLICATIONS_SETTINGS_FEATURE_ID,
    };
    use control_plane::application::ApplicationOperation;
    use std::collections::BTreeMap;
    let inventory = compile_core_console_operation_inventory_snapshot()
        .unwrap()
        .compiled_inventory;
    let group =
        ConsolePolicyGroup::SettingsFeature(SYSTEM_APPLICATIONS_SETTINGS_FEATURE_ID.to_owned());
    let registered = inventory
        .operations
        .iter()
        .filter(|entry| entry.policy_group == group)
        .map(|entry| {
            if entry.operation_id == access_control::WorkflowExtensionTarget::ID {
                assert!(
                    entry.routes.is_empty(),
                    "public target must not fabricate a console route"
                );
                assert_eq!(entry.authorization, ConsoleAuthorization::Simple);
            } else {
                assert_eq!(
                    entry.routes.len(),
                    1,
                    "{} must identify one console endpoint",
                    entry.operation_id
                );
            }
            let row = match &entry.authorization {
                ConsoleAuthorization::Simple => (false, false),
                ConsoleAuthorization::ResourceAction {
                    resource_code,
                    action_code,
                } if resource_code == "applications" => (true, action_code == "view"),
                other => panic!("unexpected application authorization: {other:?}"),
            };
            (entry.operation_id.as_str(), row)
        })
        .collect::<BTreeMap<_, _>>();
    let checked = ApplicationOperation::ALL
        .iter()
        .map(|op| (op.operation_id(), (op.is_row(), op.is_view())))
        .collect::<BTreeMap<_, _>>();
    assert_eq!(checked.len(), ApplicationOperation::ALL.len());
    assert_eq!(registered, checked);
}
