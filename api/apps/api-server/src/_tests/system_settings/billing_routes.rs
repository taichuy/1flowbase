#[path = "billing_routes/pagination.rs"]
mod pagination;

use crate::_tests::support::{
    create_member, login_and_capture_cookie, test_app_with_model_pricing_catalog_url,
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
    routing::get,
    Json, Router,
};
use rust_decimal::Decimal;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::str::FromStr;
use tower::ServiceExt;

async fn response_json(response: axum::response::Response) -> Value {
    serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap()
}

fn fixture_source(url: &str) -> crate::model_pricing_catalog::PricingCatalogSource {
    crate::model_pricing_catalog::PricingCatalogSource {
        index_url: url.to_owned(),
        native_only: false,
    }
}

fn fixture_http_client() -> reqwest::Client {
    crate::network_egress_client::ensure_rustls_ring_provider();
    reqwest::Client::new()
}

async fn read_fixture_page(
    client: &reqwest::Client,
    url: &str,
) -> Result<Vec<crate::routes::billing::PricingRuleBody>, crate::error_response::ApiError> {
    crate::model_pricing_catalog::RemotePricingCatalogReader::open(client, &fixture_source(url))
        .await?
        .read_page(1)
        .await
}

async fn remote_model_pricing_fixture() -> (String, tokio::task::JoinHandle<()>) {
    let page = json!({
        "schema_version": "1flowbase.model-pricing-page/v2",
        "catalog_version": "2026-08-18.1",
        "currency_code": "USD",
        "page": 1,
        "rules": [{
            "id": "10000000-0000-4000-8000-000000000001",
            "provider_code": "zero",
            "upstream_model_id": "any",
            "input_token_unit_size": 1000000,
            "input_token_unit_price": "0",
            "output_token_unit_size": 1000000,
            "output_token_unit_price": "0",
            "cache_hit_token_unit_size": 1000000,
            "cache_hit_token_unit_price": "0",
            "cache_write_token_unit_size": 1000000,
            "cache_write_token_unit_price": "0",
            "currency_code": "USD",
            "effective_from": "2026-08-17T00:00:00Z",
            "effective_to": null,
            "timezone": "UTC",
            "weekday_mask": 127,
            "local_time_start": null,
            "local_time_end": null,
            "priority": 0,
            "enabled": true,
            "rules": [],
            "source_kind": "official",
            "source_catalog_id": "10000000-0000-4000-8000-000000000001",
            "source_version": "2026-08-18.1",
            "source_checksum": "sha256:fixture",
            "extensions": {}
        }]
    });
    let page_checksum = format!(
        "sha256:{:x}",
        base16ct::HexDisplay(&Sha256::digest(serde_json::to_vec(&page).unwrap()))
    );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base_url = format!("http://{}", listener.local_addr().unwrap());
    let page_url = format!("{base_url}/model-pricing/catalog/v1/pages/1.json");
    let search = json!({
        "schema_version": "1flowbase.model-pricing-search/v2",
        "catalog_version": "2026-08-18.1",
        "entries": [{"id":"10000000-0000-4000-8000-000000000001", "provider_code":"zero", "upstream_model_id":"any", "catalog_page":{"page":1,"checksum":page_checksum,"locator":page_url}}]
    });
    let search_checksum = format!(
        "sha256:{:x}",
        base16ct::HexDisplay(&Sha256::digest(serde_json::to_vec(&search).unwrap()))
    );
    let index = json!({
        "schema_version": "1flowbase.model-pricing-index/v2",
        "catalog_version": "2026-08-18.1",
        "currency_code": "USD",
        "total_rules": 1,
        "search_index": {"schema_version":"1flowbase.model-pricing-search/v2", "entry_count":1,"checksum":search_checksum,"locator":format!("{base_url}/model-pricing/catalog/v1/search-index.json")},
        "pages": [{
            "page": 1,
            "rule_count": 1,
            "checksum": page_checksum,
            "locator": page_url
        }]
    });
    let app = Router::new()
        .route(
            "/model-pricing/catalog/v1/search-index.json",
            get(move || {
                let search = search.clone();
                async move { Json(search) }
            }),
        )
        .route(
            "/model-pricing/catalog/v1/index.json",
            get({
                let index = index.clone();
                move || {
                    let index = index.clone();
                    async move { Json(index) }
                }
            }),
        )
        .route(
            "/model-pricing/catalog/v1/pages/1.json",
            get(move || {
                let page = page.clone();
                async move { Json(page) }
            }),
        );
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (
        format!("{base_url}/model-pricing/catalog/v1/index.json"),
        server,
    )
}

#[tokio::test]
async fn billing_routes_validate_pricing_and_manage_workspace_credit_ledger() {
    let (catalog_index_url, catalog_server) = remote_model_pricing_fixture().await;
    let app = test_app_with_model_pricing_catalog_url(catalog_index_url).await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let member_id = create_member(&app, &cookie, &csrf, "billing-route-user", "temp-pass").await;

    let catalog = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-catalog?provider_code=zer&upstream_model_id=an&page=1&page_size=1")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(catalog.status(), StatusCode::OK);
    let catalog_payload = response_json(catalog).await;
    assert_eq!(
        catalog_payload["data"]["items"].as_array().unwrap().len(),
        1
    );
    assert_eq!(catalog_payload["data"]["total_count"], 1);
    assert_eq!(catalog_payload["data"]["page"], 1);
    assert_eq!(catalog_payload["data"]["page_size"], 1);
    assert_eq!(catalog_payload["data"]["items"][0]["provider_code"], "zero");
    assert_eq!(
        catalog_payload["data"]["items"][0]["upstream_model_id"],
        "any"
    );

    let install_catalog = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/billing/pricing-catalog/import")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "catalog_ids": ["10000000-0000-4000-8000-000000000001"]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(install_catalog.status(), StatusCode::OK);
    let install_payload = response_json(install_catalog).await;
    assert_eq!(install_payload["data"]["inserted"], 0);
    assert_eq!(install_payload["data"]["skipped"], 1);
    assert_eq!(install_payload["data"]["updated"], 0);
    assert_eq!(install_payload["data"]["deleted"], 0);

    let create_rule = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/billing/pricing-rules")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "provider_code":"fixture-provider",
                        "upstream_model_id":"fixture-model",
                        "input_token_unit_size":1000000,
                        "input_token_unit_price":"1.25",
                        "output_token_unit_size":1000000,
                        "output_token_unit_price":"5",
                        "cache_hit_token_unit_size":1000000,
                        "cache_hit_token_unit_price":"0.25",
                        "cache_write_token_unit_size":1000000,
                        "cache_write_token_unit_price":"1.5",
                        "currency_code":"USD",
                        "effective_from":"2026-01-01T00:00:00Z",
                        "effective_to":null,
                        "timezone":"UTC",
                        "weekday_mask":127,
                        "local_time_start":null,
                        "local_time_end":null,
                        "priority":0,
                        "enabled":true,
                        "rules":[{
                            "when":{"input_tokens":{"operator":"gte","value":200000}},
                            "overrides":{"input_token_unit_price":"2.5", "output_token_unit_price":"10", "cache_hit_token_unit_price":"0.5"}
                        }],
                        "source_kind":"manual",
                        "extensions":{}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_rule.status(), StatusCode::OK);
    let rule_payload = response_json(create_rule).await;
    assert_eq!(rule_payload["data"]["currency_code"], "USD");
    assert_eq!(
        rule_payload["data"]["rules"][0]["when"]["input_tokens"]["value"],
        200000
    );
    assert_eq!(
        rule_payload["data"]["cache_write_token_unit_price"]
            .as_str()
            .unwrap()
            .parse::<Decimal>()
            .unwrap(),
        Decimal::from_str("1.5").unwrap()
    );
    assert!(rule_payload["data"].get("rating_policy").is_none());
    assert_eq!(
        Decimal::from_str(
            rule_payload["data"]["input_token_unit_price"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        Decimal::from_str("1.25").unwrap()
    );

    // AC4: malformed rules are client errors and cannot create any record.
    for (index, invalid_rules) in [
        json!({}),
        json!([{"when":{},"overrides":{"input_token_unit_price":"2"}}]),
    ]
    .into_iter()
    .enumerate()
    {
        let mut input = rule_payload["data"].clone();
        let fields = input.as_object_mut().unwrap();
        for key in ["id", "created_by", "created_at", "updated_at"] {
            fields.remove(key);
        }
        input["upstream_model_id"] = json!(format!("invalid-model-{index}"));
        input["rules"] = invalid_rules;
        let rejected = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/console/settings/billing/pricing-rules")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .header("content-type", "application/json")
                    .body(Body::from(input.to_string()))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(rejected.status(), StatusCode::BAD_REQUEST);
        assert_eq!(
            response_json(rejected).await["code"],
            "pricing_rule_invalid"
        );
    }

    // AC-005: pricing rules expose the same server-owned page contract used by
    // the shared settings data table instead of returning an uncounted array.
    let rules = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(
                    "/api/console/settings/billing/pricing-rules?provider_code=fixture-provider&page=1&page_size=20&enabled=true&source_kind=manual",
                )
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rules.status(), StatusCode::OK);
    let rules_payload = response_json(rules).await;
    assert_eq!(rules_payload["data"]["total_count"], 1);
    assert_eq!(rules_payload["data"]["page"], 1);
    assert_eq!(rules_payload["data"]["page_size"], 20);
    assert_eq!(
        rules_payload["data"]["items"][0]["upstream_model_id"],
        "fixture-model"
    );

    let accounts = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/credit-accounts")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(accounts.status(), StatusCode::OK);
    let accounts_payload = response_json(accounts).await;
    let member_account = accounts_payload["data"]
        .as_array()
        .unwrap()
        .iter()
        .find(|account| account["user_id"] == member_id)
        .unwrap();
    assert_eq!(member_account["charge_enabled"], true);
    assert_eq!(member_account["available_balance"], "0.000000000000000000");

    let grant = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/billing/credits/{member_id}/grant"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "amount":"5.50",
                        "reason":"route_fixture",
                        "source_type":"test",
                        "source_id":"billing-route",
                        "idempotency_key":"billing-route:grant"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(grant.status(), StatusCode::OK);
    let grant_payload = response_json(grant).await;
    assert_eq!(
        grant_payload["data"]["balance_after"],
        "5.500000000000000000"
    );

    let ledger = app
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/console/settings/billing/credit-ledger?user_id={member_id}"
                ))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(ledger.status(), StatusCode::OK);
    let ledger_payload = response_json(ledger).await;
    assert_eq!(ledger_payload["data"][0]["transaction_type"], "grant");
    catalog_server.abort();
}

#[test]
fn model_pricing_builtin_source_contains_only_the_global_zero_fallback() {
    let rules = crate::model_pricing_catalog::builtin_pricing_rules().unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].provider_code, "zero");
    assert_eq!(rules[0].upstream_model_id, "any");
}

#[test]
fn model_pricing_bootstrap_loader_reads_directory_sources_and_catalog_version() {
    let fixture_root = std::env::temp_dir().join(format!(
        "1flowbase-model-pricing-bootstrap-{}",
        uuid::Uuid::now_v7()
    ));
    let fixture_model = fixture_root.join("@zero/any");
    std::fs::create_dir_all(&fixture_model).unwrap();
    std::fs::write(
        fixture_root.join("catalog-source.json"),
        r#"{"catalog_version":"fixture-v1"}"#,
    )
    .unwrap();
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources/model-pricing/@zero/any/pricing.json"),
        fixture_model.join("pricing.json"),
    )
    .unwrap();

    let rules = crate::model_pricing_catalog::load_bootstrap_pricing_rules(&fixture_root).unwrap();

    std::fs::remove_dir_all(&fixture_root).unwrap();
    assert_eq!(rules.len(), 1);
    assert_eq!(rules[0].provider_code, "zero");
    assert_eq!(rules[0].upstream_model_id, "any");
    assert_eq!(rules[0].source_version.as_deref(), Some("fixture-v1"));
}

// AC1/AC4: the source is one configuration; nested old records cannot masquerade as overrides.
#[test]
fn model_pricing_bootstrap_rejects_duplicate_targets_and_old_sources() {
    let root = std::env::temp_dir().join(format!("pricing-format-v2-{}", uuid::Uuid::now_v7()));
    let a = root.join("@zero/any");
    let b = root.join("@zero/duplicate");
    std::fs::create_dir_all(&a).unwrap();
    std::fs::create_dir_all(&b).unwrap();
    let source_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("resources/model-pricing/@zero/any/pricing.json");
    let mut source: Value = serde_json::from_slice(&std::fs::read(source_path).unwrap()).unwrap();
    std::fs::write(a.join("pricing.json"), source.to_string()).unwrap();
    source["id"] = json!(uuid::Uuid::now_v7());
    std::fs::write(b.join("pricing.json"), source.to_string()).unwrap();
    assert!(crate::model_pricing_catalog::load_bootstrap_pricing_rules(&root).is_err());
    std::fs::remove_file(b.join("pricing.json")).unwrap();
    source["schema_version"] = json!("1flowbase.model-pricing-source/v1");
    std::fs::write(a.join("pricing.json"), source.to_string()).unwrap();
    assert!(crate::model_pricing_catalog::load_bootstrap_pricing_rules(&root).is_err());
    source["schema_version"] = json!("1flowbase.model-pricing-source/v2");
    source["rules"] = json!([{"id":uuid::Uuid::now_v7(),"input_token_unit_price":"1"}]);
    std::fs::write(a.join("pricing.json"), source.to_string()).unwrap();
    assert!(crate::model_pricing_catalog::load_bootstrap_pricing_rules(&root).is_err());
    std::fs::remove_dir_all(root).unwrap();
}

#[tokio::test]
async fn remote_pricing_catalog_validates_v2_rules_duplicates_and_checksums() {
    for scenario in [
        "valid",
        "duplicate",
        "old_schema",
        "checksum",
        "invalid_rules",
    ] {
        let source_path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("resources/model-pricing/@zero/any/pricing.json");
        let mut item: Value = serde_json::from_slice(&std::fs::read(source_path).unwrap()).unwrap();
        item.as_object_mut().unwrap().remove("schema_version");
        item["source_kind"] = json!("official");
        item["source_catalog_id"] = item["id"].clone();
        if scenario == "invalid_rules" {
            item["rules"] = json!([{"when":{"cache_write_ttl_seconds":3600},"overrides":{"output_token_unit_price":"20"}}]);
        }
        let mut items = vec![item.clone()];
        if scenario == "duplicate" {
            let id = uuid::Uuid::now_v7();
            item["id"] = json!(id);
            item["source_catalog_id"] = json!(id);
            items.push(item);
        }
        let page = json!({"schema_version":if scenario == "old_schema" {"1flowbase.model-pricing-page/v1"} else {"1flowbase.model-pricing-page/v2"},"catalog_version":"fixture-v2","currency_code":"USD","page":1,"rules":items});
        let checksum = if scenario == "checksum" {
            "sha256:incorrect".to_string()
        } else {
            format!(
                "sha256:{:x}",
                base16ct::HexDisplay(&Sha256::digest(serde_json::to_vec(&page).unwrap()))
            )
        };
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!("http://{}/", listener.local_addr().unwrap());
        let index = json!({"schema_version":"1flowbase.model-pricing-index/v2","catalog_version":"fixture-v2","currency_code":"USD","total_rules":items.len(),"pages":[{"page":1,"rule_count":items.len(),"checksum":checksum,"locator":format!("{base}pages/1.json")}]});
        let router = Router::new()
            .route(
                "/index.json",
                get(move || {
                    let index = index.clone();
                    async move { Json(index) }
                }),
            )
            .route(
                "/pages/1.json",
                get(move || {
                    let page = page.clone();
                    async move { Json(page) }
                }),
            );
        let server = tokio::spawn(async move { axum::serve(listener, router).await.unwrap() });
        let result = read_fixture_page(&fixture_http_client(), &format!("{base}index.json")).await;
        server.abort();
        assert_eq!(
            result.is_ok(),
            scenario == "valid",
            "scenario {scenario}: {result:?}"
        );
        if let Ok(catalog) = result {
            assert_eq!(catalog.len(), 1);
            assert_eq!(catalog[0].rules, json!([]));
            assert_eq!(catalog[0].cache_write_token_unit_price, "0");
        }
    }
}

#[tokio::test]
async fn pricing_catalog_sync_job_reports_real_progress_and_accepts_cancellation() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://{}/index.json", listener.local_addr().unwrap());
    let remote = Router::new().route(
        "/index.json",
        get(|| async { StatusCode::SERVICE_UNAVAILABLE }),
    );
    let server = tokio::spawn(async move { axum::serve(listener, remote).await.unwrap() });
    let app = test_app_with_model_pricing_catalog_url(url).await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let command = |query: String| {
        let app = app.clone();
        let req = Request::builder()
            .method("POST")
            .uri(format!(
                "/api/console/settings/billing/pricing-catalog/sync?{query}"
            ))
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap();
        async move {
            let res = app.oneshot(req).await.unwrap();
            assert_eq!(res.status(), StatusCode::OK);
            response_json(res).await["data"].clone()
        }
    };
    let first = command("action=start".into()).await;
    let id = first["job_id"].as_str().unwrap();
    assert_eq!(command("action=start".into()).await["job_id"], id);
    let status = format!("action=status&job_id={id}");
    for _ in 0..40 {
        let snapshot = command(status.clone()).await;
        if snapshot["retry"].is_object() {
            assert_eq!(snapshot["retry"]["max_retries"], 3);
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    assert!(command(status.clone()).await["retry"].is_object());
    command(format!("action=cancel&job_id={id}")).await;
    for _ in 0..40 {
        if command(status.clone()).await["phase"] == "cancelled" {
            server.abort();
            return;
        }
        tokio::time::sleep(std::time::Duration::from_millis(25)).await;
    }
    panic!("cancellation did not finish");
}

// AC: syncing the complete catalog is authenticated and repeatable without duplicates.
#[tokio::test]
async fn pricing_catalog_sync_requires_auth_and_is_idempotent() {
    let (url, server) = remote_model_pricing_fixture().await;
    let app = test_app_with_model_pricing_catalog_url(url).await;
    let unauthorized = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/billing/pricing-catalog/sync")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauthorized.status(), StatusCode::UNAUTHORIZED);
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    for attempt in 0..2 {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/console/settings/billing/pricing-catalog/sync")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), StatusCode::OK);
        let payload = response_json(response).await;
        assert_eq!(payload["data"]["inserted"], 0);
        if attempt == 1 {
            assert_eq!(payload["data"]["updated"], 0);
            assert_eq!(payload["data"]["unchanged"], 1);
        }
    }
    server.abort();
}

#[tokio::test]
async fn pricing_catalog_sync_fetches_all_pages_and_rejects_ungranted_member() {
    let (source_url, source_server) = remote_model_pricing_fixture().await;
    let template = read_fixture_page(&fixture_http_client(), &source_url)
        .await
        .unwrap();
    source_server.abort();
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!(
        "http://{}/model-pricing/catalog/v1",
        listener.local_addr().unwrap()
    );
    let mut remote = Router::new();
    let mut references = Vec::new();
    let release = std::sync::Arc::new(tokio::sync::Notify::new());
    let hits = [0, 1].map(|_| std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)));
    for page_number in 1..=2 {
        let mut rule = serde_json::to_value(&template[0]).unwrap();
        let id = uuid::Uuid::now_v7().to_string();
        rule["id"] = json!(id);
        rule["source_catalog_id"] = json!(id);
        rule["provider_code"] = json!("sync-fixture");
        rule["upstream_model_id"] = json!(format!("model-{page_number}"));
        let page = json!({"schema_version":"1flowbase.model-pricing-page/v2", "catalog_version":"sync-test", "currency_code":"USD", "page":page_number, "rules":[rule]});
        references.push(json!({"page":page_number,"rule_count":1,"checksum":format!("sha256:{:x}", base16ct::HexDisplay(&Sha256::digest(serde_json::to_vec(&page).unwrap()))),"locator":format!("{base}/pages/{page_number}.json")}));
        let count = hits[page_number - 1].clone();
        let release = release.clone();
        remote = remote.route(
            &format!("/model-pricing/catalog/v1/pages/{page_number}.json"),
            get(move || {
                let page = page.clone();
                let release = release.clone();
                let attempt = count.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                async move {
                    if page_number == 2 && attempt == 0 {
                        Err(StatusCode::TOO_MANY_REQUESTS)
                    } else {
                        // Keep the second page pending until the client observes the staged first page.
                        if page_number == 2 {
                            release.notified().await;
                        }
                        Ok(Json(page))
                    }
                }
            }),
        );
    }
    let index = json!({"schema_version":"1flowbase.model-pricing-index/v2","catalog_version":"sync-test","currency_code":"USD","total_rules":2,"pages":references});
    remote = remote.route(
        "/model-pricing/catalog/v1/index.json",
        get(move || {
            let index = index.clone();
            async move { Json(index) }
        }),
    );
    let server = tokio::spawn(async move {
        axum::serve(listener, remote).await.unwrap();
    });
    let app = test_app_with_model_pricing_catalog_url(format!("{base}/index.json")).await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    create_member(&app, &cookie, &csrf, "sync-member", "temp-pass").await;
    let (member_cookie, member_csrf) =
        login_and_capture_cookie(&app, "sync-member", "temp-pass").await;
    for (request_cookie, request_csrf, status) in [
        (&member_cookie, member_csrf.as_str(), StatusCode::FORBIDDEN),
        (&cookie, "", StatusCode::FORBIDDEN),
        (&cookie, csrf.as_str(), StatusCode::OK),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/console/settings/billing/pricing-catalog/sync?action=start")
                    .header("cookie", request_cookie)
                    .header("x-csrf-token", request_csrf)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(response.status(), status);
        if status == StatusCode::OK {
            let initial = response_json(response).await;
            let id = initial["data"]["job_id"].as_str().unwrap();
            let mut progress = false;
            let last=tokio::time::timeout(std::time::Duration::from_secs(10),async {
                loop {
                    let res=app.clone().oneshot(Request::builder().method("POST")
                      .uri(format!("/api/console/settings/billing/pricing-catalog/sync?action=status&job_id={id}"))
                      .header("cookie",&cookie).header("x-csrf-token",&csrf).body(Body::empty()).unwrap()).await.unwrap();
                    assert_eq!(res.status(),StatusCode::OK);
                    let data=response_json(res).await["data"].clone();
                    if data["phase"]=="completed" || data["phase"]=="failed" {break data;}
                    if data["completed_pages"] == 1 && data["retry"]["document"] == "pages/2.json" {
                        assert_eq!(data["retry"]["attempt"], 1);
                        progress = true;
                        release.notify_one();
                    }
                    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
                }
            }).await.unwrap();
            assert!(progress, "{last}");
            assert_eq!(last["summary"]["inserted"], 2);
            assert_eq!(last["completed_pages"], 2);
            assert_eq!(
                hits.each_ref()
                    .map(|h| h.load(std::sync::atomic::Ordering::Relaxed)),
                [1, 2]
            );
        }
    }
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-rules?provider_code=sync-fixture")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert_eq!(response_json(response).await["data"]["total_count"], 2);
    server.abort();
}

#[tokio::test]
async fn pricing_targets_progressively_pages_providers_models_selected_target_and_enforces_rbac() {
    let app = crate::_tests::support::test_app().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let member_id = create_member(&app, &cookie, &csrf, "targets-member", "temp-pass").await;
    let (member_cookie, _) = login_and_capture_cookie(&app, "targets-member", "temp-pass").await;

    // Unauthenticated -> 401; ungranted member -> 403
    let unauth = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(unauth.status(), StatusCode::UNAUTHORIZED);

    let forbidden = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets")
                .header("cookie", &member_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(forbidden.status(), StatusCode::FORBIDDEN);

    // Custom role granted ONLY billing.pricing_targets.list -> 200 on pricing-targets, 403 on pricing-rules
    crate::_tests::support::create_role(&app, &cookie, &csrf, "pricing_targets_only").await;
    let policy_resp = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PUT")
                .uri("/api/console/settings/roles/pricing_targets_only/console-policy")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "groups": [{
                            "kind": "settings_feature",
                            "group_id": "system.model-providers",
                            "enabled": true,
                            "strategy": "custom",
                            "operations": [{
                                "kind": "simple",
                                "operation_id": "billing.pricing_targets.list",
                                "enabled": true
                            }]
                        }]
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(policy_resp.status(), StatusCode::NO_CONTENT);
    crate::_tests::support::replace_member_roles(
        &app,
        &cookie,
        &csrf,
        &member_id,
        &["pricing_targets_only"],
    )
    .await;
    let (granted_member_cookie, _) =
        login_and_capture_cookie(&app, "targets-member", "temp-pass").await;
    let granted_targets = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets")
                .header("cookie", &granted_member_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(granted_targets.status(), StatusCode::OK);
    let sibling_forbidden = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-rules")
                .header("cookie", &granted_member_cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(sibling_forbidden.status(), StatusCode::FORBIDDEN);

    // Seed organizations: acme (3 enabled models, 1 multi-priority model, 1 disabled model), zeta (1 model)
    for (provider, model, input_price, priority, enabled) in [
        ("acme", "model-a", "1.0", 0, true),
        ("acme", "model-b", "2.0", 0, true),
        ("acme", "model-b", "2.5", 10, true),
        ("acme", "model-c", "3.0", 0, true),
        ("acme", "model-disabled", "9.9", 0, false),
        ("zeta", "zeta-1", "4.0", 0, true),
    ] {
        let created = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("POST")
                    .uri("/api/console/settings/billing/pricing-rules")
                    .header("content-type", "application/json")
                    .header("cookie", &cookie)
                    .header("x-csrf-token", &csrf)
                    .body(Body::from(
                        json!({
                            "provider_code": provider,
                            "upstream_model_id": model,
                            "input_token_unit_size": 1000000,
                            "input_token_unit_price": input_price,
                            "output_token_unit_size": 1000000,
                            "output_token_unit_price": "5",
                            "cache_hit_token_unit_size": 1000000,
                            "cache_hit_token_unit_price": "0.1",
                            "cache_write_token_unit_size": 1000000,
                            "cache_write_token_unit_price": "0.2",
                            "currency_code": "USD",
                            "effective_from": "2026-01-01T00:00:00Z",
                            "effective_to": null,
                            "timezone": "UTC",
                            "weekday_mask": 127,
                            "local_time_start": null,
                            "local_time_end": null,
                            "priority": priority,
                            "enabled": enabled,
                            "rules": [],
                            "source_kind": "manual",
                            "extensions": {}
                        })
                        .to_string(),
                    ))
                    .unwrap(),
            )
            .await
            .unwrap();
        assert_eq!(created.status(), StatusCode::OK);
    }

    // Settings options endpoint must NOT dump pricing_targets
    let options = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/model-providers/options")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(options.status(), StatusCode::OK);
    assert_eq!(
        response_json(options).await["data"]["pricing_targets"],
        json!([])
    );

    // Stage 1: progressive organizations list (zero first, then alphabetical, paginated)
    let stage1_p1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets?page=1&page_size=2")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stage1_p1.status(), StatusCode::OK);
    let s1 = response_json(stage1_p1).await;
    assert_eq!(s1["data"]["providers_total_count"], 3);
    assert_eq!(s1["data"]["providers"].as_array().unwrap().len(), 2);
    assert_eq!(s1["data"]["providers"][0]["provider_code"], "zero");
    assert_eq!(s1["data"]["providers"][0]["model_count"], 1);
    assert_eq!(s1["data"]["providers"][1]["provider_code"], "acme");
    assert_eq!(s1["data"]["providers"][1]["model_count"], 3);
    assert_eq!(s1["data"]["items"], json!([]));
    assert_eq!(s1["data"]["total_count"], 0);
    assert!(s1["data"]["selected_target"].is_null());

    // Stage 1 with provider_query filter
    let stage1_search = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets?provider_query=zet&page=1&page_size=10")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stage1_search.status(), StatusCode::OK);
    let s1_search = response_json(stage1_search).await;
    assert_eq!(s1_search["data"]["providers_total_count"], 1);
    assert_eq!(s1_search["data"]["providers"][0]["provider_code"], "zeta");

    // Stage 2: models within exact provider_code (paginated, disabled excluded, higher priority chosen)
    let stage2_p1 = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets?provider_code=acme&page=1&page_size=2")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stage2_p1.status(), StatusCode::OK);
    let s2 = response_json(stage2_p1).await;
    assert_eq!(s2["data"]["providers"], json!([]));
    assert_eq!(s2["data"]["providers_total_count"], 0);
    assert_eq!(s2["data"]["total_count"], 3);
    assert_eq!(s2["data"]["items"].as_array().unwrap().len(), 2);
    assert_eq!(s2["data"]["items"][0]["upstream_model_id"], "model-a");
    assert_eq!(s2["data"]["items"][1]["upstream_model_id"], "model-b");
    assert_eq!(
        Decimal::from_str(
            s2["data"]["items"][1]["input_token_unit_price"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        Decimal::from_str("2.5").unwrap()
    );

    // Stage 2: selected_model_id resolves exact off-page target; non-existent returns null
    let stage2_selected = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets?provider_code=acme&selected_model_id=model-c&page=1&page_size=1")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stage2_selected.status(), StatusCode::OK);
    let s2_sel = response_json(stage2_selected).await;
    assert_eq!(s2_sel["data"]["items"].as_array().unwrap().len(), 1);
    assert_eq!(s2_sel["data"]["items"][0]["upstream_model_id"], "model-a");
    assert_eq!(s2_sel["data"]["selected_target"]["provider_code"], "acme");
    assert_eq!(
        s2_sel["data"]["selected_target"]["upstream_model_id"],
        "model-c"
    );
    assert_eq!(
        Decimal::from_str(
            s2_sel["data"]["selected_target"]["input_token_unit_price"]
                .as_str()
                .unwrap()
        )
        .unwrap(),
        Decimal::from_str("3.0").unwrap()
    );

    let stage2_missing = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets?provider_code=acme&selected_model_id=does-not-exist&page=1&page_size=1")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stage2_missing.status(), StatusCode::OK);
    assert!(response_json(stage2_missing).await["data"]["selected_target"].is_null());

    // Stage 2: upstream_model_id substring filter
    let stage2_filter = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/billing/pricing-targets?provider_code=acme&upstream_model_id=model-c&page=1&page_size=10")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(stage2_filter.status(), StatusCode::OK);
    let s2_flt = response_json(stage2_filter).await;
    assert_eq!(s2_flt["data"]["total_count"], 1);
    assert_eq!(s2_flt["data"]["items"][0]["upstream_model_id"], "model-c");
}
