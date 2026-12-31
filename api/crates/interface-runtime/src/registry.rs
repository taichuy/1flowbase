use std::{
    any::Any,
    collections::{BTreeMap, BTreeSet},
    future::Future,
    pin::Pin,
    sync::{Arc, RwLock},
};

use crate::contribution::ErasedDefinitionContribution;
use crate::decision::ErasedInterfaceDecisionPlan;
use crate::hook::ErasedInterfaceHookPlan;
use crate::{
    compile_effective_handler, ActivatedAuthenticationAdapter, AdmissionAdapterReference,
    AuthenticationAdapterReference, AuthorizationAdapterReference, AuthorizationOperation,
    BindingFingerprint, BindingId, CompiledInterfaceExtensionPlan, ContractIdentity,
    ExecutionAttempt, GraphFingerprint, HandlerReference, InterfaceExtensionPoint,
    InterfaceExtensionRegistration, InterfaceHandlerCandidate, InterfaceId, InterfaceOwner,
    InterfaceStreamHandler, InterfaceTargetFailure, InterfaceVersion, InvocationId,
    InvocationPrincipal, PlanFingerprint, PluginIdentity, PrincipalProfile, PrincipalSummary,
    RegistryFingerprint, RouteIdentity, TargetReference, TypedInterfaceAdmissionPlan,
    TypedInterfaceAuthorizationPlan, TypedInterfaceDefinitionContribution, TypedInterfaceHookPlan,
    TypedInterfaceStreamDefinitionContribution, UserPrincipal,
};
use sha2::{Digest, Sha256};
use thiserror::Error;

pub trait InterfaceContract: Send + Sync + 'static {
    const CONTRACT_ID: &'static str;
    const CONTRACT_VERSION: &'static str;

    /// Host-only business event projection. Independent of managed plugin visibility.
    /// A missing declaration cannot be inferred from a runtime sample.
    fn event_projection_schema() -> Option<serde_json::Value> {
        None
    }

    fn project_for_event(&self) -> Option<serde_json::Value> {
        None
    }

    /// Explicit safe-view schema, separate from HTTP DTO serialization and credential handling.
    /// None is not an empty schema: managed admission must reject an unregistered projection.
    fn managed_projection_schema() -> Option<serde_json::Value> {
        None
    }

    /// Separate, explicitly approved compatibility view. Never merged into the shared schema.
    fn legacy_hook_projection(&self) -> Option<serde_json::Value> {
        None
    }

    /// A typed target may restrict workspace workers, never select their execution identity.
    fn allows_workspace_hooks(&self) -> bool {
        true
    }

    /// Only explicitly projected fields may leave the trusted host. No blanket Serialize fallback.
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        None
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InterfaceAuthenticationPolicy {
    Anonymous,
    Authenticated,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InterfaceAuditPolicy {
    ReadOnly,
    Mutating,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InterfaceErrorPolicy {
    TypedTarget,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InterfaceScope {
    System,
    Workspace,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InterfaceLifecycle {
    BootSnapshot,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct InterfaceIdentity {
    interface_id: InterfaceId,
    version: InterfaceVersion,
}

impl InterfaceIdentity {
    pub fn new(interface_id: InterfaceId, version: InterfaceVersion) -> Self {
        Self {
            interface_id,
            version,
        }
    }

    pub fn interface_id(&self) -> &InterfaceId {
        &self.interface_id
    }

    pub fn version(&self) -> &InterfaceVersion {
        &self.version
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceContracts {
    input: ContractIdentity,
    result: InterfaceResultContracts,
}

impl InterfaceContracts {
    pub fn unary(
        input: ContractIdentity,
        output: ContractIdentity,
        target_error: ContractIdentity,
    ) -> Self {
        Self {
            input,
            result: InterfaceResultContracts::Unary {
                output,
                target_error,
            },
        }
    }

    pub fn server_stream(
        input: ContractIdentity,
        event: ContractIdentity,
        output: ContractIdentity,
        target_error: ContractIdentity,
    ) -> Self {
        Self {
            input,
            result: InterfaceResultContracts::ServerStream {
                output,
                event,
                target_error,
            },
        }
    }

    pub fn async_ack(
        input: ContractIdentity,
        ack: ContractIdentity,
        target_error: ContractIdentity,
    ) -> Self {
        Self {
            input,
            result: InterfaceResultContracts::AsyncAck { ack, target_error },
        }
    }

    pub fn input(&self) -> &ContractIdentity {
        &self.input
    }

    pub fn output(&self) -> &ContractIdentity {
        self.result.output()
    }

    pub fn stream_event(&self) -> Option<&ContractIdentity> {
        self.result.stream_event()
    }

    pub fn target_error(&self) -> &ContractIdentity {
        self.result.target_error()
    }

    pub fn mode(&self) -> InterfaceExecutionMode {
        self.result.mode()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum InterfaceResultContracts {
    Unary {
        output: ContractIdentity,
        target_error: ContractIdentity,
    },
    ServerStream {
        output: ContractIdentity,
        event: ContractIdentity,
        target_error: ContractIdentity,
    },
    AsyncAck {
        ack: ContractIdentity,
        target_error: ContractIdentity,
    },
}

impl InterfaceResultContracts {
    fn output(&self) -> &ContractIdentity {
        match self {
            Self::Unary { output, .. } | Self::ServerStream { output, .. } => output,
            Self::AsyncAck { ack, .. } => ack,
        }
    }

    fn stream_event(&self) -> Option<&ContractIdentity> {
        match self {
            Self::ServerStream { event, .. } => Some(event),
            Self::Unary { .. } | Self::AsyncAck { .. } => None,
        }
    }

    fn target_error(&self) -> &ContractIdentity {
        match self {
            Self::Unary { target_error, .. }
            | Self::ServerStream { target_error, .. }
            | Self::AsyncAck { target_error, .. } => target_error,
        }
    }

    fn mode(&self) -> InterfaceExecutionMode {
        match self {
            Self::Unary { .. } => InterfaceExecutionMode::Unary,
            Self::ServerStream { .. } => InterfaceExecutionMode::ServerStream,
            Self::AsyncAck { .. } => InterfaceExecutionMode::AsyncAck,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum InterfaceExecutionMode {
    Unary,
    ServerStream,
    AsyncAck,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceAccess {
    principal_profile: PrincipalProfile,
    authentication: InterfaceAuthenticationPolicy,
    authorization_operation: AuthorizationOperation,
    scope: InterfaceScope,
}

impl InterfaceAccess {
    pub fn new(
        principal_profile: PrincipalProfile,
        authentication: InterfaceAuthenticationPolicy,
        authorization_operation: AuthorizationOperation,
        scope: InterfaceScope,
    ) -> Self {
        Self {
            principal_profile,
            authentication,
            authorization_operation,
            scope,
        }
    }

    pub fn principal_profile(&self) -> PrincipalProfile {
        self.principal_profile
    }

    pub fn authentication(&self) -> InterfaceAuthenticationPolicy {
        self.authentication
    }

    pub fn authorization_operation(&self) -> &AuthorizationOperation {
        &self.authorization_operation
    }

    pub fn scope(&self) -> InterfaceScope {
        self.scope
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceExecution {
    mode: InterfaceExecutionMode,
    handler_reference: HandlerReference,
    target_reference: TargetReference,
}

impl InterfaceExecution {
    pub fn new(
        mode: InterfaceExecutionMode,
        handler_reference: HandlerReference,
        target_reference: TargetReference,
    ) -> Self {
        Self {
            mode,
            handler_reference,
            target_reference,
        }
    }

    pub fn mode(&self) -> InterfaceExecutionMode {
        self.mode
    }

    pub fn handler_reference(&self) -> &HandlerReference {
        &self.handler_reference
    }

    pub fn target_reference(&self) -> &TargetReference {
        &self.target_reference
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InterfaceDefinition {
    event_observation: bool,
    identity: InterfaceIdentity,
    contracts: InterfaceContracts,
    access: InterfaceAccess,
    execution: InterfaceExecution,
    audit: InterfaceAuditPolicy,
    error: InterfaceErrorPolicy,
    lifecycle: InterfaceLifecycle,
    owner: InterfaceOwner,
}

impl InterfaceDefinition {
    #[expect(
        clippy::too_many_arguments,
        reason = "the stable definition constructor preserves the explicit compiled contract"
    )]
    pub fn new(
        identity: InterfaceIdentity,
        contracts: InterfaceContracts,
        access: InterfaceAccess,
        execution: InterfaceExecution,
        audit: InterfaceAuditPolicy,
        error: InterfaceErrorPolicy,
        lifecycle: InterfaceLifecycle,
        owner: InterfaceOwner,
    ) -> Self {
        Self {
            event_observation: false,
            identity,
            contracts,
            access,
            execution,
            audit,
            error,
            lifecycle,
            owner,
        }
    }

    /// Explicitly opt this operation into the trusted host event capability.
    pub fn with_event_observation(mut self) -> Self {
        self.event_observation = true;
        self
    }

    pub fn event_observation_enabled(&self) -> bool {
        self.event_observation
    }

    pub fn identity(&self) -> &InterfaceIdentity {
        &self.identity
    }

    pub fn interface_id(&self) -> &InterfaceId {
        self.identity.interface_id()
    }

    pub fn version(&self) -> &InterfaceVersion {
        self.identity.version()
    }

    pub fn input_contract(&self) -> &ContractIdentity {
        self.contracts.input()
    }

    pub fn contracts(&self) -> &InterfaceContracts {
        &self.contracts
    }

    pub fn output_contract(&self) -> &ContractIdentity {
        self.contracts.output()
    }

    pub fn stream_event_contract(&self) -> Option<&ContractIdentity> {
        self.contracts.stream_event()
    }

    pub fn target_error_contract(&self) -> &ContractIdentity {
        self.contracts.target_error()
    }

    pub fn execution_mode(&self) -> InterfaceExecutionMode {
        self.execution.mode()
    }

    pub fn authorization_operation(&self) -> &AuthorizationOperation {
        self.access.authorization_operation()
    }

    pub fn authentication(&self) -> InterfaceAuthenticationPolicy {
        self.access.authentication()
    }

    pub fn principal_profile(&self) -> PrincipalProfile {
        self.access.principal_profile()
    }

    pub fn audit(&self) -> InterfaceAuditPolicy {
        self.audit
    }

    pub fn error(&self) -> InterfaceErrorPolicy {
        self.error
    }

    pub fn scope(&self) -> InterfaceScope {
        self.access.scope()
    }

    pub fn lifecycle(&self) -> InterfaceLifecycle {
        self.lifecycle
    }

    pub fn handler_reference(&self) -> &HandlerReference {
        self.execution.handler_reference()
    }

    pub fn target_reference(&self) -> &TargetReference {
        self.execution.target_reference()
    }

    pub fn owner(&self) -> &InterfaceOwner {
        &self.owner
    }
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum ProtocolProjection {
    Http(RouteIdentity),
    HttpVariant {
        route: RouteIdentity,
        variant: Arc<str>,
    },
    Mcp {
        tool: Arc<str>,
    },
    Internal {
        operation: Arc<str>,
    },
    Worker {
        operation: Arc<str>,
    },
}

impl ProtocolProjection {
    pub fn http(route: RouteIdentity) -> Self {
        Self::Http(route)
    }

    pub fn mcp(tool: impl Into<Arc<str>>) -> Self {
        Self::Mcp { tool: tool.into() }
    }

    pub fn http_variant(route: RouteIdentity, variant: impl Into<Arc<str>>) -> Self {
        Self::HttpVariant {
            route,
            variant: variant.into(),
        }
    }

    pub fn internal(operation: impl Into<Arc<str>>) -> Self {
        Self::Internal {
            operation: operation.into(),
        }
    }

    pub fn worker(operation: impl Into<Arc<str>>) -> Self {
        Self::Worker {
            operation: operation.into(),
        }
    }

    pub fn http_route(&self) -> Option<&RouteIdentity> {
        match self {
            Self::Http(route) | Self::HttpVariant { route, .. } => Some(route),
            Self::Mcp { .. } | Self::Internal { .. } | Self::Worker { .. } => None,
        }
    }

    pub fn protocol(&self) -> crate::InterfaceProtocol {
        match self {
            Self::Http(_) | Self::HttpVariant { .. } => crate::InterfaceProtocol::Http,
            Self::Mcp { .. } => crate::InterfaceProtocol::Mcp,
            Self::Internal { .. } => crate::InterfaceProtocol::Internal,
            Self::Worker { .. } => crate::InterfaceProtocol::Worker,
        }
    }

    fn fingerprint_parts(&self) -> (&'static str, &str, Option<&str>, Option<&str>) {
        match self {
            Self::Http(route) => ("http", route.method(), Some(route.path()), None),
            Self::HttpVariant { route, variant } => (
                "http-variant",
                route.method(),
                Some(route.path()),
                Some(variant),
            ),
            Self::Mcp { tool } => ("mcp", tool, None, None),
            Self::Internal { operation } => ("internal", operation, None, None),
            Self::Worker { operation } => ("worker", operation, None, None),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProtocolBinding {
    binding_id: BindingId,
    interface_identity: InterfaceIdentity,
    contracts: InterfaceContracts,
    projection: ProtocolProjection,
}

impl ProtocolBinding {
    pub fn new(
        binding_id: BindingId,
        interface_identity: InterfaceIdentity,
        contracts: InterfaceContracts,
        projection: ProtocolProjection,
    ) -> Self {
        Self {
            binding_id,
            interface_identity,
            contracts,
            projection,
        }
    }

    pub fn binding_id(&self) -> &BindingId {
        &self.binding_id
    }

    pub fn interface_identity(&self) -> &InterfaceIdentity {
        &self.interface_identity
    }

    pub fn input_contract(&self) -> &ContractIdentity {
        self.contracts.input()
    }

    pub fn output_contract(&self) -> &ContractIdentity {
        self.contracts.output()
    }

    pub fn contracts(&self) -> &InterfaceContracts {
        &self.contracts
    }

    pub fn projection(&self) -> &ProtocolProjection {
        &self.projection
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InvocationAdapterPlan {
    authentication: AuthenticationAdapterReference,
    authorization: AuthorizationAdapterReference,
    admission: Option<AdmissionAdapterReference>,
}

impl InvocationAdapterPlan {
    pub fn new(
        authentication: AuthenticationAdapterReference,
        authorization: AuthorizationAdapterReference,
        admission: Option<AdmissionAdapterReference>,
    ) -> Self {
        Self {
            authentication,
            authorization,
            admission,
        }
    }

    pub fn authentication(&self) -> &AuthenticationAdapterReference {
        &self.authentication
    }

    pub fn authorization(&self) -> &AuthorizationAdapterReference {
        &self.authorization
    }

    pub fn admission(&self) -> Option<&AdmissionAdapterReference> {
        self.admission.as_ref()
    }
}

#[derive(Clone)]
pub struct CompiledInvocationPlan {
    pub(crate) document_observer: Option<Arc<dyn crate::DocumentOperationObserver>>,
    pub(crate) document_operation:
        Option<Arc<dyn crate::event_observation::document::ErasedDocumentOperationRegistration>>,
    pub(crate) event_observer: Option<Arc<dyn crate::InterfaceEventObserver>>,
    definition: InterfaceDefinition,
    binding: ProtocolBinding,
    binding_fingerprint: BindingFingerprint,
    adapter_plan: InvocationAdapterPlan,
    authentication: ActivatedAuthenticationAdapter,
    extension_plan: CompiledInterfaceExtensionPlan,
    executable_extensions: Option<Arc<dyn ErasedInterfaceHookPlan>>,
    authorization_extensions: Option<Arc<dyn ErasedInterfaceDecisionPlan>>,
    admission_extensions: Option<Arc<dyn ErasedInterfaceDecisionPlan>>,
    effective_handler: InterfaceHandlerCandidate,
    pub(crate) managed_factory: Option<Arc<dyn crate::ManagedInterfaceInvocationFactory>>,
    fingerprint: PlanFingerprint,
}

impl std::fmt::Debug for CompiledInvocationPlan {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompiledInvocationPlan")
            .field("definition", &self.definition)
            .field("binding", &self.binding)
            .field("binding_fingerprint", &self.binding_fingerprint)
            .field("adapter_plan", &self.adapter_plan)
            .field("authentication", &self.authentication)
            .field("extension_plan", &self.extension_plan)
            .field("effective_handler", &self.effective_handler)
            .field("fingerprint", &self.fingerprint)
            .finish()
    }
}

impl CompiledInvocationPlan {
    pub fn has_managed_invocation_bridge(&self) -> bool {
        self.managed_factory.is_some()
    }

    pub fn definition(&self) -> &InterfaceDefinition {
        &self.definition
    }

    pub fn binding(&self) -> &ProtocolBinding {
        &self.binding
    }

    pub fn binding_fingerprint(&self) -> &BindingFingerprint {
        &self.binding_fingerprint
    }

    pub fn adapter_plan(&self) -> &InvocationAdapterPlan {
        &self.adapter_plan
    }

    pub fn authentication(&self) -> &ActivatedAuthenticationAdapter {
        &self.authentication
    }

    pub fn extension_plan(&self) -> &CompiledInterfaceExtensionPlan {
        &self.extension_plan
    }

    pub fn effective_handler(&self) -> &InterfaceHandlerCandidate {
        &self.effective_handler
    }

    pub fn has_executable_extensions(&self) -> bool {
        self.executable_extensions.is_some()
    }

    pub(crate) fn erased_hook_plan(&self) -> Option<&dyn ErasedInterfaceHookPlan> {
        self.executable_extensions.as_deref()
    }

    pub(crate) fn hook_plan<I, O>(&self) -> Option<&TypedInterfaceHookPlan<I, O>>
    where
        I: InterfaceContract,
        O: InterfaceContract,
    {
        self.executable_extensions
            .as_ref()?
            .as_any()
            .downcast_ref::<TypedInterfaceHookPlan<I, O>>()
    }

    pub(crate) fn authorization_plan<I, O>(&self) -> Option<&TypedInterfaceAuthorizationPlan<I, O>>
    where
        I: InterfaceContract,
        O: InterfaceContract,
    {
        self.authorization_extensions
            .as_ref()?
            .as_any()
            .downcast_ref()
    }

    pub(crate) fn admission_plan<I, O>(&self) -> Option<&TypedInterfaceAdmissionPlan<I, O>>
    where
        I: InterfaceContract,
        O: InterfaceContract,
    {
        self.admission_extensions.as_ref()?.as_any().downcast_ref()
    }

    pub fn fingerprint(&self) -> &PlanFingerprint {
        &self.fingerprint
    }
}

#[derive(Clone, Debug)]
pub struct InterfaceHandlerContext<P = UserPrincipal>
where
    P: InvocationPrincipal,
{
    principal: P,
    principal_summary: PrincipalSummary,
    attempt: ExecutionAttempt,
    invocation_id: InvocationId,
    graph_fingerprint: GraphFingerprint,
    registry_fingerprint: RegistryFingerprint,
    pub(crate) document_operation: Option<crate::DocumentOperationSession>,
}

impl<P> InterfaceHandlerContext<P>
where
    P: InvocationPrincipal,
{
    pub(crate) fn new(
        principal: P,
        attempt: ExecutionAttempt,
        invocation_id: InvocationId,
        graph_fingerprint: GraphFingerprint,
        registry_fingerprint: RegistryFingerprint,
    ) -> Self {
        Self {
            document_operation: None,
            principal_summary: principal.summary(),
            principal,
            attempt,
            invocation_id,
            graph_fingerprint,
            registry_fingerprint,
        }
    }

    pub fn document_operation(&self) -> Option<&crate::DocumentOperationSession> {
        self.document_operation.as_ref()
    }

    pub fn principal(&self) -> &P {
        &self.principal
    }

    pub fn principal_summary(&self) -> &PrincipalSummary {
        &self.principal_summary
    }

    pub fn attempt(&self) -> &ExecutionAttempt {
        &self.attempt
    }

    pub fn invocation_id(&self) -> InvocationId {
        self.invocation_id
    }

    pub fn graph_fingerprint(&self) -> &GraphFingerprint {
        &self.graph_fingerprint
    }

    pub fn registry_fingerprint(&self) -> &RegistryFingerprint {
        &self.registry_fingerprint
    }
}

#[derive(Debug, Error)]
#[error("interface target failed with {classification}")]
pub struct InterfaceTargetError {
    classification: Arc<str>,
    payload: Option<Box<dyn Any + Send + Sync>>,
}

impl InterfaceTargetError {
    pub fn classified(classification: impl AsRef<str>) -> Self {
        Self {
            classification: Arc::from(classification.as_ref()),
            payload: None,
        }
    }

    pub fn with_source<T>(classification: impl AsRef<str>, source: T) -> Self
    where
        T: Send + Sync + 'static,
    {
        Self {
            classification: Arc::from(classification.as_ref()),
            payload: Some(Box::new(source)),
        }
    }

    pub fn classification(&self) -> &str {
        self.classification.as_ref()
    }

    pub fn into_source<T>(self) -> Option<T>
    where
        T: Send + Sync + 'static,
    {
        self.payload?.downcast::<T>().ok().map(|source| *source)
    }
}

pub type InterfaceHandlerFuture<O, E> =
    Pin<Box<dyn Future<Output = Result<O, InterfaceTargetFailure<E>>> + Send + 'static>>;

pub trait InterfaceHandler<I, O, E, P = UserPrincipal>: Send + Sync + 'static
where
    I: InterfaceContract,
    O: InterfaceContract,
    E: InterfaceContract,
    P: InvocationPrincipal,
{
    fn invoke(&self, context: InterfaceHandlerContext<P>, input: I)
        -> InterfaceHandlerFuture<O, E>;
}

trait ErasedInterfaceBinding: Send + Sync {
    fn document_contract_types(&self) -> (std::any::TypeId, std::any::TypeId);
    fn event_schemas(&self) -> Option<(serde_json::Value, serde_json::Value)>;
    fn managed_contracts(&self) -> Vec<ManagedContractSchema>;
    fn install_managed(
        &self,
        compiler: &mut RegistryCompiler,
        id: &InterfaceId,
    ) -> Result<(), RegistryCompilationError>;
    fn contracts(&self) -> &InterfaceContracts;
    fn handler_reference(&self) -> &HandlerReference;
    fn principal_profile(&self) -> PrincipalProfile;
    fn as_any(&self) -> &dyn Any;
}

struct TypedInterfaceBinding<I, O, E, P>
where
    I: InterfaceContract,
    O: InterfaceContract,
    E: InterfaceContract,
    P: InvocationPrincipal,
{
    contracts: InterfaceContracts,
    handler_reference: HandlerReference,
    handler: Arc<dyn InterfaceHandler<I, O, E, P>>,
}

struct TypedInterfaceStreamBinding<I, S, O, E, P>
where
    I: InterfaceContract,
    S: InterfaceContract,
    O: InterfaceContract,
    E: InterfaceContract,
    P: InvocationPrincipal,
{
    contracts: InterfaceContracts,
    handler_reference: HandlerReference,
    handler: Arc<dyn InterfaceStreamHandler<I, S, O, E, P>>,
}

#[derive(Clone)]
struct ContributedInterfaceHandlerBinding {
    plugin: PluginIdentity,
    target: TargetReference,
    binding: Arc<dyn ErasedInterfaceBinding>,
}

impl<I, S, O, E, P> ErasedInterfaceBinding for TypedInterfaceStreamBinding<I, S, O, E, P>
where
    I: InterfaceContract,
    S: InterfaceContract,
    O: InterfaceContract,
    E: InterfaceContract,
    P: InvocationPrincipal,
{
    fn document_contract_types(&self) -> (std::any::TypeId, std::any::TypeId) {
        (std::any::TypeId::of::<I>(), std::any::TypeId::of::<O>())
    }
    fn event_schemas(&self) -> Option<(serde_json::Value, serde_json::Value)> {
        Some((I::event_projection_schema()?, O::event_projection_schema()?))
    }

    fn managed_contracts(&self) -> Vec<ManagedContractSchema> {
        vec![
            managed_contract_schema::<I>(),
            managed_contract_schema::<S>(),
            managed_contract_schema::<O>(),
            managed_contract_schema::<E>(),
        ]
    }
    fn install_managed(
        &self,
        compiler: &mut RegistryCompiler,
        id: &InterfaceId,
    ) -> Result<(), RegistryCompilationError> {
        compiler.install_managed_typed::<I, O>(id)
    }

    fn contracts(&self) -> &InterfaceContracts {
        &self.contracts
    }

    fn handler_reference(&self) -> &HandlerReference {
        &self.handler_reference
    }

    fn principal_profile(&self) -> PrincipalProfile {
        P::PROFILE
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

impl<I, O, E, P> ErasedInterfaceBinding for TypedInterfaceBinding<I, O, E, P>
where
    I: InterfaceContract,
    O: InterfaceContract,
    E: InterfaceContract,
    P: InvocationPrincipal,
{
    fn document_contract_types(&self) -> (std::any::TypeId, std::any::TypeId) {
        (std::any::TypeId::of::<I>(), std::any::TypeId::of::<O>())
    }
    fn event_schemas(&self) -> Option<(serde_json::Value, serde_json::Value)> {
        Some((I::event_projection_schema()?, O::event_projection_schema()?))
    }

    fn managed_contracts(&self) -> Vec<ManagedContractSchema> {
        vec![
            managed_contract_schema::<I>(),
            managed_contract_schema::<O>(),
            managed_contract_schema::<E>(),
        ]
    }
    fn install_managed(
        &self,
        compiler: &mut RegistryCompiler,
        id: &InterfaceId,
    ) -> Result<(), RegistryCompilationError> {
        compiler.install_managed_typed::<I, O>(id)
    }

    fn contracts(&self) -> &InterfaceContracts {
        &self.contracts
    }

    fn handler_reference(&self) -> &HandlerReference {
        &self.handler_reference
    }

    fn principal_profile(&self) -> PrincipalProfile {
        P::PROFILE
    }

    fn as_any(&self) -> &dyn Any {
        self
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum RegistryCompilationError {
    #[error("document operation registration does not match binding {0}")]
    DocumentOperationMismatch(BindingId),
    #[error("event projection schema is absent for opted-in interface {0}")]
    EventProjectionMismatch(InterfaceId),
    #[error("managed projection is absent or inconsistent for interface {0}")]
    ManagedProjectionMismatch(InterfaceId),
    #[error("duplicate interface identity {0}")]
    DuplicateInterface(InterfaceId),
    #[error("duplicate binding identity {0}")]
    DuplicateBinding(BindingId),
    #[error("duplicate protocol projection {0}")]
    DuplicateProjection(BindingId),
    #[error("interface {0} has no bound handler")]
    MissingHandler(InterfaceId),
    #[error("handler is bound for unknown interface {0}")]
    UnknownInterface(InterfaceId),
    #[error("interface {0} uses unknown authorization operation")]
    UnknownAuthorizationOperation(InterfaceId),
    #[error("interface {0} owner is inactive")]
    InactiveOwner(InterfaceId),
    #[error("binding {0} references an unknown interface")]
    BindingUnknownInterface(BindingId),
    #[error("binding {0} interface version does not match its definition")]
    BindingVersionMismatch(BindingId),
    #[error("binding {0} contract does not match its definition")]
    BindingContractMismatch(BindingId),
    #[error("interface {0} has no protocol binding")]
    MissingBinding(InterfaceId),
    #[error("interface {0} contract does not match its typed handler")]
    ContractMismatch(InterfaceId),
    #[error("interface {0} execution mode does not match its result contracts")]
    ExecutionModeMismatch(InterfaceId),
    #[error("interface {0} handler reference does not match its binding")]
    HandlerReferenceMismatch(InterfaceId),
    #[error("interface {0} principal profile does not match its typed handler")]
    PrincipalProfileMismatch(InterfaceId),
    #[error("interface {0} already has a bound handler")]
    DuplicateHandler(InterfaceId),
    #[error("interface {0} already has a bound executable hook plan")]
    DuplicateHookPlan(InterfaceId),
    #[error("interface {0} extension {1} point {2:?} has no executable binding")]
    MissingExecutableExtension(InterfaceId, PluginIdentity, InterfaceExtensionPoint),
    #[error("interface {0} extension {1} point {2:?} has an unregistered executable binding")]
    UnexpectedExecutableExtension(InterfaceId, PluginIdentity, InterfaceExtensionPoint),
    #[error("interface {0} extension handler {1} is bound more than once")]
    DuplicateExtensionHandler(InterfaceId, PluginIdentity),
    #[error("interface {0} executable extension graph fingerprint does not match the compiler")]
    ExtensionGraphFingerprintMismatch(InterfaceId),
    #[error("interface {0} executable hook input/output contract does not match its definition")]
    HookContractMismatch(InterfaceId),
    #[error("interface {0} executable {1:?} decision contract does not match its definition")]
    DecisionContractMismatch(InterfaceId, InterfaceExtensionPoint),
    #[error("interface {0} definition registration has no typed contribution binding")]
    MissingDefinitionContribution(InterfaceId),
    #[error("interface {0} has an unregistered typed definition contribution binding")]
    UnexpectedDefinitionContribution(InterfaceId),
    #[error("interface {0} authentication registration has no activated adapter binding")]
    MissingAuthenticationActivation(InterfaceId),
    #[error("interface {0} has an unregistered authentication activation binding")]
    UnexpectedAuthenticationActivation(InterfaceId),
    #[error("interface {0} authentication adapter is activated more than once")]
    DuplicateAuthenticationActivation(InterfaceId),
    #[error(
        "interface {0} authentication activation identity does not match its registration or binding"
    )]
    AuthenticationActivationMismatch(InterfaceId),
    #[error(transparent)]
    Extension(#[from] crate::InterfaceExtensionCompilationError),
}

pub struct RegistryCompiler {
    pub(crate) document_observer: Option<Arc<dyn crate::DocumentOperationObserver>>,
    document_operation_observers: BTreeMap<BindingId, Arc<dyn crate::DocumentOperationObserver>>,
    pub(crate) document_operations: BTreeMap<
        BindingId,
        Arc<dyn crate::event_observation::document::ErasedDocumentOperationRegistration>,
    >,
    event_observer: Option<Arc<dyn crate::InterfaceEventObserver>>,
    managed_factory: Option<Arc<dyn crate::ManagedInterfaceInvocationFactory>>,
    graph_fingerprint: GraphFingerprint,
    known_operations: BTreeSet<AuthorizationOperation>,
    active_owners: BTreeSet<InterfaceOwner>,
    definition_contributions: Vec<(
        u32,
        InterfaceExtensionRegistration,
        Arc<dyn ErasedDefinitionContribution>,
    )>,
    compiled_definition_contributions: BTreeMap<InterfaceId, PluginIdentity>,
    definitions: BTreeMap<InterfaceId, InterfaceDefinition>,
    protocol_bindings: BTreeMap<BindingId, (ProtocolBinding, InvocationAdapterPlan)>,
    routes: BTreeMap<RouteIdentity, BindingId>,
    handler_bindings: BTreeMap<InterfaceId, Arc<dyn ErasedInterfaceBinding>>,
    extension_handler_bindings:
        BTreeMap<InterfaceId, BTreeMap<PluginIdentity, ContributedInterfaceHandlerBinding>>,
    hook_bindings: BTreeMap<InterfaceId, Arc<dyn ErasedInterfaceHookPlan>>,
    authorization_bindings: BTreeMap<InterfaceId, Arc<dyn ErasedInterfaceDecisionPlan>>,
    admission_bindings: BTreeMap<InterfaceId, Arc<dyn ErasedInterfaceDecisionPlan>>,
    extensions: BTreeMap<InterfaceId, Vec<(u32, InterfaceExtensionRegistration)>>,
    authentication_activations:
        BTreeMap<(InterfaceId, AuthenticationAdapterReference), ActivatedAuthenticationAdapter>,
}

pub struct CompiledInterfaceRegistry {
    event_capabilities: BTreeMap<InterfaceId, crate::InterfaceEventCapability>,
    managed_contracts: BTreeMap<ContractIdentity, ManagedContractSchema>,
    graph_fingerprint: GraphFingerprint,
    fingerprint: RegistryFingerprint,
    definitions: BTreeMap<InterfaceId, InterfaceDefinition>,
    definition_contributions: BTreeMap<InterfaceId, PluginIdentity>,
    protocol_bindings: BTreeMap<BindingId, ProtocolBinding>,
    plans: BTreeMap<BindingId, CompiledInvocationPlan>,
    routes: BTreeMap<RouteIdentity, BindingId>,
    handler_bindings: BTreeMap<InterfaceId, Arc<dyn ErasedInterfaceBinding>>,
}

impl std::fmt::Debug for CompiledInterfaceRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("CompiledInterfaceRegistry")
            .field("graph_fingerprint", &self.graph_fingerprint)
            .field("fingerprint", &self.fingerprint)
            .field("definitions", &self.definitions)
            .finish_non_exhaustive()
    }
}

impl CompiledInterfaceRegistry {
    pub fn document_operations(
        &self,
    ) -> impl Iterator<Item = crate::DocumentOperationCapability<'_>> {
        self.plans.values().filter_map(|plan| {
            let registration = plan.document_operation.as_ref()?;
            Some(crate::DocumentOperationCapability {
                binding_id: plan.binding().binding_id(),
                interface_identity: plan.binding().interface_identity(),
                registration_generation: registration.generation(),
                dynamic: registration.static_descriptor().is_none(),
                observer_enabled: plan.document_observer.is_some(),
                static_descriptor: registration.static_descriptor(),
            })
        })
    }

    pub fn document_operation(
        &self,
        binding_id: &BindingId,
    ) -> Option<crate::DocumentOperationCapability<'_>> {
        let plan = self.plans.get(binding_id)?;
        let registration = plan.document_operation.as_ref()?;
        Some(crate::DocumentOperationCapability {
            binding_id: plan.binding().binding_id(),
            interface_identity: plan.binding().interface_identity(),
            registration_generation: registration.generation(),
            dynamic: registration.static_descriptor().is_none(),
            observer_enabled: plan.document_observer.is_some(),
            static_descriptor: registration.static_descriptor(),
        })
    }

    pub fn event_capabilities(
        &self,
    ) -> impl ExactSizeIterator<Item = &crate::InterfaceEventCapability> {
        self.event_capabilities.values()
    }

    pub fn event_capability(
        &self,
        interface_id: &InterfaceId,
    ) -> Option<&crate::InterfaceEventCapability> {
        self.event_capabilities.get(interface_id)
    }

    pub fn managed_contracts(&self) -> impl Iterator<Item = &ManagedContractSchema> {
        self.managed_contracts.values()
    }

    pub fn graph_fingerprint(&self) -> &GraphFingerprint {
        &self.graph_fingerprint
    }

    pub fn fingerprint(&self) -> &RegistryFingerprint {
        &self.fingerprint
    }

    pub fn authentication(
        &self,
        binding_id: &BindingId,
    ) -> Option<&ActivatedAuthenticationAdapter> {
        self.plans
            .get(binding_id)
            .map(CompiledInvocationPlan::authentication)
    }

    pub fn definitions(&self) -> impl ExactSizeIterator<Item = &InterfaceDefinition> {
        self.definitions.values()
    }

    pub fn definition(&self, interface_id: &InterfaceId) -> Option<&InterfaceDefinition> {
        self.definitions.get(interface_id)
    }

    pub fn definition_by_route(&self, route: &RouteIdentity) -> Option<&InterfaceDefinition> {
        self.routes
            .get(route)
            .and_then(|binding_id| self.plans.get(binding_id))
            .map(CompiledInvocationPlan::definition)
    }

    pub fn bindings(&self) -> impl ExactSizeIterator<Item = &ProtocolBinding> {
        self.protocol_bindings.values()
    }

    pub fn binding(&self, binding_id: &BindingId) -> Option<&ProtocolBinding> {
        self.protocol_bindings.get(binding_id)
    }

    pub fn binding_by_route(&self, route: &RouteIdentity) -> Option<&ProtocolBinding> {
        self.routes
            .get(route)
            .and_then(|binding_id| self.protocol_bindings.get(binding_id))
    }

    pub fn plan(&self, binding_id: &BindingId) -> Option<&CompiledInvocationPlan> {
        self.plans.get(binding_id)
    }

    pub fn plan_for_interface(
        &self,
        interface_id: &InterfaceId,
    ) -> Option<&CompiledInvocationPlan> {
        self.plans
            .values()
            .find(|plan| plan.definition().interface_id() == interface_id)
    }

    pub(crate) fn handler<I, O, E, P>(
        &self,
        interface_id: &InterfaceId,
    ) -> Option<Arc<dyn InterfaceHandler<I, O, E, P>>>
    where
        I: InterfaceContract,
        O: InterfaceContract,
        E: InterfaceContract,
        P: InvocationPrincipal,
    {
        self.handler_bindings
            .get(interface_id)?
            .as_any()
            .downcast_ref::<TypedInterfaceBinding<I, O, E, P>>()
            .map(|binding| Arc::clone(&binding.handler))
    }

    pub(crate) fn stream_handler<I, S, O, E, P>(
        &self,
        interface_id: &InterfaceId,
    ) -> Option<Arc<dyn InterfaceStreamHandler<I, S, O, E, P>>>
    where
        I: InterfaceContract,
        S: InterfaceContract,
        O: InterfaceContract,
        E: InterfaceContract,
        P: InvocationPrincipal,
    {
        self.handler_bindings
            .get(interface_id)?
            .as_any()
            .downcast_ref::<TypedInterfaceStreamBinding<I, S, O, E, P>>()
            .map(|binding| Arc::clone(&binding.handler))
    }
}

pub struct DynamicInterfaceRegistry {
    current: RwLock<Arc<CompiledInterfaceRegistry>>,
}

impl std::fmt::Debug for DynamicInterfaceRegistry {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("DynamicInterfaceRegistry")
            .field("current", &self.snapshot())
            .finish()
    }
}

impl DynamicInterfaceRegistry {
    pub fn new(initial: Arc<CompiledInterfaceRegistry>) -> Self {
        Self {
            current: RwLock::new(initial),
        }
    }

    pub fn snapshot(&self) -> Arc<CompiledInterfaceRegistry> {
        self.current
            .read()
            .expect("dynamic interface registry read lock must not be poisoned")
            .clone()
    }

    pub fn publish(&self, candidate: Arc<CompiledInterfaceRegistry>) {
        *self
            .current
            .write()
            .expect("dynamic interface registry write lock must not be poisoned") = candidate;
    }
}

fn contract_identity<T: InterfaceContract>() -> ContractIdentity {
    ContractIdentity::new(T::CONTRACT_ID, T::CONTRACT_VERSION)
        .expect("typed interface contract constants must be valid identities")
}

/// Frozen explicit schema metadata from the actual selected Rust handler binding.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ManagedContractSchema {
    pub contract: ContractIdentity,
    pub rust_type: &'static str,
    pub schema: Option<Arc<serde_json::Value>>,
}
fn managed_contract_schema<T: InterfaceContract>() -> ManagedContractSchema {
    ManagedContractSchema {
        contract: contract_identity::<T>(),
        rust_type: std::any::type_name::<T>(),
        schema: T::managed_projection_schema().map(Arc::new),
    }
}

mod compiler;

#[path = "registry/fingerprints.rs"]
mod fingerprints;

#[path = "registry/decision_binding.rs"]
mod decision_binding;

use fingerprints::*;

use decision_binding::*;
