use super::*;
#[test]
fn credential_only_redirect_is_unavailable_and_never_projected_as_empty_business_result() {
    let operation = ApiOperationContext {
        interface_id: OPERATIONS[2].into(),
        method: "POST".into(),
        path: "/api/console/me/external-identities/authorize".into(),
    };
    assert_eq!(
        AuthorizeOutput::document_output_unavailable(&operation),
        Some(domain::event_center::ApiEventUnavailableReason::CredentialBoundary)
    );
    let value = AuthorizeOutput {
        cookies: axum_extra::extract::cookie::CookieJar::new(),
        authorization_url:
            "https://provider.test/authorize?state=STATE-SENTINEL&code_challenge=CHALLENGE-SENTINEL"
                .into(),
    };
    assert!(value.project_document_output(&operation).is_err());
}
#[test]
fn both_public_methods_are_credential_boundaries() {
    for binding in &BINDINGS[..2] {
        let operation = ApiOperationContext {
            interface_id: binding.operation.into(),
            method: binding.method.into(),
            path: binding.path.into(),
        };
        assert_eq!(
            PublicInput::document_input_unavailable(&operation),
            Some(domain::event_center::ApiEventUnavailableReason::CredentialBoundary)
        );
    }
}
