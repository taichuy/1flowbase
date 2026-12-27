use axum::http::{Method, StatusCode};
use control_plane::{
    agent_logs::AgentLogsService,
    navigation_cache::{NavigationCache, NavigationCacheDomain},
    ports::{
        AgentLogsBatch, ApplicationPublicationRepository, SetApplicationApiEnabledInput,
        AGENT_LOGS_SCHEMA_VERSION,
    },
};
use domain::ApplicationType;
use serde_json::{json, Value};
use uuid::Uuid;

use super::{
    fixture::{request, scope_body, scope_path, Fixture, Session},
    TARGET,
};

const RECORDS: &str = "/api/console/applications/logs/records/query";
const CONVERSATIONS: &str = "/api/console/applications/logs/conversations/query";

async fn ingest(f: &Fixture, application_id: Uuid) -> Uuid {
    f.state
        .store
        .set_application_api_enabled(&SetApplicationApiEnabledInput {
            actor_user_id: f.root_id,
            application_id,
            api_enabled: true,
        })
        .await
        .unwrap();
    let event = serde_json::from_value(json!({
        "event_id": "answer", "source_session_id": "session", "source_task_id": "turn",
        "sequence": 1, "occurred_at": "2026-10-11T00:00:00Z", "kind": "assistant",
        "phase": "final_answer", "content": "scope-test answer", "raw": {}
    }))
    .unwrap();
    let batch = AgentLogsBatch {
        schema_version: AGENT_LOGS_SCHEMA_VERSION.into(),
        source_id: format!("scope-{application_id}"),
        source_client: "codex".into(),
        events: vec![event],
    };
    let result = AgentLogsService::new(f.state.store.clone())
        .ingest(
            application_id,
            f.state.bootstrap_workspace_id,
            Uuid::now_v7(),
            batch,
        )
        .await
        .unwrap();
    assert_eq!(result.record_ids.len(), 1);
    result.record_ids[0]
}

fn records(page: &Value) -> Vec<(Uuid, Uuid)> {
    let mut rows: Vec<_> = page["data"]["items"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| {
            (
                serde_json::from_value(row["application_id"].clone()).unwrap(),
                serde_json::from_value(row["record_id"].clone()).unwrap(),
            )
        })
        .collect();
    rows.sort_unstable();
    rows
}

async fn assert_implicit_pages(f: &Fixture, member: &Session, expected: &[(Uuid, Uuid)]) {
    let mut expected = expected.to_vec();
    expected.sort_unstable();
    for path in [RECORDS, CONVERSATIONS] {
        let page = request(
            &f.app,
            Method::POST,
            path,
            Some(member),
            Some(json!({})),
            StatusCode::OK,
        )
        .await;
        assert_eq!(records(&page), expected, "{path}");
        if path == CONVERSATIONS {
            assert_eq!(
                page["data"]["total"],
                json!(expected.len()),
                "hidden conversations must not contribute to the total"
            );
        }
    }
}

// Use the cache's public load contract, not its internal key/generation encoding.
// A durable log read alone would still pass if the PUT forgot to invalidate navigation.
async fn console_cache_probe(f: &Fixture, on_miss: Uuid) -> Uuid {
    NavigationCache(f.state.infrastructure.cache_store())
        .load(
            NavigationCacheDomain::ConsoleRoutes,
            f.state.bootstrap_workspace_id,
            "test:role-application-scope",
            async { Ok(on_miss) },
        )
        .await
        .unwrap()
}

#[tokio::test]
async fn log_pages_and_warm_cache_follow_replacement_on_the_same_session() {
    let f = Fixture::new().await;
    f.role(TARGET).await;
    f.policy(
        TARGET,
        "system.applications",
        json!([
            {"kind":"row", "operation_id":"query_log_records", "scope":"scope_all"},
            {"kind":"row", "operation_id":"query_log_conversations", "scope":"scope_all"}
        ]),
    )
    .await;
    let member = f.member("scope-log-reader", TARGET).await;
    let workspace = f.state.bootstrap_workspace_id;
    let a = f
        .application(workspace, ApplicationType::AgentLogs, "Log A")
        .await;
    let b = f
        .application(workspace, ApplicationType::AgentLogs, "Log B")
        .await;
    let row_a = (a, ingest(&f, a).await);
    let row_b = (b, ingest(&f, b).await);
    let path = scope_path(TARGET);
    let put = |body| {
        request(
            &f.app,
            Method::PUT,
            &path,
            Some(&f.root),
            Some(body),
            StatusCode::OK,
        )
    };
    let query = |body| {
        request(
            &f.app,
            Method::POST,
            RECORDS,
            Some(&member),
            Some(body),
            StatusCode::OK,
        )
    };

    // No independent list grant; both records are real and otherwise readable.
    request(
        &f.app,
        Method::GET,
        "/api/console/applications",
        Some(&member),
        None,
        StatusCode::FORBIDDEN,
    )
    .await;
    assert_implicit_pages(&f, &member, &[row_a, row_b]).await;
    let selected = put(scope_body("agent_logs", "allowlist", &[a])).await;
    assert_eq!(selected["data"]["role_code"], TARGET);
    assert_eq!(selected["data"]["rules"][4]["mode"], "allowlist");
    assert_eq!(selected["data"]["rules"][4]["application_ids"], json!([a]));
    let page = super::fixture::page(&f, TARGET, "agent_logs").await;
    let selected_apps = page["data"]["items"].as_array().unwrap();
    assert_eq!(selected_apps.len(), 2);
    let item = selected_apps
        .iter()
        .find(|item| item["id"] == json!(a))
        .unwrap();
    assert_eq!(
        item,
        &json!({"updated_at":item["updated_at"],"selected":true,"shared":false,
            "id": a, "name": "Log A", "description": "Log A description", "kind":"agent_logs","api_enabled":true,"extension_method":null,"extension_slug":null,
            "application_type": "agent_logs", "workflow_trigger_type": null
        })
    );
    assert_implicit_pages(&f, &member, &[row_a]).await;
    assert_eq!(
        records(&query(json!({"application_ids":[a]})).await),
        [row_a]
    );
    assert!(records(&query(json!({"application_ids":[]})).await).is_empty());
    assert!(records(&query(json!({"filter":{"application_id":{"$eq":b}}})).await).is_empty());
    // Explicit selection checks every ID even when the filter matches only the permitted one.
    request(
        &f.app,
        Method::POST,
        RECORDS,
        Some(&member),
        Some(json!({"application_ids":[a,b],"filter":{"id":{"$eq":row_a.1}}})),
        StatusCode::FORBIDDEN,
    )
    .await;

    let warm = Uuid::now_v7();
    let fresh = Uuid::now_v7();
    assert_eq!(console_cache_probe(&f, warm).await, warm);
    assert_eq!(
        console_cache_probe(&f, fresh).await,
        warm,
        "precondition: the value was actually cached"
    );
    let empty = put(scope_body("agent_logs", "allowlist", &[])).await;
    assert_eq!(empty["data"]["role_code"], TARGET);
    assert_eq!(empty["data"]["rules"][4]["mode"], "allowlist");
    assert_eq!(empty["data"]["rules"][4]["application_ids"], json!([]));
    assert!(empty["data"].get("applications").is_none());
    assert_eq!(
        console_cache_probe(&f, fresh).await,
        fresh,
        "PUT did not invalidate the workspace console cache"
    );
    assert_implicit_pages(&f, &member, &[]).await;
    let read = request(
        &f.app,
        Method::GET,
        &path,
        Some(&f.root),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(read, empty);

    // Unrestricted drops selected IDs; only the existing operation grant now bounds this query.
    let unrestricted = put(scope_body("agent_logs", "unrestricted", &[b])).await;
    assert_eq!(unrestricted["data"]["role_code"], TARGET);
    assert_eq!(unrestricted["data"]["rules"][4]["mode"], "unrestricted");
    assert_eq!(
        unrestricted["data"]["rules"][4]["application_ids"],
        json!([])
    );
    assert!(
        super::fixture::page(&f, TARGET, "agent_logs").await["data"]["items"]
            .as_array()
            .unwrap()
            .iter()
            .all(|i| i["selected"] == false)
    );
    let read = request(
        &f.app,
        Method::GET,
        &path,
        Some(&f.root),
        None,
        StatusCode::OK,
    )
    .await;
    assert_eq!(read, unrestricted);
    assert_implicit_pages(&f, &member, &[row_a, row_b]).await;
}
