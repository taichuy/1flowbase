//! Canonical host bridge: one frozen workspace graph for all phases and actual stream terminal.
use super::{managed_activation::ManagedCompositionPort, ManagedWorkspaceSnapshot};
use crate::app_state::ApiState;
use extension_contracts::{
    CompiledManagedProjection, HookPhase, ManagedHookInvocation, ManagedHookOutcome,
    ManagedHookTerminal, ManagedInterfaceInput, ManagedInterfaceProtocol,
    ManagedInterfaceReferenceInput, ManagedInterfaceReferenceView, ManagedInterfaceView,
    ManagedProjectionCompiler, ManagedProjectionContract,
};
use interface_runtime::*;
use plugin_framework::extension_bus::{
    ContributionId, ContributionResolutionStatus, EffectiveExtensionGraph, MANAGED_INTERFACE_PHASES,
};
use runtime_core::runtime_backend::{RuntimeExecutionPrincipal, RuntimeManagedHookInput};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::{Arc, OnceLock, Weak},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

type Contracts = BTreeMap<ContractIdentity, FrozenManagedProjection>;

pub struct FrozenManagedProjection {
    schema: Arc<serde_json::Value>,
    compiled: CompiledManagedProjection,
}
impl FrozenManagedProjection {
    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn compile(contract: ManagedProjectionContract) -> anyhow::Result<Self> {
        let compiled = contract.compile_for_registration()?;
        Ok(Self {
            schema: Arc::new(contract.schema),
            compiled,
        })
    }
    pub fn validate_projection(
        &self,
        projection: &ManagedInterfaceProjection,
    ) -> Result<ManagedInterfaceReferenceView, &'static str> {
        let reference = self.compiled.reference();
        if projection.contract().contract_id() != reference.contract_id
            || projection.contract().version() != reference.contract_version
        {
            return Err("managed-contract-not-frozen");
        }
        if self.schema.as_ref() != projection.schema() {
            return Err("managed-schema-changed");
        }
        let view = ManagedInterfaceReferenceView {
            contract: reference,
            value: projection.value().clone(),
        };
        self.compiled
            .validate_reference(&view)
            .map_err(|_| "managed-projection-invalid")?;
        Ok(view)
    }
    pub fn validate_reference(
        &self,
        view: &ManagedInterfaceReferenceView,
    ) -> Result<(), &'static str> {
        self.compiled
            .validate_reference(view)
            .map_err(|_| "managed-projection-invalid")
    }
}

// compile_managed_interface_module sorts declarations by point_id; compile_points
// walks its BTreeMap in the same order, omitting inactive owners without reordering.
fn point_by_id<'a, T>(points: &'a [T], id: &str, key: impl Fn(&T) -> &str) -> Option<&'a T> {
    points
        .binary_search_by(|point| key(point).cmp(id))
        .ok()
        .map(|index| &points[index])
}

#[cfg(test)]
#[path = "_tests/managed_lookup.rs"]
mod managed_lookup_tests;

pub struct ManagedInterfaceFactory {
    state: Weak<ApiState>,
    baseline: Arc<EffectiveExtensionGraph>,
    managed_service_interfaces: BTreeSet<String>,
    contracts: OnceLock<Arc<Contracts>>,
    interface_module: OnceLock<plugin_framework::extension_bus::ModuleDescriptor>,
}
impl ManagedInterfaceFactory {
    pub fn new(state: &Arc<ApiState>, baseline: Arc<EffectiveExtensionGraph>) -> Arc<Self> {
        Arc::new(Self {
            state: Arc::downgrade(state),
            baseline,
            managed_service_interfaces: state
                .console_surface_registry
                .managed_services()
                .iter()
                .flat_map(|service| {
                    service
                        .declaration
                        .operations
                        .iter()
                        .map(|op| op.interface_id.clone())
                })
                .collect(),
            contracts: OnceLock::new(),
            interface_module: OnceLock::new(),
        })
    }
    pub fn bind_registry(&self, registry: &CompiledInterfaceRegistry) -> anyhow::Result<()> {
        let mut contracts = BTreeMap::new();
        let mut schema_failures = Vec::new();
        let mut compiler = ManagedProjectionCompiler::default();
        for entry in registry.managed_contracts() {
            let schema = entry
                .schema
                .clone()
                .ok_or_else(|| anyhow::anyhow!("compiled managed schema missing"))?;
            match compiler.compile_for_registration(
                entry.contract.contract_id(),
                entry.contract.version(),
                schema.as_ref(),
            ) {
                Ok(compiled) => {
                    contracts.insert(
                        entry.contract.clone(),
                        FrozenManagedProjection { schema, compiled },
                    );
                }
                Err(error) => {
                    schema_failures.push(format!(
                        "contract_id={} version={} rust_type={} schema_bytes={}: {}",
                        entry.contract.contract_id(),
                        entry.contract.version(),
                        entry.rust_type,
                        serde_json::to_vec(schema.as_ref())?.len(),
                        error,
                    ));
                }
            }
        }
        anyhow::ensure!(
            schema_failures.is_empty(),
            "managed schema compilation rejected {} contract(s):\n{}",
            schema_failures.len(),
            schema_failures.join("\n")
        );
        for definition in registry.definitions() {
            for identity in [
                Some(definition.input_contract()),
                Some(definition.output_contract()),
                Some(definition.target_error_contract()),
                definition.stream_event_contract(),
            ]
            .into_iter()
            .flatten()
            {
                anyhow::ensure!(
                    contracts.contains_key(identity),
                    "compiled interface contract has no safe schema"
                );
            }
        }
        anyhow::ensure!(
            registry.bindings().all(|binding| registry
                .plan(binding.binding_id())
                .is_some_and(CompiledInvocationPlan::has_managed_invocation_bridge)),
            "compiled binding lacks managed bridge"
        );
        self.interface_module
            .set(
                plugin_framework::extension_bus::compile_managed_interface_module(
                    registry
                        .definitions()
                        .map(|definition| definition.interface_id().as_str()),
                )?,
            )
            .map_err(|_| anyhow::anyhow!("managed interface module already frozen"))?;
        self.contracts
            .set(Arc::new(contracts))
            .map_err(|_| anyhow::anyhow!("managed schemas already frozen"))
    }
}

struct WorkspaceInvocation {
    composition: Arc<dyn ManagedCompositionPort>,
    snapshot: Arc<ManagedWorkspaceSnapshot>,
    _reference: Box<dyn Send + Sync>,
    stages: BTreeMap<HookPhase, Vec<ContributionId>>,
}
struct FrozenInvocation {
    invocation: InvocationId,
    registry: RegistryFingerprint,
    interface_id: String,
    interface_version: String,
    input: Option<ManagedInterfaceProjection>,
    contracts: Arc<Contracts>,
    principal: Option<RuntimeExecutionPrincipal>,
    workspace: Option<WorkspaceInvocation>,
}

impl ManagedInterfaceInvocationFactory for ManagedInterfaceFactory {
    fn freeze(&self, request: ManagedInterfaceFreezeRequest) -> ManagedInterfaceFreezeFuture<'_> {
        Box::pin(async move {
            let contracts = self
                .contracts
                .get()
                .cloned()
                .ok_or("managed-catalog-not-frozen")?;
            let mut frozen = FrozenInvocation {
                invocation: request.context.invocation_id(),
                registry: request.context.registry_fingerprint().clone(),
                interface_id: request.definition.interface_id().as_str().into(),
                interface_version: request.definition.version().as_str().into(),
                input: request.input,
                contracts,
                principal: None,
                workspace: None,
            };
            if frozen
                .input
                .as_ref()
                .is_some_and(|input| !input.allows_workspace_hooks())
            {
                return Ok(Arc::new(frozen) as Arc<dyn ManagedInterfaceInvocation>);
            }
            // Execution workspace comes only from the sealed principal, never from business target fields.
            let Some(principal) = request.context.principal() else {
                return Ok(Arc::new(frozen) as Arc<dyn ManagedInterfaceInvocation>);
            };
            let Some(workspace_id) = principal.workspace_id() else {
                return Ok(Arc::new(frozen) as Arc<dyn ManagedInterfaceInvocation>);
            };
            let state = self.state.upgrade().ok_or("managed-host-unavailable")?;
            let Ok(composition) = state.provider_runtime.managed_composition() else {
                return Ok(Arc::new(frozen) as Arc<dyn ManagedInterfaceInvocation>);
            };
            let snapshot = match state
                .extension_boot_snapshot
                .as_ref()
                .filter(|boot| boot.has_pinned_managed_snapshots())
            {
                Some(boot) => boot.managed_snapshot(workspace_id),
                None => composition.snapshot(workspace_id).await,
            };
            let Some(snapshot) = snapshot else {
                return Ok(Arc::new(frozen) as Arc<dyn ManagedInterfaceInvocation>);
            };
            let reference = snapshot
                .freeze_reference()
                .map_err(|_| "managed-snapshot-retired")?;
            for provenance in self.baseline.module_provenance() {
                if !snapshot.graph.module_provenance().contains(provenance) {
                    return Err("managed-host-baseline-mismatch");
                }
            }
            let module = self
                .interface_module
                .get()
                .ok_or("managed-point-catalog-missing")?;
            let mut stages = BTreeMap::new();
            for phase in MANAGED_INTERFACE_PHASES {
                let id = extension_contracts::managed_interface_hook_point_id(
                    &frozen.interface_id,
                    phase,
                );
                let legacy = (frozen.interface_id == "model_definitions.create")
                    .then(|| plugin_framework::extension_bus::legacy_create_point(phase));
                let mut ids = Vec::new();
                for id in std::iter::once(id).chain(legacy) {
                    let declared =
                        point_by_id(&module.extension_points, &id, |p| p.point_id.as_str())
                            .ok_or("managed-point-not-declared")?;
                    let point = point_by_id(snapshot.graph.points(), &id, |p| {
                        p.descriptor().point_id.as_str()
                    });
                    let Some(point) = point else {
                        // An older workspace cannot have an active hook for a newly registered
                        // service endpoint it has never declared. Its other hooks keep their
                        // frozen graph and backlog identity until that workspace is rebuilt.
                        if self
                            .managed_service_interfaces
                            .contains(&frozen.interface_id)
                            && !snapshot
                                .graph
                                .contribution_receipts()
                                .iter()
                                .any(|receipt| receipt.descriptor().point_id.as_str() == id)
                        {
                            stages.insert(phase, Vec::new());
                            continue;
                        }
                        return Err("managed-point-not-compiled");
                    };
                    if point.descriptor() != declared {
                        return Err("managed-point-contract-mismatch");
                    }
                    for contribution in point.contributions() {
                        let id = &contribution.descriptor().contribution_id;
                        if !snapshot.authority.contributions.contains_key(id) {
                            continue;
                        }
                        let binding = snapshot
                            .bindings
                            .get(id)
                            .ok_or("managed-executable-missing")?;
                        if binding.handle.identity().workspace_id().as_str()
                            != workspace_id.to_string()
                            || &binding.descriptor != contribution.descriptor()
                            || !snapshot
                                .graph
                                .contribution_receipts()
                                .iter()
                                .any(|receipt| {
                                    &receipt.descriptor().contribution_id == id
                                        && receipt.status() == &ContributionResolutionStatus::Active
                                })
                        {
                            return Err("managed-frozen-binding-mismatch");
                        }
                        ids.push(id.clone());
                    }
                }
                stages.insert(phase, ids);
            }
            let deadline = request
                .deadline
                .unwrap_or_else(|| SystemTime::now() + Duration::from_secs(30));
            let deadline_unix_ms = i64::try_from(
                deadline
                    .duration_since(UNIX_EPOCH)
                    .map_err(|_| "managed-deadline-expired")?
                    .as_millis(),
            )
            .map_err(|_| "managed-deadline-invalid")?;
            frozen.principal = Some(RuntimeExecutionPrincipal {
                authentication_exchange: None,
                record_permissions: None,
                caller: None,
                workspace_id: workspace_id.to_string(),
                actor_id: principal.user_id().map(|id| id.to_string()),
                deadline_unix_ms,
            });
            frozen.workspace = Some(WorkspaceInvocation {
                composition: composition.clone(),
                snapshot,
                _reference: Box::new(reference),
                stages,
            });
            Ok(Arc::new(frozen) as Arc<dyn ManagedInterfaceInvocation>)
        })
    }
}

impl FrozenInvocation {
    fn view(
        &self,
        projection: Option<&ManagedInterfaceProjection>,
    ) -> Result<ManagedInterfaceView, &'static str> {
        let projection = projection.ok_or("managed-projection-limit")?;
        let contract = self
            .contracts
            .get(projection.contract())
            .ok_or("managed-contract-not-frozen")?;
        let reference = contract.validate_projection(projection)?;
        let view = ManagedInterfaceView {
            contract: ManagedProjectionContract {
                contract_id: reference.contract.contract_id,
                contract_version: reference.contract.contract_version,
                schema: contract.schema.as_ref().clone(),
            },
            value: reference.value,
        };
        Ok(view)
    }
}
impl FrozenInvocation {
    fn reference_view(
        &self,
        view: &ManagedInterfaceView,
    ) -> Result<ManagedInterfaceReferenceView, &'static str> {
        let identity =
            ContractIdentity::new(&view.contract.contract_id, &view.contract.contract_version)
                .map_err(|_| "managed-contract-not-frozen")?;
        let frozen = self
            .contracts
            .get(&identity)
            .ok_or("managed-contract-not-frozen")?;
        let reference = ManagedInterfaceReferenceView {
            contract: frozen.compiled.reference(),
            value: view.value.clone(),
        };
        frozen.validate_reference(&reference)?;
        Ok(reference)
    }
    fn reference_input(
        &self,
        input: &ManagedInterfaceInput,
    ) -> Result<ManagedInterfaceReferenceInput, &'static str> {
        Ok(match input {
            ManagedInterfaceInput::Authorization { input } => {
                ManagedInterfaceReferenceInput::Authorization {
                    input: self.reference_view(input)?,
                }
            }
            ManagedInterfaceInput::Admission { input } => {
                ManagedInterfaceReferenceInput::Admission {
                    input: self.reference_view(input)?,
                }
            }
            ManagedInterfaceInput::Before { input } => ManagedInterfaceReferenceInput::Before {
                input: self.reference_view(input)?,
            },
            ManagedInterfaceInput::After { output } => ManagedInterfaceReferenceInput::After {
                output: self.reference_view(output)?,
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
        })
    }
}
impl ManagedInterfaceInvocation for FrozenInvocation {
    fn run(
        &self,
        context: InterfaceHookContext,
        call: ManagedInterfaceCall,
    ) -> ManagedInterfaceCallFuture<'_> {
        Box::pin(async move {
            if context.invocation_id() != self.invocation
                || context.registry_fingerprint() != &self.registry
            {
                return Err("managed-invocation-mismatch");
            }
            let Some(workspace) = &self.workspace else {
                return Ok(());
            };
            let principal = self.principal.as_ref().ok_or("managed-principal-missing")?;
            if context
                .principal()
                .and_then(|p| p.workspace_id())
                .map(|id| id.to_string())
                .as_deref()
                != Some(principal.workspace_id.as_str())
                || context
                    .principal()
                    .and_then(|p| p.user_id())
                    .map(|id| id.to_string())
                    != principal.actor_id
            {
                return Err("managed-principal-mismatch");
            }
            let phase = match &call {
                ManagedInterfaceCall::Authorization => HookPhase::Authorization,
                ManagedInterfaceCall::Admission => HookPhase::Admission,
                ManagedInterfaceCall::Before => HookPhase::Before,
                ManagedInterfaceCall::After(_) => HookPhase::After,
                ManagedInterfaceCall::Failure => HookPhase::Failure,
                ManagedInterfaceCall::Completion(_) => HookPhase::Completion,
            };
            let ids = workspace
                .stages
                .get(&phase)
                .ok_or("managed-phase-missing")?;
            if ids.is_empty() {
                return Ok(());
            }
            let input = match call {
                ManagedInterfaceCall::Authorization => ManagedInterfaceInput::Authorization {
                    input: self.view(self.input.as_ref())?,
                },
                ManagedInterfaceCall::Admission => ManagedInterfaceInput::Admission {
                    input: self.view(self.input.as_ref())?,
                },
                ManagedInterfaceCall::Before => ManagedInterfaceInput::Before {
                    input: self.view(self.input.as_ref())?,
                },
                ManagedInterfaceCall::After(output) => ManagedInterfaceInput::After {
                    output: self.view(output.as_ref())?,
                },
                ManagedInterfaceCall::Failure => ManagedInterfaceInput::Failure {
                    classification: "host-target-failed".into(),
                },
                ManagedInterfaceCall::Completion(terminal) => ManagedInterfaceInput::Completion {
                    terminal: match terminal {
                        InterfaceInvocationTerminal::Completed => ManagedHookTerminal::Succeeded,
                        InterfaceInvocationTerminal::Cancelled => ManagedHookTerminal::Cancelled,
                        InterfaceInvocationTerminal::Rejected => ManagedHookTerminal::Rejected,
                        InterfaceInvocationTerminal::Failed => ManagedHookTerminal::Failed,
                    },
                },
            };
            let observer = matches!(
                phase,
                HookPhase::After | HookPhase::Failure | HookPhase::Completion
            );
            for id in ids {
                let mut principal = principal.clone();
                if observer {
                    principal.deadline_unix_ms =
                        (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64
                            + 1000;
                }
                let binding = workspace
                    .snapshot
                    .bindings
                    .get(id)
                    .ok_or("managed-executable-missing")?;
                let legacy = binding
                    .descriptor
                    .point_id
                    .as_str()
                    .starts_with("1flowbase.model-definitions.create.");
                let selected_input = match binding.interface_protocol {
                    None if legacy => {
                        use extension_contracts::ManagedCreateHookInput as Old;
                        let create = || {
                            serde_json::from_value(
                                self.input
                                    .as_ref()
                                    .and_then(|v| v.legacy())
                                    .ok_or("managed-create-view-missing")?
                                    .clone(),
                            )
                            .map_err(|_| "managed-create-invalid")
                        };
                        RuntimeManagedHookInput::LegacyCreate(match &input {
                            ManagedInterfaceInput::Authorization { .. } => {
                                Old::Authorization { create: create()? }
                            }
                            ManagedInterfaceInput::Admission { .. } => {
                                Old::Admission { create: create()? }
                            }
                            ManagedInterfaceInput::Before { .. } => {
                                Old::Before { create: create()? }
                            }
                            ManagedInterfaceInput::After { output } => Old::After {
                                model_id: output.value["0"]["id"]
                                    .as_str()
                                    .ok_or("managed-create-invalid")?
                                    .into(),
                            },
                            ManagedInterfaceInput::Failure { classification } => Old::Failure {
                                classification: classification.clone(),
                            },
                            ManagedInterfaceInput::Completion { terminal } => Old::Completion {
                                terminal: *terminal,
                            },
                        })
                    }
                    Some(ManagedInterfaceProtocol::ReferenceV2) => {
                        RuntimeManagedHookInput::InterfaceReference {
                            interface_id: self.interface_id.clone(),
                            interface_version: self.interface_version.clone(),
                            input: self.reference_input(&input)?,
                        }
                    }
                    None | Some(ManagedInterfaceProtocol::InterfaceV1) => {
                        RuntimeManagedHookInput::Interface {
                            interface_id: self.interface_id.clone(),
                            interface_version: self.interface_version.clone(),
                            input: input.clone(),
                        }
                    }
                };
                let outcome = workspace
                    .composition
                    .execute_hook(
                        &workspace.snapshot,
                        id,
                        principal,
                        ManagedHookInvocation {
                            invocation_id: self.invocation.value().to_string(),
                            registry_fingerprint: self.registry.as_str().into(),
                            graph_fingerprint: workspace
                                .snapshot
                                .graph
                                .fingerprint()
                                .as_str()
                                .into(),
                            authority_revision: 0,
                        },
                        selected_input,
                    )
                    .await;
                match outcome {
                    Ok(ManagedHookOutcome::Continue | ManagedHookOutcome::Observed) => {}
                    Ok(ManagedHookOutcome::Deny { .. }) if !observer => {
                        return Err(if legacy {
                            "managed-create-rejected"
                        } else {
                            "managed-interface-rejected"
                        });
                    }
                    _ if observer => context.report_observer_failure(),
                    _ => return Err("managed-interface-execution-failed"),
                }
            }
            Ok(())
        })
    }
}
