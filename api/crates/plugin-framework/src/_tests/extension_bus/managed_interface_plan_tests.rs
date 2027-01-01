use super::*;

#[test]
fn legacy_create_preserves_exact_six_permissions_only_on_create() {
    let m =
        compile_managed_interface_module(["model_definitions.create", "model_definitions.update"])
            .unwrap();
    assert_eq!(m.extension_points.len(), 18);
    for (phase, suffix) in [
        (HookPhase::Authorization, "authorization"),
        (HookPhase::Admission, "admission"),
        (HookPhase::Before, "before"),
        (HookPhase::After, "after"),
        (HookPhase::Failure, "failure"),
        (HookPhase::Completion, "completion"),
    ] {
        for interface in ["model_definitions.create", "model_definitions.update"] {
            let mut expected = vec![(format!("1flowbase.interface.{interface}.{suffix}"), false)];
            if interface == "model_definitions.create" {
                expected.push((format!("1flowbase.model-definitions.create.{suffix}"), true));
            }
            assert_eq!(
                managed_interface_points(interface, phase).collect::<Vec<_>>(),
                expected
            );
            for (id, legacy) in expected {
                let point = m
                    .extension_points
                    .iter()
                    .find(|p| p.point_id.as_str() == id)
                    .unwrap();
                let (contract, permission) = if legacy {
                    ("managed-hook", "hook.model_definitions.create")
                } else {
                    ("managed-interface", "hook.interface")
                };
                assert_eq!(
                    point.contract,
                    ContractDescriptor::new(contract, "1").unwrap()
                );
                let observer = matches!(suffix, "after" | "failure" | "completion");
                assert_eq!(managed_interface_is_observer(phase), observer);
                assert_eq!(
                    point.failure,
                    if observer {
                        FailureSemantics::BestEffort
                    } else {
                        FailureSemantics::FailClosed
                    }
                );
                assert_eq!(point.allowed_permissions.len(), 1);
                assert_eq!(
                    point.allowed_permissions.iter().next().unwrap().as_str(),
                    format!("{permission}.{suffix}")
                );
            }
        }
    }
}
