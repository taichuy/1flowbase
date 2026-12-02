use control_plane_contracts::{
    ports::{
        ActiveSystemTheme, DeleteThemePresetOutcome, SystemThemePreset, SystemThemePresetInput,
        SystemThemeRepository, ThemeSurfaceTintMode, DEFAULT_SYSTEM_THEME_ID,
    },
    ControlPlaneContractError::{self, InvalidInput, NotFound},
};
use uuid::Uuid;

pub struct SystemThemeService<R>(R);

impl<R: SystemThemeRepository> SystemThemeService<R> {
    pub fn new(repository: R) -> Self {
        Self(repository)
    }

    pub async fn list(&self) -> anyhow::Result<Vec<SystemThemePreset>> {
        let mut presets = self.0.list_system_theme_presets().await?;
        let has_custom_active = presets.iter().any(|preset| preset.is_active);
        let builtin = ActiveSystemTheme::default();
        presets.insert(
            0,
            SystemThemePreset {
                id: builtin.id,
                name: builtin.name,
                description: String::new(),
                primary_color: builtin.primary_color,
                accent_color: builtin.accent_color,
                surface_tint_mode: builtin.surface_tint_mode,
                bg_page: builtin.bg_page,
                button_style: builtin.button_style,
                is_builtin: builtin.is_builtin,
                is_active: !has_custom_active,
                created_at: None,
                updated_at: None,
            },
        );
        Ok(presets)
    }

    pub async fn active(&self) -> anyhow::Result<ActiveSystemTheme> {
        Ok(self
            .0
            .get_active_system_theme()
            .await?
            .map(Into::into)
            .unwrap_or_default())
    }

    pub async fn create(&self, input: SystemThemePresetInput) -> anyhow::Result<SystemThemePreset> {
        let input = validate(input)?;
        self.0
            .create_system_theme_preset(Uuid::new_v4(), &input)
            .await
    }

    pub async fn update(
        &self,
        theme_id: &str,
        input: SystemThemePresetInput,
    ) -> anyhow::Result<SystemThemePreset> {
        let id = custom_id(theme_id)?;
        let input = validate(input)?;
        self.0
            .update_system_theme_preset(id, &input)
            .await?
            .ok_or_else(|| NotFound("theme_preset_not_found").into())
    }

    pub async fn delete(&self, theme_id: &str) -> anyhow::Result<()> {
        match self
            .0
            .delete_system_theme_preset(custom_id(theme_id)?)
            .await?
        {
            DeleteThemePresetOutcome::Deleted => Ok(()),
            DeleteThemePresetOutcome::NotFound => Err(NotFound("theme_preset_not_found").into()),
            DeleteThemePresetOutcome::IsActive => {
                Err(InvalidInput("cannot_delete_active_theme").into())
            }
        }
    }

    pub async fn activate(&self, theme_id: &str) -> anyhow::Result<ActiveSystemTheme> {
        if theme_id == DEFAULT_SYSTEM_THEME_ID {
            self.0.activate_system_theme_preset(None).await?;
            return Ok(ActiveSystemTheme::default());
        }
        self.0
            .activate_system_theme_preset(Some(custom_id(theme_id)?))
            .await?
            .map(Into::into)
            .ok_or_else(|| NotFound("theme_preset_not_found").into())
    }
}

fn custom_id(theme_id: &str) -> Result<Uuid, ControlPlaneContractError> {
    if theme_id == DEFAULT_SYSTEM_THEME_ID {
        return Err(InvalidInput("builtin_theme_immutable"));
    }
    Uuid::parse_str(theme_id).map_err(|_| InvalidInput("invalid_theme_id"))
}

/// Shared by portable-template preview and install. A portable definition must not
/// carry an explicit background that the Auto mode would silently discard.
pub(crate) fn normalize_portable_theme_preset(
    preset: &control_plane_contracts::portable_template::PortableThemePreset,
) -> Result<SystemThemePresetInput, ControlPlaneContractError> {
    if preset.surface_tint_mode == ThemeSurfaceTintMode::Auto && preset.bg_page.is_some() {
        return Err(InvalidInput("invalid_theme_bg_page"));
    }
    validate(SystemThemePresetInput {
        name: preset.name.clone(),
        description: preset.description.clone(),
        primary_color: preset.primary_color.clone(),
        accent_color: preset.accent_color.clone(),
        surface_tint_mode: preset.surface_tint_mode,
        bg_page: preset.bg_page.clone(),
        button_style: preset.button_style,
    })
}

fn validate(
    mut input: SystemThemePresetInput,
) -> Result<SystemThemePresetInput, ControlPlaneContractError> {
    input.name = input.name.trim().to_owned();
    if !(1..=60).contains(&input.name.chars().count()) {
        return Err(InvalidInput("invalid_theme_name"));
    }
    input.description = input.description.trim().to_owned();
    if input.description.chars().count() > 200 {
        return Err(InvalidInput("invalid_theme_description"));
    }
    input.primary_color =
        normalize_hex(&input.primary_color).ok_or(InvalidInput("invalid_theme_color"))?;
    input.accent_color =
        normalize_hex(&input.accent_color).ok_or(InvalidInput("invalid_theme_color"))?;
    input.bg_page = match input.surface_tint_mode {
        ThemeSurfaceTintMode::Auto => None,
        ThemeSurfaceTintMode::Custom => Some(
            input
                .bg_page
                .as_deref()
                .and_then(normalize_hex)
                .ok_or(InvalidInput("invalid_theme_bg_page"))?,
        ),
    };
    Ok(input)
}

fn normalize_hex(color: &str) -> Option<String> {
    let digits = color.strip_prefix('#')?;
    (digits.len() == 6 && digits.bytes().all(|byte| byte.is_ascii_hexdigit()))
        .then(|| color.to_ascii_lowercase())
}

#[cfg(test)]
#[path = "_tests/system_theme.rs"]
mod tests;
