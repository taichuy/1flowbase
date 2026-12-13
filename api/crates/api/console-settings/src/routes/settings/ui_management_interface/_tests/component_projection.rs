use super::*;
use serde_json::json;
use sha2::{Digest, Sha256};

fn component(id: &str) -> ComponentRecordResponse {
    ComponentRecordResponse {
        owner_plugin_id: Some("private plugin".into()),
        owner_contribution_code: Some("private contribution".into()),
        owner_installation_id: Some("private installation".into()),
        id: id.into(),
        scope_id: "scope".into(),
        component_code: "code".into(),
        name: "猫".into(),
        description: "é".repeat(129),
        import_code: "import".into(),
        source_code: "source-code".into(),
        origin: domain::UiComponentRecordOrigin::Plugin,
        source: "private".into(),
        group: String::new(),
        upstream: ComponentUpstreamBody {
            identity: "hidden".into(),
            version: "upstream".into(),
        },
        version: "local".into(),
        keywords: vec!["secret".into(); 33],
        catalog_updated_at: Some(String::new()),
        source_locator: None,
        source_checksum: Some("hash".into()),
        created_at: "created".into(),
        updated_at: "updated".into(),
    }
}

#[test]
fn managed_components_preserve_ordered_schema_and_only_the_safe_fields() {
    let schema = UiManagementOutput::managed_projection_schema().unwrap();
    let digest = Sha256::digest(serde_json::to_vec(&schema).unwrap());
    assert_eq!(
        UiManagementOutput::CONTRACT_ID,
        "console-ui-management-output"
    );
    assert_eq!(UiManagementOutput::CONTRACT_VERSION, "1");
    assert_eq!(
        format!("{:x}", base16ct::HexDisplay(&digest)),
        "cff77333ef3030cf26712dd7aa957d00d962e7aa28a93956f7e34bbb80d4fc98"
    );

    let row = |id: &str| {
        json!({
            "id":id,"scope_id":"scope","component_code":"code",
            "name":{"byte_count":3},"description":{"byte_count":258},
            "import_code":"import","source_code":"source-code",
            "source":{"byte_count":7},"group":{"byte_count":0},
            "upstream":{"identity":{"byte_count":6},"version":"upstream"},"version":"local",
            "keywords":{"item_count":33},"catalog_updated_at":{"byte_count":0},
            "source_locator":null,"source_checksum":{"byte_count":4},
            "created_at":"created","updated_at":"updated"
        })
    };
    let detail = UiManagementOutput::Component(component("a"));
    let list = UiManagementOutput::Components(vec![component("b"), component("a")]);
    for (output, expected) in [
        (detail, json!({"variant":"Component","0":row("a")})),
        (
            list,
            json!({"variant":"Components","0":[row("b"),row("a")]}),
        ),
    ] {
        assert_eq!(
            output.project_for_managed_hook().unwrap().to_string(),
            expected.to_string()
        );
    }
}

#[test]
fn managed_components_reject_the_entire_projection_instead_of_truncating() {
    for n in [0, 32, 33] {
        let list = UiManagementOutput::Components((0..n).map(|_| component("a")).collect());
        let value = list.project_for_managed_hook();
        assert_eq!(
            value.as_ref().map(|v| v["0"].as_array().unwrap().len()),
            (n <= 32).then_some(n)
        );
    }
    for suffix in ["", "!"] {
        let mut record = component("a");
        record.upstream.version = "é".repeat(128) + suffix;
        let detail = UiManagementOutput::Component(component(&record.upstream.version));
        let list = UiManagementOutput::Components(vec![component("b"), record]);
        for output in [detail, list] {
            assert_eq!(
                output.project_for_managed_hook().is_some(),
                suffix.is_empty()
            );
        }
    }
}

#[test]
fn managed_non_json_outputs_keep_the_tag_and_only_safe_asset_metadata() {
    assert_eq!(
        UiManagementOutput::NoContent.project_for_managed_hook(),
        Some(json!({"variant":"NoContent"}))
    );
    let output = UiManagementOutput::PluginSettingsModuleAsset(
        control_plane_contracts::ports::RetainedFrontendModuleAsset {
            sha256: "hash".into(),
            media_type: "module".into(),
            bytes: vec![0, 255],
        },
    );
    assert_eq!(
        output.project_for_managed_hook(),
        Some(json!({
            "variant":"PluginSettingsModuleAsset","sha256":"hash","media_type":"module","byte_count":2
        }))
    );
}
