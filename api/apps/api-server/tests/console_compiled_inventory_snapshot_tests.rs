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

#[test]
fn added_console_routes_share_independent_static_metadata_with_openapi() {
    use std::collections::BTreeSet;
    use utoipa::OpenApi;

    let routes: [(&str, &str); 32] = [
        ("POST", "/access/evaluate"),
        ("GET", "/applications/:application_id/api-keys"),
        ("GET", "/assistant/runs/websocket"),
        ("GET", "/frontend-blocks"),
        ("POST", "/applications/:id/deletion/resume"),
        ("POST", "/applications/:id/deletion/stop"),
        (
            "GET",
            "/applications/:id/logs/records/:record_id/instructions",
        ),
        ("POST", "/applications/:id/logs/reprice"),
        ("PUT", "/applications/:id/sharing"),
        ("POST", "/files/upload-links"),
        ("GET", "/frontend-blocks/type-declarations"),
        ("GET", "/frontstage/bootstrap"),
        ("GET", "/mcp/instances/page"),
        ("GET", "/mcp/interface-capabilities/:interface_id"),
        ("GET", "/mcp/interface-capabilities/page"),
        ("GET", "/mcp/tools/page"),
        ("GET", "/settings/billing/pricing-targets"),
        ("GET", "/settings/mobile-navigation"),
        ("PUT", "/settings/mobile-navigation"),
        ("GET", "/settings/roles/:id/application-scope"),
        ("PUT", "/settings/roles/:id/application-scope"),
        ("GET", "/settings/roles/:id/application-scope/applications"),
        ("GET", "/settings/themes"),
        ("POST", "/settings/themes"),
        ("DELETE", "/settings/themes/:theme_id"),
        ("PUT", "/settings/themes/:theme_id"),
        ("POST", "/settings/themes/:theme_id/activate"),
        ("GET", "/shell-surfaces"),
        ("GET", "/shell-surfaces/document"),
        ("GET", "/shell-surfaces/module-asset"),
        ("GET", "/shell-surfaces/template-target"),
        ("POST", "/workspaces/invitations/redeem"),
    ];
    let snapshot = compile_core_console_operation_inventory_snapshot().unwrap();
    let doc = serde_json::to_value(api_server::openapi::ApiDoc::openapi()).unwrap();
    let mut summaries = BTreeSet::new();
    let mut descriptions = BTreeSet::new();
    for (method, suffix) in routes {
        let path = format!("/api/console{suffix}");
        let interface = snapshot
            .compiled_inventory
            .interfaces
            .iter()
            .find(|entry| entry.route.method == method && entry.route.path == path)
            .unwrap_or_else(|| panic!("missing {method} {path}"));
        let template = path
            .split('/')
            .map(|part| match part.strip_prefix(':') {
                Some(name) => format!("{{{name}}}"),
                None => part.to_owned(),
            })
            .collect::<Vec<_>>()
            .join("/");
        let operation = &doc["paths"][template][method.to_ascii_lowercase()];
        for (field, text) in [
            ("summary", interface.summary.as_str()),
            ("description", interface.description.as_str()),
        ] {
            assert!(
                domain::CatalogMessageIdentity::new(text).is_ok()
                    && text.split_whitespace().count() > 1,
                "{method} {path}: {field}"
            );
            assert_eq!(operation[field], text, "{method} {path}: {field}");
        }
        assert_ne!(interface.summary, interface.description, "{method} {path}");
        assert!(summaries.insert(&interface.summary), "{method} {path}");
        assert!(
            descriptions.insert(&interface.description),
            "{method} {path}"
        );
        if suffix == "/files/upload-links" {
            let origin = operation["parameters"]
                .as_array()
                .unwrap()
                .iter()
                .find(|param| param["name"] == "origin" && param["in"] == "query")
                .expect("direct HTTP upload links require the origin query parameter");
            assert_eq!(origin["required"], true);
            assert_eq!(origin["schema"]["type"], "string");
            for term in ["?origin=", "MCP", "300", "upload_origin_required"] {
                assert!(interface.description.contains(term), "missing {term}");
            }
        }
    }
}
