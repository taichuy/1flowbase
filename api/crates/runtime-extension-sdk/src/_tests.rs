use std::{collections::BTreeMap, io::Cursor};

use extension_contracts::{
    PluginDataOperation, PluginDataOperationResult, PluginDataRequest, PluginDataResponse,
    PluginDataTarget, RuntimeHostFrame, RUNTIME_HOST_CALL_PROTOCOL_V1,
};

use crate::{PluginDataClient, PluginDataHostSimulator};

fn count_request() -> PluginDataRequest {
    PluginDataRequest {
        idempotency_key: None,
        operations: vec![PluginDataOperation::Count {
            target: PluginDataTarget::OwnedCollection {
                collection_code: "affinity".to_string(),
            },
            filters: vec![],
        }],
    }
}

#[test]
fn pdp_011_sdk_emits_typed_correlated_host_call() {
    let host_result = serde_json::to_string(&RuntimeHostFrame::HostResult {
        protocol: RUNTIME_HOST_CALL_PROTOCOL_V1.to_string(),
        call_id: "sdk-1".to_string(),
        result: Some(PluginDataResponse {
            results: vec![PluginDataOperationResult::Count { count: 2 }],
            replayed: false,
        }),
        error: None,
    })
    .unwrap();
    let mut client = PluginDataClient::new(
        Cursor::new(format!("{host_result}\n")),
        Cursor::new(Vec::new()),
    );
    let response = client.execute(count_request()).unwrap();
    assert_eq!(
        response.results,
        vec![PluginDataOperationResult::Count { count: 2 }]
    );
    let (_, output) = client.into_inner();
    let worker_frame: serde_json::Value = serde_json::from_slice(output.get_ref()).unwrap();
    assert_eq!(worker_frame["frame"], "host_call");
    assert!(worker_frame.get("workspace_id").is_none());
    assert!(worker_frame.get("plugin_id").is_none());
}

#[test]
fn pdp_012_simulator_round_trips_sdk_wire_without_host_internals() {
    let mut simulator = PluginDataHostSimulator::new(|_| {
        Ok(PluginDataResponse {
            results: vec![PluginDataOperationResult::Count { count: 3 }],
            replayed: false,
        })
    });
    let request = serde_json::json!({
        "frame": "host_call",
        "protocol": "runtime_host_call/v1",
        "call_id": "fixture-1",
        "service": "plugin_data/v1",
        "request": count_request(),
    });
    let response = simulator.accept_worker_line(&request.to_string()).unwrap();
    assert!(response.contains("\"call_id\":\"fixture-1\""));
    assert!(response.contains("\"count\":3"));
}

#[test]
fn public_fixture_does_not_require_untyped_maps() {
    let request = count_request();
    assert!(request.operations.len() == 1);
    let _typed_placeholder: BTreeMap<String, extension_contracts::PluginDataValue> =
        BTreeMap::new();
}
#[path = "_tests/managed_hook_tests.rs"]
mod managed_hook_tests;

mod managed_event_tests;
mod notification_tests;

mod multiplex_tests;

mod multiplex_output_tests;

#[path = "_tests/host_services/plugin_credential_client_tests.rs"]
mod plugin_credential_client_tests;

mod multiplex_duplex_tests;

#[path = "_tests/multiplex/retention.rs"]
mod retention;

#[path = "_tests/file_import_client_tests.rs"]
mod file_import_client_tests;

#[path = "_tests/file_read_client_tests.rs"]
mod file_read_client_tests;

#[path = "_tests/exchange_host_services.rs"]
mod exchange_host_services;

#[path = "_tests/multiplex/large_payloads.rs"]
mod large_payloads;

#[test]
fn managed_service_context_reexport_preserves_canonical_contract() {
    let context: extension_contracts::ManagedServiceCallContext =
        crate::ManagedServiceCallContext {
            actor_id: "actor".into(),
            workspace_id: "workspace".into(),
            deadline_unix_ms: 123,
        };
    assert_eq!(
        serde_json::to_value(context).unwrap(),
        serde_json::json!({"actor_id":"actor", "workspace_id":"workspace", "deadline_unix_ms":123})
    );
}

#[path = "_tests/communication_command_tests.rs"]
mod communication_command_tests;

#[path = "_tests/host_services/plugin_ephemeral_client_tests.rs"]
mod plugin_ephemeral_client_tests;

#[path = "_tests/execution_gate_client_tests.rs"]
mod execution_gate_client_tests;

#[path = "_tests/host_services/authentication_exchange_client.rs"]
mod authentication_exchange_client;

#[test]
fn plugin_data_multiplex_requires_exactly_one_outcome_and_complete_batch() {
    use crate::plugin_data::{decode_plugin_data, PluginDataClientError};
    use serde_json::json;
    let result = PluginDataResponse {
        results: vec![PluginDataOperationResult::Count { count: 2 }],
        replayed: true,
    };
    let error = crate::PluginDataError::invalid("bad_target");
    let ok = json!({"result":result});
    assert_eq!(decode_plugin_data(ok.clone(), 1).unwrap(), result);
    assert!(matches!(decode_plugin_data(json!({"error":error}), 1),
        Err(PluginDataClientError::Host(e)) if e == error));
    for (wire, count) in [
        (ok.clone(), 2),
        (ok, 0),
        (json!({}), 1),
        (json!({"error":error, "result":result}), 1),
        (json!({"result":{"results":[null],"replayed":false}}), 1),
    ] {
        assert!(matches!(
            decode_plugin_data(wire, count),
            Err(PluginDataClientError::InvalidResponse)
        ));
    }
}
