use super::ApiConfig;

#[test]
fn pricing_defaults_follow_the_effective_index_unless_explicitly_overridden() {
    const INDEX: &str = "API_OFFICIAL_MODEL_PRICING_CATALOG_INDEX_URL";
    const FLAG: &str = "API_OFFICIAL_MODEL_PRICING_CATALOG_NATIVE_ONLY";
    const REPO: &str = "API_OFFICIAL_PLUGIN_REPOSITORY";
    const COMMUNITY: &str = "https://raw.githubusercontent.com/taichuy/1flowbase-official-plugins/main/model-pricing/catalog/v1/index.json";
    let mirror = (REPO, "sample/mirror");
    for (extra, expected) in [
        (vec![], true),
        (vec![mirror], false),
        (vec![mirror, (INDEX, COMMUNITY)], true),
        (vec![(INDEX, "https://mirror.example/index.json")], false),
        (vec![mirror, (FLAG, "true")], true),
        (vec![(FLAG, "false")], false),
    ] {
        let mut entries = vec![
            ("API_DATABASE_URL", "postgres://localhost/fixture"),
            ("BOOTSTRAP_ROOT_ACCOUNT", "root"),
            ("BOOTSTRAP_ROOT_EMAIL", "root@example.com"),
            ("BOOTSTRAP_ROOT_PASSWORD", "fixture"),
            ("BOOTSTRAP_WORKSPACE_NAME", "fixture"),
        ];
        entries.extend_from_slice(&extra);
        let source = ApiConfig::from_env_map(&entries)
            .unwrap()
            .official_model_pricing_catalog;
        assert_eq!(source.native_only, expected, "{extra:?}");
        if extra == [mirror] {
            assert_eq!(
                source.index_url,
                COMMUNITY.replace("taichuy/1flowbase-official-plugins", mirror.1)
            );
        }
    }
}
