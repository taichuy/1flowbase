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
        ("source_ids", json!([1])),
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

#[test]
fn only_explicit_null_unsubscribes_and_ingest_is_host_only() {
    let clear = json!({"operation":TELEMETRY_SET_SUBSCRIPTION,"subscription":null});
    let get = json!({"operation":TELEMETRY_GET_SUBSCRIPTION});
    for input in [clear, get] {
        let req: ProtocolTapRequest = serde_json::from_value(input.clone()).unwrap();
        assert_eq!(serde_json::to_value(req).unwrap(), input);
    }
    for invalid in [
        json!({"operation":TELEMETRY_SET_SUBSCRIPTION}),
        json!({"operation":TELEMETRY_GET_SUBSCRIPTION,"workspace_id":"x"}),
        json!({"operation":TELEMETRY_INGEST_BATCH,"spans":[],"dropped_total":0}),
    ] {
        assert!(serde_json::from_value::<ProtocolTapRequest>(invalid).is_err());
    }
    assert!(serde_json::from_value::<ProtocolTapResponse>(json!({"targets":[]})).is_err());
    let batch = ProtocolTapIngestBatch {
        spans: vec![json!({"status":200})],
        dropped_total: u64::MAX,
    };
    assert_eq!(
        serde_json::to_value(batch).unwrap(),
        json!({"spans":[{"status":200}],"dropped_total":u64::MAX})
    );
}
