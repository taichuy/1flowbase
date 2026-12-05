use control_plane_contracts::{
    ports::{SystemBranding, SystemBrandingRepository},
    ControlPlaneContractError,
};

pub struct SystemBrandingService<R>(R);

impl<R: SystemBrandingRepository> SystemBrandingService<R> {
    pub fn new(repository: R) -> Self {
        Self(repository)
    }

    pub async fn read(&self) -> anyhow::Result<SystemBranding> {
        self.0.get_system_branding().await
    }

    pub async fn save(&self, value: SystemBranding) -> anyhow::Result<SystemBranding> {
        if value.system_name.trim().is_empty() || value.system_name.chars().count() > 100 {
            return Err(ControlPlaneContractError::InvalidInput("invalid_system_name").into());
        }
        if value.system_description.chars().count() > 500 {
            return Err(
                ControlPlaneContractError::InvalidInput("invalid_system_description").into(),
            );
        }
        // Logo uploads travel with the form as a data URL; the default stays a static asset, and
        // an empty string clears the logo.
        if !value.logo_url.is_empty()
            && value.logo_url != "/icon.svg"
            && ![
                "data:image/png;base64,",
                "data:image/jpeg;base64,",
                "data:image/svg+xml;base64,",
            ]
            .iter()
            .any(|prefix| value.logo_url.starts_with(prefix))
        {
            return Err(ControlPlaneContractError::InvalidInput("invalid_system_logo").into());
        }
        if value.logo_url.len() > 750_000 {
            return Err(ControlPlaneContractError::InvalidInput("system_logo_too_large").into());
        }
        // Filing HTML is administrator-authored display content and is stored verbatim.
        self.0.save_system_branding(&value).await?;
        Ok(value)
    }
}

#[cfg(test)]
mod tests {
    use super::SystemBrandingService;
    use async_trait::async_trait;
    use control_plane_contracts::ports::{SystemBranding, SystemBrandingRepository};
    use std::sync::Mutex;

    struct MemoryBrandingRepo(Mutex<SystemBranding>);

    #[async_trait]
    impl SystemBrandingRepository for MemoryBrandingRepo {
        async fn get_system_branding(&self) -> anyhow::Result<SystemBranding> {
            Ok(self.0.lock().unwrap().clone())
        }

        async fn save_system_branding(&self, value: &SystemBranding) -> anyhow::Result<()> {
            *self.0.lock().unwrap() = value.clone();
            Ok(())
        }
    }

    #[tokio::test]
    async fn save_accepts_empty_default_and_supported_data_urls_and_rejects_invalid_logos() {
        let service = SystemBrandingService::new(MemoryBrandingRepo(Mutex::new(
            SystemBranding::default(),
        )));
        let valid_cases = [
            "",
            "/icon.svg",
            "data:image/png;base64,AAAA",
            "data:image/jpeg;base64,AAAA",
            "data:image/svg+xml;base64,PHN2Zy8+",
        ];
        for logo_url in valid_cases {
            let saved = service
                .save(SystemBranding {
                    logo_url: logo_url.to_owned(),
                    ..SystemBranding::default()
                })
                .await
                .unwrap_or_else(|err| panic!("expected logo_url={logo_url:?} to succeed: {err}"));
            assert_eq!(saved.logo_url, logo_url);
            assert_eq!(service.read().await.unwrap().logo_url, logo_url);
        }

        let oversized = format!("data:image/png;base64,{}", "A".repeat(750_000));
        let invalid_cases = [
            " ",
            "   ",
            "https://example.com/logo.png",
            "data:text/html;base64,PHNjcmlwdD4=",
            oversized.as_str(),
        ];
        for logo_url in invalid_cases {
            let err = service
                .save(SystemBranding {
                    logo_url: logo_url.to_owned(),
                    ..SystemBranding::default()
                })
                .await
                .expect_err(&format!("expected logo_url={logo_url:?} to fail"));
            assert!(
                err.to_string().contains("invalid_system_logo")
                    || err.to_string().contains("system_logo_too_large"),
                "unexpected error for {logo_url:?}: {err}"
            );
        }
    }
}
