use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

pub const DEFAULT_SYSTEM_THEME_ID: &str = "default";
pub const DEFAULT_SYSTEM_THEME_NAME: &str = "Emerald Light";
pub const DEFAULT_PRIMARY_COLOR: &str = "#00ab73";
pub const DEFAULT_ACCENT_COLOR: &str = "#1677ff";
pub const DEFAULT_BG_PAGE: &str = "#f4f8f5";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeSurfaceTintMode {
    Auto,
    Custom,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeButtonStyle {
    Soft,
    Solid,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActiveSystemTheme {
    pub id: String,
    pub name: String,
    pub is_builtin: bool,
    pub primary_color: String,
    pub accent_color: String,
    pub surface_tint_mode: ThemeSurfaceTintMode,
    pub bg_page: Option<String>,
    pub button_style: ThemeButtonStyle,
}

impl Default for ActiveSystemTheme {
    fn default() -> Self {
        Self {
            id: DEFAULT_SYSTEM_THEME_ID.into(),
            name: DEFAULT_SYSTEM_THEME_NAME.into(),
            is_builtin: true,
            primary_color: DEFAULT_PRIMARY_COLOR.into(),
            accent_color: DEFAULT_ACCENT_COLOR.into(),
            surface_tint_mode: ThemeSurfaceTintMode::Custom,
            bg_page: Some(DEFAULT_BG_PAGE.into()),
            button_style: ThemeButtonStyle::Soft,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SystemThemePreset {
    pub id: String,
    pub name: String,
    pub description: String,
    pub primary_color: String,
    pub accent_color: String,
    pub surface_tint_mode: ThemeSurfaceTintMode,
    pub bg_page: Option<String>,
    pub button_style: ThemeButtonStyle,
    pub is_builtin: bool,
    pub is_active: bool,
    pub created_at: Option<String>,
    pub updated_at: Option<String>,
}

impl From<SystemThemePreset> for ActiveSystemTheme {
    fn from(preset: SystemThemePreset) -> Self {
        Self {
            id: preset.id,
            name: preset.name,
            is_builtin: preset.is_builtin,
            primary_color: preset.primary_color,
            accent_color: preset.accent_color,
            surface_tint_mode: preset.surface_tint_mode,
            bg_page: preset.bg_page,
            button_style: preset.button_style,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SystemThemePresetInput {
    pub name: String,
    #[serde(default)]
    pub description: String,
    pub primary_color: String,
    pub accent_color: String,
    pub surface_tint_mode: ThemeSurfaceTintMode,
    #[serde(default)]
    pub bg_page: Option<String>,
    pub button_style: ThemeButtonStyle,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DeleteThemePresetOutcome {
    Deleted,
    NotFound,
    IsActive,
}

#[async_trait]
pub trait SystemThemeRepository: Send + Sync {
    async fn list_system_theme_presets(&self) -> anyhow::Result<Vec<SystemThemePreset>>;
    async fn get_active_system_theme(&self) -> anyhow::Result<Option<SystemThemePreset>>;
    async fn create_system_theme_preset(
        &self,
        id: Uuid,
        input: &SystemThemePresetInput,
    ) -> anyhow::Result<SystemThemePreset>;
    async fn update_system_theme_preset(
        &self,
        id: Uuid,
        input: &SystemThemePresetInput,
    ) -> anyhow::Result<Option<SystemThemePreset>>;
    async fn delete_system_theme_preset(
        &self,
        id: Uuid,
    ) -> anyhow::Result<DeleteThemePresetOutcome>;
    async fn activate_system_theme_preset(
        &self,
        id: Option<Uuid>,
    ) -> anyhow::Result<Option<SystemThemePreset>>;
}
