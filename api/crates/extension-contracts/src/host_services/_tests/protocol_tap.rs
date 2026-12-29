use super::*;
use serde_json::json;
#[test]
fn subscription_is_closed_and_cannot_assert_identity_or_payload_grants() {
    let mut value = json!({"protocols":["mcp"],"mode":"allowlist","route_keys":["MCP tools/list"],"capture_payload":true,"exclude_self":true});
    let sub: ProtocolTapSubscription = serde_json::from_value(value.clone()).unwrap();
    assert!(sub.authorize(&[]).is_err());
    assert!(sub.authorize(&[PROTOCOL_TAP_READ]).is_err());
    assert!(sub
        .authorize(&[PROTOCOL_TAP_READ, PROTOCOL_TAP_PAYLOAD])
        .is_ok());
    for (name, data) in [
        ("installation_id", json!("self")),
        ("source_ids", json!([])),
        ("protocols", json!(["smtp"])),
        ("mode", json!("unknown")),
    ] {
        let mut invalid = value.clone();
        invalid[name] = data;
        assert!(serde_json::from_value::<ProtocolTapSubscription>(invalid).is_err());
    }
    value["capture_payload"] = json!(false);
    let basic: ProtocolTapSubscription = serde_json::from_value(value).unwrap();
    assert!(basic.authorize(&[PROTOCOL_TAP_READ]).is_ok());
}
