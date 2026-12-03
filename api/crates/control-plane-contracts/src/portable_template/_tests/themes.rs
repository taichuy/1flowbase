use super::*;
use serde_json::json;

fn package(version: &str) -> Value {
    json!({"schema_version": version, "pages": [], "applications": [], "data_models": []})
}

#[test]
fn legacy_packages_still_omit_empty_theme_presets() {
    for version in [
        PORTABLE_TEMPLATE_SCHEMA_VERSION,
        PORTABLE_TEMPLATE_I18N_SCHEMA_VERSION,
    ] {
        let package: PortableTemplatePackage = serde_json::from_value(package(version)).unwrap();
        assert!(package.theme_presets.is_empty());
        assert!(serde_json::to_value(package)
            .unwrap()
            .get("theme_presets")
            .is_none());
    }
}

#[test]
fn legacy_selection_catalog_and_counts_default_theme_fields() {
    let selection: PortableTemplateSelection = serde_json::from_value(json!({})).unwrap();
    assert!(selection.theme_preset_ids.is_empty());
    let catalog: PortableTemplateCatalog = serde_json::from_value(json!({
        "i18n_entries": [], "pages": [], "applications": [], "data_models": [], "mcp_instances": []
    }))
    .unwrap();
    assert!(catalog.theme_presets.is_empty());
    let counts: PortableTemplateCounts = serde_json::from_value(json!({
        "i18n_entries": 0, "pages": 0, "applications": 0, "data_models": 0, "mcp_instances": 0
    }))
    .unwrap();
    assert_eq!(counts.theme_presets, 0);
}

fn preset(id: &str) -> Value {
    json!({"id": id, "name": "Night", "description": id, "primary_color": "#123456",
        "accent_color": "#abcdef", "surface_tint_mode": "custom", "bg_page": "#111111", "button_style": "solid"})
}

#[test]
fn projection_maps_theme_identity_but_preserves_literal_definition() {
    let source = Uuid::from_u128(1).to_string();
    let target = Uuid::from_u128(2).to_string();
    let mut definition = preset(&source);
    let mut wire = package(PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION);
    wire["theme_presets"] = json!([definition]);
    let package = serde_json::from_value(wire).unwrap();
    let identities = BTreeMap::from([(source.clone(), target.clone())]);
    let resources = project_template_resources(&package, &identities).unwrap();
    let [resource] = resources.as_slice() else {
        panic!("expected one theme resource")
    };
    assert_eq!(resource.key.kind, "theme_preset");
    assert_eq!(resource.key.source_id, source);
    assert_eq!(resource.target_id, target);
    definition.as_object_mut().unwrap().remove("id");
    assert_eq!(resource.value, definition);
}

#[test]
fn theme_definitions_reject_local_state() {
    for field in ["is_active", "is_builtin", "created_at", "updated_at"] {
        let mut definition = preset(&Uuid::from_u128(3).to_string());
        definition[field] = json!(true);
        let error = serde_json::from_value::<PortableThemePreset>(definition).unwrap_err();
        assert!(error.to_string().contains("unknown field"));
    }
}
