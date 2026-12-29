use std::fs;

use serde_json::json;
use time::OffsetDateTime;
use uuid::Uuid;

use super::{
    installed_entry_matches_query, populate_installed_entry_metadata, to_local_inventory_entry,
};

fn sample_extension_record(
    artifact_id: &str,
    local_path: Option<String>,
    receipt: serde_json::Value,
) -> domain::ExtensionInstallationRecord {
    domain::ExtensionInstallationRecord {
        contract_version: Some("1flowbase.provider/v2".to_string()),
        id: Uuid::now_v7(),
        identity: domain::ExtensionInstallationIdentity {
            category: domain::ExtensionCategory::RuntimeExtensions,
            organization: "taichuy".to_string(),
            artifact_id: artifact_id.to_string(),
            version: "0.1.0".to_string(),
        },
        source_kind: "official_registry".to_string(),
        trust_level: "verified_official".to_string(),
        expected_checksum: None,
        signature_status: domain::ExtensionSignatureStatus::Verified,
        signature_algorithm: None,
        signing_key_id: None,
        warnings: Vec::new(),
        receipt,
        application_action: domain::ExtensionApplicationAction::None,
        is_system_reserved: false,
        node_id: "node-1".to_string(),
        local_path,
        local_checksum: None,
        status: domain::ExtensionInstallationStatus::Installed,
        is_current: true,
        created_by: Uuid::now_v7(),
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
    }
}

fn sample_plugin_record(
    installation_id: Uuid,
    provider_code: &str,
    metadata_json: serde_json::Value,
) -> domain::PluginInstallationRecord {
    domain::PluginInstallationRecord {
        id: installation_id,
        scope_id: Uuid::nil(),
        category: domain::ExtensionCategory::RuntimeExtensions,
        organization: "taichuy".to_string(),
        provider_code: provider_code.to_string(),
        plugin_id: format!("{provider_code}@0.1.0"),
        plugin_version: "0.1.0".to_string(),
        contract_version: "1flowbase.provider/v2".to_string(),
        protocol: "stdio_json".to_string(),
        display_name: "Sample Plugin".to_string(),
        source_kind: "official_registry".to_string(),
        trust_level: "verified_official".to_string(),
        verification_status: domain::PluginVerificationStatus::Valid,
        desired_state: domain::PluginDesiredState::ActiveRequested,
        expected_checksum: None,
        signature_status: domain::ExtensionSignatureStatus::Verified,
        signature_algorithm: None,
        signing_key_id: None,
        legacy_manifest_compatibility: None,
        metadata_json,
        is_system_reserved: false,
        created_by: Uuid::now_v7(),
        updated_by: None,
        created_at: OffsetDateTime::UNIX_EPOCH,
        updated_at: OffsetDateTime::UNIX_EPOCH,
    }
}

#[test]
fn installed_source_filter_preserves_order_and_source_aliases() {
    let sources = [
        "uploaded",
        "builtin",
        "local",
        "mirror",
        "official_repository",
        "custom",
        "official",
        "official_registry",
        "builtin",
    ];
    for (filter, expected) in [
        ("official", vec![1, 4, 6, 7, 8]),
        ("uploaded", vec![0, 2]),
        ("mirror", vec![3]),
        ("custom", vec![5]),
        ("unknown", vec![]),
    ] {
        let matches: Vec<_> = sources
            .iter()
            .enumerate()
            .filter_map(|(i, source)| super::installed_source_matches(source, filter).then_some(i))
            .collect();
        assert_eq!(matches, expected);
    }
}

#[tokio::test]
async fn canonical_assets_icon_svg_encodes_as_data_uri() {
    let dir = std::env::temp_dir().join(format!("ext-icon-canonical-{}", Uuid::now_v7()));
    fs::create_dir_all(dir.join("_assets")).unwrap();
    fs::write(
        dir.join("_assets/icon.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><circle cx="12" cy="12" r="10"/></svg>"#,
    )
    .unwrap();

    let current = sample_extension_record("openai", None, json!({}));
    let plugin = sample_plugin_record(
        current.id,
        "openai",
        json!({
            "plugin_type": "model_provider",
            "icon": "_assets/icon.svg",
            "description": "OpenAI provider",
            "minimum_host_version": "0.1.0",
            "slot_codes": ["model_provider"]
        }),
    );
    let mut response = to_local_inventory_entry(current.clone()).unwrap();
    populate_installed_entry_metadata(
        &mut response,
        &current,
        Some(&plugin),
        Some(dir.to_str().unwrap()),
        None,
        runtime_profile::FALLBACK_LOCALE,
    )
    .await;
    let _ = fs::remove_dir_all(&dir);

    assert!(
        response
            .icon
            .as_deref()
            .is_some_and(|icon| icon.starts_with("data:image/svg+xml;base64,")),
        "expected canonical _assets/icon.svg to encode as data URI, got {:?}",
        response.icon
    );
}

#[tokio::test]
async fn non_canonical_icon_and_managed_feature_menu_token_return_none() {
    let dir = std::env::temp_dir().join(format!("ext-icon-noncanonical-{}", Uuid::now_v7()));
    fs::create_dir_all(dir.join("_assets")).unwrap();
    fs::write(
        dir.join("_assets/icon.svg"),
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><rect width="24" height="24"/></svg>"#,
    )
    .unwrap();

    let current = sample_extension_record("compute-monitor", None, json!({}));
    let legacy_plugin = sample_plugin_record(
        current.id,
        "compute-monitor",
        json!({
            "plugin_type": "managed_service",
            "icon": "icon.svg",
            "managed_service": {
                "feature": {
                    "icon": "monitor",
                    "description": "Monitor compute usage"
                }
            }
        }),
    );
    let mut response = to_local_inventory_entry(current.clone()).unwrap();
    populate_installed_entry_metadata(
        &mut response,
        &current,
        Some(&legacy_plugin),
        Some(dir.to_str().unwrap()),
        None,
        runtime_profile::FALLBACK_LOCALE,
    )
    .await;
    assert_eq!(response.icon, None);

    let feature_only_plugin = sample_plugin_record(
        current.id,
        "compute-monitor",
        json!({
            "plugin_type": "managed_service",
            "managed_service": {
                "feature": {
                    "icon": "monitor",
                    "description": "Monitor compute usage"
                }
            }
        }),
    );
    let mut response_feature_only = to_local_inventory_entry(current.clone()).unwrap();
    populate_installed_entry_metadata(
        &mut response_feature_only,
        &current,
        Some(&feature_only_plugin),
        Some(dir.to_str().unwrap()),
        None,
        runtime_profile::FALLBACK_LOCALE,
    )
    .await;
    let _ = fs::remove_dir_all(&dir);

    assert_eq!(response_feature_only.icon, None);
}

fn collector_record(data_uri: &str) -> domain::ExtensionInstallationRecord {
    sample_extension_record(
        "codex-logs-collector",
        None,
        json!({
            "distribution_kind": "client_collector",
            "client_collector_icon": data_uri,
            "client_collector": {
                "schema_version": "1flowbase.client-collector/v1",
                "distribution_kind": "client_collector",
                "organization": "taichuy",
                "artifact_id": "codex-logs-collector",
                "collector_code": "codex-logs-collector",
                "source_client": "codex",
                "display_name": "Codex",
                "version": "0.4.5",
                "execution_target": "client",
                "protocol_version": "1flowbase.agent-logs/v1",
                "entry": "codex-logs-collector",
                "minimum_host_version": "0.5.3",
                "icon": "icon.svg",
                "description": {
                    "en_US": "Codex collector",
                    "zh_Hans": "Codex 采集器"
                },
                "assets": []
            }
        }),
    )
}

#[tokio::test]
async fn client_collector_receipt_cached_icon_populates_data_uri() {
    let data_uri =
        "data:image/svg+xml;base64,PHN2ZyB4bWxucz0iaHR0cDovL3d3dy53My5vcmcvMjAwMC9zdmciLz4=";
    let current = collector_record(data_uri);
    let mut response = to_local_inventory_entry(current.clone()).unwrap();
    populate_installed_entry_metadata(&mut response, &current, None, None, None, "en_US").await;

    assert_eq!(response.icon.as_deref(), Some(data_uri));
    assert_eq!(response.plugin_type.as_deref(), Some("client_collector"));
}

#[tokio::test]
async fn installed_collector_description_drives_localized_search_and_falls_back_to_default() {
    for (preferred, zh, expected, absent) in [
        (
            Some("zh_Hans"),
            Some("采集日志"),
            "采集日志",
            "codex collector",
        ),
        (
            Some("en_US"),
            Some("采集日志"),
            "Codex collector",
            "采集日志",
        ),
        (None, Some("采集日志"), "Codex collector", "采集日志"),
        (Some("zh_Hans"), None, "Codex collector", "采集日志"),
        (Some("zh_Hans"), Some(" "), "Codex collector", "采集日志"),
    ] {
        let mut current = collector_record("");
        let descriptions = current.receipt["client_collector"]["description"]
            .as_object_mut()
            .unwrap();
        descriptions.remove("zh_Hans");
        if let Some(zh) = zh {
            descriptions.insert("zh_Hans".into(), json!(zh));
        }
        let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(
            &axum::http::HeaderMap::new(),
        )
        .resolve(preferred.map(str::to_owned));
        let mut response = to_local_inventory_entry(current.clone()).unwrap();
        populate_installed_entry_metadata(
            &mut response,
            &current,
            None,
            None,
            None,
            locale.as_str(),
        )
        .await;
        assert_eq!(response.description.as_deref(), Some(expected));
        assert!(installed_entry_matches_query(
            &response,
            &expected.to_lowercase()
        ));
        assert!(!installed_entry_matches_query(&response, absent));
    }
}

#[tokio::test]
async fn installed_frontstage_copy_respects_request_locale_and_provenance() {
    let manifest = plugin_framework::parse_plugin_manifest(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../plugins/capability-plugins/1flowbase/manifest.yaml"
    )))
    .unwrap();
    for (requested, preferred, source, reserved, organization, custom_name, translated) in [
        (
            "zh_Hans",
            "en_US",
            "builtin",
            true,
            "1flowbase",
            false,
            true,
        ),
        (
            "en_US",
            "zh_Hans",
            "builtin",
            true,
            "1flowbase",
            false,
            false,
        ),
        (
            "zh_Hans",
            "en_US",
            "uploaded",
            false,
            "1flowbase",
            false,
            false,
        ),
        ("zh_Hans", "en_US", "builtin", true, "other", false, false),
        ("zh_Hans", "en_US", "builtin", true, "1flowbase", true, true),
    ] {
        let mut headers = axum::http::HeaderMap::new();
        headers.insert("x-1flowbase-locale", requested.parse().unwrap());
        let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers)
            .resolve(Some(preferred.into()));
        let mut record = sample_extension_record("1flowbase", None, json!({}));
        record.identity.category = domain::ExtensionCategory::CapabilityPlugins;
        record.identity.organization = organization.into();
        record.source_kind = source.into();
        record.is_system_reserved = reserved;
        let mut plugin = sample_plugin_record(
            record.id,
            "1flowbase",
            json!({"description":manifest.description}),
        );
        plugin.display_name = if custom_name {
            "My block".into()
        } else {
            manifest.display_name.clone()
        };
        let mut response = to_local_inventory_entry(record.clone()).unwrap();
        populate_installed_entry_metadata(
            &mut response,
            &record,
            Some(&plugin),
            None,
            None,
            locale.as_str(),
        )
        .await;
        assert_eq!(
            response.display_name.as_deref(),
            Some(if translated && !custom_name {
                "1flowbase 内置前台区块"
            } else {
                &plugin.display_name
            })
        );
        assert_eq!(
            response.description.as_deref(),
            Some(if translated {
                "系统内置的通用原生 React 区块类型，可在所有工作区使用。"
            } else {
                &manifest.description
            })
        );
    }
}

#[test]
fn inventory_version_and_current_share_diagnosis_but_managed_hook_redacts_details() {
    use interface_runtime::InterfaceContract;
    let current = sample_extension_record("sample", None, json!({}));
    let artifact = domain::PluginArtifactInstanceRecord {
        node_id: current.node_id.clone(),
        installation_id: current.id,
        local_version: None,
        local_checksum: None,
        local_path: None,
        package_path: None,
        manifest_fingerprint: None,
        artifact_status: domain::PluginArtifactInstanceStatus::Corrupted,
        runtime_status: domain::PluginRuntimeStatus::LoadFailed,
        availability_status: domain::PluginAvailabilityStatus::LoadFailed,
        checked_at: current.updated_at,
        last_error: Some("plugin_fault:contract:manifest_incompatible:private diagnostic".into()),
        is_current: true,
    };
    let mut response = to_local_inventory_entry(current).unwrap();
    super::project_version_state(
        &mut response.installed_versions[0],
        domain::PluginDesiredState::ActiveRequested,
        domain::ExtensionCategory::RuntimeExtensions,
        true,
        Some(&artifact),
    );
    super::project_current_state(&mut response);
    let wire = serde_json::to_value(&response).unwrap();
    for key in [
        "desired_state",
        "artifact_status",
        "last_error",
        "runtime_status",
        "availability_status",
        "quarantine_fault_domain",
        "quarantine_reason_code",
    ] {
        assert!(wire[key].is_string(), "{key}");
        assert_eq!(wire[key], wire["installed_versions"][0][key], "{key}");
    }
    assert_eq!(wire["quarantine_fault_domain"], "contract");
    assert_eq!(wire["quarantine_reason_code"], "manifest_incompatible");
    let view = super::interface::ExtensionCenterOutput::Installation(response)
        .project_for_managed_hook()
        .unwrap();
    for record in [&view["0"], &view["0"]["installed_versions"][0]] {
        assert_eq!(
            record["last_error"]["byte_count"],
            wire["last_error"].as_str().unwrap().len()
        );
        for key in [
            "artifact_status",
            "desired_state",
            "runtime_status",
            "availability_status",
            "quarantine_fault_domain",
            "quarantine_reason_code",
        ] {
            assert_eq!(
                record[key]["byte_count"],
                wire[key].as_str().unwrap().len(),
                "{key}"
            );
        }
    }
    assert!(!view.to_string().contains("private diagnostic"));
}

#[tokio::test]
async fn slot_group_projects_declared_runtime_capabilities_and_filters_the_same_dto() {
    for (code, capability, group, excluded) in [
        (
            "redactor",
            "privacy_masking",
            "gateway_network",
            "managed_service",
        ),
        (
            "privacy-masking-demo",
            "service.execute",
            "managed_service",
            "gateway_network",
        ),
    ] {
        let current = sample_extension_record(code, None, json!({}));
        let mut plugin = sample_plugin_record(
            current.id,
            code,
            json!({
                "slot_codes": [], "plugin_type": "managed_service",
                "managed": {
                    "module": { "contributions": [{"required_permissions": ["privacy.policy.sync"]}] },
                    "execution_bindings": [{"runtime": {"capabilities": [capability]}}]
                }
            }),
        );
        let mut row = to_local_inventory_entry(current.clone()).unwrap();
        populate_installed_entry_metadata(
            &mut row,
            &current,
            Some(&plugin),
            None,
            None,
            runtime_profile::FALLBACK_LOCALE,
        )
        .await;
        assert_eq!(row.slot_group.as_deref(), Some(group));
        assert!(row.slot_codes.is_empty());
        assert!(super::installed_entry_matches_slot(&row, group));
        assert!(!super::installed_entry_matches_slot(&row, excluded));
        plugin.metadata_json["managed"]["execution_bindings"][0]["runtime"] = json!({});
        populate_installed_entry_metadata(
            &mut row,
            &current,
            Some(&plugin),
            None,
            None,
            runtime_profile::FALLBACK_LOCALE,
        )
        .await;
        assert_eq!(row.slot_group.as_deref(), Some("gateway_network"));
    }
}
