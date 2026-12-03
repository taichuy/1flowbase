use super::*;
use control_plane::ports::CatalogResolutionCandidate;

struct TestTranslations;

#[async_trait::async_trait]
impl CatalogResolutionRepository for TestTranslations {
    async fn find_catalog_resolution_candidate(
        &self,
        _: Uuid,
        identity: &domain::CatalogMessageIdentity,
        _: &domain::CatalogLocale,
    ) -> anyhow::Result<CatalogResolutionCandidate> {
        anyhow::ensure!(identity.key() == "Read sitemap", "unexpected lookup");
        Ok(CatalogResolutionCandidate {
            root_override: Some("读取站点地图".into()),
            active_official: None,
        })
    }
}

#[tokio::test]
async fn operation_display_preserves_xml_and_translates_valid_text() {
    let workspace = Uuid::now_v7();
    let resolver = CatalogResolver::new(TestTranslations, workspace);
    let locale = domain::CatalogLocale::new("zh_Hans").unwrap();
    for (source, expected) in [
        ("Read sitemap", "读取站点地图"),
        (
            "Extract <loc> and <lastmod>.",
            "Extract <loc> and <lastmod>.",
        ),
    ] {
        let mut text = source.to_owned();
        resolve_operation_display(&resolver, workspace, &locale, &mut text)
            .await
            .unwrap();
        assert_eq!(text, expected);
    }
    let mut text = "Another valid key".to_owned();
    assert!(
        resolve_operation_display(&resolver, workspace, &locale, &mut text)
            .await
            .is_err()
    );
}
