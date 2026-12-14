use super::*;

mod assistant_conversations;
mod conversation_projection;
mod monitoring;
mod run_conversation_message_items;
mod run_conversation_native_projection;
mod run_detail_summary;

mod cache_rates;
mod call_kind;
mod local_summary_successor;
mod rework;
mod task_projection;

mod rework_migration;

mod agent_logs;
mod native_log_deletion;

// The September and October migration fixtures predate applications.lifecycle_state
// (20261211090000), which the live editor reads when opening a draft.
async fn seed_historical_runtime_base(store: &PgControlPlaneStore) -> RuntimeSeedState {
    let workspace_id = seed_workspace(store, "logs-migration").await;
    let actor_user_id = seed_user(store, workspace_id, "runtime-owner").await;
    let application_id = Uuid::now_v7();
    let flow_id = Uuid::now_v7();
    let draft_id = Uuid::now_v7();
    let draft_updated_at = sqlx::query_scalar(
        "with app as (
            insert into applications(id,workspace_id,application_type,name,description,created_by,updated_by)
            values ($1,$2,'agent_flow','Historical flow','',$3,$3) returning id,scope_id
        ), flow as (
            insert into flows(id,application_id,scope_id,created_by,updated_by)
            select $4,id,scope_id,$3,$3 from app returning id,scope_id
        ) insert into flow_drafts(id,flow_id,scope_id,schema_version,document,created_by,updated_by)
          select $5,id,scope_id,'1flowbase.flow/v2','{}'::jsonb,$3,$3 from flow returning updated_at",
    )
    .bind(application_id).bind(workspace_id).bind(actor_user_id).bind(flow_id).bind(draft_id)
    .fetch_one(store.pool()).await.unwrap();
    RuntimeSeedState {
        workspace_id,
        actor_user_id,
        application_id,
        flow_id,
        draft_id,
        draft_updated_at,
    }
}
