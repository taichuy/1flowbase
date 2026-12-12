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

#[tokio::test]
async fn published_fields_validate_catalog_and_match_only_the_workspace_and_target() {
    use super::{Arc, InMemoryPrivacyRepo, PrivacyMaskingKernel, PrivacyOutputCatalog, Uuid};
    use extension_contracts::PrivacyMaskingOutputTargetDto;
    struct Catalog;
    impl PrivacyOutputCatalog for Catalog {
        fn list(
            &self,
            _: Uuid,
        ) -> std::pin::Pin<
            Box<
                dyn std::future::Future<Output = anyhow::Result<Vec<PrivacyMaskingOutputTargetDto>>>
                    + Send
                    + '_,
            >,
        > {
            Box::pin(async {
                Ok(serde_json::from_value(json!([
                    {"target_kind":"interface","target_id":"list","name":"List","paths":[["each",{"key":"memo"}]]},
                    {"target_kind":"table","target_id":"contacts","name":"Contacts","paths":[[{"key":"email"}],[{"key":"memo"}]]}
                ]))?)
            })
        }
    }
    let kernel =
        PrivacyMaskingKernel::new(Arc::new(InMemoryPrivacyRepo::default()), "test-secret").unwrap();
    let workspace = Uuid::new_v4();
    let install = Uuid::new_v4();
    let mut policy: PrivacyMaskingWorkspacePolicyDto=serde_json::from_value(json!({"output_bindings":[
        {"target_kind":"interface","target_id":"list","enabled":true,"fields":[{"path":["each",{"key":"memo"}],"literals":["abc"]}]},
        {"target_kind":"table","target_id":"contacts","enabled":true,"fields":[{"path":[{"key":"email"}],"literals":["abc"]}]}
    ]})).unwrap();
    kernel.set_output_catalog(Arc::new(Catalog)).unwrap();
    kernel
        .sync_workspace_policy(install, workspace, None, &policy)
        .await
        .unwrap();
    policy.output_bindings[1].fields[0].path = vec![Key("hidden".into())];
    assert!(kernel
        .sync_workspace_policy(install, workspace, None, &policy)
        .await
        .is_err());
    let mut data = json!([{"memo":"abc","email":"abc"}]);
    for (ws, id, table, n) in [
        (Uuid::new_v4(), "list", "contacts", 0),
        (workspace, "other", "other", 0),
        (workspace, "list", "contacts", 2),
    ] {
        assert_eq!(
            kernel
                .redact_output(ws, id, Some((table, &[Each])), &mut data)
                .await
                .unwrap(),
            n
        );
    }
    assert_eq!(data, json!([{"memo":"***","email":"***"}]));

    policy.output_bindings[1].fields[0].path = vec![Key("memo".into())];
    for (left, right) in [("ABC", "BCDE"), ("BCDE", "ABC"), ("ABC", "ABCDE")] {
        policy.output_bindings[0].fields[0].literals = vec![left.into()];
        policy.output_bindings[1].fields[0].literals = vec![right.into()];
        kernel
            .sync_workspace_policy(install, workspace, None, &policy)
            .await
            .unwrap();
        let mut rows = json!([{"memo":"ABCDE"},{"memo":"xABCDE!"}]);
        assert_eq!(
            kernel
                .redact_output(workspace, "list", Some(("contacts", &[Each])), &mut rows)
                .await
                .unwrap(),
            2
        );
        assert_eq!(rows, json!([{"memo":"***"},{"memo":"x***!"}]));
    }
}
