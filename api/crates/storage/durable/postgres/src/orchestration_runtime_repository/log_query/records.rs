use super::*;
use crate::runtime_record_repository::{append_filter_clause, to_runtime_model_metadata};
use sqlx::{Postgres, QueryBuilder};

impl VisibleLogApplications<'_> {
    async fn record_cursor_identity(
        &self,
        connection: &mut sqlx::PgConnection,
        query: &ApplicationLogRecordsQuery,
    ) -> Result<String> {
        let mut sql = QueryBuilder::<Postgres>::new("");
        self.append_ids(&mut sql);
        let ids = sql
            .build_query_scalar::<Uuid>()
            .fetch_all(connection)
            .await?;
        Ok(application_log_query_fingerprint(
            self.scope_id,
            &ids,
            query,
        ))
    }
}

pub(in crate::orchestration_runtime_repository) async fn records(
    store: &PgControlPlaneStore,
    scope_id: Uuid,
    actor_user_id: Uuid,
    visibility: &domain::ApplicationVisibilityPlan,
    application_ids: Option<&[Uuid]>,
    query: &ApplicationLogRecordsQuery,
) -> Result<ApplicationLogRecordsPage> {
    let lookahead = log_query_page_lookahead(query.limit)?;
    let limit = query.limit;
    let fields = application_log_query_fields();
    validate_application_log_query_filter(&query.filter)?;
    let field = fields
        .iter()
        .find(|f| f.field == query.sort_field && f.sortable)
        .ok_or_else(|| invalid("log_query_sort"))?;
    let mut metadata = to_runtime_model_metadata(
        control_plane_contracts::ports::ModelDefinitionRepository::list_model_definitions(
            store,
            Uuid::nil(),
        )
        .await?
        .into_iter()
        .find(|m| m.code == "application_run_log_tasks" && m.scope_id == domain::SYSTEM_SCOPE_ID)
        .ok_or_else(|| anyhow!("application_run_log_tasks metadata missing"))?,
    )?;
    // UUID columns are declared as display strings in legacy metadata. SQL
    // binding follows their persisted type, without changing field names.
    for field in &fields {
        if let Some(declared) = metadata.fields.iter_mut().find(|f| f.code == field.field) {
            if field.value_type == LogQueryValueType::Uuid {
                declared.field_kind = domain::ModelFieldKind::ManyToOne;
            }
        }
    }
    let visible = VisibleLogApplications {
        scope_id,
        actor_user_id,
        visibility,
        application_ids,
    };
    // The cursor and its page must observe the same applications/owners. The
    // ID-only fingerprint lookup is needed only to consume or issue a cursor.
    let mut tx = store.pool().begin().await?;
    sqlx::query("set transaction isolation level repeatable read read only")
        .execute(&mut *tx)
        .await?;
    let (identity, position) = if query.cursor.is_some() {
        let identity = visible.record_cursor_identity(&mut tx, query).await?;
        let position: Option<(Option<String>, Uuid)> = decode(query.cursor.as_deref(), &identity)?;
        (Some(identity), position)
    } else {
        (None, None)
    };
    let mut sql = QueryBuilder::<Postgres>::new(
        "select id,application_id,source_kind,source_id,source_client,source_session_id,source_task_id,native_run_id,log_conversation_id,requested_model_id,reasoning_effort,status,outcome,title,total_tokens,input_tokens,output_tokens,input_cache_hit_tokens,total_cost::text as total_cost,started_at,finished_at,created_at,updated_at from application_run_log_tasks where ",
    );
    visible.append_task_scope(&mut sql);
    append_filter_clause(&mut sql, &metadata, &query.filter)
        .map_err(|_| invalid("log_query_filter"))?;
    let column = format!("\"{}\"", field.field); // closed descriptor above, never arbitrary client SQL
    let direction = if query.descending { " desc" } else { " asc" };
    let comparison = if query.descending { " < " } else { " > " };
    if let Some((date, id)) = position {
        if let Some(date) = date {
            let date = time::OffsetDateTime::parse(&date, &Rfc3339)
                .map_err(|_| invalid("log_query_cursor"))?;
            sql.push(" and (")
                .push(&column)
                .push(comparison)
                .push_bind(date)
                .push(" or (")
                .push(&column)
                .push(" = ")
                .push_bind(date)
                .push(" and id")
                .push(comparison)
                .push_bind(id)
                .push(") or ")
                .push(&column)
                .push(" is null)");
        } else {
            sql.push(" and ")
                .push(&column)
                .push(" is null and id")
                .push(comparison)
                .push_bind(id);
        }
    }
    sql.push(" order by ")
        .push(&column)
        .push(direction)
        .push(" nulls last,id")
        .push(direction)
        .push(" limit ")
        .push_bind(lookahead);
    let mut rows = sql.build().fetch_all(&mut *tx).await?;
    let more = rows.len() > limit as usize;
    rows.truncate(limit as usize);
    let next_cursor = if more {
        let identity = match identity {
            Some(identity) => identity,
            None => visible.record_cursor_identity(&mut tx, query).await?,
        };
        rows.last()
            .map(|r| {
                encode(
                    (
                        optional_timestamp(r, &field.field)?,
                        r.try_get::<Uuid, _>("id")?,
                    ),
                    &identity,
                )
            })
            .transpose()?
    } else {
        None
    };
    tx.commit().await?;
    let items = rows.into_iter().map(summary).collect::<Result<Vec<_>>>()?;
    Ok(ApplicationLogRecordsPage { items, next_cursor })
}

pub(super) fn summary(r: sqlx::postgres::PgRow) -> Result<ApplicationLogRecordSummary> {
    Ok(ApplicationLogRecordSummary {
        record_id: r.try_get("id")?,
        application_id: r.try_get("application_id")?,
        source_kind: r.try_get("source_kind")?,
        source_id: r.try_get("source_id")?,
        source_client: r.try_get("source_client")?,
        source_session_id: r.try_get("source_session_id")?,
        source_task_id: r.try_get("source_task_id")?,
        native_run_id: r.try_get("native_run_id")?,
        log_conversation_id: r.try_get("log_conversation_id")?,
        requested_model_id: r.try_get("requested_model_id")?,
        reasoning_effort: r.try_get("reasoning_effort")?,
        status: r.try_get("status")?,
        outcome: r.try_get("outcome")?,
        title: r.try_get("title")?,
        total_tokens: r.try_get("total_tokens")?,
        input_tokens: r.try_get("input_tokens")?,
        output_tokens: r.try_get("output_tokens")?,
        input_cache_hit_tokens: r.try_get("input_cache_hit_tokens")?,
        total_cost: r.try_get("total_cost")?,
        cost_breakdown: ApplicationLogCostBreakdown {
            total_cost: r.try_get("total_cost")?,
        },
        started_at: timestamp(&r, "started_at")?,
        finished_at: optional_timestamp(&r, "finished_at")?,
        created_at: timestamp(&r, "created_at")?,
        updated_at: timestamp(&r, "updated_at")?,
        available_views: vec![
            ApplicationLogView::Conversation,
            ApplicationLogView::ClientTrajectory,
        ],
    })
}
