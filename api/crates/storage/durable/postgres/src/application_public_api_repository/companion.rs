use anyhow::{ensure, Result};
use uuid::Uuid;

use crate::repositories::PgControlPlaneStore;

impl PgControlPlaneStore {
    pub async fn companion_known(
        &self,
        workspace: Uuid,
        publisher: &str,
        plugin: &str,
        code: &str,
    ) -> Result<bool> {
        Ok(sqlx::query_scalar(
            "select exists (select from plugin_workflow_bindings
             where workspace_id=$1 and publisher=$2 and plugin_code=$3 and contribution_code=$4)",
        )
        .bind(workspace)
        .bind(publisher)
        .bind(plugin)
        .bind(code)
        .fetch_one(self.pool())
        .await?)
    }

    /// Use the caller's portable-template transaction. A duplicate (including a
    /// tombstone) must abort provisioning, not commit an unbound application.
    pub async fn register_companion(
        &self,
        workspace: Uuid,
        publisher: &str,
        plugin: &str,
        code: &str,
        application: Uuid,
        paths: &[String],
    ) -> Result<()> {
        let result = sqlx::query(
            "insert into plugin_workflow_bindings
                (workspace_id, publisher, plugin_code, contribution_code, application_id, allowed_paths)
             select a.workspace_id, o.publisher, o.plugin_code, $4::text, a.id, $6
             from applications a cross join active_plugin_workflow_owners o
             where a.workspace_id=$1 and a.id=$5 and a.lifecycle_state='active'
               and a.application_type='workflow' and a.workflow_trigger_type='schedule'
               and o.publisher=$2 and o.plugin_code=$3
               and o.contributions @> jsonb_build_array(jsonb_build_object('code', $4::text))
             for share",
        )
        .bind(workspace).bind(publisher).bind(plugin).bind(code).bind(application).bind(paths)
        .execute(self.pool()).await?;
        ensure!(
            result.rows_affected() == 1,
            "managed workflow or active owner unavailable"
        );
        Ok(())
    }

    pub async fn companion_paths(&self, application: Uuid) -> Result<Option<Vec<String>>> {
        Ok(sqlx::query_scalar(
            "select coalesce(a.allowed_paths, '{}'::text[]) from plugin_workflow_bindings b
             left join active_plugin_workflows a using (application_id) where b.application_id=$1",
        )
        .bind(application)
        .fetch_optional(self.pool())
        .await?)
    }
}
