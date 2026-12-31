use super::*;
use extension_contracts::{
    protocol_tap::*, ContributionId, ManagedContributionSubject, ManagedInstallationId,
    ManagedWorkspaceId,
};
use serde_json::json;
use std::sync::Mutex;

struct Tap;
impl ProtocolTapPort for Tap {
    fn execute<'a>(
        &'a self,
        binding: &'a ProtocolTapBinding,
        request: &'a ProtocolTapRequest,
    ) -> ProtocolTapFuture<'a> {
        assert_eq!(binding.subject.installation_id().as_str(), "installation");
        let subscription = match request {
            ProtocolTapRequest::SetSubscription { subscription } => subscription.clone(),
            ProtocolTapRequest::GetSubscription {} => None,
        };
        Box::pin(async move {
            Ok(ProtocolTapResponse {
                subscription,
                targets: vec!["GET /".into()],
            })
        })
    }
}

#[tokio::test]
async fn tap_requires_managed_binding_and_separate_payload_permission() {
    let mut ctx = super::credential_tests::context(Arc::new(super::credential_tests::Credentials(
        Mutex::new(vec![]),
    )));
    let service = MultiplexHostService::ProtocolTapV1;
    let get = json!({"operation":TELEMETRY_GET_SUBSCRIPTION});
    assert_eq!(
        execute_callback(service.clone(), get.clone(), Some(ctx.clone())).await["error"]["code"],
        "protocol_tap_not_granted"
    );
    ctx.protocol_tap = Some((
        ProtocolTapBinding {
            subject: ManagedContributionSubject::new(
                ManagedInstallationId::new("installation").unwrap(),
                ManagedWorkspaceId::new("system").unwrap(),
                ContributionId::new("tap").unwrap(),
            ),
            publisher_namespace: "publisher".into(),
            plugin_code: "logger".into(),
            plugin_version: "1".into(),
            can_capture_payload: false,
            deadline_unix_ms: i64::MAX,
        },
        Arc::new(Tap),
    ));
    assert_eq!(
        execute_callback(service.clone(), get, Some(ctx.clone())).await["result"],
        json!({"subscription":null,"targets":["GET /"]})
    );
    let mut set = json!({"operation":TELEMETRY_SET_SUBSCRIPTION,"subscription":{"protocols":["http"],"mode":"all","route_keys":[],"capture_payload":true,"exclude_self":true}});
    assert_eq!(
        execute_callback(service.clone(), set.clone(), Some(ctx.clone())).await["error"]["code"],
        "protocol_tap_permission_denied"
    );
    set["subscription"]["capture_payload"] = json!(false);
    assert_eq!(
        execute_callback(service.clone(), set.clone(), Some(ctx.clone())).await["result"]
            ["subscription"],
        set["subscription"]
    );
    set["installation_id"] = json!("forged");
    assert_eq!(
        execute_callback(service, set, Some(ctx)).await["error"]["code"],
        "protocol_tap_request_invalid"
    );
}
