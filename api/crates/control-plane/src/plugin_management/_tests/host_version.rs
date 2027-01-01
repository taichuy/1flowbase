use super::super::*;

fn acknowledgement(current: &str, minimum: &str) -> PluginCompatibilityOverride {
    PluginCompatibilityOverride {
        reason: PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM.into(),
        acknowledged_current_host_version: current.into(),
        acknowledged_minimum_host_version: minimum.into(),
    }
}

#[test]
fn hard_host_minimum_rejects_exact_overrides_at_install_and_boot() {
    for (current, requirement, minimum) in [
        ("0.6.99", "0.7.0", "0.7.0"),
        ("0.7.0-rc.1", " >= v0.7.0 ", "v0.7.0"),
        ("0.7.0", ">=0.7.1", "0.7.1"),
        ("0.9.0", "0.10.0", "0.10.0"),
        ("unknown", "0.7.0", "0.7.0"),
    ] {
        let projection = official_plugin_host_compatibility(requirement, current);
        assert_eq!(projection.minimum_host_version, minimum);
        assert_eq!(projection.status, PLUGIN_HOST_COMPATIBILITY_BELOW_MINIMUM);
        let ack = acknowledgement(current, minimum);
        for confirmation in [None, Some(&ack)] {
            let error =
                validate_plugin_compatibility_requirement(requirement, current, confirmation)
                    .expect_err("a hard minimum is not a risk acknowledgement");
            assert!(matches!(
                error.downcast_ref::<ControlPlaneError>(),
                Some(ControlPlaneError::Conflict(
                    "plugin_host_version_below_minimum"
                ))
            ));
            let message = error.to_string();
            assert!(
                message.contains(current)
                    && message.contains(minimum)
                    && message.contains("Upgrade"),
                "{message}"
            );
        }
        let metadata = json!({"compatibility_override": {
            "reason": ack.reason,
            "acknowledged_current_host_version": current,
            "acknowledged_minimum_host_version": minimum,
        }});
        assert!(validate_boot_requirement(requirement, current, &metadata).is_err());
    }
}

#[test]
fn host_minimum_accepts_matching_new_hosts_and_preserves_legacy_confirmation() {
    for (current, requirement) in [
        ("0.7.0", ">=0.7.0"),
        ("v0.7.0", "0.7.0+build.2"),
        ("0.10.0", "0.9.9"),
        ("0.6.0", "*"),
        ("0.6.0", ""),
    ] {
        assert_eq!(
            validate_plugin_compatibility_requirement(requirement, current, None).unwrap(),
            None
        );
    }
    let ack = acknowledgement("0.6.12", "0.6.13");
    for requirement in ["0.6.13", ">=0.6.13"] {
        assert!(validate_plugin_compatibility_requirement(requirement, "0.6.12", None).is_err());
        let receipt = validate_plugin_compatibility_requirement(requirement, "0.6.12", Some(&ack))
            .unwrap()
            .unwrap();
        let metadata = json!({"compatibility_override": receipt});
        assert!(validate_boot_requirement("0.6.13", "0.6.12", &metadata).is_ok());
        assert!(validate_boot_requirement(requirement, "0.6.11", &metadata).is_err());
    }
}
