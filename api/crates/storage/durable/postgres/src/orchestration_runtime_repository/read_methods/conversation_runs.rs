use super::*;

impl PgControlPlaneStore {
    pub(super) async fn list_application_conversation_runs_page(
        &self,
        application_id: Uuid,
        input: control_plane_contracts::ports::ListApplicationConversationRunsPageInput,
    ) -> Result<control_plane_contracts::ports::ApplicationConversationRunsPage> {
        let limit = input.limit.clamp(1, 50);
        // Membership, owner cutoff and both page edges must see the same snapshot.
        let rows = sqlx::query(include_str!("conversation_turns.sql"))
            .bind(application_id)
            .bind(&input.external_conversation_id)
            .bind(input.around_run_id)
            .bind(input.before_run_id)
            .bind(input.after_run_id)
            .bind(limit)
            .fetch_all(self.pool())
            .await?;
        let Some(first) = rows.first() else {
            return Ok(empty_application_conversation_runs_page());
        };
        let has_before = first.try_get("has_before")?;
        let has_after = first.try_get("has_after")?;
        let opening_contexts = if input.before_run_id.is_none() && input.after_run_id.is_none() {
            self.application_run_conversation_context_items(application_id, first.try_get("opening_id")?)
                .await?
        } else {
            Vec::new()
        };
        let items = rows
            .into_iter()
            .map(|row| {
                let query = application_run_log_current_input_text(&row, "query")?;
                let mut summary = map_application_conversation_run_summary(row)?;
                summary.query = query;
                Ok(summary)
            })
            .collect::<Result<Vec<_>>>()?;
        Ok(control_plane_contracts::ports::ApplicationConversationRunsPage {
            opening_contexts,
            before_cursor: items.first().map(|run| run.id),
            after_cursor: items.last().map(|run| run.id),
            has_before,
            has_after,
            items,
        })
    }

    pub(super) fn application_runs_page_order_by(
        sort_by: Option<&str>,
        sort_order: Option<&str>,
    ) -> String {
        let sort_by = sort_by.unwrap_or("created_at").to_ascii_lowercase();
        let sort_order = sort_order.unwrap_or("desc").to_ascii_lowercase();
        let field = match sort_by.as_str() {
            "started_at" => "started_at",
            "finished_at" => "finished_at",
            "updated_at" => "updated_at",
            "created_at" => "created_at",
            _ => "created_at",
        };
        let direction = match sort_order.as_str() {
            "asc" => "asc",
            _ => "desc",
        };

        format!("{field} {direction}, id {direction}")
    }
}
