use super::*;
use std::collections::BTreeSet;
struct NoCalls;
impl PluginDataPort for NoCalls {
    fn execute<'a>(
        &'a self,
        _: &'a PluginDataBinding,
        _: &'a extension_contracts::PluginDataRequest,
    ) -> extension_contracts::PluginDataFuture<'a> {
        panic!("constructing a binding must not access storage")
    }
}
#[test]
fn distribution_permissions_match_declaration() {
    use PluginDataPermission::{Read, Write};
    let dir = std::env::temp_dir().join(uuid::Uuid::now_v7().to_string());
    std::fs::create_dir_all(dir.join("bin")).unwrap();
    std::fs::write(dir.join("bin/session-retry-distribution"), []).unwrap();
    let mut observed = Vec::new();
    for declared in [
        "",
        "plugin_data.read",
        "plugin_data.write",
        "plugin_data.read, plugin_data.write",
    ] {
        std::fs::write(
            dir.join("manifest.yaml"),
            include_str!("rule.yaml").replace("plugin_data.read, plugin_data.write", declared),
        )
        .unwrap();
        let package = PackageLoader::load_provider_distribution(&dir).unwrap();
        let rule = &package.manifest.provider_distribution_rules[0];
        let mut invocation = ProviderDistributionInvocation {
            invocation_id: "inv".into(),
            conversation_id: None,
            routing_policy_id: "policy".into(),
            attempt: 1,
            rule_id: rule.rule_id.clone(),
            rule_version: rule.rule_version.clone(),
            contract_version: rule.contract_version.clone(),
            registry_fingerprint: "fp".into(),
            config: Default::default(),
            candidates: vec![],
        };
        let principal = || RuntimeExecutionPrincipal {
            authentication_exchange: None,
            record_permissions: None,
            caller: None,
            workspace_id: "w".into(),
            actor_id: None,
            deadline_unix_ms: 1,
        };
        let calls =
            distribution_host_calls(&package, &invocation, principal(), Arc::new(NoCalls)).unwrap();
        invocation.rule_version.push_str("-other");
        assert!(
            distribution_host_calls(&package, &invocation, principal(), Arc::new(NoCalls)).is_err()
        );
        observed.push(calls.map(|ctx| ctx.binding.permissions).unwrap_or_default());
    }
    std::fs::remove_dir_all(dir).unwrap();
    assert_eq!(
        observed,
        [
            BTreeSet::new(),
            BTreeSet::from([Read]),
            BTreeSet::from([Write]),
            BTreeSet::from([Read, Write])
        ]
    );
}
