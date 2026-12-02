use crate::*;
use serde_json::{json, Value};
use std::path::Path;

const FIXTURE: &str = include_str!("../../../../plugins/fixtures/acme.shell-surface/manifest.yaml");

#[test]
fn binaryless_fixture_preserves_module_identity_and_loads_source() {
    let manifest = parse_plugin_manifest(FIXTURE).unwrap();
    assert!(manifest.is_binaryless_managed_runtime());
    let root =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../plugins/fixtures/acme.shell-surface");
    assert!(!root.join("bin").exists());
    assert_eq!(
        manifest.managed.as_ref().unwrap().module.module_id.as_str(),
        manifest.plugin_code().unwrap()
    );
    let surface = &manifest.shell_surfaces[0];
    assert!(read_plugin_shell_surface_source(&root, surface)
        .unwrap()
        .contains("function Overlay"));
    assert!(surface.required_roles.is_empty() && surface.required_permissions.is_empty());
}

#[test]
fn invalid_surface_or_incomplete_binding_fails_manifest_admission() {
    let fixture: Value = serde_yaml::from_str(FIXTURE).unwrap();
    for (path, value) in [
        ("/binding_targets", json!(["workspace"])),
        ("/manifest_version", json!(1)),
        ("/shell_surfaces/0/contribution_code", json!("bad/name")),
        ("/shell_surfaces/0/title", json!(" ")),
        ("/shell_surfaces/0/source_file", json!("../bad.tsx")),
        ("/shell_surfaces/0/language", json!("jsx")),
        ("/shell_surfaces/0/slot", json!("account_menu")),
        ("/shell_surfaces/0/menu_entry/icon", json!("other")),
        ("/shell_surfaces/0/menu_entry/label", json!("")),
        ("/managed/module/module_id", json!("other")),
        ("/managed/module/contributions/0/point_id", json!("other")),
        (
            "/managed/module/contributions/0/contract_version",
            json!("1"),
        ),
        ("/managed/execution_bindings/0/payload", Value::Null),
        (
            "/managed/execution_bindings/0/execution_mode",
            json!("process_per_call"),
        ),
        ("/managed/execution_bindings", json!([])),
        ("/shell_surfaces", json!([])),
        (
            "/shell_surfaces",
            json!([fixture["shell_surfaces"][0], fixture["shell_surfaces"][0]]),
        ),
    ] {
        let mut bad = fixture.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(parse_plugin_manifest(&bad.to_string()).is_err(), "{path}");
    }
    for (key, value) in [
        ("required_roles", json!(["guest"])),
        ("required_permissions", json!([" "])),
        ("code_modules", json!([{}])),
        ("unknown", json!(true)),
    ] {
        let mut bad = fixture.clone();
        bad["shell_surfaces"][0][key] = value;
        assert!(parse_plugin_manifest(&bad.to_string()).is_err(), "{key}");
    }
}

#[test]
fn binaryless_defaults_apply_to_old_declarative_points_without_changing_explicit_bindings() {
    let mut doc: Value = serde_yaml::from_str(FIXTURE).unwrap();
    doc.as_object_mut().unwrap().remove("shell_surfaces");
    doc["managed"]["module"]["contributions"][0]["point_id"] = json!("acme.example");
    doc["managed"]["execution_bindings"][0]
        .as_object_mut()
        .unwrap()
        .remove("payload");
    let parsed = parse_plugin_manifest(&doc.to_string()).unwrap();
    let binding = &parsed.managed.unwrap().execution_bindings[0];
    assert_eq!(parsed.runtime.entry, "manifest.yaml");
    assert_eq!(binding.runtime.entry, "manifest.yaml");
    assert_eq!(binding.handler, binding.contribution_id.as_str());
    doc["managed"]["execution_bindings"][0]["runtime"] =
        json!({"protocol":"stdio_json", "entry":"ui/overlay.tsx"});
    doc["managed"]["execution_bindings"][0]["handler"] = json!("original");
    let parsed = parse_plugin_manifest(&doc.to_string()).unwrap();
    let binding = &parsed.managed.unwrap().execution_bindings[0];
    assert_eq!(binding.runtime.entry, "ui/overlay.tsx");
    assert_eq!(binding.handler, "original");
    doc["managed"]["execution_bindings"][0]["execution_mode"] = json!("process_per_call");
    assert!(parse_plugin_manifest(&doc.to_string()).is_err());
}
