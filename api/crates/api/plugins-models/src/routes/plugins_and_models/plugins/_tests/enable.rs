use super::EnablePluginBody;

#[test]
fn enable_distinguishes_legacy_empty_body_from_an_explicit_selection() {
    use EnablePluginBody::*;
    for body in ["", "{}", " \n{ }\t"] {
        assert!(matches!(
            EnablePluginBody::parse(body.as_bytes()),
            Ok(Unchanged {})
        ));
    }
    for body in [
        r#"{"resource_bindings":{}}"#,
        r#"{"resource_bindings":{"files":{"source_mode":"local"}}}"#,
    ] {
        assert!(matches!(
            EnablePluginBody::parse(body.as_bytes()),
            Ok(WithSources { .. })
        ));
    }
    for body in [
        "null",
        "[]",
        "[{}]",
        "{",
        "   ",
        r#"{"unexpected":true}"#,
        r#"{"resource_bindings":null}"#,
        r#"{"resource_bindings":{},"other":1}"#,
        r#"{"resource_bindings":{},"resource_bindings":{}}"#,
        r#"{"resource_bindings":{"files":{"source_mode":"external"}}}"#,
    ] {
        assert!(EnablePluginBody::parse(body.as_bytes()).is_err(), "{body}");
    }
}
