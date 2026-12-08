use super::*;
use crate::extension_bus::boot_snapshot::SnapshotAssembly;
#[tokio::test]
async fn external_auth_complete_boot_catalog_recognizes_all_safe_contracts() {
    use interface_runtime::InterfaceContract;
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let boot = state.extension_boot_snapshot.as_ref().unwrap();
    let _owner = boot
        .publish_complete_catalog(&state)
        .expect("complete managed catalog must accept every external-auth binding at startup");
    let registry = boot.interface_registry().unwrap().snapshot();
    for binding in [
        interface::GET_BINDING,
        interface::POST_BINDING,
        interface::AUTHORIZE_BINDING,
    ] {
        let plan = registry
            .plan(&interface_runtime::BindingId::new(binding).unwrap())
            .unwrap();
        assert!(plan.has_managed_invocation_bridge());
    }
    for contract_id in [
        interface::PublicInput::CONTRACT_ID,
        interface::PublicOutput::CONTRACT_ID,
        interface::AuthorizeInput::CONTRACT_ID,
        interface::AuthorizeOutput::CONTRACT_ID,
        interface::TargetError::CONTRACT_ID,
    ] {
        let descriptor = registry
            .managed_contracts()
            .find(|item| item.contract.contract_id() == contract_id)
            .expect("startup catalog must retain the actual typed contract");
        crate::extension_bus::FrozenManagedProjection::compile(
            extension_contracts::ManagedProjectionContract {
                contract_id: descriptor.contract.contract_id().into(),
                contract_version: descriptor.contract.version().into(),
                schema: descriptor
                    .schema
                    .as_deref()
                    .expect("canonical startup requires every safe schema")
                    .clone(),
            },
        )
        .unwrap();
    }
}

#[test]
fn callback_cancellation_and_failures_use_only_finite_safe_redirects() {
    assert_eq!(
        failure_redirect(&transaction::denied()),
        "/sign-in?auth_error=invalid_state"
    );
    assert_eq!(
        failure_redirect(&ApiError::from(
            control_plane::errors::ControlPlaneError::PermissionDenied(
                "self_registration_disabled"
            )
        )),
        "/sign-in?auth_error=registration_disabled"
    );
    assert_eq!(
        failure_redirect(&ApiError::from(
            control_plane::errors::ControlPlaneError::InvalidInput(
                "external_registration_email_required"
            )
        )),
        "/sign-in?auth_error=email_required"
    );
    assert_eq!(
        failure_redirect(&ApiError::from(
            control_plane::errors::ControlPlaneError::Conflict("external_identity_already_bound")
        )),
        "/sign-in?auth_error=identity_exists"
    );
    for (policy_code, expected_redirect) in [
        (
            "invitation_required",
            "/sign-in?auth_error=invitation_required",
        ),
        (
            "invitation_invalid",
            "/sign-in?auth_error=invitation_invalid",
        ),
        (
            "invitation_expired",
            "/sign-in?auth_error=invitation_expired",
        ),
        (
            "invitation_exhausted",
            "/sign-in?auth_error=invitation_exhausted",
        ),
        (
            "invitation_max_uses_reached",
            "/sign-in?auth_error=invitation_exhausted",
        ),
        (
            "invitation_revoked",
            "/sign-in?auth_error=invitation_revoked",
        ),
        (
            "invitation_email_mismatch",
            "/sign-in?auth_error=invitation_email_mismatch",
        ),
        (
            "unlisted_policy_secret",
            "/sign-in?auth_error=external_auth_failed",
        ),
    ] {
        let err = ApiError(control_plane::auth::workspace_policy_denied(
            policy_code.to_string(),
        ));
        assert_eq!(
            failure_redirect(&err),
            expected_redirect,
            "policy_code={policy_code}"
        );
    }
}
