use super::*;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
#[tokio::test]
async fn exchange_host_services_network_preserves_redirect_status_and_body() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (socket, _) = listener.accept().await.unwrap();
        let mut socket = BufReader::new(socket);
        let mut request = String::new();
        while !request.ends_with("\r\n\r\n") {
            assert_ne!(
                socket.read_line(&mut request).await.unwrap(),
                0,
                "HTTP request ended before its complete headers"
            );
        }
        assert!(request.starts_with("GET / HTTP/1.1\r\n"));
        socket.write_all(b"HTTP/1.1 307 Temporary Redirect\r\nLocation: http://127.0.0.1:1/should-not-follow\r\nContent-Length: 5\r\nConnection: close\r\n\r\nretry").await.unwrap();
    });
    let scope = NetworkEgressHttpClientResolver::direct_for_tests()
        .resolve_managed_plugin_request(
            Uuid::now_v7(),
            Uuid::now_v7(),
            &ManagedPluginTransport::default(),
        )
        .await
        .unwrap();
    let result: anyhow::Result<_> = async {
        let response = scope
            .http_client()
            .get(format!("http://{address}/"))
            .send()
            .await?;
        assert_eq!(response.status().as_u16(), 307);
        assert_eq!(response.text().await?, "retry");
        Ok(())
    }
    .await;
    scope.finish(result).await.unwrap();
    server.await.unwrap();
}

#[tokio::test]
async fn direct_plugin_reuses_transport_only_within_the_same_scope() {
    use axum::{extract::ConnectInfo, routing::get, Router};
    use std::net::SocketAddr;
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let app = Router::new().route(
        "/",
        get(|ConnectInfo(peer): ConnectInfo<SocketAddr>| async move { peer.to_string() }),
    );
    let server = tokio::spawn(async move {
        axum::serve(
            listener,
            app.into_make_service_with_connect_info::<SocketAddr>(),
        )
        .await
        .unwrap();
    });
    let resolver = NetworkEgressHttpClientResolver::direct_for_tests();
    let transport = ManagedPluginTransport::default();
    let peer = async |workspace, installation| {
        let scope = resolver
            .resolve_managed_plugin_request(workspace, installation, &transport)
            .await
            .unwrap();
        let response = scope
            .http_client()
            .get(format!("http://{address}/"))
            .send()
            .await
            .unwrap();
        scope
            .finish::<_, anyhow::Error>(Ok(response.text().await.unwrap()))
            .await
            .unwrap()
    };
    let workspace = Uuid::now_v7();
    let installation = Uuid::now_v7();
    let first = peer(workspace, installation).await;
    assert_eq!(first, peer(workspace, installation).await);
    let other = Uuid::now_v7();
    let second = peer(workspace, other).await;
    assert_ne!(first, second);
    assert_ne!(second, peer(Uuid::now_v7(), other).await);
    server.abort();
}
