use super::*;
use control_plane_contracts::ports::{
    SystemThemePresetInput, SystemThemeRepository, ThemeButtonStyle, ThemeSurfaceTintMode,
};

#[tokio::test]
async fn selective_theme_presets_catalog_and_export_cover_the_active_preset() {
    // Exercise the theme migration independently of other features' backup ownership.
    let url = std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:1flowbase@127.0.0.1:35432/1flowbase".into());
    let db = postgres_test_support::PostgresTestSchema::create(&url)
        .await
        .unwrap()
        .connect()
        .await
        .unwrap();
    sqlx::raw_sql(include_str!(
        "../../../../migrations/20261130020000_system_theme_presets.sql"
    ))
    .execute(&db)
    .await
    .unwrap();
    let store = crate::PgControlPlaneStore::new(db.clone());
    let repo = PgSelectiveBackupRepository::new(db.clone());
    let input = SystemThemePresetInput {
        name: "Custom theme".into(),
        description: "Installation colors".into(),
        primary_color: "#112233".into(),
        accent_color: "#445566".into(),
        surface_tint_mode: ThemeSurfaceTintMode::Auto,
        bg_page: None,
        button_style: ThemeButtonStyle::Solid,
    };
    let first = Uuid::from_u128(1);
    let second = Uuid::from_u128(2);
    store
        .create_system_theme_preset(second, &input)
        .await
        .unwrap();
    store
        .create_system_theme_preset(first, &input)
        .await
        .unwrap();
    sqlx::query("UPDATE system_theme_presets SET created_at = NOW()")
        .execute(&db)
        .await
        .unwrap();
    let (one, two) = tokio::join!(
        store.activate_system_theme_preset(Some(first)),
        store.activate_system_theme_preset(Some(second)),
    );
    assert!(one.unwrap().unwrap().is_active);
    assert!(two.unwrap().unwrap().is_active);
    let original = store.list_system_theme_presets().await.unwrap();
    assert_eq!(original[0].id, first.to_string());
    assert_eq!(original[1].id, second.to_string());
    assert_eq!(original.iter().filter(|preset| preset.is_active).count(), 1);

    let theme = repo
        .catalog()
        .await
        .unwrap()
        .into_iter()
        .find(|category| category.feature_id == "system.theme")
        .unwrap();
    assert_eq!(theme.label_key, "theme_settings.title");
    assert_eq!(theme.structure_tables, ["system_theme_presets"]);
    assert!(theme.data_tables.is_empty());

    let bytes = capture(&repo, select("theme", true, false)).await;
    let scratch = archive::unpack(reader(bytes)).await.unwrap();
    let mut exported = scratch.reader().await.unwrap();
    let header = archive::header(&mut exported).await.unwrap();
    assert_eq!(header.tables.len(), 1);
    assert_eq!(header.tables[0].name, "system_theme_presets");
    for preset in original {
        let line = archive::line(&mut exported).await.unwrap().unwrap();
        let record: Record = serde_json::from_slice(&line).unwrap();
        assert_eq!(record.row["id"], preset.id);
        assert_eq!(record.row["is_active"], preset.is_active);
    }
    assert!(archive::line(&mut exported).await.unwrap().is_none());
}
