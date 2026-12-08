use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    path::{Path, PathBuf},
    sync::Arc,
};

use extension_contracts::{
    PluginDataBinding, PluginDataOperation, PluginDataOperationResult, PluginDataPort,
    PluginDataRequest, PluginDataResponse, PluginDataRow, PluginDataValue,
    ProviderCountTokensInput, ProviderDistributionCandidate, ProviderDistributionInvocation,
    ProviderFinishReason, ProviderInvocationInput, ProviderStreamEvent,
};
use extension_package_runtime::{
    parse_plugin_manifest, PluginConsumptionKind, PluginExecutionMode,
};
use runtime_core::runtime_backend::{
    NetworkEgressRuntimePort, ProviderRuntimePort, RuntimeArtifactReference, RuntimeBackendError,
    RuntimeExecutionPort, RuntimeExecutionPrincipal, RuntimeExecutionRequest,
    RuntimeNetworkEgressActivation, RuntimePackageActivation, RuntimeProviderDistributionRequest,
    RuntimeRequestId, RuntimeStreamSinks, RuntimeTargetId,
};
use runtime_extension_host::{RuntimeArtifactResolver, RuntimeExtensionHost};

const PROVIDERS: [&str; 7] = [
    "aliyun_bailian",
    "anthropic",
    "chatgpt-codex",
    "deepseek",
    "gemini",
    "openai",
    "openai_compatible",
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OfficialEvidenceScope {
    StatefulExecution,
    ManifestAndBinary,
}

// Stateful compatibility evidence stays closed over actual real-host cases.
// Process-per-call managed extensions share a manifest/build evidence class;
// new package names do not imply a stateful execution case or behavior coverage.
fn official_evidence_scope(
    plugin_id: &str,
    mode: PluginExecutionMode,
    contract: &str,
    protocol: &str,
) -> Result<OfficialEvidenceScope, &'static str> {
    let (expected_mode, expected_contract, expected_protocol) = if PROVIDERS.contains(&plugin_id) {
        (
            PluginExecutionMode::StatefulProviderWorker,
            "1flowbase.provider/v2",
            if plugin_id == "chatgpt-codex" {
                "stdio_json_worker"
            } else {
                "stdio_json_multiplex_v1"
            },
        )
    } else {
        match plugin_id {
            "clash-proxy" => (
                PluginExecutionMode::StatefulRuntimeWorker,
                "1flowbase.network_egress_provider/v1",
                "stdio_json_worker",
            ),
            "session_retry_distribution" => (
                PluginExecutionMode::StatefulRuntimeWorker,
                extension_contracts::PROVIDER_DISTRIBUTION_RULE_CONTRACT_V1,
                "stdio_json_worker",
            ),
            _ => {
                return match (mode, contract, protocol) {
                    (
                        PluginExecutionMode::ProcessPerCall,
                        "1flowbase.extension-bus/v1",
                        "stdio_json" | "stdio_json_multiplex_v1",
                    ) => Ok(OfficialEvidenceScope::ManifestAndBinary),
                    _ => Err(
                        "unclassified official package requires explicit compatibility coverage",
                    ),
                };
            }
        }
    };
    if mode != expected_mode || contract != expected_contract || protocol != expected_protocol {
        return Err("official package mode/contract/protocol differs from its evidence scope");
    }
    Ok(OfficialEvidenceScope::StatefulExecution)
}

#[test]
fn official_evidence_inventory_rejects_new_stateful_and_misclassified_packages() {
    for protocol in ["stdio_json", "stdio_json_multiplex_v1"] {
        // A future valid managed package has the same evidence scope as the
        // original connectors. The former ID whitelist rejected both carriers.
        assert_eq!(
            official_evidence_scope(
                "future-managed-extension",
                PluginExecutionMode::ProcessPerCall,
                "1flowbase.extension-bus/v1",
                protocol,
            ),
            Ok(OfficialEvidenceScope::ManifestAndBinary)
        );
        for mode in [
            PluginExecutionMode::StatefulProviderWorker,
            PluginExecutionMode::StatefulRuntimeWorker,
            PluginExecutionMode::InProcess,
            PluginExecutionMode::DeclarativeOnly,
        ] {
            assert!(official_evidence_scope(
                "future-managed-extension",
                mode,
                "1flowbase.extension-bus/v1",
                protocol,
            )
            .is_err());
        }
        assert!(official_evidence_scope(
            "future-managed-extension",
            PluginExecutionMode::ProcessPerCall,
            "1flowbase.provider/v2",
            protocol,
        )
        .is_err());
    }
    for protocol in ["stdio_json_worker", "unknown_carrier"] {
        assert!(official_evidence_scope(
            "future-managed-extension",
            PluginExecutionMode::ProcessPerCall,
            "1flowbase.extension-bus/v1",
            protocol,
        )
        .is_err());
    }
    for id in PROVIDERS
        .into_iter()
        .chain(["clash-proxy", "session_retry_distribution"])
    {
        let (mode, contract, protocol) = match id {
            "clash-proxy" => (
                PluginExecutionMode::StatefulRuntimeWorker,
                "1flowbase.network_egress_provider/v1",
                "stdio_json_worker",
            ),
            "session_retry_distribution" => (
                PluginExecutionMode::StatefulRuntimeWorker,
                extension_contracts::PROVIDER_DISTRIBUTION_RULE_CONTRACT_V1,
                "stdio_json_worker",
            ),
            _ => (
                PluginExecutionMode::StatefulProviderWorker,
                "1flowbase.provider/v2",
                if id == "chatgpt-codex" {
                    "stdio_json_worker"
                } else {
                    "stdio_json_multiplex_v1"
                },
            ),
        };
        assert_eq!(
            official_evidence_scope(id, mode, contract, protocol),
            Ok(OfficialEvidenceScope::StatefulExecution)
        );
        assert!(official_evidence_scope(id, mode, contract, "unknown_carrier").is_err());
        assert!(official_evidence_scope(id, mode, "1flowbase.extension-bus/v1", protocol).is_err());
        assert!(official_evidence_scope(
            id,
            PluginExecutionMode::ProcessPerCall,
            "1flowbase.extension-bus/v1",
            "stdio_json_multiplex_v1",
        )
        .is_err());
    }
    for mode in [
        PluginExecutionMode::StatefulProviderWorker,
        PluginExecutionMode::StatefulRuntimeWorker,
        PluginExecutionMode::ProcessPerCall,
    ] {
        assert!(official_evidence_scope(
            "new-package",
            mode,
            "1flowbase.provider/v2",
            "stdio_json_multiplex_v1",
        )
        .is_err());
    }
}

struct StagedPackages(PathBuf);

impl Drop for StagedPackages {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

struct StagedArtifactResolver(PathBuf);

#[async_trait::async_trait]
impl RuntimeArtifactResolver for StagedArtifactResolver {
    async fn resolve(
        &self,
        artifact: &RuntimeArtifactReference,
    ) -> Result<PathBuf, RuntimeBackendError> {
        Ok(self.0.join(artifact.as_str()))
    }
}

fn official_root() -> PathBuf {
    std::env::var_os("ONEFLOWBASE_OFFICIAL_PLUGIN_ROOT")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../../..")
                .join("1flowbase-official-plugins")
        })
}

fn copy_runtime_assets(source: &Path, destination: &Path) {
    fs::create_dir_all(destination).expect("stage official package directory");
    for entry in fs::read_dir(source).expect("read official package source") {
        let entry = entry.expect("official package source entry");
        if matches!(
            entry.file_name().to_str(),
            Some("demo" | "scripts" | "src" | "tests" | "target")
        ) {
            continue;
        }
        let destination = destination.join(entry.file_name());
        if entry.path().is_dir() {
            copy_runtime_assets(&entry.path(), &destination);
        } else if entry.path().is_file() {
            fs::copy(entry.path(), destination).expect("copy official runtime asset");
        }
    }
}

fn stage_built_packages(official_root: &Path) -> StagedPackages {
    let stage_root = std::env::temp_dir().join(format!(
        "oneflowbase-official-runtime-conformance-{}-{}",
        std::process::id(),
        time::OffsetDateTime::now_utc().unix_timestamp_nanos()
    ));
    let extension_root = official_root.join("runtime-extensions/@taichuy");
    for plugin_id in PROVIDERS
        .into_iter()
        .chain(["clash-proxy", "session-retry-distribution"])
    {
        let source = extension_root.join(plugin_id);
        let destination = stage_root.join(plugin_id);
        copy_runtime_assets(&source, &destination);
        let manifest = parse_plugin_manifest(
            &fs::read_to_string(source.join("manifest.yaml")).expect("official manifest"),
        )
        .expect("official manifest contract");
        let entry = Path::new(&manifest.runtime.entry);
        let binary_name = entry.file_name().expect("runtime entry binary name");
        let built_binary = source.join("target/debug").join(binary_name);
        assert!(
            built_binary.is_file(),
            "{} must be built before host conformance",
            built_binary.display()
        );
        let staged_binary = destination.join(entry);
        fs::create_dir_all(staged_binary.parent().expect("runtime entry parent"))
            .expect("stage runtime bin directory");
        fs::copy(&built_binary, &staged_binary).expect("stage built official executable");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mut permissions = fs::metadata(&staged_binary).unwrap().permissions();
            permissions.set_mode(0o755);
            fs::set_permissions(&staged_binary, permissions).unwrap();
        }
    }
    StagedPackages(stage_root)
}

fn count_tokens_input(provider_code: &str) -> ProviderCountTokensInput {
    ProviderCountTokensInput::from_invocation(ProviderInvocationInput {
        provider_instance_id: format!("conformance-{provider_code}"),
        provider_code: provider_code.to_string(),
        protocol: "openai_chat".to_string(),
        model: "conformance-model".to_string(),
        ..ProviderInvocationInput::default()
    })
}

fn generate_input(provider_code: &str) -> ProviderInvocationInput {
    ProviderInvocationInput {
        provider_instance_id: format!("conformance-{provider_code}"),
        provider_code: provider_code.to_string(),
        protocol: "openai_chat".to_string(),
        model: "conformance-model".to_string(),
        ..ProviderInvocationInput::default()
    }
}

fn versioned_plugin_id(extension_root: &Path, plugin_id: &str) -> String {
    let manifest_path = extension_root.join(plugin_id).join("manifest.yaml");
    let manifest = parse_plugin_manifest(
        &fs::read_to_string(&manifest_path).expect("official manifest must be readable"),
    )
    .unwrap_or_else(|error| panic!("{}: {error}", manifest_path.display()));
    format!("{}@{}", manifest.plugin_id, manifest.version)
}

#[tokio::test]
#[ignore = "requires every official runtime package built; executes 9 stateful packages, process-per-call manifest/build-only"]
async fn d_008_eight_official_runtime_extensions_execute_through_the_real_host() {
    let official_root = official_root();
    let staged = stage_built_packages(&official_root);
    let extension_root = official_root.join("runtime-extensions/@taichuy");
    let expected = BTreeSet::from([
        "aliyun_bailian".to_string(),
        "anthropic".to_string(),
        "chatgpt-codex".to_string(),
        "clash-proxy".to_string(),
        "deepseek".to_string(),
        "gemini".to_string(),
        "openai".to_string(),
        "openai_compatible".to_string(),
        "session_retry_distribution".to_string(),
    ]);
    let mut actual = BTreeSet::new();
    let mut manifest_build_only = BTreeSet::new();
    let mut modes = BTreeSet::new();
    let mut protocols = BTreeSet::new();

    for entry in fs::read_dir(&extension_root).expect("official runtime-extension directory") {
        let entry = entry.expect("official runtime-extension entry");
        let manifest_path = entry.path().join("manifest.yaml");
        if !manifest_path.is_file() {
            continue;
        }
        let manifest = parse_plugin_manifest(&fs::read_to_string(&manifest_path).unwrap())
            .unwrap_or_else(|error| panic!("{}: {error}", manifest_path.display()));
        assert_eq!(
            manifest.consumption_kind,
            PluginConsumptionKind::RuntimeExtension
        );
        let scope = official_evidence_scope(
            &manifest.plugin_id,
            manifest.execution_mode,
            &manifest.contract_version,
            &manifest.runtime.protocol,
        )
        .unwrap_or_else(|error| panic!("{}: {error}", manifest_path.display()));
        // CI builds every official package. Process-per-call managed extensions
        // are parsed and have their binary checked here, but are not activated
        // or executed by this stateful-host test. Do not claim behavior coverage.
        let built_binary = entry.path().join("target/debug").join(
            Path::new(&manifest.runtime.entry)
                .file_name()
                .expect("runtime entry binary name"),
        );
        assert!(
            built_binary.is_file(),
            "{} must be built before compatibility evidence",
            built_binary.display()
        );
        if scope == OfficialEvidenceScope::ManifestAndBinary {
            assert!(
                manifest_build_only.insert(manifest.plugin_id.clone()),
                "duplicate official package identity"
            );
            continue;
        }
        assert!(
            actual.insert(manifest.plugin_id.clone()),
            "duplicate official package identity"
        );
        modes.insert(manifest.execution_mode.as_str());
        protocols.insert(manifest.runtime.protocol.clone());
    }
    eprintln!(
        "official compatibility: {} manifests and built binaries; {} stateful real-host targets; {} process-per-call manifest/build-only (not executed): {:?}",
        actual.len() + manifest_build_only.len(),
        actual.len(),
        manifest_build_only.len(),
        manifest_build_only,
    );
    assert_eq!(actual, expected);
    assert_eq!(
        modes,
        BTreeSet::from(["stateful_provider_worker", "stateful_runtime_worker",])
    );
    assert_eq!(
        protocols,
        BTreeSet::from([
            "stdio_json_multiplex_v1".to_string(),
            "stdio_json_worker".to_string(),
        ])
    );

    let host = RuntimeExtensionHost::new_with_artifact_resolver(
        time::OffsetDateTime::now_utc(),
        Arc::new(StagedArtifactResolver(staged.0.clone())),
    )
    .unwrap();
    host.mark_ready().unwrap();
    for plugin_id in PROVIDERS {
        let runtime_plugin_id = versioned_plugin_id(&extension_root, plugin_id);
        host.activate_provider(RuntimePackageActivation {
            expected_manifest_fingerprint: None,
            plugin_id: runtime_plugin_id.clone(),
            artifact: RuntimeArtifactReference::new(plugin_id).unwrap(),
            source_identity: Some(format!("official-conformance:{plugin_id}")),
            legacy_eligibility: None,
        })
        .await
        .unwrap_or_else(|error| panic!("{plugin_id} must load: {error}"));

        let validation = host
            .provider_validate(&runtime_plugin_id, serde_json::json!({}))
            .await;
        match validation {
            Ok(output) => assert!(
                output.is_object() || output.is_null(),
                "{plugin_id} config.validate must return its real result envelope"
            ),
            Err(RuntimeBackendError::Contract(error)) => assert!(
                !error.to_string().trim().is_empty(),
                "{plugin_id} config.validate must preserve its real contract error"
            ),
            Err(error) => panic!("{plugin_id} config.validate wire failed: {error}"),
        }
        let counted = host
            .provider_count_tokens(&runtime_plugin_id, count_tokens_input(plugin_id))
            .await
            .unwrap_or_else(|error| panic!("{plugin_id} CountTokens wire failed: {error}"));
        assert_eq!(
            counted.operation,
            extension_contracts::ProviderWireOperation::CountTokens
        );

        let generate = host
            .execute_stream(
                RuntimeExecutionRequest {
                    request_id: RuntimeRequestId::new(format!("generate-error-{plugin_id}"))
                        .unwrap(),
                    target: RuntimeTargetId::new(runtime_plugin_id).unwrap(),
                    input: generate_input(plugin_id),
                    principal: None,
                },
                RuntimeStreamSinks::default(),
            )
            .await;
        match generate {
            Ok(outcome) => {
                assert_eq!(
                    outcome.result.finish_reason,
                    Some(ProviderFinishReason::Error)
                );
                assert!(
                    outcome.events.iter().any(|event| matches!(
                        event,
                        ProviderStreamEvent::Error { error }
                            if !error.message.trim().is_empty()
                    )),
                    "{plugin_id} must preserve its real streaming error event"
                );
            }
            Err(RuntimeBackendError::Contract(error)) => assert!(
                !error.to_string().trim().is_empty(),
                "{plugin_id} must preserve its real terminal contract error"
            ),
            Err(error) => panic!("{plugin_id} Generate wire failed: {error}"),
        }
    }

    let clash_plugin_id = versioned_plugin_id(&extension_root, "clash-proxy");
    let clash_error = host
        .network_egress_preflight(RuntimeNetworkEgressActivation {
            expected_manifest_fingerprint: None,
            runtime_id: "clash-conformance".to_string(),
            plugin_id: clash_plugin_id,
            artifact: RuntimeArtifactReference::new("clash-proxy").unwrap(),
            source_identity: "official-conformance:clash-proxy".to_string(),
            secret_json: serde_json::json!({}),
        })
        .await
        .expect_err("empty Clash secret must return a real worker error");
    assert!(!clash_error.to_string().trim().is_empty());

    host.stop().await.unwrap();
}

#[derive(Default)]
struct AffinityDataPort {
    values: tokio::sync::Mutex<HashMap<String, String>>,
}

impl PluginDataPort for AffinityDataPort {
    fn execute<'a>(
        &'a self,
        _binding: &'a PluginDataBinding,
        request: &'a PluginDataRequest,
    ) -> extension_contracts::PluginDataFuture<'a> {
        Box::pin(async move {
            let mut state = self.values.lock().await;
            let mut results = Vec::new();
            for operation in &request.operations {
                match operation {
                    PluginDataOperation::FindOne { filters, .. } => {
                        let key = filters
                            .iter()
                            .map(|filter| {
                                format!(
                                    "{}={:?}",
                                    filter.field,
                                    filter.value.as_ref().expect("equal filter value")
                                )
                            })
                            .collect::<Vec<_>>()
                            .join("|");
                        let row = state.get(&key).map(|target| PluginDataRow {
                            values: BTreeMap::from([(
                                "target_id".to_string(),
                                PluginDataValue::String(target.clone()),
                            )]),
                        });
                        results.push(PluginDataOperationResult::OptionalRow { row });
                    }
                    PluginDataOperation::Upsert {
                        identity, values, ..
                    } => {
                        let key = identity
                            .iter()
                            .map(|(field, value)| format!("{field}={value:?}"))
                            .collect::<Vec<_>>()
                            .join("|");
                        if let Some(PluginDataValue::String(target)) = values.get("target_id") {
                            state.entry(key).or_insert_with(|| target.clone());
                        }
                        results.push(PluginDataOperationResult::Mutation { affected: 1 });
                    }
                    _ => {
                        return Err(extension_contracts::PluginDataError::invalid(
                            "fixture_operation",
                        ));
                    }
                }
            }
            Ok(PluginDataResponse {
                results,
                replayed: false,
            })
        })
    }
}

#[tokio::test]
#[ignore = "requires built official Session Retry executable"]
async fn drs_008_013_session_retry_executes_through_real_host_and_plugin_data() {
    let official_root = official_root();
    let staged = stage_built_packages(&official_root);
    let host = RuntimeExtensionHost::new_with_artifact_resolver_and_plugin_data(
        time::OffsetDateTime::now_utc(),
        Arc::new(StagedArtifactResolver(staged.0.clone())),
        Arc::new(AffinityDataPort::default()),
    )
    .unwrap();
    let plugin_id = versioned_plugin_id(
        &official_root.join("runtime-extensions/@taichuy"),
        "session-retry-distribution",
    );
    host.activate_provider_distribution_rule(RuntimePackageActivation {
        expected_manifest_fingerprint: None,
        plugin_id: plugin_id.clone(),
        artifact: RuntimeArtifactReference::new("session-retry-distribution").unwrap(),
        source_identity: None,
        legacy_eligibility: None,
    })
    .await
    .unwrap();
    host.mark_ready().unwrap();
    let invocation = ProviderDistributionInvocation {
        invocation_id: "invocation-1".into(),
        conversation_id: Some("conversation-1".into()),
        routing_policy_id: "policy-1".into(),
        attempt: 0,
        rule_id: "@taichuy/session_retry".into(),
        rule_version: "1.0.0".into(),
        contract_version: extension_contracts::PROVIDER_DISTRIBUTION_RULE_CONTRACT_V1.into(),
        registry_fingerprint: "fixture-registry".into(),
        config: BTreeMap::new(),
        candidates: vec!["provider-a", "provider-b"]
            .into_iter()
            .enumerate()
            .map(|(order, target_id)| ProviderDistributionCandidate {
                target_id: target_id.into(),
                order: order as u32,
                ready: true,
                capabilities: BTreeSet::new(),
            })
            .collect(),
    };
    let receipt = host
        .select_provider_distribution(RuntimeProviderDistributionRequest {
            request_id: RuntimeRequestId::new("distribution-1").unwrap(),
            target: RuntimeTargetId::new(plugin_id).unwrap(),
            invocation,
            principal: RuntimeExecutionPrincipal {
                authentication_exchange: None,
                record_permissions: None,
                caller: None,
                workspace_id: "workspace-1".into(),
                actor_id: None,
                deadline_unix_ms: i64::MAX,
            },
        })
        .await
        .unwrap();
    assert_eq!(
        receipt.decision,
        extension_contracts::ProviderDistributionDecision::Select {
            target_id: "provider-a".into()
        }
    );
}
