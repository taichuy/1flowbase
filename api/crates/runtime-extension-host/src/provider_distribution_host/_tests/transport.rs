use super::*;
use std::{fs, os::unix::fs::PermissionsExt};

struct NoStorage;
impl PluginDataPort for NoStorage {
    fn execute<'a>(
        &'a self,
        _: &'a PluginDataBinding,
        _: &'a extension_contracts::PluginDataRequest,
    ) -> extension_contracts::PluginDataFuture<'a> {
        panic!("undeclared storage access")
    }
}

#[tokio::test]
async fn distribution_transports_preserve_decision_and_eligibility() {
    for protocol in [
        "stdio_json_worker",
        extension_contracts::STDIO_JSON_MULTIPLEX_V1,
    ] {
        let dir = std::env::temp_dir().join(uuid::Uuid::now_v7().to_string());
        fs::create_dir_all(dir.join("bin")).unwrap();
        fs::write(
            dir.join("manifest.yaml"),
            include_str!("../../_tests/distribution/rule.yaml")
                .replace("stdio_json_worker", protocol)
                .replace("plugin_data.read, plugin_data.write", ""),
        )
        .unwrap();
        let exe = dir.join("bin/session-retry-distribution");
        fs::write(&exe, r#"#!/usr/bin/env python3
import json, sys
for line in sys.stdin:
    frame = json.loads(line)
    mux = 'EXPECTED_PROTOCOL' == 'stdio_json_multiplex_v1'
    if mux:
        assert frame['protocol'] == 'EXPECTED_PROTOCOL'
    req = frame['request'] if mux else frame
    assert req['method'] == 'select_distribution'
    result = dict(ok=True, result=dict(decision='select', target_id='a'))
    if mux:
        result = dict(protocol=frame['protocol'], kind='response', call_id=frame['call_id'], response=result)
    print(json.dumps(result), flush=True)
"#.replace("EXPECTED_PROTOCOL", protocol)).unwrap();
        fs::set_permissions(&exe, fs::Permissions::from_mode(0o700)).unwrap();
        let package = PackageLoader::load_provider_distribution(&dir).unwrap();
        let id = package.manifest.versioned_plugin_id().unwrap();
        let rule = &package.manifest.provider_distribution_rules[0];
        let mut host = ProviderDistributionHost::default();
        host.load(dir.to_str().unwrap(), &id, None).unwrap();
        for ready in [true, false] {
            let invocation = ProviderDistributionInvocation {
                invocation_id: "inv".into(),
                conversation_id: None,
                routing_policy_id: "policy".into(),
                attempt: 1,
                rule_id: rule.rule_id.clone(),
                rule_version: rule.rule_version.clone(),
                contract_version: rule.contract_version.clone(),
                registry_fingerprint: "fp".into(),
                config: Default::default(),
                candidates: vec![extension_contracts::ProviderDistributionCandidate {
                    target_id: "a".into(),
                    order: 1,
                    ready,
                    capabilities: Default::default(),
                }],
            };
            let principal = || RuntimeExecutionPrincipal {
                authentication_exchange: None,
                record_permissions: None,
                caller: None,
                workspace_id: "w".into(),
                actor_id: None,
                deadline_unix_ms: i64::MAX,
            };
            assert!(distribution_host_calls(
                &package,
                &invocation,
                principal(),
                Arc::new(NoStorage)
            )
            .unwrap()
            .is_none());
            let result = host
                .select(&id, invocation, principal(), Arc::new(NoStorage))
                .await;
            if ready {
                assert_eq!(
                    result.unwrap().decision,
                    ProviderDistributionDecision::Select {
                        target_id: "a".into()
                    }
                );
            } else {
                assert!(result
                    .unwrap_err()
                    .to_string()
                    .contains("ineligible target"));
            }
        }
        host.unload(&id).await.unwrap();
        fs::remove_dir_all(dir).unwrap();
    }
}
