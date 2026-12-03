use super::*;
use control_plane_contracts::ports::{
    DeleteThemePresetOutcome, SystemThemePresetInput, SystemThemeRepository, ThemeButtonStyle,
    ThemeSurfaceTintMode,
};

fn theme_package(ids: &[Uuid]) -> PortableTemplatePackage {
    let mut package = fixture();
    package.pages.clear();
    package.data_models.clear();
    package.schema_version = PORTABLE_TEMPLATE_THEME_SCHEMA_VERSION.into();
    package.theme_presets = ids
        .iter()
        .map(|&id| PortableThemePreset {
            id,
            name: " Ocean ".into(),
            description: "portable".into(),
            primary_color: "#AABBCC".into(),
            accent_color: "#334455".into(),
            surface_tint_mode: ThemeSurfaceTintMode::Auto,
            bg_page: None,
            button_style: ThemeButtonStyle::Soft,
        })
        .collect();
    package
}

fn editor_input(name: &str) -> SystemThemePresetInput {
    SystemThemePresetInput {
        name: name.into(),
        description: "local".into(),
        primary_color: "#123456".into(),
        accent_color: "#223344".into(),
        surface_tint_mode: ThemeSurfaceTintMode::Auto,
        bg_page: None,
        button_style: ThemeButtonStyle::Solid,
    }
}

#[tokio::test]
async fn theme_collision_forks_once_and_baselines_preserve_edits_deletions_and_activation() {
    let (store, workspace, actor) = support::seed_store().await;
    let (colliding, free) = (Uuid::new_v4(), Uuid::new_v4());
    store
        .create_system_theme_preset(colliding, &editor_input("Ocean"))
        .await
        .unwrap();
    let original = store
        .activate_system_theme_preset(Some(colliding))
        .await
        .unwrap()
        .unwrap();
    let mut package = theme_package(&[colliding, free]);
    let scope = template_baseline_scope(workspace.id, &package);
    let installer = PortableTemplateInstallService::new(store.clone());
    let preview = PortableTemplateService::new(store.clone())
        .preview(actor.id, &package)
        .await
        .unwrap();
    assert!(preview.valid, "{:?}", preview.failures);
    let created = installer.install(actor.id, package.clone()).await.unwrap();
    assert!(created.complete, "{:?}", created.failures);
    assert_eq!(created.created.len(), 2);
    let fork: Uuid = created.id_map[&colliding.to_string()].parse().unwrap();
    assert_ne!(fork, colliding);
    assert_eq!(created.id_map[&free.to_string()], free.to_string());
    assert!(preview.effects.iter().any(|e| e.kind == "theme_preset"
        && e.source_id == colliding.to_string()
        && e.action == "create"
        && e.target_id == Some(fork.to_string())));
    assert_eq!(
        store.get_active_system_theme().await.unwrap(),
        Some(original)
    );
    let rows = store.list_system_theme_presets().await.unwrap();
    assert_eq!(rows.len(), 3);
    let copied = rows.iter().find(|r| r.id == fork.to_string()).unwrap();
    assert!(!copied.is_builtin && !copied.is_active);
    assert_eq!(
        (&*copied.name, &*copied.primary_color),
        ("Ocean", "#aabbcc")
    );
    let baselines = store.load_template_baselines(&scope).await.unwrap();
    assert_eq!(baselines.len(), 2);
    assert!(baselines.iter().all(|b| b.key.kind == "theme_preset"
        && b.pending.is_none()
        && b.applied_fingerprint.is_some()));

    let repeat = installer.install(actor.id, package.clone()).await.unwrap();
    assert!(
        repeat.complete && repeat.updated.is_empty() && repeat.created.is_empty(),
        "{repeat:?}"
    );
    store
        .activate_system_theme_preset(Some(fork))
        .await
        .unwrap()
        .unwrap();
    package.theme_presets[0].description = "release two".into();
    // A baseline is authoritative even when the historical identity row is absent.
    // Re-allocating from the occupied source UUID would create a second fork.
    sqlx::query("DELETE FROM portable_template_identities WHERE workspace_id = $1 AND kind = 'theme_preset' AND source_id = $2")
        .bind(workspace.id)
        .bind(colliding.to_string())
        .execute(store.pool())
        .await
        .unwrap();
    let preview = PortableTemplateService::new(store.clone())
        .preview(actor.id, &package)
        .await
        .unwrap();
    assert!(preview.valid, "{:?}", preview.failures);
    assert!(preview.effects.iter().any(|e| e.kind == "theme_preset"
        && e.source_id == colliding.to_string()
        && e.action == "update"
        && e.target_id == Some(fork.to_string())));
    let updated = installer.install(actor.id, package.clone()).await.unwrap();
    assert!(updated.complete, "{:?}", updated.failures);
    assert!(updated.created.is_empty());
    assert_eq!(updated.updated.len(), 1);
    assert_eq!(updated.updated[0].target_id, fork.to_string());
    let active = store.get_active_system_theme().await.unwrap().unwrap();
    assert_eq!(
        (active.id, active.description),
        (fork.to_string(), "release two".into())
    );

    store
        .update_system_theme_preset(fork, &editor_input("Editor change"))
        .await
        .unwrap()
        .unwrap();
    assert_eq!(
        store.delete_system_theme_preset(free).await.unwrap(),
        DeleteThemePresetOutcome::Deleted
    );
    let preserved = installer.install(actor.id, package.clone()).await.unwrap();
    assert!(
        preserved.complete && preserved.created.is_empty() && preserved.updated.is_empty(),
        "{preserved:?}"
    );
    for (source, reason) in [(colliding, "user_modified"), (free, "user_deleted")] {
        assert!(preserved.skipped.iter().any(|r| r.kind == "theme_preset"
            && r.source_id == source.to_string()
            && r.reason == reason));
    }
    assert_eq!(
        store.get_active_system_theme().await.unwrap().unwrap().name,
        "Editor change"
    );
    assert_eq!(store.list_system_theme_presets().await.unwrap().len(), 2);

    // A historical mapping without a baseline is not a license to adopt the row.
    let legacy = Uuid::new_v4();
    store
        .record_portable_template_identity(
            workspace.id,
            "theme_preset",
            &legacy.to_string(),
            &colliding.to_string(),
        )
        .await
        .unwrap();
    let unknown = installer
        .install(actor.id, theme_package(&[legacy]))
        .await
        .unwrap();
    assert!(
        unknown.complete && unknown.created.is_empty() && unknown.updated.is_empty(),
        "{unknown:?}"
    );
    assert!(unknown
        .skipped
        .iter()
        .any(|s| s.reason == "unknown_baseline" && s.target_id == Some(colliding.to_string())));
    assert_eq!(
        store.load_template_baselines(&scope).await.unwrap().len(),
        2
    );
}

#[tokio::test]
async fn theme_baseline_failure_rolls_back_preset_and_identity_without_activating_on_retry() {
    let (store, workspace, actor) = support::seed_store().await;
    let source = Uuid::new_v4();
    let package = theme_package(&[source]);
    let scope = template_baseline_scope(workspace.id, &package);
    let installer = PortableTemplateInstallService::new(store.clone());
    // Inject failure after the theme owner and identity writes, in this test schema only.
    sqlx::query("ALTER TABLE application_template_resource_baselines ADD CONSTRAINT reject_theme_receipt CHECK (kind <> 'theme_preset')").execute(store.pool()).await.unwrap();
    let failed = installer.install(actor.id, package.clone()).await.unwrap();
    assert!(!failed.complete && failed.created.is_empty() && failed.id_map.is_empty());
    assert!(
        failed
            .failures
            .iter()
            .any(|f| f.contains("reject_theme_receipt")),
        "{failed:?}"
    );
    assert!(store.list_system_theme_presets().await.unwrap().is_empty());
    assert!(store
        .load_portable_template_identity_map(workspace.id)
        .await
        .unwrap()
        .is_empty());
    assert!(store
        .load_template_baselines(&scope)
        .await
        .unwrap()
        .is_empty());
    sqlx::query(
        "ALTER TABLE application_template_resource_baselines DROP CONSTRAINT reject_theme_receipt",
    )
    .execute(store.pool())
    .await
    .unwrap();
    let retry = installer.install(actor.id, package).await.unwrap();
    assert!(retry.complete, "{:?}", retry.failures);
    assert_eq!(retry.created.len(), 1);
    assert_eq!(retry.created[0].target_id, source.to_string());
    assert!(store.get_active_system_theme().await.unwrap().is_none());
}
