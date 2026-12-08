//! Opaque instance gateway and authenticated security-center bindings.
use super::transaction::{self, BindingIntent};
use crate::{app_state::ApiState, error_response::ApiError};
use control_plane::ports::SessionStore;
use domain::LoginEntryRecord;
use interface_runtime::{
    ActivatedAuthenticationAdapter, AuthenticationActivationIdentity,
    AuthenticationAdapterReference, AuthorizationAdapterReference, AuthorizationOperation,
    BindingId, CompiledInterfaceRegistry, ContractIdentity, GraphFingerprint, HandlerReference,
    InterfaceAccess, InterfaceAuditPolicy, InterfaceAuthenticationPolicy, InterfaceContract,
    InterfaceContracts, InterfaceDefinition, InterfaceErrorPolicy, InterfaceExecution,
    InterfaceExecutionMode, InterfaceExtensionIsolation, InterfaceExtensionPermission,
    InterfaceExtensionPoint, InterfaceExtensionRegistration, InterfaceExtensionTier,
    InterfaceHandler, InterfaceHandlerContext, InterfaceHandlerFuture, InterfaceId,
    InterfaceIdentity, InterfaceInvocationError, InterfaceInvocationKernel, InterfaceLifecycle,
    InterfaceOwner, InterfaceProtocol, InterfaceScope, InterfaceTargetFailure, InterfaceVersion,
    InvocationAdapterPlan, PluginIdentity, PrincipalProfile, ProtocolBinding, ProtocolProjection,
    PublicPrincipal, RegistryCompilationError, RegistryCompiler, RouteIdentity, TargetReference,
    UserPrincipal,
};
use std::sync::Arc;
use storage_durable_postgres::MainDurableStore;
use uuid::Uuid;

pub const OWNER: &str = "api-server.external-auth";
test_support_item! { pub(crate), []
const GET_BINDING: &str = "http.public.auth.entries.get.v1";
}
test_support_item! { pub(crate), []
const POST_BINDING: &str = "http.public.auth.entries.post.v1";
}
test_support_item! { pub(crate), []
const AUTHORIZE_BINDING: &str = "http.console.identity.external-authorize.v1";
}
pub const OPERATIONS: &[&str] = &[
    "public.auth.entries.get",
    "public.auth.entries.post",
    "console.identity.external-authorize",
];

/// Same declarations drive registry bindings and API-owner static documentation.
#[derive(Clone, Copy)]
pub struct BindingMetadata {
    pub operation: &'static str,
    pub binding_id: &'static str,
    pub method: &'static str,
    pub path: &'static str,
    pub summary: &'static str,
    pub description: &'static str,
    pub console: bool,
}
impl BindingMetadata {
    pub fn openapi_path(&self) -> &str {
        if self.console {
            self.path
        } else {
            "/api/public/auth/entries/{login_entry_id}/{action}"
        }
    }
}
const BINDINGS: &[BindingMetadata] = &[
    BindingMetadata {
        operation: OPERATIONS[0],
        binding_id: GET_BINDING,
        method: "GET",
        path: "/api/public/auth/entries/:login_entry_id/*action",
        summary: "Forward authentication GET",
        description: "Forward a GET action to the selected authenticator instance.",
        console: false,
    },
    BindingMetadata {
        operation: OPERATIONS[1],
        binding_id: POST_BINDING,
        method: "POST",
        path: "/api/public/auth/entries/:login_entry_id/*action",
        summary: "Forward authentication POST",
        description: "Forward a POST action to the selected authenticator instance.",
        console: false,
    },
    BindingMetadata {
        operation: OPERATIONS[2],
        binding_id: AUTHORIZE_BINDING,
        method: "POST",
        path: "/api/console/me/external-identities/authorize",
        summary: "Authorize an external identity binding",
        description: "Create an external authentication transaction bound to the current cookie session and return its authorization URL.",
        console: true,
    },
];
pub fn bindings_metadata() -> &'static [BindingMetadata] {
    BINDINGS
}

test_support_item! { pub(super), []
struct PublicInput { pub(super) state: Arc<ApiState>, pub(super) headers: axum::http::HeaderMap, pub(super) id: Uuid, pub(super) request: extension_contracts::AuthenticationRequest }
}
test_support_item! { pub(super), []
struct PublicOutput { pub(super) response: extension_contracts::AuthenticationResponse, pub(super) session: Option<domain::SessionRecord> }
}
test_support_item! { pub(super), []
struct AuthorizeInput(pub Uuid, Arc<ApiState>, axum::http::HeaderMap);
}
impl serde::Serialize for AuthorizeInput {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // The internal scalar is the complete public body DTO's single field.
        serde::Serialize::serialize(
            &super::AuthorizeBody {
                login_entry_id: self.0,
            },
            serializer,
        )
    }
}
impl crate::openapi_interface::json_contract::JsonApiInput for AuthorizeInput {
    const LOCATION: crate::openapi_interface::json_contract::JsonInputLocation =
        crate::openapi_interface::json_contract::JsonInputLocation::Body;
}
test_support_item! { pub(super), []
struct AuthorizeOutput {
    pub cookies: axum_extra::extract::cookie::CookieJar,
    pub authorization_url: String,
}
}
test_support_item! { pub(super), []
struct TargetError(pub ApiError);
}

// Public contracts publish only an empty closed summary. Their sealed identity,
// profile, authority lease, session and authorization carrier remain Host-only.
macro_rules! opaque_contract {
    ($type:ty, $id:literal) => {
        impl InterfaceContract for $type {
            const CONTRACT_ID: &'static str = $id;
            const CONTRACT_VERSION: &'static str = "1";
            fn managed_projection_schema() -> Option<serde_json::Value> {
                Some(crate::extension_bus::managed_projection::object_schema([]))
            }
            fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
                Some(crate::extension_bus::managed_projection::object_value([]))
            }
        }
    };
}
opaque_contract!(PublicInput, "external-auth-public-input");
opaque_contract!(PublicOutput, "external-auth-public-output");

impl InterfaceContract for AuthorizeInput {
    const CONTRACT_ID: &'static str = "external-auth-authorize-input";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_schema([("login_entry_id", mp::text_schema())]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_value([(
            "login_entry_id",
            mp::text(&self.0.to_string())?,
        )]))
    }
}
impl InterfaceContract for AuthorizeOutput {
    const CONTRACT_ID: &'static str = "external-auth-authorize-output";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_schema([(
            "authorization_url",
            mp::object_schema([("byte_count", mp::count_schema())]),
        )]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        use crate::extension_bus::managed_projection as mp;
        Some(mp::object_value([(
            "authorization_url",
            mp::object_value([(
                "byte_count",
                serde_json::json!(self.authorization_url.len()),
            )]),
        )]))
    }
}
impl InterfaceContract for TargetError {
    const CONTRACT_ID: &'static str = "external-auth-error";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(crate::extension_bus::managed_projection::object_schema([(
            "kind",
            crate::extension_bus::managed_projection::tag_schema("ExternalAuthTargetError"),
        )]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(crate::extension_bus::managed_projection::object_value([(
            "kind",
            serde_json::json!("ExternalAuthTargetError"),
        )]))
    }
}

#[derive(Clone)]
struct Adapter {
    store: MainDurableStore,
    sessions: Arc<dyn SessionStore>,
}

impl Adapter {
    async fn entry(&self, id: Uuid) -> Result<LoginEntryRecord, ApiError> {
        let entry = self
            .store
            .find_login_entry(id)
            .await?
            .ok_or_else(transaction::denied)?;
        Ok(entry)
    }
    async fn public(&self, input: PublicInput) -> Result<PublicOutput, ApiError> {
        let entry = self.entry(input.id).await?;
        super::exchange::forward(input.state, input.headers, entry, input.request).await
    }
    async fn authorize(
        &self,
        principal: &UserPrincipal,
        input: AuthorizeInput,
    ) -> Result<AuthorizeOutput, ApiError> {
        let session_id = principal
            .authenticated_session()
            .ok_or_else(transaction::denied)?
            .expose_to_trusted_handler();
        let session = self
            .sessions
            .get(session_id)
            .await?
            .ok_or_else(transaction::denied)?;
        let binding = BindingIntent {
            actor_id: principal.actor().user_id,
            session_hash: transaction::digest(session_id),
        };
        if !transaction::binding_matches(
            &binding,
            &session,
            principal.actor(),
            time::OffsetDateTime::now_utc().unix_timestamp(),
        ) {
            return Err(transaction::denied());
        }
        let entry = self.entry(input.0).await?;
        let (cookies, authorization_url) =
            super::begin_for_purpose(input.1, input.2, entry, binding, transaction::Purpose::Bind)
                .await?;
        Ok(AuthorizeOutput {
            cookies,
            authorization_url,
        })
    }
}
impl InterfaceHandler<PublicInput, PublicOutput, TargetError, PublicPrincipal> for Adapter {
    fn invoke(
        &self,
        _context: InterfaceHandlerContext<PublicPrincipal>,
        input: PublicInput,
    ) -> InterfaceHandlerFuture<PublicOutput, TargetError> {
        let adapter = self.clone();
        Box::pin(async move {
            adapter
                .public(input)
                .await
                .map_err(|error| InterfaceTargetFailure::new("external_auth", TargetError(error)))
        })
    }
}
impl InterfaceHandler<AuthorizeInput, AuthorizeOutput, TargetError, UserPrincipal> for Adapter {
    fn invoke(
        &self,
        context: InterfaceHandlerContext<UserPrincipal>,
        input: AuthorizeInput,
    ) -> InterfaceHandlerFuture<AuthorizeOutput, TargetError> {
        let adapter = self.clone();
        Box::pin(async move {
            adapter
                .authorize(context.principal(), input)
                .await
                .map_err(|error| InterfaceTargetFailure::new("external_auth", TargetError(error)))
        })
    }
}

pub fn compile_registry(
    state: &Arc<ApiState>,
) -> Result<Arc<CompiledInterfaceRegistry>, RegistryCompilationError> {
    let owner = InterfaceOwner::new(OWNER).expect("static owner");
    let mut compiler = RegistryCompiler::new(
        GraphFingerprint::new("graph:external-auth-v1").expect("static graph"),
        OPERATIONS
            .iter()
            .map(|v| AuthorizationOperation::new(*v).expect("static operation")),
        [owner.clone()],
    );
    let adapter = Arc::new(Adapter {
        store: state.store.clone(),
        sessions: Arc::clone(&state.session_store),
    });
    for declaration in bindings_metadata() {
        let BindingMetadata {
            operation,
            binding_id: binding,
            method,
            path,
            console,
            ..
        } = *declaration;
        let interface = InterfaceId::new(operation).expect("static interface");
        let identity = InterfaceIdentity::new(
            interface.clone(),
            InterfaceVersion::new("1").expect("static version"),
        );
        let contracts = if console {
            InterfaceContracts::unary(
                contract_identity::<AuthorizeInput>(),
                contract_identity::<AuthorizeOutput>(),
                contract_identity::<TargetError>(),
            )
        } else {
            InterfaceContracts::unary(
                contract_identity::<PublicInput>(),
                contract_identity::<PublicOutput>(),
                contract_identity::<TargetError>(),
            )
        };
        let handler =
            HandlerReference::new(format!("{operation}.handler")).expect("static handler");
        let profile = if console {
            PrincipalProfile::User
        } else {
            PrincipalProfile::Public
        };
        let scope = if console {
            InterfaceScope::Workspace
        } else {
            InterfaceScope::System
        };
        let auth = if console {
            "api-server.console.require-session"
        } else {
            "api-server.public"
        };
        let authorization = if console {
            "api-server.console.compiled-operation"
        } else {
            "api-server.public"
        };
        let plugin = if console {
            "api-server.console-authentication"
        } else {
            "api-server.public-authentication"
        };
        let activation = if console {
            "api-server.console.require-session.activation.v1"
        } else {
            "api-server.public.activation.v1"
        };
        compiler.register_definition(InterfaceDefinition::new(
            identity.clone(),
            contracts.clone(),
            InterfaceAccess::new(
                profile,
                if console {
                    InterfaceAuthenticationPolicy::Authenticated
                } else {
                    InterfaceAuthenticationPolicy::Anonymous
                },
                AuthorizationOperation::new(operation).expect("static operation"),
                scope,
            ),
            InterfaceExecution::new(
                InterfaceExecutionMode::Unary,
                handler.clone(),
                TargetReference::new(format!("control-plane.{operation}")).expect("static target"),
            ),
            InterfaceAuditPolicy::Mutating,
            InterfaceErrorPolicy::TypedTarget,
            InterfaceLifecycle::BootSnapshot,
            owner.clone(),
        ))?;
        compiler.register_authentication_adapter(
            &interface,
            1,
            InterfaceExtensionRegistration::new(
                PluginIdentity::new(plugin).expect("static plugin"),
                InterfaceExtensionTier::BuiltIn,
                InterfaceExtensionPoint::AuthenticationAdapter,
                InterfaceExtensionPermission::Authenticate,
                scope,
                InterfaceExtensionIsolation::TrustedInProcess,
                [],
            )
            .expect("static authentication"),
            ActivatedAuthenticationAdapter::new(
                PluginIdentity::new(plugin).expect("static plugin"),
                InterfaceExtensionTier::BuiltIn,
                AuthenticationAdapterReference::new(auth).expect("static adapter"),
                AuthenticationActivationIdentity::new(activation).expect("static activation"),
                profile,
            ),
        )?;
        let event_binding = ProtocolBinding::new(
            BindingId::new(binding).expect("static binding"),
            identity,
            contracts,
            ProtocolProjection::http(RouteIdentity::new(method, path).expect("static route")),
        );
        if console {
            crate::openapi_interface::contract::register_static_api_operation::<
                AuthorizeInput,
                AuthorizeOutput,
            >(&mut compiler, &event_binding, "graph:external-auth-v1")?;
        } else {
            crate::openapi_interface::contract::register_static_api_operation::<
                PublicInput,
                PublicOutput,
            >(&mut compiler, &event_binding, "graph:external-auth-v1")?;
        }
        compiler.register_binding(
            event_binding,
            InvocationAdapterPlan::new(
                AuthenticationAdapterReference::new(auth).expect("static adapter"),
                AuthorizationAdapterReference::new(authorization).expect("static authorization"),
                None,
            ),
        )?;
        if console {
            compiler.bind_handler::<AuthorizeInput, AuthorizeOutput, TargetError, UserPrincipal>(
                &interface,
                handler,
                adapter.clone(),
            )?;
        } else {
            compiler.bind_handler::<PublicInput, PublicOutput, TargetError, PublicPrincipal>(
                &interface,
                handler,
                adapter.clone(),
            )?;
        }
    }
    compiler.compile()
}

fn contract_identity<T: InterfaceContract>() -> ContractIdentity {
    ContractIdentity::new(T::CONTRACT_ID, T::CONTRACT_VERSION).expect("static contract")
}

fn target_error(error: InterfaceInvocationError) -> ApiError {
    match error {
        InterfaceInvocationError::TargetFailed(error) => error
            .into_source::<TargetError>()
            .map(|error| error.0)
            .unwrap_or_else(transaction::denied),
        InterfaceInvocationError::AuthorizationRejected(error) => error
            .into_source::<ApiError>()
            .unwrap_or_else(transaction::denied),
        _ => transaction::denied(),
    }
}

pub(super) async fn invoke_public(
    state: &Arc<ApiState>,
    binding: &str,
    input: PublicInput,
) -> Result<PublicOutput, ApiError> {
    let boot = state
        .extension_boot_snapshot
        .as_ref()
        .ok_or_else(transaction::denied)?;
    let snapshot = boot
        .interface_registry()
        .ok_or_else(transaction::denied)?
        .snapshot();
    let binding = BindingId::new(binding).expect("static binding");
    let authenticated = boot
        .authenticate_invocation::<_, PublicPrincipal>(
            Arc::clone(&snapshot),
            &binding,
            InterfaceProtocol::Http,
            crate::extension_bus::PublicAuthenticationCredential,
        )
        .await?;
    let outcome = InterfaceInvocationKernel::new(Arc::new(
        super::super::public_residual_interface::PublicResidualAuthorization,
    ))
    .invoke::<PublicInput, PublicOutput, TargetError>(snapshot, authenticated.into_envelope(input))
    .await
    .map_err(|failure| target_error(failure.into_error()))?;
    let _receipt = outcome.receipt().clone().projected();
    Ok(outcome.into_value())
}

pub(super) async fn invoke_authorize(
    state: &Arc<ApiState>,
    headers: axum::http::HeaderMap,
    id: Uuid,
) -> Result<AuthorizeOutput, ApiError> {
    let boot = state
        .extension_boot_snapshot
        .as_ref()
        .ok_or_else(transaction::denied)?;
    let snapshot = boot
        .interface_registry()
        .ok_or_else(transaction::denied)?
        .snapshot();
    let binding = BindingId::new(AUTHORIZE_BINDING).expect("static binding");
    let authenticated = boot
        .authenticate_invocation::<_, UserPrincipal>(
            Arc::clone(&snapshot),
            &binding,
            InterfaceProtocol::Http,
            crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf {
                state: Arc::clone(state),
                headers: headers.clone(),
            },
        )
        .await?;
    let kernel = api_host_kernel::console_invocation::invocation_kernel(
        Arc::clone(&state.console_policy_reader),
        Arc::clone(&state.console_operation_registry),
        state.bootstrap_workspace_id,
    );
    let outcome = kernel
        .invoke::<AuthorizeInput, AuthorizeOutput, TargetError>(
            snapshot,
            authenticated.into_envelope(AuthorizeInput(id, state.clone(), headers)),
        )
        .await
        .map_err(|failure| target_error(failure.into_error()))?;
    let _receipt = outcome.receipt().clone().projected();
    Ok(outcome.into_value())
}

#[path = "event_projection.rs"]
mod event_projection;
