use crate::frontstage::FrontstagePageService;
use control_plane_contracts::{
    ports::{FrontstagePageRepository, MobileNavigation, MobileNavigationRepository},
    ControlPlaneContractError::InvalidInput,
};
use domain::{ActorContext, FrontstagePageKind, FrontstagePageTreeNode};
use std::collections::HashSet;
use uuid::Uuid;

fn collect(nodes: &[FrontstagePageTreeNode], ids: &mut HashSet<Uuid>) {
    for node in nodes {
        if node.page.is_hidden {
            continue;
        }
        if node.page.kind == FrontstagePageKind::Page {
            ids.insert(node.page.id);
        }
        collect(&node.children, ids);
    }
}

fn project(mut value: MobileNavigation, ids: &HashSet<Uuid>) -> MobileNavigation {
    value.home_page_id = value.home_page_id.filter(|id| ids.contains(id));
    value.shortcuts.retain(|item| ids.contains(&item.page_id));
    value
}

fn validate(value: &MobileNavigation) -> anyhow::Result<()> {
    let mut ids = HashSet::new();
    for item in &value.shortcuts {
        if !ids.insert(item.page_id) || item.label.as_ref().is_some_and(|v| v.trim().is_empty()) {
            return Err(InvalidInput("invalid_mobile_shortcut").into());
        }
    }
    for icon in value
        .home_icon
        .iter()
        .chain(value.shortcuts.iter().filter_map(|item| item.icon.as_ref()))
    {
        if icon.is_empty() || !icon.bytes().all(|b| b.is_ascii_alphanumeric()) {
            return Err(InvalidInput("invalid_mobile_icon").into());
        }
    }
    Ok(())
}

pub struct MobileNavigationService<R>(pub R);
impl<R: MobileNavigationRepository + FrontstagePageRepository + Clone> MobileNavigationService<R> {
    pub async fn resolve(
        &self,
        actor: &ActorContext,
        replacement: Option<MobileNavigation>,
    ) -> anyhow::Result<MobileNavigation> {
        let workspace = actor.current_workspace_id;
        let current = self.0.mobile_navigation(workspace).await?;
        if replacement.is_none() && current.home_page_id.is_none() && current.shortcuts.is_empty() {
            return Ok(current);
        }
        let tree = FrontstagePageService::for_actor(self.0.clone(), actor.clone())
            .list_page_tree(actor.user_id, workspace)
            .await?;
        let mut ids = HashSet::new();
        collect(&tree, &mut ids);
        let Some(draft) = replacement else {
            return Ok(project(current, &ids));
        };
        validate(&draft)?;
        if project(draft.clone(), &ids) != draft {
            return Err(InvalidInput("invalid_mobile_page").into());
        }
        // Do not let a filtered administrator overwrite another role's shortcuts.
        if !actor.is_root && project(current.clone(), &ids) != current {
            return Err(InvalidInput("mobile_navigation_requires_full_visibility").into());
        }
        self.0.save_mobile_navigation(workspace, &draft).await?;
        Ok(draft)
    }
}

#[cfg(test)]
#[path = "_tests/mobile_navigation.rs"]
mod tests;
