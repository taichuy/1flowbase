use super::*;
use control_plane_contracts::ports::ThemeButtonStyle;
use std::sync::Mutex;

#[derive(Default)]
struct Repository(Mutex<Vec<SystemThemePreset>>);

#[async_trait::async_trait]
impl SystemThemeRepository for Repository {
    async fn list_system_theme_presets(&self) -> anyhow::Result<Vec<SystemThemePreset>> {
        Ok(self.0.lock().unwrap().clone())
    }

    async fn get_active_system_theme(&self) -> anyhow::Result<Option<SystemThemePreset>> {
        Ok(self
            .0
            .lock()
            .unwrap()
            .iter()
            .find(|preset| preset.is_active)
            .cloned())
    }

    async fn create_system_theme_preset(
        &self,
        id: Uuid,
        input: &SystemThemePresetInput,
    ) -> anyhow::Result<SystemThemePreset> {
        let preset = SystemThemePreset {
            id: id.to_string(),
            name: input.name.clone(),
            description: input.description.clone(),
            primary_color: input.primary_color.clone(),
            accent_color: input.accent_color.clone(),
            surface_tint_mode: input.surface_tint_mode,
            bg_page: input.bg_page.clone(),
            button_style: input.button_style,
            is_builtin: false,
            is_active: false,
            created_at: None,
            updated_at: None,
        };
        self.0.lock().unwrap().push(preset.clone());
        Ok(preset)
    }

    async fn update_system_theme_preset(
        &self,
        _: Uuid,
        _: &SystemThemePresetInput,
    ) -> anyhow::Result<Option<SystemThemePreset>> {
        panic!("unexpected repository update")
    }

    async fn delete_system_theme_preset(
        &self,
        id: Uuid,
    ) -> anyhow::Result<DeleteThemePresetOutcome> {
        let presets = self.0.lock().unwrap();
        let found = presets.iter().find(|preset| preset.id == id.to_string());
        Ok(match found {
            Some(preset) if preset.is_active => DeleteThemePresetOutcome::IsActive,
            Some(_) => panic!("unexpected deletion of inactive preset"),
            None => DeleteThemePresetOutcome::NotFound,
        })
    }

    async fn activate_system_theme_preset(
        &self,
        id: Option<Uuid>,
    ) -> anyhow::Result<Option<SystemThemePreset>> {
        let id = id.map(|id| id.to_string());
        let mut presets = self.0.lock().unwrap();
        for preset in &mut *presets {
            preset.is_active = Some(&preset.id) == id.as_ref();
        }
        Ok(presets.iter().find(|preset| preset.is_active).cloned())
    }
}

fn input() -> SystemThemePresetInput {
    SystemThemePresetInput {
        name: "  Ocean \n".into(),
        description: " Cool hues ".into(),
        primary_color: "#FFa123".into(),
        accent_color: "#abcD10".into(),
        surface_tint_mode: ThemeSurfaceTintMode::Custom,
        bg_page: Some("#AbC123".into()),
        button_style: ThemeButtonStyle::Solid,
    }
}

fn invalid<T: std::fmt::Debug>(result: anyhow::Result<T>, code: &'static str) {
    assert!(
        matches!(result.unwrap_err().downcast_ref(), Some(ControlPlaneContractError::InvalidInput(actual)) if *actual == code)
    );
}

#[tokio::test]
async fn validates_and_normalizes_inputs_at_creation() {
    let service = SystemThemeService::new(Repository::default());
    let preset = service.create(input()).await.unwrap();
    assert_eq!(preset.name, "Ocean");
    assert_eq!(preset.description, "Cool hues");
    assert_eq!(preset.primary_color, "#ffa123");
    assert_eq!(preset.accent_color, "#abcd10");
    assert_eq!(preset.bg_page.as_deref(), Some("#abc123"));
    let auto = SystemThemePresetInput {
        surface_tint_mode: ThemeSurfaceTintMode::Auto,
        bg_page: Some("ignored".into()),
        ..input()
    };
    assert_eq!(service.create(auto).await.unwrap().bg_page, None);

    for name in ["  ".to_owned(), "色".repeat(61)] {
        invalid(
            service
                .create(SystemThemePresetInput { name, ..input() })
                .await,
            "invalid_theme_name",
        );
    }
    invalid(
        service
            .create(SystemThemePresetInput {
                description: "色".repeat(201),
                ..input()
            })
            .await,
        "invalid_theme_description",
    );
    for color in ["abc123", "#abc", "#abcdef00", " #abcdef", "#abcdeg"] {
        invalid(
            service
                .create(SystemThemePresetInput {
                    primary_color: color.into(),
                    ..input()
                })
                .await,
            "invalid_theme_color",
        );
    }
    invalid(
        service
            .create(SystemThemePresetInput {
                accent_color: "#xyz123".into(),
                ..input()
            })
            .await,
        "invalid_theme_color",
    );
    for bg_page in [None, Some("#123".into())] {
        invalid(
            service
                .create(SystemThemePresetInput { bg_page, ..input() })
                .await,
            "invalid_theme_bg_page",
        );
    }
    assert_eq!(service.list().await.unwrap().len(), 3);
}

#[tokio::test]
async fn built_in_is_first_and_immutable_and_active_preset_cannot_be_deleted() {
    let service = SystemThemeService::new(Repository::default());
    let default = ActiveSystemTheme::default();
    assert_eq!(service.active().await.unwrap(), default);
    let first = service
        .create(SystemThemePresetInput {
            name: "Zinc".into(),
            ..input()
        })
        .await
        .unwrap();
    let second = service.create(input()).await.unwrap();
    let list = service.list().await.unwrap();
    assert_eq!(list[0].id, DEFAULT_SYSTEM_THEME_ID);
    assert!(list[0].is_active && list[0].is_builtin);
    assert_eq!(list[1..], [first, second.clone()]);
    invalid(
        service.update(DEFAULT_SYSTEM_THEME_ID, input()).await,
        "builtin_theme_immutable",
    );
    invalid(
        service.delete(DEFAULT_SYSTEM_THEME_ID).await,
        "builtin_theme_immutable",
    );
    invalid(service.activate("not-a-uuid").await, "invalid_theme_id");
    let active = service.activate(&second.id).await.unwrap();
    assert_eq!(active.id, second.id);
    assert_eq!(service.active().await.unwrap(), active);
    assert!(!service.list().await.unwrap()[0].is_active);
    invalid(
        service.delete(&second.id).await,
        "cannot_delete_active_theme",
    );
    assert_eq!(
        service.activate(DEFAULT_SYSTEM_THEME_ID).await.unwrap(),
        default
    );
    assert!(service.list().await.unwrap()[0].is_active);
}
