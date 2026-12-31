use super::*;
use crate::{serve_io, MultiplexEnvelope, MultiplexHostMessage, MultiplexWorkerMessage};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn protocol_tap_client_correlates_typed_callbacks() {
    tokio::task::LocalSet::new().run_until(exchange()).await;
}

async fn send(write: &mut (impl AsyncWriteExt + Unpin), message: MultiplexHostMessage) {
    let mut bytes = serde_json::to_vec(&MultiplexEnvelope::new(message)).unwrap();
    bytes.push(b'\n');
    write.write_all(&bytes).await.unwrap();
}

async fn exchange() {
    let (host, worker) = tokio::io::duplex(8192);
    let (read, write) = tokio::io::split(worker);
    let runner = tokio::task::spawn_local(serve_io(read, write, |_, emitter| async move {
        let client = ProtocolTapClient::new(emitter);
        assert_eq!(
            client.get_subscription().await.unwrap().targets,
            vec!["GET /"]
        );
        assert!(client
            .set_subscription(None)
            .await
            .unwrap()
            .subscription
            .is_none());
        assert!(matches!(
            client.get_subscription().await,
            Err(ProtocolTapClientError::InvalidResponse)
        ));
        json!({"ok":true})
    }));
    let (read, mut write) = tokio::io::split(host);
    let mut lines = BufReader::new(read).lines();
    send(
        &mut write,
        MultiplexHostMessage::Call {
            call_id: "1".into(),
            request: json!({}),
        },
    )
    .await;
    let result = json!({"subscription":null,"targets":["GET /"]});
    let bindings = [
        (
            json!({"operation":"telemetry.get_subscription"}),
            result.clone(),
        ),
        (
            json!({"operation":"telemetry.set_subscription","subscription":null}),
            result,
        ),
        (
            json!({"operation":"telemetry.get_subscription"}),
            json!({"targets":[]}),
        ),
    ];
    for (index, (operation, result)) in bindings.into_iter().enumerate() {
        let envelope: MultiplexEnvelope<MultiplexWorkerMessage> =
            serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        let MultiplexWorkerMessage::Callback {
            call_id,
            callback_id,
            service,
            request,
        } = envelope.message
        else {
            panic!("expected host callback")
        };
        assert_eq!(call_id, "1");
        assert_eq!(callback_id, (index + 1).to_string());
        assert_eq!(service, MultiplexHostService::ProtocolTapV1);
        assert_eq!(request, operation);
        send(
            &mut write,
            MultiplexHostMessage::CallbackResult {
                call_id,
                callback_id,
                response: json!({"result":result}),
            },
        )
        .await;
    }
    let response: MultiplexEnvelope<MultiplexWorkerMessage> =
        serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
    assert!(matches!(
        response.message,
        MultiplexWorkerMessage::Response { .. }
    ));
    write.shutdown().await.unwrap();
    runner.await.unwrap().unwrap();
}
