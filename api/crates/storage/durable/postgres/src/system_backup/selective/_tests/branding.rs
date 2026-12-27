use super::*;
use control_plane_contracts::ports::{
    MobileNavigation, MobileNavigationRepository, SystemBranding, SystemBrandingRepository,
};

#[tokio::test]
async fn selective_branding_configuration_roundtrips_the_complete_singleton() {
    let (db, _) = fixture().await;
    let store = crate::PgControlPlaneStore::new(db.clone());
    let tenant = Uuid::now_v7();
    let workspace = Uuid::now_v7();
    sqlx::query("insert into tenants(id,code,name) values($1,'mobile','Mobile')")
        .bind(tenant)
        .execute(&db)
        .await
        .unwrap();
    sqlx::query("insert into workspaces(id,tenant_id,name) values($1,$2,'Mobile')")
        .bind(workspace)
        .bind(tenant)
        .execute(&db)
        .await
        .unwrap();
    let navigation = MobileNavigation {
        home_icon: Some("HomeOutlined".into()),
        ..Default::default()
    };
    store
        .save_mobile_navigation(workspace, &navigation)
        .await
        .unwrap();
    let repo = PgSelectiveBackupRepository::new(db);
    let original = SystemBranding {
        logo_url: "/brand.svg".into(),
        system_name: "Configured system".into(),
        hide_login_tagline: true,
        system_description: "Installation description".into(),
        filing_html: "<style>a{color:red}</style><a href=\"https://example.com\">备案</a>".into(),
    };
    store.save_system_branding(&original).await.unwrap();
    let categories = repo.catalog().await.unwrap();
    let branding = categories
        .iter()
        .find(|category| category.feature_id == "system.branding")
        .unwrap();
    assert_eq!(branding.label_key, "system_settings.title");
    assert_eq!(
        branding.structure_tables,
        ["system_branding", "workspace_mobile_navigation"]
    );
    assert!(branding.data_tables.is_empty());

    let bytes = capture(&repo, select("branding", true, false)).await;
    let changed = SystemBranding::default();
    store.save_system_branding(&changed).await.unwrap();
    store
        .save_mobile_navigation(workspace, &MobileNavigation::default())
        .await
        .unwrap();
    let pending = repo
        .prepare_restore(reader(bytes.clone()), "source", "target", true)
        .await
        .unwrap();
    pending.rollback().await.unwrap();
    assert_eq!(store.get_system_branding().await.unwrap(), changed);

    assert_eq!(
        store.mobile_navigation(workspace).await.unwrap(),
        MobileNavigation::default()
    );
    repo.restore(reader(bytes), "source", "target", true)
        .await
        .unwrap();
    assert_eq!(store.get_system_branding().await.unwrap(), original);
    assert_eq!(
        store.mobile_navigation(workspace).await.unwrap(),
        navigation
    );
}
