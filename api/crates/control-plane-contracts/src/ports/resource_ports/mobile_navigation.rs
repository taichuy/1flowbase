use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// Ordered references, never arbitrary URLs or copied page content.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobileShortcut {
    pub page_id: Uuid,
    pub icon: Option<String>,
    pub label: Option<String>,
}

#[derive(Debug, Default, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MobileNavigation {
    pub home_page_id: Option<Uuid>,
    pub home_icon: Option<String>,
    pub shortcuts: Vec<MobileShortcut>,
}

#[async_trait]
pub trait MobileNavigationRepository: Send + Sync {
    async fn mobile_navigation(&self, workspace_id: Uuid) -> anyhow::Result<MobileNavigation>;
    async fn save_mobile_navigation(
        &self,
        workspace_id: Uuid,
        settings: &MobileNavigation,
    ) -> anyhow::Result<()>;
}
