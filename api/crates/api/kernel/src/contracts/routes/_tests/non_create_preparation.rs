use super::*;
use crate::openapi_interface::contract::{ApiInput, ApiOperationContext, ApiOutput};
use serde_json::{json, Value};

struct ValueContract;
impl InterfaceContract for ValueContract {
    const CONTRACT_ID: &'static str = "non-create-preparation-fixture";
    const CONTRACT_VERSION: &'static str = "1";
}
impl ApiInput for ValueContract {
    fn project_document_input(&self, _: &ApiOperationContext) -> Result<Value, Arc<str>> {
        Ok(json!({}))
    }
}
impl ApiOutput for ValueContract {
    fn project_document_output(&self, _: &ApiOperationContext) -> Result<Value, Arc<str>> {
        Ok(json!({}))
    }
}
struct Identity;
impl ConsoleInterfacePort<ValueContract, ValueContract> for Identity {
    fn execute<'a>(
        &'a self,
        _: &'a UserPrincipal,
        input: ValueContract,
    ) -> ConsoleInterfaceFuture<'a, ValueContract> {
        Box::pin(async move { Ok(input) })
    }
}
#[test]
fn application_and_model_creation_compile_as_regular_console_bindings() {
    let binding = BindingId::new("http.non-create.fixture.v1").unwrap();
    for operation in ["applications.list", "model_definitions.create"] {
        let registry = compile_registry(
            "api-server.non-create-fixture",
            "api-server.non-create-fixture.graph.v1",
            &[ConsoleInterfaceDeclaration {
                interface_id: operation,
                binding_id: binding.as_str(),
                method: "POST",
                path: "/api/console/fixture",
                mutating: true,
            }],
            Arc::new(Identity),
        )
        .unwrap();
        assert_eq!(
            registry
                .plan(&binding)
                .unwrap()
                .definition()
                .interface_id()
                .as_str(),
            operation
        );
    }
}

#[test]
fn established_principal_producer_envelope_preserves_session_and_has_independent_controls() {
    let binding = BindingId::new("http.non-create.fixture.v1").unwrap();
    let registry = compile_registry(
        "api-server.non-create-fixture",
        "api-server.non-create-fixture.graph.v1",
        &[ConsoleInterfaceDeclaration {
            interface_id: "applications.list",
            binding_id: binding.as_str(),
            method: "POST",
            path: "/api/console/fixture",
            mutating: true,
        }],
        Arc::new(Identity),
    )
    .unwrap();
    let actor =
        domain::ActorContext::scoped(uuid::Uuid::now_v7(), uuid::Uuid::now_v7(), "member", []);
    let principal = UserPrincipal::with_authenticated_session(
        actor.clone(),
        interface_runtime::AuthenticatedSessionIdentity::new("live-owner-session").unwrap(),
    );
    let browser = established_principal_envelope(
        &registry,
        binding.clone(),
        principal.clone(),
        ValueContract,
    )
    .unwrap();
    browser.controls().cancellation().cancel();
    let producer =
        established_principal_envelope(&registry, binding.clone(), principal, ValueContract)
            .unwrap();
    assert_eq!(producer.principal().actor().user_id, actor.user_id);
    assert_eq!(
        producer.principal().actor().current_workspace_id,
        actor.current_workspace_id
    );
    assert_eq!(
        producer.principal().credential_kind(),
        interface_runtime::UserCredentialKind::CookieSession
    );
    assert_eq!(
        producer
            .principal()
            .authenticated_session()
            .unwrap()
            .expose_to_trusted_handler(),
        "live-owner-session"
    );
    assert_eq!(producer.binding_id(), &binding);
    assert_eq!(producer.protocol(), InterfaceProtocol::Http);
    let activated = registry.authentication(&binding).unwrap();
    assert_eq!(producer.authentication_adapter(), activated.adapter());
    assert_eq!(producer.authentication_activation(), activated.activation());
    assert_ne!(
        producer.lineage().invocation_id(),
        browser.lineage().invocation_id()
    );
    assert!(producer.lineage().parent_invocation_id().is_none());
    assert!(!producer.controls().cancellation().is_cancelled());
    assert!(producer.controls().deadline().is_none());
    assert!(established_principal_envelope(
        &registry,
        BindingId::new("http.missing.fixture.v1").unwrap(),
        producer.principal().clone(),
        ValueContract,
    )
    .is_err());
}
