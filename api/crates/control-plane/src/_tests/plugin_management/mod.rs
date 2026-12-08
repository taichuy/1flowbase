mod catalog;
mod extension_installation;
mod family;
mod install;
mod managed_service_install;
mod package_router;
pub(super) mod support;

#[test]
fn native_http_recovery_release_excludes_pre_contract_hosts() {
    use crate::plugin_management::{
        official_plugin_host_compatibility, validate_plugin_compatibility_requirement,
        PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM,
    };

    let minimum = "0.5.4";
    assert_eq!(
        official_plugin_host_compatibility(minimum, "0.5.3").status,
        PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM
    );
    let rejection = validate_plugin_compatibility_requirement(minimum, "0.5.3", None)
        .expect_err("pre-contract host must not install without an explicit override");
    assert!(rejection
        .to_string()
        .contains("plugin_host_version_below_minimum"));
    assert_eq!(
        official_plugin_host_compatibility(minimum, "0.5.4").status,
        "compatible"
    );
    assert!(
        validate_plugin_compatibility_requirement(minimum, "0.5.4", None)
            .expect("paired host meets recovery release minimum")
            .is_none()
    );
}

#[test]
fn embedded_javascript_release_rejects_pre_budget_and_mixed_ui_hosts() {
    use crate::plugin_management::{
        official_plugin_host_compatibility, validate_plugin_compatibility_requirement,
        PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM,
    };
    let minimum = "0.6.2";
    assert_eq!(
        official_plugin_host_compatibility(minimum, "0.6.1").status,
        PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM
    );
    assert!(
        validate_plugin_compatibility_requirement(minimum, "0.6.1", None)
            .expect_err(
                "old host must reject this release without an explicit compatibility override"
            )
            .to_string()
            .contains("plugin_host_version_below_minimum")
    );
    assert!(
        validate_plugin_compatibility_requirement(minimum, "0.6.2", None)
            .expect("paired host supports execution budget and mixed UI")
            .is_none()
    );
}

#[test]
fn boot_compatibility_override_is_specific_to_both_versions() {
    use crate::plugin_management::{
        validate_boot_requirement, PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM,
    };
    let metadata = serde_json::json!({"compatibility_override": {
        "reason": PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM,
        "acknowledged_current_host_version":"0.6.12", "acknowledged_minimum_host_version":"0.6.13"
    }});
    assert!(validate_boot_requirement("0.6.13", "0.6.12", &serde_json::Value::Null).is_err());
    assert!(validate_boot_requirement("0.6.13", "0.6.12", &metadata).is_ok());
    assert!(validate_boot_requirement("0.6.13", "0.6.11", &metadata).is_err());
    assert!(validate_boot_requirement("0.6.14", "0.6.12", &metadata).is_err());
    assert!(validate_boot_requirement("0.6.13", "0.6.13", &serde_json::Value::Null).is_ok());
}
