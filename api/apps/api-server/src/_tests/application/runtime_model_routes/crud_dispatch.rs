use super::*;

#[tokio::test]
async fn runtime_model_routes_create_fetch_update_delete_and_filter_records() {
    let (app, database_url) = test_app_with_database_url().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let model_id = create_orders_model(&app, &cookie, &csrf).await;
    create_text_field(&app, &cookie, &csrf, &model_id, "title").await;
    create_enum_field(&app, &cookie, &csrf, &model_id, "status").await;

    let create_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/runtime/models/orders/create")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "title": "A-001", "status": "draft" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(create_response.status(), StatusCode::CREATED);
    let created: serde_json::Value = serde_json::from_slice(
        &to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let record_id = created["data"]["id"].as_str().unwrap().to_string();

    let list_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/orders/list?filter=%7B%22status%22%3A%7B%22%24eq%22%3A%22draft%22%7D%7D&sort=title:desc")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(list_response.status(), StatusCode::OK);

    let invalid_filter_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/orders/list?filter=%7B%22status%22%3A%7B%22%24startsWith%22%3A%22dra%22%7D%7D")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(invalid_filter_response.status(), StatusCode::BAD_REQUEST);

    let get_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/runtime/models/orders/get/{record_id}"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_response.status(), StatusCode::OK);

    let update_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!("/api/runtime/models/orders/update/{record_id}"))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "title": "A-001-UPDATED", "status": "draft" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(update_response.status(), StatusCode::OK);

    for old_route_request in [
        Request::builder()
            .method("GET")
            .uri("/api/runtime/models/orders/records")
            .header("cookie", &cookie)
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .method("POST")
            .uri("/api/runtime/models/orders/records")
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "title": "legacy", "status": "draft" }).to_string(),
            ))
            .unwrap(),
        Request::builder()
            .method("GET")
            .uri(format!("/api/runtime/models/orders/records/{record_id}"))
            .header("cookie", &cookie)
            .body(Body::empty())
            .unwrap(),
        Request::builder()
            .method("PATCH")
            .uri(format!("/api/runtime/models/orders/records/{record_id}"))
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .header("content-type", "application/json")
            .body(Body::from(
                json!({ "title": "legacy", "status": "draft" }).to_string(),
            ))
            .unwrap(),
        Request::builder()
            .method("DELETE")
            .uri(format!("/api/runtime/models/orders/records/{record_id}"))
            .header("cookie", &cookie)
            .header("x-csrf-token", &csrf)
            .body(Body::empty())
            .unwrap(),
    ] {
        let old_route_response = app.clone().oneshot(old_route_request).await.unwrap();
        assert_eq!(old_route_response.status(), StatusCode::NOT_FOUND);
    }

    let delete_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri(format!("/api/runtime/models/orders/delete/{record_id}"))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete_response.status(), StatusCode::OK);

    drop_runtime_table(&database_url, &model_id).await;

    let unavailable_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/orders/list")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(unavailable_response.status(), StatusCode::CONFLICT);
    let unavailable_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(unavailable_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        unavailable_payload["code"],
        json!("runtime_model_unavailable")
    );
}

#[tokio::test]
async fn runtime_model_routes_cache_main_source_reads_and_invalidate_after_writes() {
    let (state, database_url) = test_api_state_with_database_url().await;
    let app = crate::app_with_state_and_config(state.clone(), &test_config());
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let model_id = create_model_with_status(&app, &cookie, &csrf, "cache_orders", None).await;
    create_text_field(&app, &cookie, &csrf, &model_id, "title").await;

    let create_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/runtime/models/cache_orders/create")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(json!({ "title": "cached-title" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create_response.status(), StatusCode::CREATED);
    let created: serde_json::Value = serde_json::from_slice(
        &to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let record_id = created["data"]["id"].as_str().unwrap().to_string();

    let first_list = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/cache_orders/list")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first_list.status(), StatusCode::OK);
    let first_get = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/runtime/models/cache_orders/get/{record_id}"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(first_get.status(), StatusCode::OK);

    let cache_entries = state
        .infrastructure
        .cache_store()
        .list_cache_entries("runtime-records")
        .await
        .unwrap();
    assert!(cache_entries
        .iter()
        .any(|entry| entry.key.starts_with("runtime-records:list:v1:")));
    assert!(cache_entries
        .iter()
        .any(|entry| entry.key.starts_with("runtime-records:get:v1:")));
    for entry in &cache_entries {
        assert!(state
            .infrastructure
            .cache_store()
            .touch(&entry.key, time::Duration::minutes(5))
            .await
            .unwrap());
    }

    update_runtime_record_title_directly(&database_url, &model_id, &record_id, "db-bypass-title")
        .await;

    let cached_list = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/cache_orders/list")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let cached_list_payload: serde_json::Value =
        serde_json::from_slice(&to_bytes(cached_list.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(
        cached_list_payload["data"]["items"][0]["title"],
        json!("cached-title")
    );

    let cached_get = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/runtime/models/cache_orders/get/{record_id}"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let cached_get_payload: serde_json::Value =
        serde_json::from_slice(&to_bytes(cached_get.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(cached_get_payload["data"]["title"], json!("cached-title"));

    let patch_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!(
                    "/api/runtime/models/cache_orders/update/{record_id}"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "title": "api-updated-title" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(patch_response.status(), StatusCode::OK);

    let invalidated_get = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!("/api/runtime/models/cache_orders/get/{record_id}"))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let invalidated_get_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(invalidated_get.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        invalidated_get_payload["data"]["title"],
        json!("api-updated-title")
    );
}

#[tokio::test]
async fn runtime_model_routes_dispatch_external_source_crud_to_data_source_runtime() {
    let package = TempDataSourcePackage::new();
    write_external_runtime_package(&package);
    let (app, database_url) = test_app_with_database_url().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let data_source_instance_id = seed_runtime_data_source_instance(&database_url, &package).await;
    let model = map_external_runtime_model(
        &app,
        &cookie,
        &csrf,
        &data_source_instance_id,
        "core",
        "general",
        "v1",
    )
    .await;
    assert_eq!(model["code"], json!("contacts"));
    assert_eq!(model["external_resource_key"], json!("contacts"));
    assert_eq!(model["template_provider"], json!("core"));
    assert_eq!(model["template_code"], json!("general"));
    assert_eq!(model["template_version"], json!("v1"));

    let list_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/contacts/list")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let list_status = list_response.status();
    let list_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(list_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        list_status,
        StatusCode::OK,
        "unexpected list payload: {list_payload}"
    );
    assert_eq!(list_payload["data"]["total"], json!(1));
    assert_eq!(list_payload["data"]["has_more"], json!(false));
    assert_eq!(
        list_payload["data"].get("next_cursor"),
        Some(&serde_json::Value::Null)
    );
    assert_eq!(
        list_payload["data"]["items"][0]["email_address"],
        json!("list@example.com")
    );
    assert_eq!(
        list_payload["data"]["items"][0]["secret_echo"],
        json!("Bearer ***")
    );
    assert!(!list_payload.to_string().contains("route-runtime-secret"));
    let continued = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/runtime/models/contacts/list?cursor=next%2B1")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(continued.status(), StatusCode::OK);
    let continued: serde_json::Value =
        serde_json::from_slice(&to_bytes(continued.into_body(), usize::MAX).await.unwrap())
            .unwrap();
    assert_eq!(
        continued["data"],
        json!({"items":[],"total":null,"has_more":true,"next_cursor":"next+2"})
    );

    let get_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/contacts/get/contact-1")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(get_response.status(), StatusCode::OK);
    let get_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(get_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        get_payload["data"]["email_address"],
        json!("get@example.com")
    );
    assert_eq!(get_payload["data"]["secret_echo"], json!("Bearer ***"));

    let create_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/runtime/models/contacts/create")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "email_address": "created@example.com" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let create_status = create_response.status();
    let create_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(create_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        create_status,
        StatusCode::CREATED,
        "external core/general create must not require descriptor system fields: {create_payload}"
    );
    assert_eq!(create_payload["data"]["id"], json!("contact-created"));
    assert_eq!(
        create_payload["data"]["email_address"],
        json!("created@example.com")
    );
    assert_eq!(create_payload["data"]["secret_echo"], json!("Bearer ***"));

    let update_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/runtime/models/contacts/update/contact-1")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "email_address": "updated@example.com" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(update_response.status(), StatusCode::OK);
    let update_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(update_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        update_payload["data"]["email_address"],
        json!("updated@example.com")
    );
    assert_eq!(update_payload["data"]["secret_echo"], json!("Bearer ***"));

    let delete_response = app
        .oneshot(
            Request::builder()
                .method("DELETE")
                .uri("/api/runtime/models/contacts/delete/contact-1")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(delete_response.status(), StatusCode::OK);
    let delete_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(delete_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(delete_payload["data"]["deleted"], json!(true));
}

#[tokio::test]
async fn runtime_model_data_model_template_maps_and_dispatches_external_operation() {
    let package = TempDataSourcePackage::new();
    write_external_runtime_package(&package);
    let (app, database_url) = test_app_with_database_url().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let data_source_instance_id = seed_runtime_data_source_instance(&database_url, &package).await;

    let catalog_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/console/settings/data-models/model-templates?data_source_id={data_source_instance_id}&resource_key=contacts"
                ))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let catalog_status = catalog_response.status();
    let catalog_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(catalog_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        catalog_status,
        StatusCode::OK,
        "unexpected template catalog payload: {catalog_payload}"
    );
    let external_templates = catalog_payload["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|template| template["template_provider"] == json!("plugin.crm"))
        .collect::<Vec<_>>();
    assert_eq!(external_templates.len(), 1);
    assert_eq!(
        external_templates[0],
        &json!({
            "template_provider": "plugin.crm",
            "template_code": "contact_tree",
            "template_version": "v2",
            "summary": "联系人树",
            "description": "外部 CRM 联系人树。",
            "system_fields": [{
                "code": "id",
                "summary": "Contact identifier",
                "description": "Stable external contact identifier.",
                "field_kind": "string",
                "required": true
            }]
        })
    );

    let model = map_external_runtime_model(
        &app,
        &cookie,
        &csrf,
        &data_source_instance_id,
        "plugin.crm",
        "contact_tree",
        "v2",
    )
    .await;
    assert_eq!(model["code"], json!("contacts"));
    assert_eq!(model["title"], json!("Contacts"));
    assert_eq!(model["template_provider"], json!("plugin.crm"));
    assert_eq!(model["template_code"], json!("contact_tree"));
    assert_eq!(model["template_version"], json!("v2"));

    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    let persisted = sqlx::query(
        r#"
        select external_resource_key, external_capability_snapshot,
               template_provider, template_code, template_version
        from model_definitions
        where id = $1
        "#,
    )
    .bind(uuid::Uuid::parse_str(model["id"].as_str().unwrap()).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        persisted.get::<String, _>("external_resource_key"),
        "contacts"
    );
    assert_eq!(
        persisted.get::<String, _>("template_provider"),
        "plugin.crm"
    );
    assert_eq!(persisted.get::<String, _>("template_code"), "contact_tree");
    assert_eq!(persisted.get::<String, _>("template_version"), "v2");
    let capability_snapshot: serde_json::Value = persisted.get("external_capability_snapshot");
    assert_eq!(capability_snapshot["supports_list"], json!(true));
    assert_eq!(capability_snapshot["supports_get"], json!(true));

    let operation_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/contacts/tree/contact-1")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let operation_status = operation_response.status();
    let operation_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(operation_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        operation_status,
        StatusCode::OK,
        "unexpected external operation payload: {operation_payload}"
    );
    assert_eq!(
        operation_payload["data"],
        json!({
            "root_id": "contact-1",
            "children": [{ "id": "contact-2", "label": "Alice" }]
        })
    );

    for (query, expected_status, expected_code) in [
        (
            "malformed=true",
            StatusCode::BAD_REQUEST,
            "data_source_runtime",
        ),
        (
            "timeout=true",
            StatusCode::BAD_GATEWAY,
            "data_source_runtime",
        ),
        (
            "unknown_handler=true",
            StatusCode::BAD_GATEWAY,
            "data_source_runtime",
        ),
    ] {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!(
                        "/api/runtime/models/contacts/tree/contact-1?{query}"
                    ))
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let payload: serde_json::Value =
            serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap())
                .unwrap();
        assert_eq!(
            status, expected_status,
            "unexpected {query} payload: {payload}"
        );
        assert_eq!(payload["code"], json!(expected_code));
        assert!(payload.get("data").is_none());
    }

    sqlx::query(
        r#"
        update model_definitions
        set external_capability_snapshot =
            external_capability_snapshot || '{"supports_get":false}'::jsonb
        where id = $1
        "#,
    )
    .bind(uuid::Uuid::parse_str(model["id"].as_str().unwrap()).unwrap())
    .execute(&pool)
    .await
    .unwrap();
    let rebuild_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!(
                    "/api/console/settings/data-models/model-definitions/{}",
                    model["id"].as_str().unwrap()
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(json!({ "title": "Contacts" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(rebuild_response.status(), StatusCode::OK);

    let drift_response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/runtime/models/contacts/tree/contact-1")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let drift_status = drift_response.status();
    let drift_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(drift_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(drift_status, StatusCode::CONFLICT);
    assert_eq!(drift_payload["code"], json!("data_source_capability_drift"));
    assert!(drift_payload.get("data").is_none());
}

#[tokio::test]
async fn runtime_model_data_model_template_uses_checked_in_provider_catalog_and_operation() {
    let package = TempDataSourcePackage::new();
    let package_root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../plugins/templates/data_source_http_fixture");
    copy_fixture_tree(&package_root, package.path());
    let (app, database_url) = test_app_with_database_url().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let data_source_instance_id = seed_runtime_data_source_instance_with_options(
        &database_url,
        &package,
        RuntimeDataSourceSeedOptions {
            organization: "flowbase",
            provider_code: "data_source_http_fixture",
            plugin_id: "data_source_http_fixture@0.1.0",
            display_name: "Data Source HTTP Fixture",
            source_code: "data_source_http_fixture",
            ..RuntimeDataSourceSeedOptions::default()
        },
    )
    .await;

    let catalog_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("GET")
                .uri(format!(
                    "/api/console/settings/data-models/model-templates?data_source_id={data_source_instance_id}&resource_key=contacts"
                ))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let catalog_status = catalog_response.status();
    let catalog_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(catalog_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        catalog_status,
        StatusCode::OK,
        "unexpected checked-in provider catalog payload: {catalog_payload}"
    );
    let external_templates = catalog_payload["data"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|template| template["template_provider"] == json!("data_source_http_fixture"))
        .collect::<Vec<_>>();
    assert_eq!(
        external_templates,
        vec![&json!({
            "template_provider": "data_source_http_fixture",
            "template_code": "contact_archive",
            "template_version": "v1",
            "summary": "Archived contact data model",
            "description": "Non-Core data model template contributed by the HTTP fixture provider.",
            "system_fields": [{
                "code": "contact_id",
                "summary": "Contact identifier",
                "description": "Stable identifier projected from the external contact resource.",
                "field_kind": "string",
                "required": true
            }]
        })]
    );

    let model = map_external_runtime_model(
        &app,
        &cookie,
        &csrf,
        &data_source_instance_id,
        "data_source_http_fixture",
        "contact_archive",
        "v1",
    )
    .await;
    assert_eq!(model["code"], json!("contacts"));
    assert_eq!(
        model["template_provider"],
        json!("data_source_http_fixture")
    );
    assert_eq!(model["template_code"], json!("contact_archive"));
    assert_eq!(model["template_version"], json!("v1"));

    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    let persisted = sqlx::query(
        r#"
        select external_resource_key, external_capability_snapshot,
               template_provider, template_code, template_version
        from model_definitions
        where id = $1
        "#,
    )
    .bind(uuid::Uuid::parse_str(model["id"].as_str().unwrap()).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        persisted.get::<String, _>("external_resource_key"),
        "contacts"
    );
    assert_eq!(
        persisted.get::<String, _>("template_provider"),
        "data_source_http_fixture"
    );
    assert_eq!(
        persisted.get::<String, _>("template_code"),
        "contact_archive"
    );
    assert_eq!(persisted.get::<String, _>("template_version"), "v1");
    assert_eq!(
        persisted.get::<serde_json::Value, _>("external_capability_snapshot"),
        json!({
            "supports_list": true,
            "supports_get": true,
            "supports_create": true,
            "supports_update": true,
            "supports_delete": true,
            "supports_filter": true,
            "supports_sort": true,
            "supports_pagination": true,
            "supports_owner_filter": false,
            "supports_scope_filter": true,
            "supports_write": true,
            "supports_transactions": false
        })
    );

    let operation_response = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/runtime/models/contacts/archive/contact-1")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(json!({ "reason": "duplicate" }).to_string()))
                .unwrap(),
        )
        .await
        .unwrap();
    let operation_status = operation_response.status();
    let operation_payload: serde_json::Value = serde_json::from_slice(
        &to_bytes(operation_response.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        operation_status,
        StatusCode::OK,
        "unexpected checked-in provider operation payload: {operation_payload}"
    );
    assert_eq!(
        operation_payload["data"],
        json!({ "archived": true, "contact_id": "contact-1" })
    );
}

#[tokio::test]
async fn runtime_model_routes_external_source_runtime_blocks_unassigned_or_unavailable_installations(
) {
    let cases = [
        (
            "instance_not_ready",
            RuntimeDataSourceSeedOptions {
                provider_code: "fixture_external_data_source_instance_not_ready",
                source_code: "fixture_external_data_source_instance_not_ready",
                instance_status: "draft",
                ..RuntimeDataSourceSeedOptions::default()
            },
            StatusCode::CONFLICT,
            "data_source_instance_not_ready",
        ),
        (
            "unassigned",
            RuntimeDataSourceSeedOptions {
                provider_code: "fixture_external_data_source_unassigned",
                source_code: "fixture_external_data_source_unassigned",
                assign: false,
                ..RuntimeDataSourceSeedOptions::default()
            },
            StatusCode::CONFLICT,
            "plugin_assignment_required",
        ),
        (
            "disabled",
            RuntimeDataSourceSeedOptions {
                provider_code: "fixture_external_data_source_disabled",
                source_code: "fixture_external_data_source_disabled",
                desired_state: "disabled",
                runtime_status: "active",
                availability_status: "disabled",
                ..RuntimeDataSourceSeedOptions::default()
            },
            StatusCode::CONFLICT,
            "plugin_unavailable",
        ),
        (
            "load_failed",
            RuntimeDataSourceSeedOptions {
                provider_code: "fixture_external_data_source_load_failed",
                source_code: "fixture_external_data_source_load_failed",
                desired_state: "active_requested",
                runtime_status: "load_failed",
                availability_status: "load_failed",
                ..RuntimeDataSourceSeedOptions::default()
            },
            StatusCode::CONFLICT,
            "plugin_unavailable",
        ),
        (
            "artifact_missing",
            RuntimeDataSourceSeedOptions {
                provider_code: "fixture_external_data_source_artifact_missing",
                source_code: "fixture_external_data_source_artifact_missing",
                installed_path: Some(
                    "/tmp/1flowbase-plan-d-runtime-artifact-missing-does-not-exist",
                ),
                ..RuntimeDataSourceSeedOptions::default()
            },
            StatusCode::CONFLICT,
            "plugin_unavailable",
        ),
        (
            "contract_mismatch",
            RuntimeDataSourceSeedOptions {
                provider_code: "fixture_external_data_source_contract_mismatch",
                source_code: "fixture_external_data_source_contract_mismatch",
                contract_version: "1flowbase.model_provider/v1",
                ..RuntimeDataSourceSeedOptions::default()
            },
            StatusCode::BAD_REQUEST,
            "plugin_installation",
        ),
        (
            "source_code_mismatch",
            RuntimeDataSourceSeedOptions {
                provider_code: "fixture_external_data_source_source_mismatch",
                source_code: "fixture_external_data_source_other",
                ..RuntimeDataSourceSeedOptions::default()
            },
            StatusCode::BAD_REQUEST,
            "source_code",
        ),
    ];

    for (case_name, options, expected_status, expected_code) in cases {
        let package = TempDataSourcePackage::new();
        write_external_runtime_package(&package);
        let (app, database_url) = test_app_with_database_url().await;
        let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
        let data_source_instance_id =
            seed_runtime_data_source_instance_with_options(&database_url, &package, options).await;
        let model_code = format!("external_runtime_blocked_{case_name}");

        let model_id = seed_external_runtime_model(
            &database_url,
            &data_source_instance_id,
            &model_code,
            &format!("External Runtime Blocked {case_name}"),
        )
        .await;
        create_text_field_with_external_key(&app, &cookie, &csrf, &model_id, "email", "email")
            .await;

        let list_response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method("GET")
                    .uri(format!("/api/runtime/models/{model_code}/list"))
                    .header("cookie", &cookie)
                    .body(Body::empty())
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = list_response.status();
        let payload: serde_json::Value = serde_json::from_slice(
            &to_bytes(list_response.into_body(), usize::MAX)
                .await
                .unwrap(),
        )
        .unwrap();

        assert_eq!(
            status, expected_status,
            "unexpected status for {case_name}: {payload}"
        );
        assert_eq!(payload["code"], json!(expected_code));
        assert!(
            !payload.to_string().contains("list@example.com"),
            "runtime fixture was called for {case_name}: {payload}"
        );
    }
}
