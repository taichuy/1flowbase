use crate::{AuthenticationProviderDescriptor, AuthenticationRequest, AuthenticationResponse};
use serde_json::json;

#[test]
fn authentication_wire_preserves_instance_request_and_rejects_host_authority() {
    let wire = json!({"login_entry_id":"entry","method":"POST","action":"complete","query":{},"cookies":{},"body_base64":"AA=="});
    let req: AuthenticationRequest = serde_json::from_value(wire.clone()).unwrap();
    assert_eq!(serde_json::to_value(req).unwrap(), wire);
    let response = json!({"type":"redirect","location":"/"});
    let out: AuthenticationResponse = serde_json::from_value(response.clone()).unwrap();
    assert_eq!(serde_json::to_value(out).unwrap(), response);
    for key in ["connection_id", "session_id", "config"] {
        let mut forged = wire.clone();
        forged[key] = json!("forged");
        assert!(serde_json::from_value::<AuthenticationRequest>(forged).is_err());
    }
}

#[test]
fn authentication_descriptor_rejects_public_secret_controls_and_local_password_claims() {
    let valid = json!({"auth_type":"1flowbase/github-login","display_name":"GitHub","config_schema":[{"key":"client_id","label":"Client ID","type":"string"},{"key":"token","label":"Token","type":"string","control":"password"}],"default_public_ui_block":"github-login","public_variable_keys":["client_id"],"contribution_id":"fixture.auth"});
    let descriptor: AuthenticationProviderDescriptor =
        serde_json::from_value(valid.clone()).unwrap();
    descriptor.validate().unwrap();
    for key in ["client_secret", "PASSWORD", "token"] {
        let mut value = valid.clone();
        value["public_variable_keys"] = json!([key]);
        assert!(
            serde_json::from_value::<AuthenticationProviderDescriptor>(value)
                .unwrap()
                .validate()
                .is_err()
        );
    }
    for auth_type in [
        "password-local",
        "",
        "/github-login",
        "1flowbase/",
        "../github-login",
        "1flowbase/..",
        "1flowbase/./github-login",
        "1flowbase/github/login",
    ] {
        let mut value = valid.clone();
        value["auth_type"] = json!(auth_type);
        assert!(
            serde_json::from_value::<AuthenticationProviderDescriptor>(value)
                .unwrap()
                .validate()
                .is_err(),
            "{auth_type} must be rejected"
        );
    }
    for auth_type in [
        "github",
        "publisher.name/github-login",
        "publisher_name/login-type",
    ] {
        let mut value = valid.clone();
        value["auth_type"] = json!(auth_type);
        serde_json::from_value::<AuthenticationProviderDescriptor>(value)
            .unwrap()
            .validate()
            .unwrap();
    }
    let mut undeclared = valid.clone();
    undeclared["public_variable_keys"] = json!(["not_declared"]);
    assert!(
        serde_json::from_value::<AuthenticationProviderDescriptor>(undeclared)
            .unwrap()
            .validate()
            .is_err()
    );
    for field_type in ["secret", "password"] {
        let mut exposed = valid.clone();
        exposed["config_schema"][0] = json!({"key":"api_key","label":"API Key","type":field_type});
        exposed["public_variable_keys"] = json!(["api_key"]);
        assert!(
            serde_json::from_value::<AuthenticationProviderDescriptor>(exposed)
                .unwrap()
                .validate()
                .is_err(),
            "a harmless field name must not hide a {field_type} control"
        );
    }
}

#[test]
fn authentication_entry_action_is_explicit_finite_and_defaults_to_form() {
    use crate::AuthenticationEntryAction;
    let base = json!({"auth_type":"publisher/login","display_name":"External","config_schema":[],"default_public_ui_block":"form","public_variable_keys":[],"contribution_id":"fixture.auth"});
    let form: AuthenticationProviderDescriptor = serde_json::from_value(base.clone()).unwrap();
    assert_eq!(form.entry_action, AuthenticationEntryAction::RenderUi);
    for (wire, action) in [
        ("render_ui", AuthenticationEntryAction::RenderUi),
        ("external_login", AuthenticationEntryAction::ExternalLogin),
    ] {
        let mut input = base.clone();
        input["entry_action"] = json!(wire);
        let descriptor: AuthenticationProviderDescriptor = serde_json::from_value(input).unwrap();
        assert_eq!(descriptor.entry_action, action);
        assert_eq!(
            serde_json::to_value(descriptor).unwrap()["entry_action"],
            wire
        );
    }
    for unsupported in [
        json!("javascript"),
        json!({"url":"https://evil.example"}),
        json!(null),
    ] {
        let mut input = base.clone();
        input["entry_action"] = unsupported;
        assert!(serde_json::from_value::<AuthenticationProviderDescriptor>(input).is_err());
    }
}
