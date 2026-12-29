use std::{future::Future, pin::Pin, sync::Arc};

use interface_runtime::{
    AuthenticationAdapterReference, AuthorizationAdapterReference, AuthorizationOperation,
    BindingId, CompiledInterfaceRegistry, ContractIdentity, GraphFingerprint, HandlerReference,
    InterfaceAccess, InterfaceAuditPolicy, InterfaceAuthenticationPolicy,
    InterfaceAuthorizationFuture, InterfaceAuthorizationPort, InterfaceAuthorizationRequest,
    InterfaceContract, InterfaceContracts, InterfaceDefinition, InterfaceErrorPolicy,
    InterfaceExecution, InterfaceExecutionMode, InterfaceHandler, InterfaceHandlerContext,
    InterfaceHandlerFuture, InterfaceId, InterfaceIdentity, InterfaceLifecycle, InterfaceOwner,
    InterfaceScope, InterfaceTargetFailure, InterfaceVersion, InvocationAdapterPlan,
    ProtocolBinding, ProtocolProjection, PublicPrincipal, RegistryCompiler, RouteIdentity,
    TargetReference,
};

use crate::error_response::ApiError;
use crate::openapi_interface::contract::{ApiInput, ApiOutput};
pub(super) const UPLOAD_BINDING_ID: &str = "http.public.files.temporary.upload.v1";
const UPLOAD_ID: &str = "public.files.temporary.upload";
pub(super) struct TemporaryUploadInput(
    pub control_plane::file_management::FileUploadKey,
    pub super::super::MultipartFile,
);
pub(super) struct TemporaryUploadOutput(pub super::super::UploadedFileResponse);
impl InterfaceContract for TemporaryUploadInput {
    const CONTRACT_ID: &'static str = "temporary-file-upload-input";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_schema([("byte_count", mp::count_schema())]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({"byte_count":self.1.bytes.len()}))
    }
}
impl InterfaceContract for TemporaryUploadOutput {
    const CONTRACT_ID: &'static str = "temporary-file-upload-output";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_schema([
            ("file_table_id", mp::text_schema()),
            ("storage_id", mp::text_schema()),
        ]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(
            serde_json::json!({"file_table_id":self.0.file_table_id,"storage_id":self.0.storage_id}),
        )
    }
}
pub(crate) const INTERFACE_ID: &str = "public.files.temporary.read";
const HANDLER_REFERENCE: &str = "api-server.temporary-files.read";
pub(crate) const BINDING_ID: &str = "http.public.files.temporary.read.v1";
test_support_item! { pub(crate), []
struct TemporaryFileInput(pub control_plane::file_management::FileAccessKey, pub bool);
}
impl InterfaceContract for TemporaryFileInput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(crate::extension_bus::managed_projection::object_schema([(
            "preview",
            serde_json::json!({"type":"boolean"}),
        )]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({"preview":self.1}))
    }
    const CONTRACT_ID: &'static str = "temporary-file-access-input";
    const CONTRACT_VERSION: &'static str = "1";
}
test_support_item! { pub(crate), []
struct TemporaryFileOutput(pub control_plane::file_management::FileContent);
}
impl InterfaceContract for TemporaryFileOutput {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(
            serde_json::json!({"type":"object","properties":{"size":{"type":"integer"}},"required":["size"],"additionalProperties":false}),
        )
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(serde_json::json!({"size":self.0.content_length}))
    }
    const CONTRACT_ID: &'static str = "temporary-file-access-output";
    const CONTRACT_VERSION: &'static str = "1";
}
test_support_item! { pub(crate), []
struct TemporaryFileTargetError(pub(crate) ApiError);
}

impl From<ApiError> for TemporaryFileTargetError {
    fn from(error: ApiError) -> Self {
        Self(error)
    }
}

impl InterfaceContract for TemporaryFileTargetError {
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_schema([(
            "kind",
            mp::tag_schema("TemporaryFileTargetError"),
        )]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_value([(
            "kind",
            serde_json::Value::String("TemporaryFileTargetError".to_owned()),
        )]))
    }

    const CONTRACT_ID: &'static str = "temporary-file-access-error";
    const CONTRACT_VERSION: &'static str = "1";
}

pub(crate) type TemporaryFileFuture<'a, T = TemporaryFileOutput> =
    Pin<Box<dyn Future<Output = Result<T, TemporaryFileTargetError>> + Send + 'a>>;

pub(super) trait TemporaryFilePort: Send + Sync + 'static {
    fn upload(&self, input: TemporaryUploadInput)
        -> TemporaryFileFuture<'_, TemporaryUploadOutput>;
    fn download(&self, input: TemporaryFileInput) -> TemporaryFileFuture<'_>;
}

struct TemporaryFileHandler {
    port: Arc<dyn TemporaryFilePort>,
}

impl
    InterfaceHandler<
        TemporaryFileInput,
        TemporaryFileOutput,
        TemporaryFileTargetError,
        PublicPrincipal,
    > for TemporaryFileHandler
{
    fn invoke(
        &self,
        _context: InterfaceHandlerContext<PublicPrincipal>,
        input: TemporaryFileInput,
    ) -> InterfaceHandlerFuture<TemporaryFileOutput, TemporaryFileTargetError> {
        let port = Arc::clone(&self.port);
        Box::pin(async move {
            port.download(input)
                .await
                .map_err(|error| InterfaceTargetFailure::new("temporary_file_access", error))
        })
    }
}

impl
    InterfaceHandler<
        TemporaryUploadInput,
        TemporaryUploadOutput,
        TemporaryFileTargetError,
        PublicPrincipal,
    > for TemporaryFileHandler
{
    fn invoke(
        &self,
        _context: InterfaceHandlerContext<PublicPrincipal>,
        input: TemporaryUploadInput,
    ) -> InterfaceHandlerFuture<TemporaryUploadOutput, TemporaryFileTargetError> {
        let port = self.port.clone();
        Box::pin(async move {
            port.upload(input)
                .await
                .map_err(|error| InterfaceTargetFailure::new("temporary_file_upload", error))
        })
    }
}
pub(crate) struct TemporaryFileAuthorization;

impl InterfaceAuthorizationPort<PublicPrincipal> for TemporaryFileAuthorization {
    fn adapter_reference(&self) -> AuthorizationAdapterReference {
        AuthorizationAdapterReference::new("api-server.public").expect("static adapter is valid")
    }

    fn authorize(
        &self,
        _request: InterfaceAuthorizationRequest<PublicPrincipal>,
    ) -> InterfaceAuthorizationFuture<'_> {
        Box::pin(async { Ok(()) })
    }
}

pub(super) fn compile_registry(
    port: Arc<dyn TemporaryFilePort>,
) -> Result<Arc<CompiledInterfaceRegistry>, interface_runtime::RegistryCompilationError> {
    let owner = InterfaceOwner::new("api-server.temporary-files").expect("static owner");
    let mut compiler = RegistryCompiler::new(
        GraphFingerprint::new("graph:public-temporary-file-access-v1").expect("static graph"),
        [INTERFACE_ID, UPLOAD_ID]
            .map(|id| AuthorizationOperation::new(id).expect("static operation")),
        [owner.clone()],
    );
    let handler = Arc::new(TemporaryFileHandler { port });
    register::<TemporaryFileInput, TemporaryFileOutput>(
        &mut compiler,
        owner.clone(),
        handler.clone(),
        Operation {
            id: INTERFACE_ID,
            binding: BINDING_ID,
            handler: HANDLER_REFERENCE,
            target: "control-plane.temporary-files.download",
            method: "GET",
            path: "/api/public/files/content",
            audit: InterfaceAuditPolicy::ReadOnly,
        },
    )?;
    register::<TemporaryUploadInput, TemporaryUploadOutput>(
        &mut compiler,
        owner,
        handler,
        Operation {
            id: UPLOAD_ID,
            binding: UPLOAD_BINDING_ID,
            handler: "api-server.temporary-files.upload",
            target: "control-plane.temporary-files.upload",
            method: "POST",
            path: "/api/public/files/upload",
            audit: InterfaceAuditPolicy::Mutating,
        },
    )?;
    compiler.compile()
}
struct Operation {
    id: &'static str,
    binding: &'static str,
    handler: &'static str,
    target: &'static str,
    method: &'static str,
    path: &'static str,
    audit: InterfaceAuditPolicy,
}
fn register<I: ApiInput, O: ApiOutput>(
    compiler: &mut RegistryCompiler,
    owner: InterfaceOwner,
    handler: Arc<dyn InterfaceHandler<I, O, TemporaryFileTargetError, PublicPrincipal>>,
    op: Operation,
) -> Result<(), interface_runtime::RegistryCompilationError> {
    let interface_id = InterfaceId::new(op.id).expect("static interface");
    let identity = InterfaceIdentity::new(
        interface_id.clone(),
        InterfaceVersion::new("1").expect("static version"),
    );
    let contracts = InterfaceContracts::unary(
        contract::<I>(),
        contract::<O>(),
        contract::<TemporaryFileTargetError>(),
    );
    let operation = AuthorizationOperation::new(op.id).expect("static operation");
    compiler.register_definition(InterfaceDefinition::new(
        identity.clone(),
        contracts.clone(),
        InterfaceAccess::new(
            interface_runtime::PrincipalProfile::Public,
            InterfaceAuthenticationPolicy::Anonymous,
            operation,
            InterfaceScope::System,
        ),
        InterfaceExecution::new(
            InterfaceExecutionMode::Unary,
            HandlerReference::new(op.handler).expect("static handler is valid"),
            TargetReference::new(op.target).expect("static target is valid"),
        ),
        op.audit,
        InterfaceErrorPolicy::TypedTarget,
        InterfaceLifecycle::BootSnapshot,
        owner,
    ))?;
    compiler.register_authentication_adapter(
        &interface_id,
        1,
        interface_runtime::InterfaceExtensionRegistration::new(
            interface_runtime::PluginIdentity::new("api-server.public-authentication")
                .expect("static plugin is valid"),
            interface_runtime::InterfaceExtensionTier::BuiltIn,
            interface_runtime::InterfaceExtensionPoint::AuthenticationAdapter,
            interface_runtime::InterfaceExtensionPermission::Authenticate,
            InterfaceScope::System,
            interface_runtime::InterfaceExtensionIsolation::TrustedInProcess,
            [],
        )
        .expect("built-in authentication registration is valid"),
        interface_runtime::ActivatedAuthenticationAdapter::new(
            interface_runtime::PluginIdentity::new("api-server.public-authentication")
                .expect("static plugin is valid"),
            interface_runtime::InterfaceExtensionTier::BuiltIn,
            AuthenticationAdapterReference::new("api-server.public")
                .expect("static adapter is valid"),
            interface_runtime::AuthenticationActivationIdentity::new(
                "api-server.public.activation.v1",
            )
            .expect("static activation is valid"),
            interface_runtime::PrincipalProfile::Public,
        ),
    )?;
    let event_binding = ProtocolBinding::new(
        BindingId::new(op.binding).expect("static binding is valid"),
        identity,
        contracts,
        ProtocolProjection::http(
            RouteIdentity::new(op.method, op.path).expect("static route is valid"),
        ),
    );
    crate::openapi_interface::contract::register_static_api_operation::<I, O>(
        compiler,
        &event_binding,
        "graph:public-temporary-file-access-v1",
    )?;
    compiler.register_binding(
        event_binding,
        InvocationAdapterPlan::new(
            AuthenticationAdapterReference::new("api-server.public")
                .expect("static adapter is valid"),
            AuthorizationAdapterReference::new("api-server.public")
                .expect("static adapter is valid"),
            None,
        ),
    )?;
    compiler.bind_handler::<I, O, TemporaryFileTargetError, PublicPrincipal>(
        &interface_id,
        HandlerReference::new(op.handler).expect("static handler is valid"),
        handler,
    )?;
    Ok(())
}

fn contract<T: InterfaceContract>() -> ContractIdentity {
    ContractIdentity::new(T::CONTRACT_ID, T::CONTRACT_VERSION)
        .expect("static interface contract is valid")
}

#[path = "api_event_projection.rs"]
mod api_event_projection;
