use super::*;
use crate::host::network::network_egress_client::static_proxy_execution_scope_for_test_support;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

#[tokio::test]
async fn artifact_proxy_lease_retries_transient_status_and_maps_terminal_status() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let proxy = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        for (status, body) in [
            ("503 Service Unavailable", ""),
            ("200 OK", "artifact"),
            ("404 Not Found", ""),
        ] {
            let (socket, _) = listener.accept().await.unwrap();
            let mut socket = BufReader::new(socket);
            let mut request = String::new();
            while !request.ends_with("\r\n\r\n") {
                assert_ne!(socket.read_line(&mut request).await.unwrap(), 0);
            }
            assert!(request.starts_with("GET http://artifact.invalid/file HTTP/1.1\r\n"));
            let response = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(response.as_bytes()).await.unwrap();
        }
        // Keep accepting until the test ends so an unexpected retry cannot hide behind EOF.
        let _ = listener.accept().await;
        panic!("terminal status must not be retried");
    });
    let lease = || {
        static_proxy_execution_scope_for_test_support(
            domain::StaticProxyProtocol::Http,
            serde_json::json!({"host": "127.0.0.1", "port": proxy.port()}),
        )
        .unwrap()
        .unwrap()
    };
    let service = ApiOfficialExtensionCatalogSource::new(BTreeMap::new());
    let url = "http://artifact.invalid/file";
    let result = async {
        let bytes = service
            .download_artifact_with_lease(url, lease(), 64)
            .await?;
        assert_eq!(bytes, b"artifact");
        service.download_artifact_with_lease(url, lease(), 64).await
    }
    .await;
    server.abort();
    assert!(server.await.unwrap_err().is_cancelled());
    let error = result
        .unwrap_err()
        .downcast::<OfficialExtensionArtifactError>()
        .unwrap();
    assert_eq!(error.api_code(), "extension_artifact_not_published");
}
