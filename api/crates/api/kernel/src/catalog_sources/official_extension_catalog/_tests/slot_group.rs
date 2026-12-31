use super::*;

#[test]
fn declared_capabilities_classify_without_artifact_names_or_synthetic_slots() {
    let mut source = OfficialExtensionCatalogEntrySource {
        kind: "runtime_extension_manifest".into(),
        locator: "unrelated/privacy-masking-demo".into(),
        metadata: Default::default(),
    };
    let category = "runtime-extensions";
    assert_eq!(
        catalog_slot_group(category, &[], &source, &[]),
        Some("managed_service")
    );
    source.locator = "another/redactor".into();
    source.metadata.insert(
        "required_permissions".into(),
        serde_json::json!(["privacy.policy.sync"]),
    );
    assert_eq!(
        catalog_slot_group(category, &[], &source, &[]),
        Some("gateway_network")
    );
    source
        .metadata
        .insert("runtime_capabilities".into(), serde_json::json!([]));
    assert_eq!(
        catalog_slot_group(category, &[], &source, &[]),
        Some("managed_service")
    );
    source.metadata.insert(
        "runtime_capabilities".into(),
        serde_json::json!(["privacy_masking"]),
    );
    assert_eq!(
        catalog_slot_group(category, &[], &source, &[]),
        Some("gateway_network")
    );
    source.metadata.clear();
    let legacy = ["privacy".into(), "masking".into()];
    assert_eq!(
        catalog_slot_group(category, &[], &source, &legacy),
        Some("gateway_network")
    );
    assert_eq!(
        catalog_slot_group(category, &[], &source, &legacy[..1]),
        Some("managed_service")
    );
    for key in ["runtime_capabilities", "required_permissions"] {
        source.metadata.insert(key.into(), serde_json::json!([]));
        assert_eq!(
            catalog_slot_group(category, &[], &source, &legacy),
            Some("managed_service"),
            "explicit {key} must win over legacy tags"
        );
        source.metadata.clear();
    }
    assert_eq!(
        catalog_slot_group(category, &["managed_service".into()], &source, &legacy),
        Some("managed_service")
    );
    assert_eq!(
        catalog_slot_group(category, &["model_provider".into()], &source, &legacy),
        Some("model_provider")
    );
    assert_eq!(catalog_slot_group("mcp", &[], &source, &legacy), None);
    assert_eq!(
        plugin_slot_group(
            category,
            &["managed_service".into()],
            None,
            ["privacy_masking"]
        ),
        Some("gateway_network")
    );
    assert!(!matches_slot_group(
        Some("gateway_network"),
        &["managed_service".into()],
        None,
        "managed_service"
    ));
    assert!(matches_slot_group(
        Some("gateway_network"),
        &["network_egress_provider".into()],
        None,
        "network_egress_provider"
    ));
}
