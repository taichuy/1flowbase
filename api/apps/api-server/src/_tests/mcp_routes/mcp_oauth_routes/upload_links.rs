use super::*;
use control_plane::mcp_oauth::{
    public_resource_url, AuthorizationRequest, McpOAuthService, TokenRequest,
};

async fn access_for(state: &ApiState, client: &str, key: &str, origin: &str) -> String {
    let service = McpOAuthService::new(state.store.clone(), origin.into());
    let service = service.with_explicit_origin();
    let resource = public_resource_url(origin, "taichuy").unwrap();
    let id = service
        .begin(
            AuthorizationRequest {
                client_id: client.into(),
                redirect_uri: CALLBACK.into(),
                response_type: "code".into(),
                code_challenge: URL_SAFE_NO_PAD.encode(Sha256::digest(VERIFIER.as_bytes())),
                code_challenge_method: "S256".into(),
                state: "test".into(),
                resource,
                scope: None,
            },
            "browser",
        )
        .await
        .unwrap();
    let verified = service.verify(&id, "browser", key).await.unwrap();
    let redirect = service
        .decision(&id, "browser", Some(&verified.approval_token), true)
        .await
        .unwrap();
    let code = url::Url::parse(&redirect)
        .unwrap()
        .query_pairs()
        .find(|(k, _)| k == "code")
        .unwrap()
        .1
        .into_owned();
    service
        .token(TokenRequest {
            grant_type: "authorization_code".into(),
            client_id: client.into(),
            code: Some(code),
            redirect_uri: Some(CALLBACK.into()),
            code_verifier: Some(VERIFIER.into()),
            refresh_token: None,
            resource: None,
        })
        .await
        .unwrap()
        .access_token
}

#[tokio::test]
async fn upload_links_require_explicit_origin() {
    let (state, app, key, client) = setup().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    crate::_tests::mcp_protocol_routes::create_interface_tool_and_binding(
        &app,
        &cookie,
        &csrf,
        "upload_ticket",
        "files.upload_links.create",
        json!({}),
    )
    .await;
    let public = "https://public.example:8443";
    let access = access_for(&state, &client, &key, public).await;
    assert!(access.starts_with("mcp_at_"));
    for (host, query, expected, credentials) in [
        ("flow.example.com", "", None, &[&key][..]),
        (
            "127.0.0.1:7800",
            "?origin=http%3A%2F%2F192.168.1.50%3A8000",
            Some("http://192.168.1.50:8000"),
            &[&key][..],
        ),
        (
            "127.0.0.1:8000",
            "?origin=https%3A%2F%2Fpublic.example%3A8443",
            Some(public),
            &[&key, &access][..],
        ),
    ] {
        for credential in credentials {
            for (name, arguments) in [
                ("mcp_list", json!({"path":"/runtime","depth":1})),
                ("mcp_get", json!({"tool_id":"upload_ticket"})),
                (
                    "mcp_call",
                    json!({"tool_id":"upload_ticket","arguments":{"body":{"expires_in_seconds":60}}}),
                ),
            ] {
                let mut req = Request::post(format!("/api/mcp/taichuy{query}"))
                    .header("host", host)
                    .header("authorization", format!("Bearer {credential}"))
                    .header("content-type", "application/json")
                    .header("mcp-protocol-version", "2025-11-25");
                if query.is_empty() {
                    req = req.header("x-forwarded-proto", "https");
                }
                let rpc = json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}});
                let res = app
                    .clone()
                    .oneshot(req.body(Body::from(rpc.to_string())).unwrap())
                    .await
                    .unwrap();
                assert_eq!(res.status(), StatusCode::OK, "{host} {name}");
                let payload = json_response(res).await;
                if name == "mcp_call" && expected.is_none() {
                    let error = &payload["error"];
                    let data = &error["data"];
                    assert_eq!(data["http_status"], 400, "{payload}");
                    assert_eq!(data["target_code"], "upload_origin_required");
                    assert_eq!(data["target_details"]["required_query_parameter"], "origin");
                    assert!(error["message"].as_str().unwrap().contains("?origin="));
                    assert_eq!(data["reason"], error["message"]);
                    continue;
                }
                assert_eq!(payload["result"]["isError"], false, "{payload}");
                let data = &payload["result"]["structuredContent"];
                if name == "mcp_call" {
                    let path = data["upload_path"].as_str().expect("upload path");
                    assert!(path.starts_with("/api/public/files/upload?token="));
                    assert_eq!(data["upload_url"], format!("{}{path}", expected.unwrap()));
                } else {
                    assert!(data.to_string().contains("upload_ticket"), "{data}");
                }
            }
        }
    }
}
