use crate::PgControlPlaneStore;
use async_trait::async_trait;
use control_plane_contracts::ports::{
    DeleteThemePresetOutcome, SystemThemePreset, SystemThemePresetInput, SystemThemeRepository,
    ThemeButtonStyle, ThemeSurfaceTintMode,
};
use sqlx::{postgres::PgRow, Row};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};
use uuid::Uuid;

#[async_trait]
impl SystemThemeRepository for PgControlPlaneStore {
    async fn list_system_theme_presets(&self) -> anyhow::Result<Vec<SystemThemePreset>> {
        sqlx::query("SELECT * FROM system_theme_presets ORDER BY created_at ASC, id ASC")
            .fetch_all(self.pool())
            .await?
            .into_iter()
            .map(preset)
            .collect()
    }

    async fn get_active_system_theme(&self) -> anyhow::Result<Option<SystemThemePreset>> {
        sqlx::query("SELECT * FROM system_theme_presets WHERE is_active = TRUE")
            .fetch_optional(self.pool())
            .await?
            .map(preset)
            .transpose()
    }

    async fn create_system_theme_preset(
        &self,
        id: Uuid,
        input: &SystemThemePresetInput,
    ) -> anyhow::Result<SystemThemePreset> {
        let row = write_preset(
            "INSERT INTO system_theme_presets (id, name, description, primary_color, accent_color, surface_tint_mode, bg_page, button_style)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8) RETURNING *",
            id,
            input,
        )
        .fetch_one(self.pool())
        .await?;
        preset(row)
    }

    async fn update_system_theme_preset(
        &self,
        id: Uuid,
        input: &SystemThemePresetInput,
    ) -> anyhow::Result<Option<SystemThemePreset>> {
        write_preset(
            "UPDATE system_theme_presets SET name = $2, description = $3, primary_color = $4, accent_color = $5,
             surface_tint_mode = $6, bg_page = $7, button_style = $8, updated_at = NOW() WHERE id = $1 RETURNING *",
            id,
            input,
        )
        .fetch_optional(self.pool())
        .await?
        .map(preset)
        .transpose()
    }

    async fn delete_system_theme_preset(
        &self,
        id: Uuid,
    ) -> anyhow::Result<DeleteThemePresetOutcome> {
        let active = sqlx::query_scalar::<_, bool>(
            "WITH target AS (SELECT is_active FROM system_theme_presets WHERE id = $1 FOR UPDATE),
                  deleted AS (DELETE FROM system_theme_presets WHERE id = $1 AND NOT (SELECT is_active FROM target))
             SELECT is_active FROM target",
        )
        .bind(id)
        .fetch_optional(self.pool())
        .await?;
        Ok(match active {
            Some(true) => DeleteThemePresetOutcome::IsActive,
            Some(false) => DeleteThemePresetOutcome::Deleted,
            None => DeleteThemePresetOutcome::NotFound,
        })
    }

    async fn activate_system_theme_preset(
        &self,
        id: Option<Uuid>,
    ) -> anyhow::Result<Option<SystemThemePreset>> {
        let mut tx = self.pool().begin().await?;
        // Serialize switches even without a current active row to lock.
        sqlx::query("LOCK TABLE system_theme_presets IN SHARE ROW EXCLUSIVE MODE")
            .execute(&mut *tx)
            .await?;
        sqlx::query("UPDATE system_theme_presets SET is_active = FALSE, updated_at = NOW() WHERE is_active = TRUE")
            .execute(&mut *tx)
            .await?;
        let active = if let Some(id) = id {
            let row = sqlx::query("UPDATE system_theme_presets SET is_active = TRUE, updated_at = NOW() WHERE id = $1 RETURNING *")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;
            let Some(row) = row else {
                tx.rollback().await?;
                return Ok(None);
            };
            Some(preset(row)?)
        } else {
            None
        };
        tx.commit().await?;
        Ok(active)
    }
}

fn write_preset(
    sql: &'static str,
    id: Uuid,
    input: &SystemThemePresetInput,
) -> sqlx::query::Query<'static, sqlx::Postgres, sqlx::postgres::PgArguments> {
    sqlx::query(sql)
        .bind(id)
        .bind(&input.name)
        .bind(&input.description)
        .bind(&input.primary_color)
        .bind(&input.accent_color)
        .bind(match input.surface_tint_mode {
            ThemeSurfaceTintMode::Auto => "auto",
            ThemeSurfaceTintMode::Custom => "custom",
        })
        .bind(&input.bg_page)
        .bind(match input.button_style {
            ThemeButtonStyle::Soft => "soft",
            ThemeButtonStyle::Solid => "solid",
        })
}

fn preset(row: PgRow) -> anyhow::Result<SystemThemePreset> {
    Ok(SystemThemePreset {
        id: row.try_get::<Uuid, _>("id")?.to_string(),
        name: row.try_get("name")?,
        description: row.try_get("description")?,
        primary_color: row.try_get("primary_color")?,
        accent_color: row.try_get("accent_color")?,
        surface_tint_mode: match row.try_get("surface_tint_mode")? {
            "auto" => ThemeSurfaceTintMode::Auto,
            "custom" => ThemeSurfaceTintMode::Custom,
            value => anyhow::bail!("invalid stored surface_tint_mode: {value}"),
        },
        bg_page: row.try_get("bg_page")?,
        button_style: match row.try_get("button_style")? {
            "soft" => ThemeButtonStyle::Soft,
            "solid" => ThemeButtonStyle::Solid,
            value => anyhow::bail!("invalid stored button_style: {value}"),
        },
        is_builtin: false,
        is_active: row.try_get("is_active")?,
        created_at: Some(
            row.try_get::<OffsetDateTime, _>("created_at")?
                .format(&Rfc3339)?,
        ),
        updated_at: Some(
            row.try_get::<OffsetDateTime, _>("updated_at")?
                .format(&Rfc3339)?,
        ),
    })
}
