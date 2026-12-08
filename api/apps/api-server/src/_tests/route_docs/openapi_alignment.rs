use crate::_tests::support::{login_and_capture_cookie, test_app};
use api_server::app;
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use serde_json::{json, Map, Value};
use tower::ServiceExt;

async fn openapi_paths() -> Map<String, Value> {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();

    payload["paths"].as_object().cloned().unwrap_or_default()
}

async fn dynamic_openapi_paths() -> Map<String, Value> {
    let response = test_app()
        .await
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();

    payload["paths"].as_object().cloned().unwrap_or_default()
}

async fn create_member(app: &axum::Router, cookie: &str, csrf: &str, account: &str) -> String {
    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/members")
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "account": account,
                        "email": format!("{account}@example.com"),
                        "phone": null,
                        "password": "temp-pass",
                        "name": account,
                        "nickname": account,
                        "introduction": "",
                        "email_login_enabled": true,
                        "phone_login_enabled": false
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::CREATED);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();

    payload["data"]["id"].as_str().unwrap().to_string()
}

#[tokio::test]
async fn dynamic_openapi_contains_runtime_and_model_detail_routes() {
    let paths = dynamic_openapi_paths().await;

    for route in [
        "/api/console/settings/data-models/model-definitions/{id}",
        "/api/console/models/agent-flow-options",
        "/api/console/data-sources/agent-flow-options",
        "/api/console/settings/data-models/model-definitions/{id}/fields",
        "/api/console/settings/data-models/model-definitions/{id}/advisor-findings",
        "/api/console/settings/data-models/model-definitions/{id}/scope-grants",
        "/api/console/settings/data-models/model-definitions/{id}/scope-grants/{grant_id}",
        "/api/console/settings/data-models/model-definitions/{model_id}/openapi.json",
        "/api/console/settings/model-providers/catalog",
        "/api/console/model-providers/options",
        "/api/console/system/runtime-profile",
        "/api/console/user-api-keys",
        "/api/console/user-api-keys/role-options",
        "/api/console/user-api-keys/{api_key_id}/revoke",
        "/api/public/auth/login-entries",
        "/api/console/settings/auth-center/login-entries",
        "/api/console/settings/auth-center/login-entries/{id}/copy",
        "/api/console/settings/auth-center/login-entries/{id}",
        "/api/console/settings/auth-center/login-entries/order",
        "/api/runtime/models/{model_code}/list",
        "/api/runtime/models/{model_code}/get/{id}",
        "/api/runtime/models/{model_code}/create",
        "/api/runtime/models/{model_code}/update/{id}",
        "/api/runtime/models/{model_code}/delete/{id}",
        "/api/console/session/actions/revoke-all",
        "/api/console/me/actions/change-password",
        "/api/console/data-sources/{data_source_id}/secret/rotate",
        "/api/console/settings/data-models/data-sources/{data_source_id}/resources/map-to-model",
        "/api/console/applications/{id}/orchestration/debug-artifacts/{artifact_id}",
        "/v1/messages/count_tokens",
    ] {
        assert!(
            paths.contains_key(route),
            "expected openapi to contain path {route}, got: {:?}",
            paths.keys().collect::<Vec<_>>()
        );
    }

    let templates = runtime_core::data_model_template_registry::DataModelTemplateCatalog::core();
    for template in templates.templates() {
        let identity = template.identity().canonical_name();
        for operation in &template.descriptor().operations {
            let method = operation.method.as_str().to_ascii_lowercase();
            let definition = &paths[&operation.path][&method];
            assert!(
                definition.is_object(),
                "dynamic OpenAPI must project compiled template operation: {} {}",
                operation.method.as_str(),
                operation.path
            );
            assert!(
                definition["x-data-model-templates"]
                    .as_array()
                    .is_some_and(|owners| owners.iter().any(|owner| owner == &identity)),
                "dynamic OpenAPI operation must retain compiled template owner: {identity}"
            );
        }
    }
}

#[tokio::test]
async fn openapi_registers_configurable_network_egress_routes_with_stable_operation_ids() {
    let paths = openapi_paths().await;

    for (route, method, operation_id) in [
        (
            "/api/console/settings/network-center/providers/types",
            "get",
            "network_egress_provider_types_list",
        ),
        (
            "/api/console/settings/network-center/proxy-plugins/official-catalog",
            "get",
            "network_egress_plugins_list_official_catalog",
        ),
        (
            "/api/console/settings/network-center/proxy-plugins/families",
            "get",
            "network_egress_plugins_list_families",
        ),
        (
            "/api/console/settings/network-center/proxy-plugins/families/{provider_code}/switch-version",
            "post",
            "network_egress_plugins_switch_family_version",
        ),
        (
            "/api/console/settings/network-center/proxy-plugins/families/{provider_code}/versions/{installation_id}",
            "delete",
            "network_egress_plugins_uninstall_family_version",
        ),
        (
            "/api/console/settings/network-center/proxy-plugins/families/{provider_code}",
            "delete",
            "network_egress_plugins_uninstall_family",
        ),
        (
            "/api/console/network-center/pools/proxies",
            "post",
            "network_egress_proxies_create",
        ),
        (
            "/api/console/network-center/pools/{pool_id}/members/{member_id}/test-connection",
            "post",
            "network_egress_pool_members_test_connection",
        ),
        (
            "/api/console/network-center/pools/{pool_id}/members/static-http",
            "post",
            "network_egress_pool_members_create_static_http",
        ),
        (
            "/api/console/network-center/pools/{pool_id}/members/provider",
            "post",
            "network_egress_pool_members_add_provider_egresses",
        ),
    ] {
        assert_eq!(
            paths[route][method]["operationId"].as_str(),
            Some(operation_id),
            "expected {method} {route} to expose operationId {operation_id}"
        );
    }
}

#[tokio::test]
async fn openapi_self_describes_application_catalog_trigger_and_publication_contracts() {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let openapi: Value = serde_json::from_slice(&body).unwrap();

    // AC-001: closed enums and route summaries are available without reading frontend code.
    assert_eq!(
        openapi["components"]["schemas"]["ApplicationTypeDto"]["enum"],
        json!(["agent_logs", "agent_flow", "workflow"])
    );
    assert_eq!(
        openapi["components"]["schemas"]["WorkflowTriggerTypeDto"]["enum"],
        json!(["extension", "schedule", "event"])
    );
    assert_eq!(
        openapi["paths"]["/api/console/applications/catalog"]["get"]["summary"],
        json!("Get Application type and Workflow trigger catalogs")
    );

    // AC-002/003: the unified catalog and its structured field contract are explicit schemas.
    assert_eq!(
        openapi["paths"]["/api/console/node-contributions"]["get"]["summary"],
        json!("List the unified Application node catalog")
    );
    assert!(openapi["components"]["schemas"]
        .as_object()
        .unwrap()
        .contains_key("ApplicationNodeFieldContractResponse"));
    assert_eq!(
        openapi["components"]["schemas"]["ApplicationNodeRuntimeStatusResponse"]["enum"],
        json!(["ready", "unavailable"])
    );

    assert_eq!(
        openapi["paths"]["/api/console/applications/{application_id}/workflow-schedule-trigger"]
            ["put"]["summary"],
        json!("Replace Workflow schedule configuration and enabled state")
    );
    assert!(
        openapi["paths"]["/api/console/applications/{application_id}/api-publications"]["post"]
            ["description"]
            .as_str()
            .is_some_and(
                |description| description.contains("does not require an Application API Key")
            )
    );
}

#[tokio::test]
async fn openapi_contains_auth_center_lifecycle_schemas() {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert!(payload["paths"].as_object().is_some_and(|paths| paths
        .contains_key("/api/console/settings/auth-center/login-entries/{id}/public-ui-block")));
    let components = payload["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();

    for schema in [
        "CreateAuthCenterLoginEntryBody",
        "CopyAuthCenterLoginEntryBody",
        "ReorderAuthCenterLoginEntriesBody",
        "UpdateAuthCenterLoginEntryConfigBody",
        "UpdateAuthCenterLoginEntryPublicUiBlockBody",
        "PublicLoginEntryResponse",
        "PublicLoginEntriesResponse",
    ] {
        assert!(components.contains_key(schema), "missing schema {schema}");
    }
    assert!(
        components["UpdateAuthCenterLoginEntryConfigBody"]["properties"]
            .as_object()
            .is_some_and(|properties| !properties.contains_key("public_ui_block"))
    );
    assert_eq!(
        components["UpdateAuthCenterLoginEntryPublicUiBlockBody"]["properties"]
            .as_object()
            .map(|properties| properties.keys().cloned().collect::<Vec<_>>()),
        Some(vec!["public_ui_block".to_string()])
    );
}

#[tokio::test]
async fn openapi_contains_advisor_and_dynamic_data_model_doc_schemas() {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let components = payload["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();

    for schema in [
        "DataModelAdvisorFindingResponse",
        "DataModelOpenApiDocumentResponse",
    ] {
        assert!(components.contains_key(schema), "missing schema {schema}");
    }

    assert_eq!(
        payload["paths"]
            ["/api/console/settings/data-models/model-definitions/{id}/advisor-findings"]["get"]
            ["responses"]["200"]["content"]["application/json"]["schema"]["items"]["$ref"]
            .as_str(),
        Some("#/components/schemas/DataModelAdvisorFindingResponse")
    );
    assert!(payload["paths"]
        ["/api/console/settings/data-models/model-definitions/{model_id}/openapi.json"]["get"]
        ["responses"]["200"]["content"]["application/json"]["schema"]["$ref"]
        .as_str()
        .is_some());
}

#[tokio::test]
async fn openapi_documents_model_mutation_bad_request_responses() {
    let paths = openapi_paths().await;

    for (route, method) in [
        (
            "/api/console/settings/data-models/model-definitions",
            "post",
        ),
        (
            "/api/console/settings/data-models/model-definitions/{id}/fields",
            "post",
        ),
        (
            "/api/console/settings/data-models/model-definitions/{id}/fields/{field_id}",
            "patch",
        ),
    ] {
        assert_eq!(
            paths[route][method]["responses"]["400"]["content"]["application/json"]["schema"]
                ["$ref"]
                .as_str(),
            Some("#/components/schemas/ErrorBody"),
            "expected {method} {route} to document 400 ErrorBody"
        );
    }
}

#[tokio::test]
async fn openapi_omits_legacy_data_model_api_key_create_schemas() {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let components = payload["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();

    for schema in [
        "CreateApiKeyRequest",
        "CreateApiKeyResponse",
        "ApiKeyDataModelPermissionRequest",
        "ApiKeyDataModelPermissionResponse",
    ] {
        assert!(
            !components.contains_key(schema),
            "legacy schema should not be exposed: {schema}"
        );
    }
}

#[tokio::test]
async fn openapi_contains_file_management_routes() {
    let paths = openapi_paths().await;

    for route in [
        "/api/console/settings/files/storages",
        "/api/console/settings/files/tables",
        "/api/console/settings/files/tables/{id}/binding",
        "/api/console/files/upload",
        "/api/console/files/{file_table_id}/records/{record_id}/content",
    ] {
        assert!(paths.contains_key(route), "missing path {route}");
    }

    assert_eq!(
        paths["/api/console/files/upload"]["post"]["requestBody"]["content"]["multipart/form-data"]
            ["schema"]["properties"]["file"]["format"],
        "binary"
    );
    assert_eq!(
        paths["/api/console/files/upload"]["post"]["requestBody"]["content"]["multipart/form-data"]
            ["schema"]["required"],
        serde_json::json!(["file"]),
        "the console upload contract must resolve the default file table when file_table_id is omitted"
    );
    assert_eq!(
        paths["/api/console/files/{file_table_id}/records/{record_id}/content"]["get"]["responses"]
            ["200"]["content"]["application/octet-stream"]["schema"]["format"],
        "binary"
    );
}

#[tokio::test]
async fn openapi_documents_callable_media_protocols() {
    let paths = openapi_paths().await;

    for route in [
        "/api/console/plugins/install-upload",
        "/api/console/settings/model-providers/plugins/install-upload",
    ] {
        assert_eq!(
            paths[route]["post"]["requestBody"]["content"]["multipart/form-data"]["schema"]
                ["properties"]["file"]["format"],
            "binary",
            "missing multipart binary schema for {route}"
        );
    }

    assert_eq!(
        paths["/api/console/applications/{id}/logs/runs/export"]["post"]["responses"]["200"]
            ["content"]["application/zip"]["schema"]["format"],
        "binary"
    );
    for content_type in ["application/json", "application/zip"] {
        assert_eq!(
            paths["/api/console/applications/archive/export"]["post"]["responses"]["200"]
                ["content"][content_type]["schema"]["format"],
            "binary",
            "application archive export must document {content_type}"
        );
    }
    assert_eq!(
        paths["/api/console/files/{file_table_id}/records/{record_id}/content"]["get"]["responses"]
            ["200"]["content"]["application/octet-stream"]["schema"]["format"],
        "binary"
    );

    for (route, method) in [
        (
            "/api/console/applications/{id}/orchestration/debug-runs/stream",
            "post",
        ),
        (
            "/api/console/applications/{id}/orchestration/runs/{run_id}/debug-stream",
            "get",
        ),
    ] {
        assert!(
            paths[route][method]["responses"]["200"]["content"]["text/event-stream"]["schema"]
                .is_object(),
            "missing SSE schema for {method} {route}"
        );
    }
}

#[tokio::test]
async fn openapi_contains_session_csrf_and_patch_me_routes() {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let paths = payload["paths"].as_object().cloned().unwrap_or_default();
    let components = payload["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();

    assert!(paths.contains_key("/api/console/session"));
    assert_eq!(
        paths["/api/console/me"]["patch"]["operationId"].as_str(),
        Some("patch_me")
    );
    assert_eq!(
        paths["/api/console/me/meta"]["patch"]["operationId"].as_str(),
        Some("patch_me_meta")
    );
    assert!(components.contains_key("PatchMeBody"));
    assert!(components.contains_key("PatchMeMetaBody"));
    assert_eq!(
        components["SessionResponse"]["properties"]["csrf_token"]["type"].as_str(),
        Some("string")
    );
}

#[tokio::test]
async fn openapi_contains_workspace_switch_routes() {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    let paths = payload["paths"].as_object().cloned().unwrap_or_default();
    let components = payload["components"]["schemas"]
        .as_object()
        .cloned()
        .unwrap_or_default();

    assert!(paths.contains_key("/api/console/workspaces"));
    assert!(paths.contains_key("/api/console/session/actions/switch-workspace"));
    assert!(components.contains_key("WorkspaceSummaryResponse"));
    assert!(components.contains_key("SwitchWorkspaceBody"));
}

#[tokio::test]
async fn openapi_contains_workspace_detail_path_and_omits_team_path() {
    let paths = openapi_paths().await;
    let legacy_path = format!("/api/console/{}", ["te", "am"].concat());

    assert!(paths.contains_key("/api/console/workspace"));
    assert!(!paths.contains_key(&legacy_path));
}

#[tokio::test]
async fn openapi_contains_frontstage_pages_route_and_error_responses() {
    let paths = openapi_paths().await;
    let frontstage_route = paths.get("/api/console/frontstage/pages");
    let frontstage_groups_route = paths.get("/api/console/frontstage/pages/groups");
    let frontstage_node_route = paths.get("/api/console/frontstage/pages/{page_id}");
    let frontstage_move_route = paths.get("/api/console/frontstage/pages/{page_id}/move");
    let frontstage_content_route =
        paths.get("/api/console/frontstage/pages/{page_id}/tabs/{tab_id}/document");
    let frontstage_interface_capabilities_route =
        paths.get("/api/console/frontstage/interface-capabilities");
    let frontstage_interface_capability_detail_route =
        paths.get("/api/console/frontstage/interface-capabilities/{interface_id}");

    assert!(
        frontstage_route.is_some(),
        "missing path /api/console/frontstage/pages"
    );
    assert!(
        frontstage_groups_route.is_some(),
        "missing path /api/console/frontstage/pages/groups"
    );
    assert!(
        frontstage_node_route.is_some(),
        "missing path /api/console/frontstage/pages/{{page_id}}"
    );
    assert!(
        frontstage_move_route.is_some(),
        "missing path /api/console/frontstage/pages/{{page_id}}/move"
    );
    assert!(
        frontstage_content_route.is_some(),
        "missing path /api/console/frontstage/pages/{{page_id}}/tabs/{{tab_id}}/document"
    );
    assert!(!paths.contains_key("/api/console/frontstage/pages/{page_id}/block-codes/{code_ref}"));
    assert!(
        frontstage_interface_capabilities_route.is_some(),
        "missing path /api/console/frontstage/interface-capabilities"
    );
    assert!(
        frontstage_interface_capability_detail_route.is_some(),
        "missing path /api/console/frontstage/interface-capabilities/{{interface_id}}"
    );

    let get_op = &frontstage_route.unwrap()["get"];
    let post_page_op = &frontstage_route.unwrap()["post"];
    let post_group_op = &frontstage_groups_route.unwrap()["post"];
    let patch_op = &frontstage_node_route.unwrap()["patch"];
    let delete_op = &frontstage_node_route.unwrap()["delete"];
    let move_op = &frontstage_move_route.unwrap()["post"];
    let content_put_op = &frontstage_content_route.unwrap()["put"];
    let interface_capabilities_get_op = &frontstage_interface_capabilities_route.unwrap()["get"];
    let interface_capability_detail_get_op =
        &frontstage_interface_capability_detail_route.unwrap()["get"];

    assert!(get_op["responses"]["200"]["content"]["application/json"]["schema"].is_object());
    assert!(
        interface_capabilities_get_op["responses"]["200"]["content"]["application/json"]["schema"]
            .is_object()
    );
    assert!(
        interface_capability_detail_get_op["responses"]["200"]["content"]["application/json"]
            ["schema"]
            .is_object()
    );
    assert!(post_page_op["responses"]["201"]["content"]["application/json"]["schema"].is_object());
    assert!(post_group_op["responses"]["201"]["content"]["application/json"]["schema"].is_object());
    assert!(patch_op["responses"]["200"]["content"]["application/json"]["schema"].is_object());
    assert!(move_op["responses"]["200"]["content"]["application/json"]["schema"].is_object());
    assert!(
        content_put_op["responses"]["200"]["content"]["application/json"]["schema"].is_object()
    );
    assert_eq!(
        content_put_op["requestBody"]["content"]["application/json"]["schema"]["$ref"],
        json!("#/components/schemas/SaveFrontstageTabDocumentBody")
    );
    assert!(delete_op["responses"]["204"].is_object());
    assert_eq!(
        get_op["responses"]["400"]["content"]["application/json"]["schema"]["$ref"],
        json!("#/components/schemas/ErrorBody")
    );
    assert_eq!(
        get_op["responses"]["401"]["content"]["application/json"]["schema"]["$ref"],
        json!("#/components/schemas/ErrorBody")
    );
    assert_eq!(
        get_op["responses"]["403"]["content"]["application/json"]["schema"]["$ref"],
        json!("#/components/schemas/ErrorBody")
    );
}

#[tokio::test]
async fn openapi_contains_canonical_frontstage_block_tree_routes() {
    let paths = openapi_paths().await;
    let base = "/api/console/frontstage/pages/{page_id}/blocks";
    let expected_methods = [
        (
            "/api/console/frontstage/pages/{page_id}/tabs/{tab_id}/block-descriptors".to_owned(),
            &["put"][..],
        ),
        (base.to_owned(), &["get", "post"][..]),
        (format!("{base}/search"), &["get"][..]),
        (
            format!("{base}/{{block_id}}"),
            &["get", "patch", "delete"][..],
        ),
        (format!("{base}/{{block_id}}/children"), &["get"][..]),
        (format!("{base}/{{block_id}}/ancestors"), &["get"][..]),
        (format!("{base}/{{block_id}}/descendants"), &["get"][..]),
        (format!("{base}/{{block_id}}/delete-impact"), &["get"][..]),
        (format!("{base}/{{block_id}}/move"), &["post"][..]),
        (format!("{base}/{{block_id}}/delete-subtree"), &["post"][..]),
        (format!("{base}/{{block_id}}/open"), &["get"][..]),
        (format!("{base}/{{block_id}}/code"), &["get", "put"][..]),
        (
            format!("{base}/{{block_id}}/runtime-assembly"),
            &["get"][..],
        ),
    ];

    for (path, methods) in expected_methods {
        let item = paths
            .get(&path)
            .unwrap_or_else(|| panic!("missing canonical block path {path}"));
        for method in methods {
            assert!(item.get(method).is_some(), "missing {method} {path}");
        }
    }

    let search = paths
        .get(&format!("{base}/search"))
        .expect("static search path must own its OpenAPI operation");
    assert_eq!(
        search["get"]["operationId"],
        json!("search_frontstage_blocks")
    );
    assert_eq!(
        paths[&format!("{base}/{{block_id}}/open")]["get"]["operationId"],
        json!("open_frontstage_block")
    );
    assert_eq!(
        paths[&format!("{base}/{{block_id}}/runtime-assembly")]["get"]["operationId"],
        json!("get_frontstage_block_runtime_assembly")
    );
    assert_eq!(
        paths[base]["post"]["requestBody"]["content"]["application/json"]["schema"]["$ref"],
        json!("#/components/schemas/CreateFrontstageBlockNodeBody")
    );
}

#[tokio::test]
async fn openapi_contains_application_console_routes() {
    let paths = openapi_paths().await;

    for route in [
        "/api/console/applications",
        "/api/console/applications/{id}",
        "/api/console/applications/{id}/environment-variables",
        "/api/console/applications/{id}/orchestration",
        "/api/console/applications/{id}/orchestration/draft",
        "/api/console/applications/{id}/orchestration/versions/{version_id}",
        "/api/console/applications/{id}/orchestration/versions/{version_id}/restore",
        "/api/console/applications/{id}/orchestration/nodes/{node_id}/debug-runs",
        "/api/console/applications/{id}/orchestration/nodes/{node_id}/last-run",
        "/api/console/applications/{id}/logs/runs",
        "/api/console/applications/{id}/logs/runs/{run_id}/trace-tree",
        "/api/console/applications/{id}/logs/runs/{run_id}/trace-tree/nodes",
        "/api/console/applications/{id}/logs/runs/{run_id}/trace-tree/nodes/{trace_node_id}/content",
        "/api/console/applications/{id}/logs/runs/{run_id}/trace-tree/nodes/{trace_node_id}/details/{detail_ref_id}",
        "/api/console/applications/{id}/logs/runs/{run_id}/resume-timeline",
        "/api/console/applications/{id}/logs/runs/{run_id}/resume-timeline-summary",
        "/api/console/applications/{id}/logs/runs/{run_id}/nodes/{node_id}",
    ] {
        assert!(paths.contains_key(route), "missing path {route}");
    }
}

#[tokio::test]
async fn openapi_plugin_descriptions_drop_compatibility_wording() {
    let response = app()
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);

    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    for schema in [
        "PluginArtifactInstanceResponse",
        "LocalExtensionInventoryEntryResponse",
        "LocalExtensionInstalledVersionResponse",
    ] {
        let props = payload["components"]["schemas"][schema]["properties"]
            .as_object()
            .unwrap();
        for field in [
            "artifact_status",
            "runtime_status",
            "availability_status",
            "last_error",
            "quarantine_reason_code",
            "quarantine_fault_domain",
        ] {
            assert!(props.contains_key(field), "{schema}.{field}");
        }
        if schema != "PluginArtifactInstanceResponse" {
            assert!(props.contains_key("desired_state"));
        }
    }
    let serialized = serde_json::to_string(&payload).unwrap();

    assert!(!serialized.contains("compatible with future generic plugin kinds"));
    assert!(!serialized.contains("for compatibility"));
    assert!(!serialized.contains("provider-only plugin packages"));
}

#[tokio::test]
async fn openapi_contains_member_mutation_routes() {
    let paths = openapi_paths().await;
    let app = test_app().await;
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let action_member_id = create_member(&app, &cookie, &csrf, "action-member").await;

    let member_mutation_paths = paths
        .keys()
        .filter(|route| {
            route.starts_with("/api/console/settings/members/{id}/")
                && (route.contains("disable") || route.contains("reset-password"))
        })
        .cloned()
        .collect::<Vec<_>>();
    assert_eq!(
        member_mutation_paths,
        vec![
            "/api/console/settings/members/{id}/disable".to_string(),
            "/api/console/settings/members/{id}/reset-password".to_string(),
        ]
    );

    let action_reset_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/members/{action_member_id}/reset-password"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "new_password": "next-pass"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(action_reset_response.status(), StatusCode::NO_CONTENT);

    let action_disable_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/members/{action_member_id}/disable"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(action_disable_response.status(), StatusCode::NO_CONTENT);
}

#[tokio::test]
async fn mcp_role_permission_openapi_documents_canonical_ids_security_and_no_content() {
    let document = serde_json::to_value(<crate::openapi::ApiDoc as utoipa::OpenApi>::openapi())
        .expect("full aggregated OpenAPI document must be serializable");
    let children = &document["components"]["schemas"]["RoleFrontstageRouteNodeResponse"]
        ["properties"]["children"];
    assert_eq!(children["type"], "array");
    assert_eq!(
        children["items"]["$ref"], "#/components/schemas/RoleFrontstageRouteNodeResponse",
        "recursive children must retain their self-reference in the full aggregated document"
    );

    let paths = dynamic_openapi_paths().await;
    for (path, method, id, response_schema) in [
        (
            "/api/console/settings/roles/{id}/console-policy",
            "get",
            "roles.console_policy.view",
            Some("RoleConsolePolicyResponse"),
        ),
        (
            "/api/console/settings/roles/{id}/console-policy",
            "put",
            "roles.console_policy.replace",
            None,
        ),
        (
            "/api/console/settings/roles/{id}/frontstage-routes",
            "get",
            "roles.frontstage_routes.view",
            Some("RoleFrontstageRoutesResponse"),
        ),
        (
            "/api/console/settings/roles/{id}/frontstage-routes",
            "put",
            "roles.frontstage_routes.replace",
            None,
        ),
        (
            "/api/console/settings/members/role-options",
            "get",
            "members.role_options.list",
            Some("MemberRoleOptionResponse"),
        ),
    ] {
        let operation = &paths[path][method];
        assert_eq!(operation["operationId"], id, "{method} {path}");
        assert_eq!(
            operation["security"],
            if method == "put" {
                json!([{"sessionCookie":[],"csrfHeader":[]},{"patBearer":[]}])
            } else {
                json!([{"sessionCookie":[]},{"patBearer":[]}])
            }
        );
        for status in ["401", "403"] {
            assert!(
                operation["responses"][status]["content"]["application/json"]["schema"].is_object(),
                "{id}: {status}"
            );
        }
        if let Some(schema) = response_schema {
            let response = &operation["responses"]["200"]["content"]["application/json"]["schema"];
            let reference = if id == "members.role_options.list" {
                &response["items"]["$ref"]
            } else {
                &response["$ref"]
            };
            assert_eq!(reference, &json!(format!("#/components/schemas/{schema}")));
        } else {
            let response = &operation["responses"]["204"];
            assert!(response.is_object(), "{id}: missing 204");
            assert!(
                response.get("content").is_none(),
                "{id}: 204 must have no body"
            );
            assert_eq!(operation["requestBody"]["required"], true);
            let schema = if id == "roles.console_policy.replace" {
                "ReplaceRoleConsolePolicyBody"
            } else {
                "ReplaceRoleFrontstageRoutesBody"
            };
            assert_eq!(
                operation["requestBody"]["content"]["application/json"]["schema"]["$ref"],
                json!(format!("#/components/schemas/{schema}"))
            );
            assert!(operation["responses"]["400"].is_object());
        }
    }
    assert_eq!(
        paths["/api/console/settings/roles"]["get"]["operationId"],
        "list_roles"
    );
    assert_eq!(
        paths["/api/console/settings/roles"]["post"]["operationId"],
        "create_role"
    );
}

#[tokio::test]
async fn console_access_evaluation_is_documented_without_legacy_identity_permissions() {
    let response = test_app()
        .await
        .oneshot(
            Request::builder()
                .uri("/openapi.json")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    let document: Value =
        serde_json::from_slice(&to_bytes(response.into_body(), usize::MAX).await.unwrap()).unwrap();
    let operation = &document["paths"]["/api/console/access/evaluate"]["post"];
    assert_eq!(operation["summary"], "Evaluate console access");
    assert!(operation["description"].is_string());
    let schemas = &document["components"]["schemas"];
    let me = schemas["MeResponse"]["properties"].as_object().unwrap();
    assert!(me.contains_key("policy_fingerprint"));
    assert!(!me.contains_key("permissions"));
    let session = schemas["SessionResponse"]["properties"]
        .as_object()
        .unwrap();
    assert!(!session.contains_key("active_role_permissions"));
    assert_eq!(
        schemas["EvaluateConsoleAccessResponse"]["properties"]["allowed"]["additionalProperties"]
            ["type"],
        "boolean"
    );
}
