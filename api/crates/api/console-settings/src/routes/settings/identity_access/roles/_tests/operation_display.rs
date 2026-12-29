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
        let translation = match identity.key() {
            "Read sitemap" => "读取站点地图",
            "Language catalog" => "语言目录",
            _ => anyhow::bail!("unexpected lookup"),
        };
        Ok(CatalogResolutionCandidate {
            root_override: Some(translation.into()),
            active_official: None,
        })
    }
}

#[tokio::test]
async fn operation_display_preserves_xml_and_translates_valid_text() {
    let workspace = Uuid::now_v7();
    let resolver = CatalogResolver::new(TestTranslations, workspace);
    let locale = domain::CatalogLocale::new("zh_Hans").unwrap();
    let mut first = "Read sitemap".to_string();
    let mut second = first.clone();
    let mut xml = "Extract <loc> and <lastmod>.".to_string();
    let mut known = "Language catalog".to_owned();
    let mut unknown = first.clone();
    let mut fields = PolicyDisplayFields::default();
    fields.operation(&mut first);
    fields.operation(&mut second);
    fields.operation(&mut xml);
    fields.core(&mut known);
    fields.core(&mut unknown);
    fields.resolve(&resolver, workspace, &locale).await.unwrap();
    assert_eq!(first, "读取站点地图");
    assert_eq!(second, first);
    assert_eq!(xml, "Extract <loc> and <lastmod>.");
    assert_eq!(known, "语言目录");
    assert_eq!(unknown, "Read sitemap");
    let mut text = "Another valid key".to_owned();
    let mut fields = PolicyDisplayFields::default();
    fields.operation(&mut text);
    assert!(fields.resolve(&resolver, workspace, &locale).await.is_err());
}
