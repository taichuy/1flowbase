//! Root #2014 AC-001–004. Real compiled inventory and formally installed external SDK worker.
use super::{create_pair, managed_create_pair::Fixture};
use axum::{body::Body, http::Request};
use control_plane::plugin_management::{
    GrantContributionPermission, HostContributionGrantPolicy, PluginContributionAuthorityService,
    RevokeContributionPermission,
};
use extension_contracts::{
    ManagedInterfaceHostFrame, ManagedInterfaceReferenceHostFrame, ManagedProjectionContract,
};
use interface_runtime::*;
use serde_json::json;
use std::{collections::BTreeSet, sync::Arc};
use tower::ServiceExt;

const INTERFACES: [&str; 3] = [
    "model_definitions.create",
    "host_infrastructure.memory.overview.get",
    "application.native.runs.execute-stream",
];
const PHASES: [&str; 6] = [
    "authorization",
    "admission",
    "before",
    "after",
    "failure",
    "completion",
];

fn package() -> Vec<u8> {
    package_protocol("reference-v2", "1.0.0")
}
fn package_protocol(protocol: &str, version: &str) -> Vec<u8> {
    let raw = std::fs::read_to_string(
        crate::api_workspace_root()
            .unwrap()
            .join("plugins/fixtures/northwind.lifecycle-auditor/manifest.yaml"),
    )
    .unwrap()
    .replace(
        "interface_protocol: reference-v2",
        &format!("interface_protocol: {protocol}"),
    )
    .replace("version: 1.0.0", &format!("version: {version}"));
    let mut archive = tar::Builder::new(flate2::write::GzEncoder::new(
        Vec::new(),
        flate2::Compression::default(),
    ));
    let mut header = tar::Header::new_gnu();
    header.set_size(raw.len() as u64);
    header.set_mode(0o644);
    header.set_cksum();
    archive
        .append_data(&mut header, "manifest.yaml", raw.as_bytes())
        .unwrap();
    let executable = std::env::var_os("MANAGED_HOOK_WORKER_FIXTURE")
        .expect("Root Test Batch builds the real SDK worker once");
    archive
        .append_path_with_name(executable, "bin/worker.py")
        .unwrap();
    archive.into_inner().unwrap().finish().unwrap()
}
async fn fixture() -> Fixture {
    static DIAGNOSTICS: std::sync::Once = std::sync::Once::new();
    DIAGNOSTICS.call_once(|| {
        tracing_subscriber::fmt()
            .with_env_filter("off,runtime_extension_host::managed_worker::binding=debug,api_server::extension_bus::managed_activation=debug,api_server::routes::console_interface=debug")
            .with_test_writer()
            .with_ansi(false)
            .try_init()
            .expect("observer diagnostic fixture owns the test tracing subscriber");
    });
    Fixture::new_with_package(package(), interface_grants()).await
}
fn interface_grants() -> Vec<GrantContributionPermission> {
    INTERFACES
        .iter()
        .enumerate()
        .flat_map(|(i, _)| {
            PHASES.map(move |phase| GrantContributionPermission {
                contribution_id: format!("northwind.lifecycle-auditor.i{i}.{phase}"),
                permission: format!("hook.interface.{phase}"),
                resource_scope: domain::ContributionResourceScope::Workspace,
                permission_contract_id: "managed-interface".into(),
                permission_contract_version: "1".into(),
            })
        })
        .collect()
}
fn trace(f: &Fixture) -> Vec<ManagedInterfaceReferenceHostFrame> {
    std::fs::read_to_string(f.worker.with_extension("trace"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}
fn assert_trace(f: &Fixture, interface: &str, phases: &[&str]) {
    let frames = trace(f);
    assert_eq!(
        frames
            .iter()
            .map(|f| f.handler.strip_prefix("trace.").unwrap())
            .collect::<Vec<_>>(),
        phases
    );
    let first = frames
        .first()
        .expect("installed worker must actually execute");
    for frame in &frames {
        frame.validate().unwrap();
        assert_eq!(
            frame.protocol,
            extension_contracts::MANAGED_INTERFACE_PROTOCOL_V2
        );
        assert_eq!(frame.interface_id, interface);
        assert_eq!(frame.context.invocation, first.context.invocation);
        assert_eq!(frame.context.actor_id, Some(f.actor.user_id.to_string()));
        assert_eq!(
            frame.context.execution_identity.workspace_id().as_str(),
            f.actor.current_workspace_id.to_string()
        );
        assert_eq!(
            frame.context.execution_identity.installation_id().as_str(),
            f.installation_id.to_string()
        );
    }
}
async fn memory_overview(f: &Fixture) -> u16 {
    f.app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/host-infrastructure/memory")
                .header("cookie", &f.cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap()
        .status()
        .as_u16()
}

#[tokio::test]
async fn root_2014_ac_001_complete_compiled_profiles() {
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let _app = crate::app_with_state(state.clone());
    let registry = state
        .extension_boot_snapshot
        .as_ref()
        .unwrap()
        .interface_registry()
        .unwrap()
        .snapshot();
    let inventory: serde_json::Value = serde_json::from_str(include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../../../scripts/node/plugin-composition-test-batch/root-2014-inventory.json"
    )))
    .unwrap();
    // The frozen #2014 inventory predates these API-owned console additions.
    let console_additions = [
        (
            "console.mobile_navigation.get",
            "http.console.mobile-navigation.get.v1",
        ),
        (
            "system.mobile_navigation.save",
            "http.console.mobile-navigation.put.v1",
        ),
        (
            "billing.pricing_targets.list",
            "http.console.settings.billing.pricing-targets.list.v1",
        ),
        // cc12e575a: on-demand console access evaluation.
        (
            "console.identity.access.evaluate",
            "http.console.identity.access.evaluate.v1",
        ),
        // b39c135f3: declarative system shell surface read routes.
        (
            "console.shell_surfaces.list",
            "http.console.shell-surfaces.list.get.v1",
        ),
        (
            "console.shell_surfaces.document",
            "http.console.shell-surfaces.document.get.v1",
        ),
        (
            "console.shell_surfaces.module_asset",
            "http.console.shell-surfaces.module-asset.get.v1",
        ),
        (
            "console.shell_surfaces.template_target",
            "http.console.shell-surfaces.template-target.get.v1",
        ),
        (
            "console.workspaces.invitations.redeem",
            "http.console.workspaces.invitations.redeem.v1",
        ),
        (
            "frontend_blocks.type_declarations.view",
            "http.console.frontend-blocks.type-declarations.get.v1",
        ),
        // 03185d6db and aabfed224: role-local application scope and paged candidates.
        (
            "roles.application_scope.view",
            "http.console.roles.application-scope.view.v1",
        ),
        (
            "roles.application_scope.replace",
            "http.console.roles.application-scope.replace.v1",
        ),
        (
            "roles.application_scope.applications.list",
            "http.console.roles.application-scope.applications.list.v1",
        ),
        // 90b6cca61: system theme presets.
        ("system.theme.list", "http.console.system-theme.list.v1"),
        ("system.theme.create", "http.console.system-theme.create.v1"),
        ("system.theme.update", "http.console.system-theme.update.v1"),
        ("system.theme.delete", "http.console.system-theme.delete.v1"),
        (
            "system.theme.activate",
            "http.console.system-theme.activate.v1",
        ),
        (
            "applications.sharing.set",
            "http.console.applications.sharing.set.v1",
        ),
        // ba02290d4: controls for an in-progress application deletion.
        (
            "applications.deletion.stop",
            "http.console.applications.deletion.stop.v1",
        ),
        (
            "applications.deletion.resume",
            "http.console.applications.deletion.resume.v1",
        ),
        // Imported log instructions and explicit estimate recalculation.
        (
            "applications.runtime.record-instructions.get",
            "http.console.applications.runtime.record-instructions.get.v1",
        ),
        (
            "applications.logs.reprice",
            "http.console.applications.logs.reprice.v1",
        ),
    ];
    let expected = |baseline: &str, added: &str, removed: &str, additions: &[&str]| {
        let mut ids = inventory[baseline]
            .as_array()
            .unwrap()
            .iter()
            .map(|id| id.as_str().unwrap().to_string())
            .collect::<BTreeSet<_>>();
        for id in inventory[removed].as_array().unwrap() {
            assert!(ids.remove(id.as_str().unwrap()));
        }
        for id in inventory[added].as_array().unwrap() {
            assert!(ids.insert(id.as_str().unwrap().to_string()));
        }
        for id in additions {
            assert!(ids.insert(id.to_string()));
        }
        ids
    };
    assert_eq!(
        registry
            .definitions()
            .map(|definition| definition.interface_id().as_str().to_string())
            .collect::<BTreeSet<_>>(),
        expected(
            "definitions",
            "approvedAddedDefinitions",
            "approvedRemovedDefinitions",
            &console_additions.map(|(interface_id, _)| interface_id),
        )
    );
    assert_eq!(
        registry
            .bindings()
            .map(|binding| binding.binding_id().as_str().to_string())
            .collect::<BTreeSet<_>>(),
        expected(
            "bindings",
            "approvedAddedBindings",
            "approvedRemovedBindings",
            &console_additions.map(|(_, binding_id)| binding_id),
        )
    );
    for (interface_id, binding_id) in console_additions {
        let plan = registry.plan(&BindingId::new(binding_id).unwrap()).unwrap();
        assert_eq!(plan.definition().interface_id().as_str(), interface_id);
        assert_eq!(
            plan.definition().principal_profile(),
            PrincipalProfile::User
        );
    }
    // Exact identity sets above own definition/binding completeness. New routes
    // can reuse existing managed contract identities; validate those separately.
    let mut ids = BTreeSet::new();
    for descriptor in registry.managed_contracts() {
        assert!(ids.insert(descriptor.contract.clone()));
        ManagedProjectionContract {
            contract_id: descriptor.contract.contract_id().into(),
            contract_version: descriptor.contract.version().into(),
            schema: descriptor.schema.as_deref().unwrap().clone(),
        }
        .compile_for_registration()
        .unwrap();
    }
    let mut profiles = BTreeSet::new();
    for binding in registry.bindings() {
        let plan = registry.plan(binding.binding_id()).unwrap();
        assert!(plan.has_managed_invocation_bridge());
        profiles.insert(plan.definition().principal_profile());
        assert!(ids.contains(plan.definition().input_contract()));
        assert!(ids.contains(plan.definition().output_contract()));
        assert!(ids.contains(plan.definition().target_error_contract()));
        if let Some(event) = plan.definition().stream_event_contract() {
            assert!(ids.contains(event));
        }
    }
    assert_eq!(profiles.len(), 3);
    assert_compiler_negatives(&registry);
}

#[tokio::test]
async fn root_2014_ac_002_installed_two_interface_plugin() {
    let f = fixture().await;
    f.mode("");
    let mut body = create_pair::input();
    body["code"] = json!("root_2014_generic_create");
    assert_eq!(f.call(false, body).await.0, 201);
    assert_trace(
        &f,
        INTERFACES[0],
        &[
            "authorization",
            "admission",
            "before",
            "after",
            "completion",
        ],
    );
    f.mode("");
    assert_eq!(memory_overview(&f).await, 200);
    assert_trace(
        &f,
        INTERFACES[1],
        &[
            "authorization",
            "admission",
            "before",
            "after",
            "completion",
        ],
    );
    f.mode("fail.after");
    assert_eq!(
        memory_overview(&f).await,
        200,
        "observer failure cannot replace the host result"
    );
    assert_trace(
        &f,
        INTERFACES[1],
        &[
            "authorization",
            "admission",
            "before",
            "after",
            "completion",
        ],
    );
    f.mode("deny.authorization");
    assert!(memory_overview(&f).await >= 400);
    assert_trace(
        &f,
        INTERFACES[1],
        &["authorization", "failure", "completion"],
    );

    // Current authority is rechecked despite an already published frozen executable graph.
    let authority = PluginContributionAuthorityService::new(
        f.state.store.clone(),
        HostContributionGrantPolicy::root_composition(),
    );
    let snapshot = authority.query(&f.actor, f.installation_id).await.unwrap();
    let grant = snapshot
        .authorizations
        .iter()
        .find(|g| g.contribution_id == "northwind.lifecycle-auditor.i1.authorization")
        .unwrap();
    authority
        .revoke(
            &f.actor,
            f.installation_id,
            RevokeContributionPermission {
                authorization_id: grant.id,
                expected_revision: snapshot.revision,
            },
        )
        .await
        .unwrap();
    f.mode("");
    assert!(memory_overview(&f).await >= 400);
    assert!(!trace(&f)
        .iter()
        .any(|frame| frame.handler == "trace.before"));
}

// Negative handlers are never invoked: they exercise real activation rejection, not projection helpers.
struct MissingCodec;
impl InterfaceContract for MissingCodec {
    const CONTRACT_ID: &'static str = "root2014-missing-codec";
    const CONTRACT_VERSION: &'static str = "1";
}
struct MissingCodecHandler;
impl InterfaceHandler<MissingCodec, MissingCodec, MissingCodec> for MissingCodecHandler {
    fn invoke(
        &self,
        _: InterfaceHandlerContext,
        _: MissingCodec,
    ) -> InterfaceHandlerFuture<MissingCodec, MissingCodec> {
        panic!("activation must reject this handler before invocation")
    }
}
struct UnusedFactory;
impl ManagedInterfaceInvocationFactory for UnusedFactory {
    fn freeze(&self, _: ManagedInterfaceFreezeRequest) -> ManagedInterfaceFreezeFuture<'_> {
        panic!("compiler negative does not invoke")
    }
}
fn assert_compiler_negatives(registry: &CompiledInterfaceRegistry) {
    let definition = registry.definitions().next().unwrap();
    let mut duplicate = RegistryCompiler::new(
        registry.graph_fingerprint().clone(),
        [definition.authorization_operation().clone()],
        [definition.owner().clone()],
    );
    duplicate.register_definition(definition.clone()).unwrap();
    assert!(matches!(
        duplicate.register_definition(definition.clone()),
        Err(RegistryCompilationError::DuplicateInterface(_))
    ));

    let binding = registry.bindings().next().unwrap();
    let mut orphan = RegistryCompiler::new(registry.graph_fingerprint().clone(), [], []);
    orphan
        .register_binding(
            binding.clone(),
            registry
                .plan(binding.binding_id())
                .unwrap()
                .adapter_plan()
                .clone(),
        )
        .unwrap();
    assert!(matches!(
        orphan.compile(),
        Err(RegistryCompilationError::BindingUnknownInterface(_))
    ));

    let id = InterfaceId::new("root2014.missing-codec").unwrap();
    let identity = InterfaceIdentity::new(id.clone(), InterfaceVersion::new("1").unwrap());
    let contract = ContractIdentity::new(MissingCodec::CONTRACT_ID, "1").unwrap();
    let contracts = InterfaceContracts::unary(contract.clone(), contract.clone(), contract);
    let operation = AuthorizationOperation::new("root2014.codec.read").unwrap();
    let owner = InterfaceOwner::new("root2014.codec-owner").unwrap();
    let handler = HandlerReference::new("root2014.codec-handler").unwrap();
    let auth = AuthenticationAdapterReference::new("root2014.codec-auth").unwrap();
    let plugin = PluginIdentity::new("root2014.codec-auth").unwrap();
    let mut missing = RegistryCompiler::new(
        registry.graph_fingerprint().clone(),
        [operation.clone()],
        [owner.clone()],
    )
    .with_managed_invocations(Arc::new(UnusedFactory));
    missing
        .register_definition(InterfaceDefinition::new(
            identity.clone(),
            contracts.clone(),
            InterfaceAccess::new(
                PrincipalProfile::User,
                InterfaceAuthenticationPolicy::Authenticated,
                operation,
                InterfaceScope::System,
            ),
            InterfaceExecution::new(
                InterfaceExecutionMode::Unary,
                handler.clone(),
                TargetReference::new("root2014.codec-target").unwrap(),
            ),
            InterfaceAuditPolicy::ReadOnly,
            InterfaceErrorPolicy::TypedTarget,
            InterfaceLifecycle::BootSnapshot,
            owner,
        ))
        .unwrap();
    missing
        .register_authentication_adapter(
            &id,
            1,
            InterfaceExtensionRegistration::new(
                plugin.clone(),
                InterfaceExtensionTier::BuiltIn,
                InterfaceExtensionPoint::AuthenticationAdapter,
                InterfaceExtensionPermission::Authenticate,
                InterfaceScope::System,
                InterfaceExtensionIsolation::TrustedInProcess,
                [],
            )
            .unwrap(),
            ActivatedAuthenticationAdapter::new(
                plugin,
                InterfaceExtensionTier::BuiltIn,
                auth.clone(),
                AuthenticationActivationIdentity::new("root2014.codec-auth.v1").unwrap(),
                PrincipalProfile::User,
            ),
        )
        .unwrap();
    missing
        .register_binding(
            ProtocolBinding::new(
                BindingId::new("http.root2014.codec.v1").unwrap(),
                identity,
                contracts,
                ProtocolProjection::http(RouteIdentity::new("GET", "/root2014/codec").unwrap()),
            ),
            InvocationAdapterPlan::new(
                auth,
                AuthorizationAdapterReference::new("root2014.codec-authz").unwrap(),
                None,
            ),
        )
        .unwrap();
    missing
        .bind_handler::<MissingCodec, MissingCodec, MissingCodec, UserPrincipal>(
            &id,
            handler,
            Arc::new(MissingCodecHandler),
        )
        .unwrap();
    assert!(matches!(
        missing.compile(),
        Err(RegistryCompilationError::ManagedProjectionMismatch(_))
    ));
}

async fn start_native_stream(
    f: &Fixture,
    token: &str,
    controls: InvocationControls,
    invalid: bool,
) -> Result<
    InterfaceStreamInvocation<
        crate::routes::application_public_api::native_interface::ApplicationNativeRunStreamEvent,
        crate::routes::application_public_api::native_interface::ApplicationNativeRunOutput,
        crate::routes::application_public_api::native_interface::ApplicationNativeRunTargetError,
    >,
    InterfaceInvocationFailure,
> {
    use crate::routes::application_public_api::{native, native_interface::*};
    let boot = f.state.extension_boot_snapshot.as_ref().unwrap();
    let registry = boot.interface_registry().unwrap().snapshot();
    let binding = BindingId::new(STREAM_BINDING_ID).unwrap();
    let authenticated = boot
        .authenticate_invocation::<_, ApplicationPrincipal>(
            registry.clone(),
            &binding,
            InterfaceProtocol::Http,
            crate::extension_bus::ApplicationApiKeyAuthenticationCredential {
                state: f.state.clone(),
                bearer_token: token.into(),
            },
        )
        .await
        .unwrap();
    let principal = authenticated.principal().clone();
    let lineage = authenticated.lineage().clone();
    let target = native::application_runtime_target(
        &f.state,
        &registry,
        &binding,
        principal.application_id(),
    );
    let activation = registry.authentication(&binding).unwrap();
    let input = {
        let protocol=control_plane::application_public_api::protocol_translation::TranslationProtocol::Native;
        let request = serde_json::from_value(
            json!({"query":"Root 2014 native stream", "response_mode":"streaming",
            "stream_options": {"include_workflow_events": if invalid { "debug" } else { "none" }}}),
        )
        .unwrap();
        ApplicationNativeRunInput::for_test_support(request, protocol)
    };
    let envelope = InvocationEnvelope::with_principal_and_controls(
        lineage,
        binding.clone(),
        InterfaceProtocol::Http,
        activation.adapter().clone(),
        activation.activation().clone(),
        principal,
        controls,
        input,
    );
    InterfaceInvocationKernel::new(Arc::new(ApplicationNativeRunAuthorization))
        .invoke_server_stream_with_dispatch_target::<ApplicationNativeRunInput, ApplicationNativeRunStreamEvent,
            ApplicationNativeRunOutput, ApplicationNativeRunTargetError>(registry, envelope, target).await
}

#[tokio::test]
async fn root_2014_ac_003_unary_stream_terminals() {
    use extension_contracts::{ManagedHookTerminal, ManagedInterfaceReferenceInput};
    use std::time::{Duration, SystemTime};
    let f = fixture().await;
    let token = crate::_tests::application_public_api::setup_published_native_app(
        &f.app,
        &f.state,
        "Root 2014 lifecycle stream",
    )
    .await;
    // The same compiled bridge still preserves unary result ownership.
    f.mode("fail.completion");
    assert_eq!(memory_overview(&f).await, 200);
    assert_trace(
        &f,
        INTERFACES[1],
        &[
            "authorization",
            "admission",
            "before",
            "after",
            "completion",
        ],
    );

    for mode in ["", "fail.after", "fail.completion"] {
        f.mode(mode);
        let stream = start_native_stream(
            &f,
            &token,
            InvocationControls::new(None, InvocationCancellation::new(), None),
            false,
        )
        .await
        .unwrap_or_else(|_| panic!("real native stream must establish"));
        assert_trace(&f, INTERFACES[2], &["authorization", "admission", "before"]);
        let (mut events, completion) = stream.into_parts();
        let drain = async {
            let mut count = 0;
            while events.recv().await.is_some() {
                count += 1;
            }
            count
        };
        let (count, terminal) = tokio::time::timeout(Duration::from_secs(10), async {
            tokio::join!(drain, completion.complete())
        })
        .await
        .unwrap();
        assert!(count > 0, "actual stream events must flow");
        let terminal =
            terminal.unwrap_or_else(|_| panic!("observer errors cannot replace native terminal"));
        assert_eq!(
            terminal.receipt().terminal(),
            InterfaceInvocationTerminal::Completed
        );
        assert_trace(
            &f,
            INTERFACES[2],
            &[
                "authorization",
                "admission",
                "before",
                "after",
                "completion",
            ],
        );
        assert!(matches!(
            trace(&f).last().unwrap().input,
            ManagedInterfaceReferenceInput::Completion {
                terminal: ManagedHookTerminal::Succeeded
            }
        ));
    }
    for (mode, invalid, expected, phases) in [
        (
            "",
            true,
            InterfaceInvocationTerminal::Failed,
            vec![
                "authorization",
                "admission",
                "before",
                "failure",
                "completion",
            ],
        ),
        (
            "deny.admission",
            false,
            InterfaceInvocationTerminal::Rejected,
            vec!["authorization", "admission", "failure", "completion"],
        ),
    ] {
        f.mode(mode);
        let error = match start_native_stream(
            &f,
            &token,
            InvocationControls::new(None, InvocationCancellation::new(), None),
            invalid,
        )
        .await
        {
            Ok(_) => panic!("real target validation or plugin veto must reject"),
            Err(error) => error,
        };
        assert_eq!(error.receipt().terminal(), expected);
        assert_trace(&f, INTERFACES[2], &phases);
    }
    // Controls terminate an established stream, so Completion cannot be emitted at setup.
    for deadline_case in [false, true] {
        f.mode("");
        let cancellation = InvocationCancellation::new();
        let deadline = deadline_case.then(|| SystemTime::now() + Duration::from_secs(3));
        let stream = start_native_stream(
            &f,
            &token,
            InvocationControls::new(deadline, cancellation.clone(), None),
            false,
        )
        .await
        .unwrap_or_else(|_| panic!("controlled stream must establish"));
        assert_trace(&f, INTERFACES[2], &["authorization", "admission", "before"]);
        let (events, completion) = stream.into_parts();
        if let Some(deadline) = deadline {
            if let Ok(remaining) = deadline.duration_since(SystemTime::now()) {
                tokio::time::sleep(remaining + Duration::from_millis(5)).await;
            }
        } else {
            cancellation.cancel();
        }
        let error = match completion.complete().await {
            Ok(_) => panic!("stream control must terminate"),
            Err(error) => error,
        };
        drop(events);
        assert_eq!(
            error.receipt().terminal(),
            InterfaceInvocationTerminal::Cancelled
        );
        assert_trace(
            &f,
            INTERFACES[2],
            &["authorization", "admission", "before", "completion"],
        );
        assert!(matches!(
            trace(&f).last().unwrap().input,
            ManagedInterfaceReferenceInput::Completion {
                terminal: ManagedHookTerminal::Cancelled
            }
        ));
    }
}

/// Root #2014 AC-015/016/018: complete candidate registry, without schema export.
#[tokio::test]
async fn root_2014_r3_probe_complete_contract_compilation() {
    let total = std::time::Instant::now();
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let _app = crate::app_with_state(state.clone());
    let registry = state
        .extension_boot_snapshot
        .as_ref()
        .unwrap()
        .interface_registry()
        .unwrap()
        .snapshot();
    let required_large = [
        "console-application-runtime-debug-commands-output",
        "console-application-runtime-reads-output",
        "console-extension-center-output",
        "console-mcp-bundles-output",
    ];
    let mut seen_large = BTreeSet::new();
    let mut count = 0;
    let mut failures = Vec::new();
    for descriptor in registry.managed_contracts() {
        count += 1;
        let contract = ManagedProjectionContract {
            contract_id: descriptor.contract.contract_id().into(),
            contract_version: descriptor.contract.version().into(),
            schema: descriptor
                .schema
                .as_deref()
                .expect("every candidate contract has its complete schema")
                .clone(),
        };
        let bytes = serde_json::to_vec(&contract.schema).unwrap().len();
        let started = std::time::Instant::now();
        let result = crate::extension_bus::FrozenManagedProjection::compile(contract.clone());
        eprintln!(
            "R3 contract={} version={} rust_type={} schema_bytes={} compile_us={} accepted={}",
            contract.contract_id,
            contract.contract_version,
            descriptor.rust_type,
            bytes,
            started.elapsed().as_micros(),
            result.is_ok()
        );
        if let Err(error) = result {
            failures.push(format!("{}: {error}", contract.contract_id));
        } else if required_large.contains(&contract.contract_id.as_str()) {
            seen_large.insert(contract.contract_id);
        }
    }
    let peak = std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|status| {
            status
                .lines()
                .find(|line| line.starts_with("VmHWM:"))
                .map(str::to_owned)
        });
    eprintln!(
        "R3 contracts={count} total_ms={} linux_peak={:?}",
        total.elapsed().as_millis(),
        peak
    );
    assert_eq!(
        seen_large,
        required_large.into_iter().map(str::to_owned).collect()
    );
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}

/// Root #2014 AC-015/017: same business state, actor and grants through both formally installed peers.
#[tokio::test]
async fn root_2014_ac_015_017_protocol_equivalence() {
    use crate::provider_runtime::ApiProviderRuntime;
    use control_plane::plugin_management::{
        AssignPluginCommand, DisablePluginCommand, EnablePluginCommand,
        InstallUploadedPluginCommand, PluginManagementService,
    };
    use extension_contracts::{
        ManagedInterfaceInput, ManagedInterfaceReferenceInput, ManagedInterfaceReferenceView,
    };
    let f = Fixture::new_with_package(
        package_protocol("interface-v1", "1.0.0"),
        interface_grants(),
    )
    .await;
    async fn response(f: &Fixture) -> (u16, serde_json::Value) {
        let response = f
            .app
            .clone()
            .oneshot(
                Request::builder()
                    .uri("/api/console/settings/host-infrastructure/memory")
                    .header("cookie", &f.cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status().as_u16();
        let bytes = axum::body::to_bytes(response.into_body(), 1024 * 1024)
            .await
            .unwrap();
        (status, serde_json::from_slice(&bytes).unwrap())
    }
    let read_old = || -> Vec<ManagedInterfaceHostFrame> {
        std::fs::read_to_string(f.worker.with_extension("trace"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    };
    f.mode("");
    let old_result = response(&f).await;
    assert_eq!(old_result.0, 200);
    let old_frames = read_old();
    assert_eq!(old_frames.len(), 5);
    f.mode("deny.authorization");
    let old_denied = response(&f).await;
    assert!(old_denied.0 >= 400);
    let old_denied_frames = read_old();
    assert!(!old_denied_frames
        .iter()
        .any(|frame| frame.handler == "trace.before"));
    f.mode("");
    // A distinct installed version has its own immutable artifact and grant identity.
    let management = PluginManagementService::new(
        f.state.store.clone(),
        ApiProviderRuntime::new(f.state.provider_runtime.clone()),
        f.state.official_plugin_source.clone(),
        &f.state.provider_install_root,
    )
    .with_node_id(&f.state.api_node_id)
    .with_managed_activation();
    management
        .disable_plugin(DisablePluginCommand {
            actor_user_id: f.actor.user_id,
            installation_id: f.installation_id,
        })
        .await
        .unwrap();
    let installed = management
        .install_uploaded_plugin(InstallUploadedPluginCommand {
            actor_user_id: f.actor.user_id,
            file_name: "northwind-v2.1flowbasepkg".into(),
            package_bytes: package_protocol("reference-v2", "2.0.0"),
        })
        .await
        .unwrap();
    let new_id = installed.installation.id;
    assert_ne!(new_id, f.installation_id);
    management
        .assign_plugin(AssignPluginCommand {
            actor_user_id: f.actor.user_id,
            installation_id: new_id,
        })
        .await
        .unwrap();
    let authority = PluginContributionAuthorityService::new(
        f.state.store.clone(),
        HostContributionGrantPolicy::root_composition(),
    );
    for grant in interface_grants() {
        authority.grant(&f.actor, new_id, grant).await.unwrap();
    }
    management
        .enable_plugin(EnablePluginCommand {
            actor_user_id: f.actor.user_id,
            installation_id: new_id,
        })
        .await
        .unwrap();
    let new_worker = std::path::Path::new(installed.local_artifact.local_path.as_ref().unwrap())
        .join("bin/worker.py");
    std::fs::write(new_worker.with_extension("mode"), "").unwrap();
    let new_result = response(&f).await;
    // No business DTO fields or response branches are removed from the equality assertion.
    assert_eq!(new_result, old_result);
    let new_frames: Vec<ManagedInterfaceReferenceHostFrame> =
        std::fs::read_to_string(new_worker.with_extension("trace"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
    assert_eq!(new_frames.len(), old_frames.len());
    fn reference(
        view: &extension_contracts::ManagedInterfaceView,
    ) -> ManagedInterfaceReferenceView {
        let compiled = view.contract.compile().unwrap();
        compiled.validate(&view.value).unwrap();
        ManagedInterfaceReferenceView {
            contract: compiled.reference(),
            value: view.value.clone(),
        }
    }
    fn canonical(input: &ManagedInterfaceInput) -> ManagedInterfaceReferenceInput {
        match input {
            ManagedInterfaceInput::Authorization { input } => {
                ManagedInterfaceReferenceInput::Authorization {
                    input: reference(input),
                }
            }
            ManagedInterfaceInput::Admission { input } => {
                ManagedInterfaceReferenceInput::Admission {
                    input: reference(input),
                }
            }
            ManagedInterfaceInput::Before { input } => ManagedInterfaceReferenceInput::Before {
                input: reference(input),
            },
            ManagedInterfaceInput::After { output } => ManagedInterfaceReferenceInput::After {
                output: reference(output),
            },
            ManagedInterfaceInput::Failure { classification } => {
                ManagedInterfaceReferenceInput::Failure {
                    classification: classification.clone(),
                }
            }
            ManagedInterfaceInput::Completion { terminal } => {
                ManagedInterfaceReferenceInput::Completion {
                    terminal: *terminal,
                }
            }
        }
    }
    for (old, new) in old_frames.iter().zip(&new_frames) {
        old.validate().unwrap();
        new.validate().unwrap();
        assert_eq!(
            old.protocol,
            extension_contracts::MANAGED_INTERFACE_PROTOCOL_V1
        );
        assert_eq!(
            new.protocol,
            extension_contracts::MANAGED_INTERFACE_PROTOCOL_V2
        );
        assert_eq!(old.interface_id, new.interface_id);
        assert_eq!(old.interface_version, new.interface_version);
        assert_eq!(old.handler, new.handler);
        assert_eq!(canonical(&old.input), new.input);
        assert_eq!(old.context.actor_id, new.context.actor_id);
        assert_eq!(
            old.context.invocation.registry_fingerprint,
            new.context.invocation.registry_fingerprint
        );
        assert_eq!(
            old.context.invocation.authority_revision,
            new.context.invocation.authority_revision
        );
        assert_eq!(
            old.context.execution_identity.workspace_id(),
            new.context.execution_identity.workspace_id()
        );
        assert_eq!(
            old.context.execution_identity.installation_id().as_str(),
            f.installation_id.to_string()
        );
        assert_eq!(
            new.context.execution_identity.installation_id().as_str(),
            new_id.to_string()
        );
        assert_ne!(
            old.context.execution_identity.binding_fingerprint(),
            new.context.execution_identity.binding_fingerprint()
        );
        assert!(!serde_json::to_string(&new.input)
            .unwrap()
            .contains("\"schema\":"));
    }
    // Correlation and deadlines belong to separate invocations; assert each run's internal consistency.
    for frame in &old_frames {
        assert_eq!(frame.context.invocation, old_frames[0].context.invocation);
    }
    for frame in &new_frames {
        assert_eq!(frame.context.invocation, new_frames[0].context.invocation);
    }
    std::fs::write(new_worker.with_extension("mode"), "deny.authorization").unwrap();
    std::fs::remove_file(new_worker.with_extension("trace")).unwrap();
    let new_denied = response(&f).await;
    assert_eq!(new_denied, old_denied);
    let denied: Vec<ManagedInterfaceReferenceHostFrame> =
        std::fs::read_to_string(new_worker.with_extension("trace"))
            .unwrap()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect();
    assert_eq!(
        denied
            .iter()
            .map(|frame| frame.input.phase())
            .collect::<Vec<_>>(),
        old_denied_frames
            .iter()
            .map(|frame| frame.input.phase())
            .collect::<Vec<_>>()
    );
    assert!(!denied.iter().any(|frame| frame.handler == "trace.before"));
    management
        .disable_plugin(DisablePluginCommand {
            actor_user_id: f.actor.user_id,
            installation_id: new_id,
        })
        .await
        .unwrap();
}
