use super::*;
#[tokio::test]
async fn instance_gateway_uses_public_credential_factory_for_both_methods() {
    let (state, _) = crate::_tests::support::test_api_state_with_database_url().await;
    let _app = crate::app_with_state(state.clone());
    let boot = state.extension_boot_snapshot.as_ref().unwrap();
    let registry = boot.interface_registry().unwrap().snapshot();
    for binding in [interface::GET_BINDING, interface::POST_BINDING] {
        let binding = interface_runtime::BindingId::new(binding).unwrap();
        let activation = registry.authentication(&binding).unwrap();
        assert_eq!(activation.adapter().as_str(), "api-server.public");
    }
}
