use super::*;
use crate::openapi_interface::contract::ApiInput;
fn context(id: &str) -> ApiOperationContext {
    ApiOperationContext {
        interface_id: id.into(),
        method: "GET".into(),
        path: "/fixture".into(),
    }
}
#[test]
fn catalog_download_projects_json_while_retained_asset_is_non_json() {
    let c = context("ui_management.catalog.download");
    assert!(UiManagementInput::document_input_unavailable(&c).is_none());
    assert!(UiManagementOutput::document_output_unavailable(&c).is_none());
    assert!(
        UiManagementOutput::document_output_schema(&c).is_none(),
        "inherit authentic catalog DTO schema"
    );
    let record = CatalogComponentResponse {
        component_code: "chart".into(),
        name: "Actual chart".into(),
        description: "Actual description".into(),
        import_code: "import Chart from './Chart'".into(),
        source_code: "export default function Chart() {}".into(),
        source: "official".into(),
        group: "visual".into(),
        upstream: super::super::super::ui_management::ComponentUpstreamBody {
            identity: "chart".into(),
            version: "1".into(),
        },
        version: "1".into(),
        keywords: vec!["chart".into()],
        catalog_updated_at: "2030-01-01".into(),
        source_locator: "catalog/chart".into(),
        source_checksum: "sha256:actual".into(),
        local_version: None,
    };
    let value = UiManagementOutput::CatalogComponent(record)
        .project_document_output(&c)
        .unwrap();
    assert_eq!(value["name"], "Actual chart");
    assert_eq!(value["source_code"], "export default function Chart() {}");
    let asset = context("ui_management.plugin_settings_module_asset.view");
    assert!(UiManagementInput::document_input_unavailable(&asset).is_none());
    assert!(matches!(
        UiManagementOutput::document_output_unavailable(&asset),
        Some(ApiEventUnavailableReason::BinaryResponse)
    ));
}

#[test]
fn plugin_settings_permissions_are_http_only() {
    use super::super::super::ui_management::{
        PluginSettingsPageDocument, PluginSettingsPageResponse, PluginSettingsRenderMode,
    };
    use interface_runtime::InterfaceContract;
    use serde_json::json;

    let user = uuid::Uuid::from_u128(1);
    let workspace = uuid::Uuid::from_u128(2);
    let mut actor = domain::ActorContext::root(user, workspace, "member");
    actor.is_root = false;
    actor.permissions = ["settings.write".into(), "settings.read".into()].into();
    actor.console_policy_fingerprint = Some("policy-fingerprint".into());
    let document = PluginSettingsPageDocument {
        route_id: "settings.plugin".into(),
        feature_id: "plugin.settings".into(),
        template_id: "template".into(),
        provider_code: "plugin".into(),
        contribution_code: "settings".into(),
        source: "export default function Settings() {}".into(),
        language: domain::UiCodeTemplateLanguage::Tsx,
        revision: 1,
        applied_plugin_version: "1.0.0".into(),
        overwrite_on_plugin_upgrade: true,
        code_modules: vec![],
    };
    let response = PluginSettingsPageResponse::for_actor(
        document,
        PluginSettingsRenderMode::Restricted,
        None,
        &actor,
    );
    let wire = serde_json::to_value(&response).unwrap();
    assert_eq!(wire["route_id"], "settings.plugin");
    assert_eq!(wire["render_mode"], "restricted");
    assert_eq!(wire["source"], "");
    assert!(wire.get("origin_grant").is_none());
    assert_eq!(
        wire["permissions"],
        json!(["settings.read", "settings.write"])
    );
    assert_eq!(wire["access_scope"]["user_id"], json!(user));
    assert_eq!(
        wire["access_scope"]["current_workspace_id"],
        json!(workspace)
    );
    assert_eq!(wire["access_scope"]["effective_display_role"], "member");
    assert_eq!(
        wire["access_scope"]["policy_fingerprint"],
        "policy-fingerprint"
    );

    let op = context("ui_management.plugin_settings_page.view");
    let output = UiManagementOutput::PluginSettingsPage(response);
    let document_value = output.project_document_output(&op).unwrap();
    let document_schema = UiManagementOutput::document_output_schema(&op).unwrap();
    let managed = output.project_for_managed_hook().unwrap();
    assert_eq!(document_value["route_id"], wire["route_id"]);
    assert!(document_schema.to_string().contains("route_id"));
    assert!(managed.to_string().contains("settings.plugin"));
    for projection in [document_value, document_schema, managed] {
        let projection = projection.to_string();
        assert!(!projection.contains("permissions"));
        assert!(!projection.contains("access_scope"));
        assert!(!projection.contains("policy-fingerprint"));
    }
}

#[test]
fn only_host_verification_or_explicit_origin_authority_enables_native_settings() {
    use super::super::super::ui_management::PluginSettingsRenderMode as Mode;
    use domain::ExtensionSignatureStatus::*;
    for signature in [Missing, UnknownKey, Invalid, Verified] {
        let expected = if signature == Verified {
            Mode::NativeTrusted
        } else {
            Mode::Restricted
        };
        assert_eq!(Mode::from_authority(signature, false), expected);
        assert_eq!(Mode::from_authority(signature, true), Mode::NativeTrusted);
    }
    assert_eq!(
        serde_json::to_value(Mode::NativeTrusted).unwrap(),
        "native_trusted"
    );
}
