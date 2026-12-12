use super::super::{CompiledWorkspacePolicy, OutputMaskingError};
use extension_contracts::{
    PrivacyMaskingFieldRuleDto, PrivacyMaskingPathStep::*, PrivacyMaskingWorkspacePolicyDto,
};
use serde_json::json;

#[test]
fn output_masking_is_exact_irreversible_and_fails_on_type_drift() {
    let dto: PrivacyMaskingWorkspacePolicyDto = serde_json::from_value(json!({
        "rules":[{"rule_id":"r", "name":"contact", "kind":"custom_regex", "placeholder_kind":"PRIVATE", "pattern":"abc|上海"}],
        "allowlist":["上海"]
    })).unwrap();
    let policy = CompiledWorkspacePolicy::compile(None, 1, &dto).unwrap();
    let mut rule = PrivacyMaskingFieldRuleDto {
        path: vec![Key("data".into()), Each, Key("a.b".into())],
        rule_ids: vec!["r".into()],
        literals: vec!["bcde".into(), "秘密.*".into()],
    };
    let mut data = json!({"data":[{"a.b":"abcde 上海 秘密.* 秘密X", "a":{"b":"abc"}}, {}, {"a.b":null}], "a.b":"abc"});
    let compiled = policy
        .compile_output_fields(std::slice::from_ref(&rule))
        .unwrap();
    assert_eq!(compiled.redact(&mut data).unwrap(), 2);
    assert_eq!(
        data,
        json!({"data":[{"a.b":"*** 上海 *** 秘密X", "a":{"b":"abc"}}, {}, {"a.b":null}], "a.b":"abc"})
    );
    assert_eq!(
        compiled.redact(&mut json!({"data":[{"a.b":123}]})),
        Err(OutputMaskingError::Shape)
    );
    assert_eq!(
        compiled.redact(&mut json!({"data":{}})),
        Err(OutputMaskingError::Shape)
    );
    drop(compiled);
    rule.rule_ids.push("missing".into());
    assert!(policy.compile_output_fields(&[rule]).is_err());
}
