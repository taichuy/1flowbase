use crate::{serve_io, AuthenticationExchangeClient};
use extension_contracts::{
    MultiplexEnvelope, MultiplexHostMessage, MultiplexHostService, MultiplexWorkerMessage,
};
use serde_json::json;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn authentication_exchange_client_receives_only_outcome_or_safe_error() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let (host, worker) = tokio::io::duplex(8192);
            let (worker_read, worker_write) = tokio::io::split(worker);
            let runner = tokio::task::spawn_local(serve_io(
                worker_read,
                worker_write,
                |_, emitter| async move {
                    let client = AuthenticationExchangeClient::new(emitter);
                    let claim=||serde_json::from_value(json!({"subject_type":"account","subject_value":"42","issuer":"fixture","profile":{}})).unwrap();
                    let outcome = client.execute(claim()).await.unwrap(); assert_eq!(outcome.redirect_path,"/");
                    assert!(matches!(client.execute(claim()).await,Err(crate::AuthenticationExchangeClientError::Host(e)) if e.code=="identity_unlinked"));
                    json!({"ok":true})
                },
            ));
            let (host_read, mut host_write) = tokio::io::split(host);
            let mut reader = BufReader::new(host_read);
            let mut line =
                serde_json::to_vec(&MultiplexEnvelope::new(MultiplexHostMessage::Call {
                    call_id: "1".into(),
                    request: json!({}),
                }))
                .unwrap();
            line.push(b'\n');
            host_write.write_all(&line).await.unwrap();
            for index in 0..2 {
                let mut line = String::new();
                reader.read_line(&mut line).await.unwrap();
                let envelope: MultiplexEnvelope<MultiplexWorkerMessage> =
                    serde_json::from_str(&line).unwrap();
                let MultiplexWorkerMessage::Callback {
                    call_id,
                    callback_id,
                    service,
                    request,
                } = envelope.message
                else {
                    panic!("expected callback")
                };
                assert_eq!(service,MultiplexHostService::AuthenticationExchangeV1);
                assert_eq!(request["registration_eligible"],true);
                assert!(request.get("installation_id").is_none());
                let response=if index==0 {json!({"result":{"outcome":"signed_in","redirect_path":"/"}})}else{json!({"error":{"code":"identity_unlinked","redirect_path":"/sign-in?auth_error=identity_unlinked"}})};
                let mut line = serde_json::to_vec(&MultiplexEnvelope::new(
                    MultiplexHostMessage::CallbackResult {
                        call_id,
                        callback_id,
                        response,
                    },
                ))
                .unwrap();
                line.push(b'\n');
                host_write.write_all(&line).await.unwrap();
            }
            let mut line = String::new();
            reader.read_line(&mut line).await.unwrap();
            let envelope: MultiplexEnvelope<MultiplexWorkerMessage> =
                serde_json::from_str(&line).unwrap();
            assert!(matches!(
                envelope.message,
                MultiplexWorkerMessage::Response { .. }
            ));
            host_write.shutdown().await.unwrap();
            runner.await.unwrap().unwrap();
        })
        .await;
}
