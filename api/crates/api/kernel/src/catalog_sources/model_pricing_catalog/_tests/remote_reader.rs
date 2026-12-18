use super::*;
use std::sync::{
    atomic::{AtomicUsize, Ordering},
    Arc,
};

#[tokio::test]
async fn transient_documents_retry_but_permanent_failures_stop() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    for (status, attempts) in [(503, 3), (408, 3), (404, 1), (429, 4)] {
        let hits = Arc::new(AtomicUsize::new(0));
        let count = hits.clone();
        let router = axum::Router::new().route(
            "/",
            axum::routing::get(move || {
                let n = count.fetch_add(1, Ordering::SeqCst);
                async move {
                    axum::http::StatusCode::from_u16(if n == 2 && status != 429 {
                        200
                    } else {
                        status
                    })
                    .unwrap()
                }
            }),
        );
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let events = Arc::new(std::sync::Mutex::new(Vec::new()));
        let target = events.clone();
        let result = observe_pricing_downloads(
            move |event| target.lock().unwrap().push(event),
            fetch_document(
                &reqwest::Client::builder().no_proxy().build().unwrap(),
                &url,
                100,
            ),
        )
        .await;
        let delays = events
            .lock()
            .unwrap()
            .iter()
            .filter_map(|e| e.retry_after_ms)
            .collect::<Vec<_>>();
        assert_eq!(delays, &[1000, 2000, 4000][..attempts - 1]);
        server.abort();
        assert_eq!(hits.load(Ordering::SeqCst), attempts);
        assert_eq!(result.is_ok(), matches!(status, 503 | 408));
    }
}

#[test]
fn native_scope_is_exact_and_keeps_zero() {
    assert!(native_target("alibaba", Some("Qwen3")));
    assert!(!native_target("alibaba", Some("glm-5")));
    assert!(!native_target("tencent", Some("deepseek-v4")));
    assert!(!native_target("openai", Some("ft:gpt")));
    assert!(native_target("zero", Some("any")));
    assert!(!native_target("zero", Some("other")));
    for code in [
        "zero",
        "OpenAI",
        "google",
        "deepseek",
        "zai",
        "anthropic",
        "kimi",
    ] {
        assert!(native_target(code, None));
    }
    for code in [
        "302ai",
        "openrouter",
        "google-vertex-anthropic",
        "azure_ai",
        "openai_compatible",
    ] {
        assert!(!native_target(code, None));
    }
}

#[tokio::test]
async fn native_plan_skips_unrelated_shards_installed_pages_and_mixed_resellers() {
    let _ = rustls::crypto::ring::default_provider().install_default();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    let schema = "1flowbase.model-pricing-search/v2";
    let entries = [(1, "openai"), (2, "302ai"), (2, "google")].map(|(page, provider)| {
        serde_json::json!({
            "id":Uuid::now_v7(), "provider_code":provider,"upstream_model_id":"model",
            "catalog_page":{"page":page,"checksum":"digest","locator":"unused"}
        })
    });
    let bytes = serde_json::to_vec(
        &serde_json::json!({"schema_version":schema,"catalog_version":"version","entries":entries}),
    )
    .unwrap();
    let checksum = format!("sha256:{:x}", base16ct::HexDisplay(&Sha256::digest(&bytes)));
    let router = axum::Router::new().route("/", axum::routing::get(move || async move { bytes }));
    let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
    let index=serde_json::from_value(serde_json::json!({
        "schema_version":"1flowbase.model-pricing-index/v2","currency_code":"USD","catalog_version":"version","total_rules":4,
        "pages":([1,2,3].map(|page|serde_json::json!({"page":page,"rule_count":if page==2 {2} else {1},"checksum":"digest","locator":"unused"}))),
        "search_shards":[{"schema_version":schema,"entry_count":3,"checksum":checksum,"locator":url,"provider_codes":["openai","302ai","google"],"pages":[1,2]},
        {"schema_version":schema,"entry_count":1,"checksum":"unused","locator":"unreachable","provider_codes":["openrouter"],"pages":[3]}]
    })).unwrap();
    let reader = RemotePricingCatalogReader {
        client: reqwest::Client::builder().no_proxy().build().unwrap(),
        index_url: COMMUNITY_INDEX.into(),
        index,
    };
    assert_eq!(reader.count(None, None).await.unwrap(), 2);
    assert_eq!(reader.count(Some("302ai"), None).await.unwrap(), 0);
    let installed = HashSet::from([("openai".into(), "model".into())]);
    let (pages, unchanged) = reader.sync_pages(&installed).await.unwrap();
    assert_eq!(unchanged, 1);
    assert_eq!(pages.len(), 1);
    assert_eq!(pages[0].number, 2);
    let selected = pages[0].entries.as_ref().unwrap();
    assert_eq!(selected.len(), 1);
    assert_eq!(selected[0].provider_code, "google");
    server.abort();
}

#[test]
fn server_cooldowns_accept_seconds_and_http_date() {
    assert_eq!(retry_after("5"), Some(5));
    assert_eq!(retry_after("Wed, 21 Oct 2015 07:28:00 GMT"), Some(0));
    assert_eq!(retry_after("-5"), None);
}
