use super::*;
use control_plane_contracts::ports::{ThemeButtonStyle, ThemeSurfaceTintMode};

fn theme(id: u128) -> PortableThemePreset {
    PortableThemePreset {
        id: Uuid::from_u128(id),
        name: " Theme ".into(),
        description: " Preset ".into(),
        primary_color: "#ABCDEF".into(),
        accent_color: "#223344".into(),
        surface_tint_mode: ThemeSurfaceTintMode::Auto,
        bg_page: None,
        button_style: ThemeButtonStyle::Soft,
    }
}

#[test]
fn selected_themes_use_v3_without_leaking_unselected_presets() {
    let mut source = snapshot();
    source.theme_presets = vec![theme(1), theme(2)];
    source.i18n_entries.push(PortableI18nEntry {
        key: "title".into(),
        locale: "en".into(),
        translation: "Title".into(),
    });
    for include_translation in [false, true] {
        let exported = export_selected_template(
            source.clone(),
            PortableTemplateSelection {
                theme_preset_ids: vec![theme(2).id],
                i18n_keys: if include_translation {
                    vec!["title".into()]
                } else {
                    vec![]
                },
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            exported.schema_version,
            PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION
        );
        assert_eq!(
            exported
                .theme_presets
                .iter()
                .map(|t| t.id)
                .collect::<Vec<_>>(),
            vec![theme(2).id]
        );
        assert_eq!(
            exported.i18n_entries.len(),
            usize::from(include_translation)
        );
    }
    let translations = export_selected_template(
        source.clone(),
        PortableTemplateSelection {
            i18n_keys: vec!["title".into()],
            ..Default::default()
        },
    )
    .unwrap();
    assert!(translations.theme_presets.is_empty());
    assert_eq!(
        translations.schema_version,
        PORTABLE_TEMPLATE_I18N_SCHEMA_VERSION
    );
    source.pages.push(group(4, None));
    let legacy = export_selected_template(
        source.clone(),
        PortableTemplateSelection {
            page_ids: vec![Uuid::from_u128(4)],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(legacy.schema_version, PORTABLE_TEMPLATE_SCHEMA_VERSION);
    assert!(legacy.theme_presets.is_empty());
    let error = export_selected_template(
        source,
        PortableTemplateSelection {
            theme_preset_ids: vec![theme(3).id],
            ..Default::default()
        },
    )
    .unwrap_err();
    assert_eq!(
        error.to_string(),
        "portable_template_selection_missing_or_external_source"
    );
}

#[test]
fn theme_text_is_not_a_route_dependency() {
    let description = "For /api/runtime/models/orders and /api/ex/reports";
    let mut preset = theme(1);
    preset.description = description.into();
    let mut source = snapshot();
    source.theme_presets.push(preset);
    let exported = export_selected_template(
        source,
        PortableTemplateSelection {
            theme_preset_ids: vec![Uuid::from_u128(1)],
            ..Default::default()
        },
    )
    .unwrap();
    assert_eq!(exported.theme_presets[0].description, description);
    assert!(exported.data_models.is_empty() && exported.applications.is_empty());
    let preview = preview_portable_template_with_map(&exported, &snapshot(), &BTreeMap::new());
    assert!(preview.valid, "{:?}", preview.failures);
}

#[test]
fn theme_validation_checks_settings_version_and_identity() {
    let mut source = snapshot();
    source.theme_presets.push(theme(1));
    for version in [
        PORTABLE_TEMPLATE_SCHEMA_VERSION,
        PORTABLE_TEMPLATE_I18N_SCHEMA_VERSION,
    ] {
        source.schema_version = version.into();
        assert!(!validate_portable_template(&source).is_empty());
    }
    source.schema_version = PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION.into();
    assert!(validate_portable_template(&source).is_empty());
    let normalized =
        crate::system_theme::normalize_portable_theme_preset(&source.theme_presets[0]).unwrap();
    assert_eq!(
        (
            normalized.name.as_str(),
            normalized.description.as_str(),
            normalized.primary_color.as_str()
        ),
        ("Theme", "Preset", "#abcdef")
    );
    source.theme_presets[0].bg_page = Some("#ffffff".into());
    assert!(!validate_portable_template(&source).is_empty());
    source.theme_presets = vec![theme(0), theme(1), theme(1)];
    source.pages.push(group(1, None));
    let failures = validate_portable_template(&source);
    for id in [0, 1] {
        assert!(failures.contains(&format!(
            "portable_template_duplicate_or_nil_id:{}",
            Uuid::from_u128(id)
        )));
    }
    assert!(failures.contains(&format!(
        "portable_template_identity_collision:{}",
        theme(1).id
    )));
}

#[test]
fn theme_preview_uses_mapped_identity_not_name() {
    let mut source = snapshot();
    source.schema_version = PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION.into();
    source.theme_presets = vec![theme(1), theme(2)];
    let mut target = snapshot();
    target.theme_presets.push(theme(3));
    let ids = BTreeMap::from([(theme(1).id.to_string(), theme(3).id.to_string())]);
    let preview = preview_portable_template_with_map(&source, &target, &ids);
    assert!(preview.valid, "{:?}", preview.failures);
    assert_eq!(preview.counts.theme_presets, 2);
    assert_eq!(preview.effects.len(), 2);
    let update = &preview.effects[0];
    assert_eq!(update.kind, "theme_preset");
    assert_eq!(update.action, "update");
    assert_eq!(update.target_id, Some(theme(3).id.to_string()));
    assert_eq!(preview.effects[1].action, "create");
    assert_eq!(preview.effects[1].target_id, None);
}
