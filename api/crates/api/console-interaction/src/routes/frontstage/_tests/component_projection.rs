use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};

fn component() -> FrontstageComponentResponse {
    FrontstageComponentResponse {
        owner_plugin_id: Some("private plugin".into()),
        owner_contribution_code: Some("private contribution".into()),
        owner_installation_id: Some("private installation".into()),
        id: "component".into(),
        scope_id: "workspace".into(),
        component_code: "chart".into(),
        name: "é".into(),
        description: "图".into(),
        import_code: "import".into(),
        source_code: "code".into(),
        origin: UiComponentRecordOrigin::Plugin,
        source: "local".into(),
        group: "charts".into(),
        upstream: FrontstageComponentUpstreamResponse {
            identity: "mask".into(),
            version: "v1".into(),
        },
        version: "v2".into(),
        keywords: vec![],
        catalog_updated_at: None,
        source_locator: Some("密".repeat(90)),
        source_checksum: Some(String::new()),
        created_at: "created".into(),
        updated_at: "updated".into(),
    }
}

#[test]
fn managed_frontstage_component_preserves_schema_bytes_and_page_envelope() {
    let schema = FrontstageComponentsOutput::managed_projection_schema().unwrap();
    let digest = Sha256::digest(serde_json::to_vec(&schema).unwrap());
    assert_eq!(
        FrontstageComponentsOutput::CONTRACT_ID,
        "console-frontstage-components-output"
    );
    assert_eq!(FrontstageComponentsOutput::CONTRACT_VERSION, "1");
    assert_eq!(
        format!("{:x}", base16ct::HexDisplay(&digest)),
        "439eca602a5df3efa90766f3dbd4141c061077cb7731422e9941c01d692f41a6"
    );

    let row = json!({
        "id":"component","scope_id":"workspace","component_code":"chart",
        "name":{"byte_count":2},"description":{"byte_count":3},
        "import_code":"import","source_code":"code",
        "source":{"byte_count":5},"group":{"byte_count":6},
        "upstream":{"identity":{"byte_count":4},"version":"v1"},"version":"v2",
        "keywords":{"item_count":0},"catalog_updated_at":null,
        "source_locator":{"byte_count":270},"source_checksum":{"byte_count":0},
        "created_at":"created","updated_at":"updated"
    });
    let detail = FrontstageComponentsOutput::Component(component());
    let page = FrontstageComponentsOutput::Page(FrontstageComponentPageResponse {
        items: vec![component()],
        total: 8,
        offset: 3,
        limit: 1,
        has_more: true,
        next_offset: Some(4),
    });
    assert_eq!(
        detail.project_for_managed_hook().unwrap().to_string(),
        json!({"variant":"Component","0":row}).to_string()
    );
    assert_eq!(
        page.project_for_managed_hook().unwrap().to_string(),
        json!({"variant":"Page","0":{
            "items":[row],"total":8,"offset":3,"limit":1,"has_more":true,"next_offset":4
        }})
        .to_string()
    );
}

#[test]
fn managed_frontstage_page_fails_closed_on_oversize_or_invalid_rows() {
    let page = |items: Vec<FrontstageComponentResponse>| {
        FrontstageComponentsOutput::Page(FrontstageComponentPageResponse {
            total: items.len(),
            items,
            offset: 0,
            limit: 32,
            has_more: false,
            next_offset: None,
        })
        .project_for_managed_hook()
    };
    assert_eq!(
        page(vec![]),
        Some(json!({"variant":"Page","0":{
            "items":[],"total":0,"offset":0,"limit":32,"has_more":false,"next_offset":null
        }}))
    );
    assert_eq!(
        page(vec![component(); 32]).unwrap()["0"]["items"]
            .as_array()
            .unwrap()
            .len(),
        32
    );
    assert!(page(vec![component(); 33]).is_none());
    for suffix in ["", "!"] {
        let mut last = component();
        last.updated_at = "é".repeat(128) + suffix;
        let detail = FrontstageComponentsOutput::Component(last.clone());
        assert_eq!(
            detail.project_for_managed_hook().is_some(),
            suffix.is_empty()
        );
        assert_eq!(page(vec![component(), last]).is_some(), suffix.is_empty());
    }
}

#[test]
fn managed_frontstage_asset_exposes_only_its_tag() {
    let asset = FrontstageComponentsOutput::Asset(FrontstageComponentAsset {
        bytes: vec![0, 255],
        media_type: "private".into(),
        sha256: "x".repeat(257),
    });
    assert_eq!(
        asset.project_for_managed_hook(),
        Some(json!({"variant":"Asset"}))
    );
}
