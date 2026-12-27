use crate::PgControlPlaneStore;
use async_trait::async_trait;
use control_plane_contracts::ports::{MobileNavigation, MobileNavigationRepository};
use sqlx::types::Json;
use uuid::Uuid;

#[async_trait]
impl MobileNavigationRepository for PgControlPlaneStore {
    async fn mobile_navigation(&self, workspace_id: Uuid) -> anyhow::Result<MobileNavigation> {
        Ok(sqlx::query_scalar::<_, Json<MobileNavigation>>(
            "SELECT settings FROM workspace_mobile_navigation WHERE workspace_id = $1",
        )
        .bind(workspace_id)
        .fetch_optional(self.pool())
        .await?
        .map(|value| value.0)
        .unwrap_or_default())
    }

    async fn save_mobile_navigation(
        &self,
        workspace_id: Uuid,
        settings: &MobileNavigation,
    ) -> anyhow::Result<()> {
        sqlx::query(
            "INSERT INTO workspace_mobile_navigation (workspace_id, settings) VALUES ($1, $2)
                     ON CONFLICT (workspace_id) DO UPDATE SET settings = EXCLUDED.settings",
        )
        .bind(workspace_id)
        .bind(Json(settings))
        .execute(self.pool())
        .await?;
        Ok(())
    }
}
