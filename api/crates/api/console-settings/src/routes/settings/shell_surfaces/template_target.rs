use control_plane::{
    errors::ControlPlaneError,
    frontstage::{
        FrontstageBlockScopeCommand, FrontstagePageService, GetFrontstagePageDetailCommand,
    },
    portable_template::{TemplateBaselineScope, TemplateResourceBaseline},
    ports::{
        FrontstageBlockTreeRepository, FrontstagePageRepository, PortableTemplateBaselineRepository,
    },
};
use domain::frontstage::{
    FrontstageNavigationPlacement, FrontstagePageKind, FrontstagePageTreeNode,
};
use serde::{Deserialize, Serialize};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

#[derive(Deserialize, Serialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct TemplateTargetQuery {
    pub template_id: String,
    pub source_page_id: Uuid,
    pub source_block_id: Option<String>,
}

#[derive(Serialize, ToSchema)]
pub struct TemplateTarget {
    pub path: String,
    pub block_id: Option<String>,
}

fn committed_target<'a>(
    rows: &'a [TemplateResourceBaseline],
    kind: &str,
    source: &str,
) -> Option<&'a str> {
    rows.iter()
        .find(|entry| {
            entry.key.kind == kind
                && entry.key.source_id == source
                && (entry.applied_fingerprint.is_some()
                    || entry.committed_operation_id.is_some()
                        && entry.committed_fingerprint.is_some())
        })
        .map(|entry| entry.target_id.as_str())
}

fn contains_page(nodes: &[FrontstagePageTreeNode], page_id: Uuid) -> bool {
    nodes.iter().any(|node| {
        (node.page.id == page_id && node.page.kind == FrontstagePageKind::Page)
            || contains_page(&node.children, page_id)
    })
}

pub(super) async fn resolve<
    R: FrontstagePageRepository
        + FrontstageBlockTreeRepository
        + PortableTemplateBaselineRepository
        + Clone,
>(
    repository: R,
    actor: &domain::ActorContext,
    query: TemplateTargetQuery,
) -> anyhow::Result<TemplateTarget> {
    let missing = || ControlPlaneError::NotFound("shell_template_target");
    let workspace_id = actor.current_workspace_id;
    let actor_user_id = actor.user_id;
    if query.template_id.is_empty()
        || query.template_id.len() > 256
        || query
            .source_block_id
            .as_ref()
            .is_some_and(|id| id.is_empty() || id.len() > 256)
    {
        return Err(ControlPlaneError::InvalidInput("shell_template_target").into());
    }
    let mappings = repository
        .load_template_baselines(&TemplateBaselineScope {
            workspace_id,
            template_id: query.template_id,
        })
        .await?;
    let page_id = committed_target(&mappings, "page", &query.source_page_id.to_string())
        .and_then(|id| id.parse().ok())
        .ok_or_else(missing)?;
    let pages = FrontstagePageService::for_actor(repository.clone(), actor.clone());
    let tree = pages.list_page_tree(actor_user_id, workspace_id).await?;
    let root = tree
        .iter()
        .find(|node| {
            node.page.placement == FrontstageNavigationPlacement::Topbar
                && node.page.slug.is_some()
                && (node.page.id == page_id && node.page.kind == FrontstagePageKind::Page
                    || contains_page(&node.children, page_id))
        })
        .ok_or_else(missing)?;
    let root_slug = root.page.slug.as_deref().ok_or_else(missing)?;
    let mut path = if root.page.id == page_id {
        format!("/{root_slug}")
    } else {
        format!("/{root_slug}/pages/{page_id}")
    };
    let block = if let Some(source) = query.source_block_id {
        let block_id = committed_target(&mappings, "block", &source)
            .ok_or_else(missing)?
            .to_owned();
        Some(
            pages
                .get_block_node(FrontstageBlockScopeCommand {
                    actor_user_id,
                    workspace_id,
                    page_id,
                    block_id,
                })
                .await?,
        )
    } else {
        None
    };
    let tabs = repository
        .list_frontstage_page_tabs(workspace_id, page_id)
        .await?;
    let tab = tabs
        .iter()
        .find(|tab| {
            block
                .as_ref()
                .map_or(tab.is_default, |block| tab.id == block.tab_id)
        })
        .ok_or_else(missing)?;
    pages
        .get_page_detail(GetFrontstagePageDetailCommand {
            actor_user_id,
            workspace_id,
            page_id,
            tab_reference: tab.id.to_string(),
        })
        .await?;
    if !tab.is_default {
        path = format!("/{root_slug}/pages/{page_id}/tabs/{}", tab.id);
    }
    Ok(TemplateTarget {
        path,
        block_id: block.map(|block| block.block_id),
    })
}

#[cfg(test)]
#[path = "_tests/template_target.rs"]
mod tests;
