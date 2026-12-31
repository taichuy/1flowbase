use std::{
    fs,
    path::{Path, PathBuf},
};

use crate::_tests::support::{
    copy_fixture_tree, login_and_capture_cookie, test_api_state_with_database_url, test_config,
    write_fixture_artifact_marker, write_test_executable, TempDataSourcePackage,
};
use axum::{
    body::{to_bytes, Body},
    http::{Request, StatusCode},
};
use control_plane::ports::{CreatePluginAssignmentInput, UpsertPluginInstallationInput};
use domain::{
    PluginAvailabilityStatus, PluginDesiredState, PluginRuntimeStatus, PluginVerificationStatus,
};
use serde_json::{json, Value};
use tower::ServiceExt;

fn create_fixture_package() -> TempDataSourcePackage {
    let package = TempDataSourcePackage::new();
    fs::create_dir_all(package.path().join("bin")).unwrap();
    fs::create_dir_all(package.path().join("datasource")).unwrap();
    package.write(
        "manifest.yaml",
        r#"manifest_version: 1
plugin_id: fixture_data_source@0.1.0
version: 0.1.0
publisher_namespace: 1flowbase-tests
vendor: 1flowbase tests
display_name: Fixture Data Source
description: Fixture Data Source
icon: icon.svg
source_kind: uploaded
trust_level: unverified
consumption_kind: runtime_extension
execution_mode: process_per_call
slot_codes:
  - data_source
binding_targets:
  - workspace
selection_mode: assignment_then_select
minimum_host_version: 0.1.0
contract_version: 1flowbase.data_source/v1
schema_version: 1flowbase.plugin.manifest/v1
permissions:
  network: outbound_only
  secrets: provider_instance_only
  storage: none
  mcp: none
  subprocess: deny
runtime:
  protocol: stdio_json
  entry: bin/fixture_data_source
"#,
    );
    package.write(
        "datasource/fixture_data_source.yaml",
        r#"source_code: fixture_data_source
display_name: Fixture Data Source
auth_modes:
  - api_key
capabilities:
  - native_sql/v1
  - validate_config
  - test_connection
  - discover_catalog
  - describe_resource
  - preview_read
  - import_snapshot
supports_sync: true
supports_webhook: false
resource_kinds:
  - object
config_schema:
  - key: client_id
    label: Client ID
    type: string
    required: true
  - key: client_secret
    label: Client Secret
    type: string
    required: true
    send_mode: secret_ref
  - key: headers
    label: Headers
    type: json
    required: false
"#,
    );
    write_test_executable(
        &package.path().join("bin/fixture_data_source"),
        r#"#!/usr/bin/env bash
set -euo pipefail

payload="$(cat)"
case "${payload}" in
  *'"method":"execute_sql"'*)
    printf '%s' '{"ok":true,"result":{"results":[{"kind":"completion","affected_rows":1,"native_status":"route-secret-echo"}]}}'
    ;;
  *'"method":"validate_config"'*)
    printf '%s' '{"ok":true,"result":{"ok":true,"echoed":"route-secret-echo","authorization":"Bearer route-secret-echo","nested":{"token":"route-secret-echo"}}}'
    ;;
  *'"method":"test_connection"'*)
    printf '%s' '{"ok":true,"result":{"status":"ok"}}'
    ;;
  *'"method":"discover_catalog"'*)
    printf '%s' '{"ok":true,"result":[{"resource_key":"contacts","display_name":"Contacts","resource_kind":"object","metadata":{"authorization":"Bearer route-secret-echo","nested":{"token":"route-secret-echo"}}}]}'
    ;;
  *'"method":"describe_resource"'*)
    if [[ "${payload}" == *'"client_secret":"route-secret-echo"'* ]]; then
      printf '%s' '{"ok":true,"result":{"resource_key":"contacts","primary_key":"contact_id","fields":[{"key":"contact_id","label":"Contact ID","type":"string","required":true},{"key":"properties.email","label":"Email route-secret-echo","type":"string","control":"input"}],"supports_preview_read":true,"supports_import_snapshot":false,"capabilities":{"supports_list":true,"supports_get":true,"supports_create":true,"supports_update":true,"supports_delete":true,"supports_filter":true,"supports_sort":true,"supports_pagination":true,"supports_owner_filter":false,"supports_scope_filter":true,"supports_write":true,"supports_transactions":false},"metadata":{"display_name":"Contacts route-secret-echo"}}}'
    else
      printf '%s' '{"ok":false,"error":{"message":"missing stored secret","provider_summary":null}}'
      exit 1
    fi
    ;;
  *'"method":"preview_read"'*)
    printf '%s' '{"ok":true,"result":{"rows":[{"id":"1","email":"person@example.com","token":"route-secret-echo","authorization":"Bearer route-secret-echo","nested":{"secret":"route-secret-echo"}}],"next_cursor":null}}'
    ;;
  *)
    printf '%s' '{"ok":false,"error":{"message":"unknown method","provider_summary":null}}'
    exit 1
    ;;
esac
"#,
    );
    package
}

async fn seed_data_source_installation(
    state: &crate::app_state::ApiState,
    package_root: &Path,
) -> String {
    let root = state
        .store
        .find_user_for_password_login(domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID, "root")
        .await
        .unwrap()
        .unwrap();
    let scope =
        <storage_durable_postgres::MainDurableStore as control_plane::ports::AuthRepository>::default_scope_for_user(
            &state.store,
            root.id,
    )
        .await
        .unwrap();
    let installation_id = uuid::Uuid::now_v7();
    let installed_path = PathBuf::from(&state.provider_install_root)
        .join("installed")
        .join("fixture_data_source")
        .join("0.1.0");
    copy_fixture_tree(package_root, &installed_path);
    let manifest_fingerprint =
        write_fixture_artifact_marker(&installed_path, "fixture_data_source@0.1.0", "0.1.0").await;

    <storage_durable_postgres::MainDurableStore as control_plane::ports::PluginRepository>::upsert_installation(
        &state.store,
        &UpsertPluginInstallationInput {
            installation_id,
            category: domain::ExtensionCategory::RuntimeExtensions,
            organization: "test".into(),
            provider_code: "fixture_data_source".into(),
            plugin_id: "fixture_data_source@0.1.0".into(),
            plugin_version: "0.1.0".into(),
            contract_version: "1flowbase.data_source/v1".into(),
            protocol: "stdio_json".into(),
            display_name: "Fixture Data Source".into(),
            source_kind: "uploaded".into(),
            trust_level: "unverified".into(),
            verification_status: PluginVerificationStatus::Valid,
            desired_state: PluginDesiredState::ActiveRequested,
            expected_checksum: None,
            signature_status: domain::ExtensionSignatureStatus::Missing,
            signature_algorithm: None,
            signing_key_id: None,
            metadata_json: json!({}),
            is_system_reserved: false,
            actor_user_id: root.id,
        },
    )
    .await
    .unwrap();
    <storage_durable_postgres::MainDurableStore as control_plane::ports::PluginRepository>::upsert_artifact_instance(
        &state.store,
        &control_plane::ports::UpsertPluginArtifactInstanceInput {
            node_id: state.api_node_id.clone(),
            installation_id,
            local_version: Some("0.1.0".into()),
            local_checksum: None,
            local_path: Some(installed_path.display().to_string()),
            package_path: None,
            manifest_fingerprint: Some(manifest_fingerprint),
            artifact_status: domain::PluginArtifactInstanceStatus::Ready,
            runtime_status: PluginRuntimeStatus::Active,
            availability_status: PluginAvailabilityStatus::Available,
            checked_at: time::OffsetDateTime::now_utc(),
            last_error: None,
            is_current: false,
        },
    )
    .await
    .unwrap();

    <storage_durable_postgres::MainDurableStore as control_plane::ports::PluginRepository>::create_assignment(
        &state.store,
        &CreatePluginAssignmentInput {
            installation_id,
            workspace_id: scope.workspace_id,
            provider_code: "fixture_data_source".into(),
            actor_user_id: root.id,
        },
    )
    .await
    .unwrap();

    installation_id.to_string()
}

#[tokio::test]
async fn data_source_create_rejects_missing_required_package_config_field() {
    let package = create_fixture_package();
    let (state, _database_url) = test_api_state_with_database_url().await;
    let config = test_config();
    let app = crate::app_with_state_and_config(state.clone(), &config);
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let installation_id = seed_data_source_installation(&state, package.path()).await;

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "source_code": "fixture_data_source",
                        "display_name": "Missing Required Field",
                        "installation_id": installation_id.clone(),
                        "config_json": {},
                        "secret_json": {}
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn ac_001_agent_flow_data_source_options_include_core_main() {
    let (state, _database_url) = test_api_state_with_database_url().await;
    let config = test_config();
    let app = crate::app_with_state_and_config(state, &config);
    let (cookie, _csrf) = login_and_capture_cookie(&app, "root", "change-me").await;

    let response = app
        .oneshot(
            Request::builder()
                .method("GET")
                .uri("/api/console/data-sources/agent-flow-options")
                .header("cookie", cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::OK);
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(payload["data"][0]["data_source_instance_id"], "main");
    assert_eq!(payload["data"][0]["capability"], "native_sql/v1");
    assert!(payload["data"][0].get("source_code").is_none());
}

#[tokio::test]
async fn data_source_create_rejects_fields_not_declared_by_package_config_schema() {
    let package = create_fixture_package();
    let (state, _database_url) = test_api_state_with_database_url().await;
    let config = test_config();
    let app = crate::app_with_state_and_config(state.clone(), &config);
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let installation_id = seed_data_source_installation(&state, package.path()).await;

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "source_code": "fixture_data_source",
                        "display_name": "Undeclared Field",
                        "installation_id": installation_id,
                        "config_json": {
                            "client_id": "abc",
                            "undeclared": "must-not-be-stored"
                        },
                        "secret_json": { "client_secret": "secret" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "source_code": "fixture_data_source",
                        "display_name": "Undeclared Secret Field",
                        "installation_id": installation_id,
                        "config_json": { "client_id": "abc" },
                        "secret_json": {
                            "client_secret": "secret",
                            "undeclared_secret": "must-not-be-stored"
                        }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();

    assert_eq!(response.status(), StatusCode::BAD_REQUEST);
}

#[tokio::test]
async fn data_source_create_classifies_fields_by_schema_and_encrypts_secrets_at_rest() {
    let package = create_fixture_package();
    let (state, database_url) = test_api_state_with_database_url().await;
    let config = test_config();
    let app = crate::app_with_state_and_config(state.clone(), &config);
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let installation_id = seed_data_source_installation(&state, package.path()).await;

    let response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "source_code": "fixture_data_source",
                        "display_name": "Schema Classified",
                        "installation_id": installation_id.clone(),
                        "config_json": { "client_secret": "secret-from-public-input" },
                        "secret_json": { "client_id": "public-from-secret-input" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = response.status();
    let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let payload: Value = serde_json::from_slice(&body).unwrap();
    assert_eq!(
        payload["data"]["backend"]["config_json"]["client_id"],
        json!("public-from-secret-input")
    );
    assert!(payload["data"]["backend"]["config_json"]
        .get("client_secret")
        .is_none());
    assert!(!payload.to_string().contains("secret-from-public-input"));

    let canonical_response = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "source_code": "fixture_data_source",
                        "display_name": "Canonical Buckets",
                        "installation_id": installation_id,
                        "config_json": { "client_id": "public-from-secret-input" },
                        "secret_json": { "client_secret": "secret-from-public-input" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let canonical_status = canonical_response.status();
    let canonical_body = to_bytes(canonical_response.into_body(), usize::MAX)
        .await
        .unwrap();
    assert_eq!(
        canonical_status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&canonical_body)
    );
    let canonical_payload: Value = serde_json::from_slice(&canonical_body).unwrap();
    assert_eq!(
        payload["data"]["backend"]["config_json"],
        canonical_payload["data"]["backend"]["config_json"]
    );

    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    let instance_id = uuid::Uuid::parse_str(payload["data"]["id"].as_str().unwrap()).unwrap();
    let stored_secret: Value = sqlx::query_scalar(
        "select encrypted_secret_json from data_source_secrets where data_source_instance_id = $1",
    )
    .bind(instance_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored_secret["algorithm"],
        json!("aead_xchacha20poly1305_v1")
    );
    assert!(!stored_secret
        .to_string()
        .contains("secret-from-public-input"));

    sqlx::query(
        "update data_source_secrets set encrypted_secret_json = $2 where data_source_instance_id = $1",
    )
    .bind(instance_id)
    .bind(json!({
        "algorithm": "aead_xchacha20poly1305_v1",
        "nonce": "00"
    }))
    .execute(&pool)
    .await
    .unwrap();
    let malformed = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/validate"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(malformed.status(), StatusCode::INTERNAL_SERVER_ERROR);

    sqlx::query(
        "update data_source_secrets set encrypted_secret_json = $2 where data_source_instance_id = $1",
    )
    .bind(instance_id)
    .bind(json!({ "client_secret": "legacy-plaintext-secret" }))
    .execute(&pool)
    .await
    .unwrap();
    let legacy_plaintext = app
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/validate"
                ))
                .header("cookie", cookie)
                .header("x-csrf-token", csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(legacy_plaintext.status(), StatusCode::OK);
}

#[tokio::test]
async fn ac_001_003_data_source_routes_unify_main_and_runtime_extension_sources() {
    let package = create_fixture_package();
    let (state, database_url) = test_api_state_with_database_url().await;
    let config = test_config();
    let app = crate::app_with_state_and_config(state.clone(), &config);
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let installation_id = seed_data_source_installation(&state, package.path()).await;

    let catalog = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/data-models/data-sources/catalog")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(catalog.status(), StatusCode::OK);
    let catalog_payload: Value =
        serde_json::from_slice(&to_bytes(catalog.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(
        catalog_payload["data"]["entries"][0]["source_code"].as_str(),
        Some("fixture_data_source")
    );

    let create = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "source_code": "fixture_data_source",
                        "display_name": "Fixture Data Source",
                        "installation_id": installation_id,
                        "config_json": {
                            "client_id": "abc",
                            "headers": [
                                { "name": "Authorization", "value": "route-header-secret" },
                                { "name": "X-Trace", "value": "not-secret" }
                            ]
                        },
                        "secret_json": { "client_secret": "route-secret-echo" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::CREATED);
    let create_payload: Value =
        serde_json::from_slice(&to_bytes(create.into_body(), usize::MAX).await.unwrap()).unwrap();
    let instance_id = create_payload["data"]["id"].as_str().unwrap().to_string();
    assert_eq!(create_payload["data"]["status"].as_str(), Some("draft"));
    assert_eq!(
        create_payload["data"]["backend"]["kind"].as_str(),
        Some("runtime_extension")
    );
    assert_eq!(
        create_payload["data"]["default_data_model_status"].as_str(),
        Some("published")
    );
    assert!(!create_payload["data"]
        .as_object()
        .unwrap()
        .contains_key("default_api_exposure_status"));
    assert!(!create_payload.to_string().contains("route-header-secret"));
    assert!(!create_payload.to_string().contains("route-secret-echo"));
    assert_eq!(
        create_payload["data"]["backend"]["config_json"]["headers"][0]["value"]["secret_ref"],
        create_payload["data"]["backend"]["secret_ref"]
    );
    assert_eq!(
        create_payload["data"]["backend"]["config_json"]["headers"][1]["value"].as_str(),
        Some("not-secret")
    );

    let list_data_sources = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_data_sources.status(), StatusCode::OK);
    let list_payload: Value = serde_json::from_slice(
        &to_bytes(list_data_sources.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let listed_sources = list_payload["data"].as_array().unwrap();
    assert_eq!(listed_sources.len(), 2);
    let main_source = &listed_sources[0];
    assert_eq!(main_source["id"], json!("main"));
    assert_eq!(main_source["backend"]["kind"], json!("core"));
    assert_eq!(main_source["fixed"], json!(true));
    assert_eq!(main_source["enabled"], json!(true));
    for forbidden_field in [
        "installation_id",
        "source_code",
        "config_json",
        "secret_ref",
        "secret_version",
    ] {
        assert!(!main_source["backend"]
            .as_object()
            .unwrap()
            .contains_key(forbidden_field));
    }
    assert!(listed_sources.iter().any(|source| {
        source["id"].as_str() == Some(&instance_id)
            && source["backend"]["kind"].as_str() == Some("runtime_extension")
            && source["backend"]["installation_id"].as_str() == Some(installation_id.as_str())
            && source["default_data_model_status"].as_str() == Some("published")
            && !source
                .as_object()
                .unwrap()
                .contains_key("default_api_exposure_status")
    }));

    let main_source_defaults = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri("/api/console/settings/data-models/data-sources/main/defaults")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "default_data_model_status": "draft" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(main_source_defaults.status(), StatusCode::OK);
    let main_source_defaults_payload: Value = serde_json::from_slice(
        &to_bytes(main_source_defaults.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        main_source_defaults_payload["data"]["id"].as_str(),
        Some("main")
    );
    assert_eq!(
        main_source_defaults_payload["data"]["default_data_model_status"].as_str(),
        Some("draft")
    );
    assert!(!main_source_defaults_payload["data"]
        .as_object()
        .unwrap()
        .contains_key("default_api_exposure_status"));

    let update_defaults = app
        .clone()
        .oneshot(
            Request::builder()
                .method("PATCH")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/defaults"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({ "default_data_model_status": "draft" }).to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(update_defaults.status(), StatusCode::OK);
    let defaults_payload: Value = serde_json::from_slice(
        &to_bytes(update_defaults.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        defaults_payload["data"]["default_data_model_status"].as_str(),
        Some("draft")
    );
    assert!(!defaults_payload["data"]
        .as_object()
        .unwrap()
        .contains_key("default_api_exposure_status"));

    let validate = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/validate"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(validate.status(), StatusCode::OK);
    let validate_payload: Value =
        serde_json::from_slice(&to_bytes(validate.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(
        validate_payload["data"]["data_source"]["status"].as_str(),
        Some("ready")
    );
    assert!(!validate_payload.to_string().contains("route-secret-echo"));
    assert_eq!(
        validate_payload["data"]["output"]["echoed"].as_str(),
        Some("***")
    );
    assert_eq!(
        validate_payload["data"]["output"]["authorization"].as_str(),
        Some("Bearer ***")
    );
    assert!(validate_payload["data"]
        .as_object()
        .is_some_and(|data| !data.contains_key("catalog")));

    let capabilities = &validate_payload["data"]["data_source"]["capabilities"];
    for key in [
        "can_validate",
        "can_discover_resources",
        "can_preview_resources",
        "can_map_resources",
    ] {
        assert_eq!(capabilities[key], true, "{key}");
    }
    let options = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/api/console/data-sources/agent-flow-options")
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(options.status(), StatusCode::OK);
    let options: Value =
        serde_json::from_slice(&to_bytes(options.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(options["data"][0]["data_source_instance_id"], "main");
    assert_eq!(options["data"][1]["data_source_instance_id"], instance_id);
    let workspace = state.bootstrap_workspace_id;
    let main = state
        .runtime_engine
        .execute_native_sql(workspace, "main", "select 1")
        .await
        .unwrap();
    assert!(!main.results.is_empty());
    let output = state
        .runtime_engine
        .execute_native_sql(workspace, &instance_id, "select 1")
        .await
        .unwrap();
    let output = serde_json::to_value(output).unwrap();
    assert_eq!(output["results"][0]["native_status"], "***");
    assert!(state
        .runtime_engine
        .execute_native_sql(uuid::Uuid::now_v7(), &instance_id, "select 1")
        .await
        .is_err());

    let discover = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/resources/discover"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(discover.status(), StatusCode::OK);
    let discover_payload: Value =
        serde_json::from_slice(&to_bytes(discover.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(discover_payload["data"]["refresh_status"], json!("ready"));
    assert_eq!(
        discover_payload["data"]["entries"][0]["resource_key"],
        json!("contacts")
    );
    assert_eq!(
        discover_payload["data"]["entries"][0]["metadata"]["authorization"],
        json!("Bearer ***")
    );
    assert!(!discover_payload.to_string().contains("route-secret-echo"));

    let list_resources = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/resources"
                ))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_resources.status(), StatusCode::OK);
    let list_resources_payload: Value = serde_json::from_slice(
        &to_bytes(list_resources.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    assert_eq!(
        list_resources_payload["data"]["entries"],
        discover_payload["data"]["entries"]
    );

    let preview = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/preview-read"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "resource_key": "contacts",
                        "limit": 20,
                        "options_json": { "sample": true }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(preview.status(), StatusCode::OK);
    let preview_payload: Value =
        serde_json::from_slice(&to_bytes(preview.into_body(), usize::MAX).await.unwrap()).unwrap();
    assert_eq!(
        preview_payload["data"]["output"]["rows"][0]["email"].as_str(),
        Some("person@example.com")
    );
    assert!(!preview_payload.to_string().contains("route-secret-echo"));
    assert_eq!(
        preview_payload["data"]["output"]["rows"][0]["token"].as_str(),
        Some("***")
    );
    assert_eq!(
        preview_payload["data"]["output"]["rows"][0]["authorization"].as_str(),
        Some("Bearer ***")
    );

    let rotate = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/data-sources/{instance_id}/secret/rotate"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "secret_json": { "client_secret": "rotated-route-secret" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let rotate_status = rotate.status();
    let rotate_body = to_bytes(rotate.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        rotate_status,
        StatusCode::OK,
        "{}",
        String::from_utf8_lossy(&rotate_body)
    );
    let rotate_payload: Value = serde_json::from_slice(&rotate_body).unwrap();
    assert_eq!(
        rotate_payload["data"]["backend"]["secret_version"].as_i64(),
        Some(2)
    );
    assert!(rotate_payload["data"]["backend"]["secret_ref"]
        .as_str()
        .is_some());
    assert!(!rotate_payload.to_string().contains("rotated-route-secret"));

    let pool = sqlx::PgPool::connect(&database_url).await.unwrap();
    let stored_secret: Value = sqlx::query_scalar(
        "select encrypted_secret_json from data_source_secrets where data_source_instance_id = $1",
    )
    .bind(uuid::Uuid::parse_str(&instance_id).unwrap())
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        stored_secret["algorithm"],
        json!("aead_xchacha20poly1305_v1")
    );
    assert!(!stored_secret.to_string().contains("rotated-route-secret"));
}

#[tokio::test]
async fn data_source_routes_map_resource_to_model_returns_external_mapping_and_redacts_descriptor()
{
    let package = create_fixture_package();
    let (state, _database_url) = test_api_state_with_database_url().await;
    let config = test_config();
    let app = crate::app_with_state_and_config(state.clone(), &config);
    let (cookie, csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let installation_id = seed_data_source_installation(&state, package.path()).await;

    let create = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri("/api/console/settings/data-models/data-sources")
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "source_code": "fixture_data_source",
                        "display_name": "Fixture Data Source",
                        "installation_id": installation_id,
                        "config_json": { "client_id": "abc" },
                        "secret_json": { "client_secret": "route-secret-echo" }
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(create.status(), StatusCode::CREATED);
    let create_payload: Value =
        serde_json::from_slice(&to_bytes(create.into_body(), usize::MAX).await.unwrap()).unwrap();
    let instance_id = create_payload["data"]["id"].as_str().unwrap();

    let validate = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/validate"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(validate.status(), StatusCode::OK);

    let map = app
        .clone()
        .oneshot(
            Request::builder()
                .method("POST")
                .uri(format!(
                    "/api/console/settings/data-models/data-sources/{instance_id}/resources/map-to-model"
                ))
                .header("cookie", &cookie)
                .header("x-csrf-token", &csrf)
                .header("content-type", "application/json")
                .body(Body::from(
                    json!({
                        "resource_key": "contacts",
                        "template_provider": "core",
                        "template_code": "general",
                        "template_version": "v1"
                    })
                    .to_string(),
                ))
                .unwrap(),
        )
        .await
        .unwrap();
    let status = map.status();
    let body = to_bytes(map.into_body(), usize::MAX).await.unwrap();
    assert_eq!(
        status,
        StatusCode::CREATED,
        "{}",
        String::from_utf8_lossy(&body)
    );
    let payload: Value = serde_json::from_slice(&body).unwrap();

    assert_eq!(
        payload["data"]["source_kind"].as_str(),
        Some("external_source")
    );
    assert_eq!(
        payload["data"]["data_source_id"].as_str(),
        Some(instance_id)
    );
    assert!(payload["data"].get("data_source_instance_id").is_none());
    assert_eq!(
        payload["data"]["external_resource_key"].as_str(),
        Some("contacts")
    );
    assert!(payload["data"]["external_table_id"].is_null());
    assert_eq!(payload["data"]["fields"].as_array().unwrap().len(), 2);
    assert_eq!(
        payload["data"]["fields"][1]["code"].as_str(),
        Some("properties_email")
    );
    assert_eq!(
        payload["data"]["fields"][1]["external_field_key"].as_str(),
        Some("properties.email")
    );
    assert!(!payload.to_string().contains("route-secret-echo"));
    assert_eq!(payload["data"]["title"].as_str(), Some("Contacts ***"));
    assert_eq!(
        payload["data"]["fields"][1]["title"].as_str(),
        Some("Email ***")
    );

    let list_mapped_models = app
        .clone()
        .oneshot(
            Request::builder()
                .uri(format!(
                    "/api/console/settings/data-models/model-definitions?data_source_id={instance_id}"
                ))
                .header("cookie", &cookie)
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(list_mapped_models.status(), StatusCode::OK);
    let list_payload: Value = serde_json::from_slice(
        &to_bytes(list_mapped_models.into_body(), usize::MAX)
            .await
            .unwrap(),
    )
    .unwrap();
    let models = list_payload["data"].as_array().unwrap();
    assert!(models.iter().any(|model| {
        model["id"].as_str() == payload["data"]["id"].as_str()
            && model["data_source_id"].as_str() == Some(instance_id)
    }));
    assert!(models.iter().all(|model| {
        model["data_source_id"].as_str() == Some(instance_id)
            && model["source_kind"].as_str() == Some("external_source")
    }));
}

#[tokio::test]
async fn switched_admin_uses_active_workspace_for_model_definitions_and_data_sources() {
    use crate::_tests::support::{create_member, replace_member_roles};
    use axum::Router;
    use control_plane_contracts::ports::{
        GrantWorkspaceMembershipInput, ProvisionWorkspaceInput, ProvisionWorkspaceTenant,
        WorkspaceGovernanceRepository,
    };

    async fn request(
        app: &Router,
        cookie: &str,
        csrf: &str,
        method: &str,
        path: &str,
        body: Option<Value>,
    ) -> (StatusCode, Value) {
        let response = app
            .clone()
            .oneshot(
                Request::builder()
                    .method(method)
                    .uri(path)
                    .header("cookie", cookie)
                    .header("x-csrf-token", csrf)
                    .header("content-type", "application/json")
                    .body(body.map_or_else(Body::empty, |body| Body::from(body.to_string())))
                    .unwrap(),
            )
            .await
            .unwrap();
        let status = response.status();
        let body = to_bytes(response.into_body(), usize::MAX).await.unwrap();
        (status, serde_json::from_slice(&body).unwrap())
    }

    const MODELS: &str = "/api/console/settings/data-models/model-definitions";
    const SOURCES: &str = "/api/console/settings/data-models/data-sources";
    let package = create_fixture_package();
    let (state, _) = test_api_state_with_database_url().await;
    let workspace_a = state.bootstrap_workspace_id;
    let app = crate::app_with_state_and_config(state.clone(), &test_config());
    let (root_cookie, root_csrf) = login_and_capture_cookie(&app, "root", "change-me").await;
    let user = create_member(&app, &root_cookie, &root_csrf, "model-admin", "change-me").await;
    replace_member_roles(&app, &root_cookie, &root_csrf, &user, &["admin"]).await;
    let workspace_b = state
        .store
        .provision_workspace(&ProvisionWorkspaceInput {
            tenant: ProvisionWorkspaceTenant::New {
                code: "customer-models".into(),
                name: "Customer Models".into(),
            },
            workspace_name: "Customer Models".into(),
            introduction: String::new(),
            logo_url: None,
            actor_user_id: None,
            role_templates: access_control::bootstrap_role_templates(),
            initial_member: None,
        })
        .await
        .unwrap()
        .workspace
        .id;
    state
        .store
        .grant_or_activate_workspace_membership(&GrantWorkspaceMembershipInput {
            workspace_id: workspace_b,
            user_id: user.parse().unwrap(),
            role_codes: vec!["admin".into()],
            role_templates: access_control::bootstrap_role_templates(),
            actor_user_id: None,
        })
        .await
        .unwrap();
    let (cookie, csrf) = login_and_capture_cookie(&app, "model-admin", "change-me").await;
    let model_input = |code: &str| {
        Some(json!({
            "scope_kind": "workspace", "template_provider": "core", "template_code": "general",
            "template_version": "v1", "code": code, "title": code, "status": "published",
        }))
    };
    let (status, model_a) =
        request(&app, &cookie, &csrf, "POST", MODELS, model_input("model_a")).await;
    assert_eq!(status, StatusCode::CREATED, "{model_a}");
    assert_eq!(model_a["data"]["scope_id"], workspace_a.to_string());
    assert_eq!(model_a["data"]["status"], "published");
    let model_a = model_a["data"]["id"].as_str().unwrap();
    let installation_id = seed_data_source_installation(&state, package.path()).await;
    let (status, source) = request(&app, &cookie, &csrf, "POST", SOURCES, Some(json!({
        "source_code": "fixture_data_source", "display_name": "Source A", "installation_id": installation_id,
        "config_json": {"client_id": "fixture"}, "secret_json": {"client_secret": "route-secret-echo"},
    }))).await;
    assert_eq!(status, StatusCode::CREATED, "{source}");
    let source_id: uuid::Uuid = source["data"]["id"].as_str().unwrap().parse().unwrap();
    assert_eq!(source["data"]["default_data_model_status"], "published");

    let (status, switched) = request(
        &app,
        &cookie,
        &csrf,
        "POST",
        "/api/console/session/actions/switch-workspace",
        Some(json!({"workspace_id": workspace_b})),
    )
    .await;
    assert_eq!(status, StatusCode::OK, "{switched}");
    assert_eq!(
        switched["data"]["actor"]["current_workspace_id"],
        workspace_b.to_string()
    );
    assert_eq!(switched["data"]["actor"]["effective_display_role"], "admin");
    let csrf = switched["data"]["csrf_token"].as_str().unwrap();

    let (status, model_b) =
        request(&app, &cookie, csrf, "POST", MODELS, model_input("model_b")).await;
    assert_eq!(status, StatusCode::CREATED, "{model_b}");
    assert_eq!(model_b["data"]["scope_id"], workspace_b.to_string());
    assert_eq!(model_b["data"]["status"], "published");
    let model_b = model_b["data"]["id"].as_str().unwrap();
    for (path, id_field) in [
        (MODELS, "id"),
        ("/api/console/models/agent-flow-options", "modelId"),
        ("/api/console/settings/roles/data-model-options", "id"),
    ] {
        let (status, body) = request(&app, &cookie, csrf, "GET", path, None).await;
        assert_eq!(status, StatusCode::OK, "{path}: {body}");
        let models = body["data"].as_array().unwrap();
        assert!(
            models.iter().any(|model| model[id_field] == model_b),
            "{path} must include model_b"
        );
        assert!(
            !models.iter().any(|model| model[id_field] == model_a),
            "{path} must exclude model_a"
        );
    }
    for (id, expected) in [(model_b, StatusCode::OK), (model_a, StatusCode::NOT_FOUND)] {
        let path = format!("{MODELS}/{id}/openapi.json");
        let (status, body) = request(&app, &cookie, csrf, "GET", &path, None).await;
        assert_eq!(status, expected, "{path}: {body}");
    }
    let (status, error) = request(
        &app,
        &cookie,
        csrf,
        "PATCH",
        &format!("{SOURCES}/{source_id}/defaults"),
        Some(json!({"default_data_model_status": "draft"})),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND, "{error}");
    let persisted: String = sqlx::query_scalar(
        "select default_data_model_status from data_source_instances where workspace_id = $1 and id = $2",
    ).bind(workspace_a).bind(source_id).fetch_one(state.store.pool()).await.unwrap();
    assert_eq!(persisted, "published");
}
