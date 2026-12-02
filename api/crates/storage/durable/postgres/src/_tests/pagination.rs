use control_plane_contracts::{
    application_public_runtime::{
        ApplicationPublishedFlowRunRepository, ListAssistantConversationsInput,
    },
    ports::{
        ListApplicationRunsPageInput, ListModelProviderRequestLogsPageInput,
        OrchestrationRuntimeRepository,
    },
    ControlPlaneContractError,
};
use sqlx::postgres::PgPoolOptions;
use uuid::Uuid;

use crate::PgControlPlaneStore;

fn assert_pre_sql_boundary<T>(consumer: &str, page_size: i64, result: anyhow::Result<T>) {
    let error = result
        .err()
        .unwrap_or_else(|| panic!("{consumer}: unexpectedly succeeded at size {page_size}"));
    if page_size == 1 {
        assert!(
            matches!(
                error.downcast_ref::<sqlx::Error>(),
                Some(sqlx::Error::PoolClosed)
            ),
            "{consumer}: representable offset did not reach SQL: {error:#}"
        );
    } else {
        assert_eq!(
            error.downcast_ref::<ControlPlaneContractError>(),
            Some(&ControlPlaneContractError::InvalidInput("pagination")),
            "{consumer}: overflow did not map before SQL: {error:#}"
        );
    }
}

#[tokio::test]
async fn storage_pagination_maps_overflow_before_sql() {
    // No database is needed: reaching the query path deterministically fails on pool acquisition.
    let pool = PgPoolOptions::new()
        .min_connections(0)
        .connect_lazy("postgres://postgres@127.0.0.1:1/postgres")
        .unwrap();
    let store = PgControlPlaneStore::new(pool);
    store.close().await;
    let id = Uuid::nil();
    let page = i64::MAX;

    // Size 1 is representable; size 2 overflows. Neither size is clamped.
    for page_size in [1, 2] {
        let runs = ListApplicationRunsPageInput {
            page,
            page_size,
            created_after: None,
            sort_by: None,
            sort_order: None,
        };
        assert_pre_sql_boundary(
            "application runs",
            page_size,
            store.list_application_runs_page(id, runs.clone()).await,
        );
        assert_pre_sql_boundary(
            "application run logs",
            page_size,
            store.list_application_run_logs_page(id, runs).await,
        );
        assert_pre_sql_boundary(
            "assistant conversations",
            page_size,
            store
                .list_assistant_conversations(&ListAssistantConversationsInput {
                    workspace_id: id,
                    application_id: id,
                    actor_user_id: id,
                    page,
                    page_size,
                })
                .await,
        );
        assert_pre_sql_boundary(
            "model provider request logs",
            page_size,
            store
                .list_model_provider_request_logs_page(ListModelProviderRequestLogsPageInput {
                    scope_id: id,
                    flow_run_id: None,
                    user_id: None,
                    application_name: None,
                    provider_instance_id: None,
                    model_id: None,
                    status: None,
                    zero_output_only: false,
                    started_after: None,
                    started_before: None,
                    page,
                    page_size,
                })
                .await,
        );
    }
}
