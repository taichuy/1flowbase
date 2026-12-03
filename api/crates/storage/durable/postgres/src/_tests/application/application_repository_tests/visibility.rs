use super::*;
use control_plane_contracts::ports::{
    ApplicationManagementQuery, ApplicationManagementRepository,
    ApplicationManagementSortDirection, ApplicationManagementSortField, CreateApplicationTagInput,
};
use domain::{ApplicationVisibilityPlan, ResourceFilterExpr};
use std::collections::BTreeSet;

#[tokio::test]
async fn list_management_pages_and_tag_counts_use_the_same_application_visibility() {
    let schema = isolated_database().await;
    let pool = schema.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let workspace = seed_workspace(&store, "Visibility").await;
    let other_workspace = seed_workspace(&store, "Other").await;
    let actor = seed_user(&store, workspace, "actor").await;
    let peer = seed_user(&store, workspace, "peer").await;

    // Names order a denied row before the first allowed row; filtering only
    // after pagination would underfill the page and leak an incorrect total.
    let create = async |workspace_id, owner, name| {
        seed_release_application(&store, workspace_id, owner, name)
            .await
            .id
    };
    let other_owner = create(workspace, peer, "A-other-owner").await;
    let own = create(workspace, actor, "B-own-selected").await;
    let own_extra = create(workspace, actor, "C-own-not-selected").await;
    let any_owner = create(workspace, peer, "D-any-owner").await;
    let foreign = create(other_workspace, actor, "E-other-workspace").await;
    let tag_input = |name: &str| CreateApplicationTagInput {
        actor_user_id: actor,
        workspace_id: workspace,
        name: name.into(),
    };
    let tag = store
        .create_application_tag(&tag_input("shared"))
        .await
        .unwrap();
    let unused = store
        .create_application_tag(&tag_input("unused"))
        .await
        .unwrap();
    for app in [other_owner, own, own_extra, any_owner] {
        sqlx::query("insert into application_tag_bindings (id,scope_id,application_id,tag_id,created_by,updated_by) values ($1,$2,$3,$4,$5,$5)")
            .bind(Uuid::now_v7()).bind(workspace).bind(app).bind(tag.id).bind(actor)
            .execute(store.pool()).await.unwrap();
    }

    for (plan, expected) in [
        (ApplicationVisibilityPlan::default(), vec![]),
        (
            ApplicationVisibilityPlan::all(),
            vec![other_owner, own, own_extra, any_owner],
        ),
        (
            ApplicationVisibilityPlan(
                [(
                    domain::ApplicationKind::AgentFlow,
                    domain::KindVisibilityPlan::Scoped {
                        unrestricted_own: false,
                        any_owner_ids: [any_owner, foreign].into(),
                        own_only_ids: [own, other_owner].into(),
                    },
                )]
                .into(),
            ),
            vec![own, any_owner],
        ),
        (
            ApplicationVisibilityPlan(
                [(
                    domain::ApplicationKind::AgentFlow,
                    domain::KindVisibilityPlan::Scoped {
                        unrestricted_own: true,
                        any_owner_ids: [any_owner].into(),
                        own_only_ids: Default::default(),
                    },
                )]
                .into(),
            ),
            vec![own, own_extra, any_owner],
        ),
    ] {
        let listed = store
            .list_applications(workspace, actor, plan.clone())
            .await
            .unwrap();
        assert_eq!(
            listed.iter().map(|a| a.id).collect::<BTreeSet<_>>(),
            expected.iter().copied().collect()
        );
        let tags = store
            .list_application_tags(workspace, actor, plan.clone())
            .await
            .unwrap();
        assert_eq!(
            tags.iter()
                .map(|t| (t.id, t.application_count))
                .collect::<Vec<_>>(),
            vec![(tag.id, expected.len() as i64), (unused.id, 0)]
        );
        for index in 0..=expected.len() {
            let page = store
                .list_application_management(
                    workspace,
                    actor,
                    plan.clone(),
                    &ApplicationManagementQuery {
                        filter: ResourceFilterExpr::All(vec![]),
                        sort_field: ApplicationManagementSortField::Name,
                        sort_direction: ApplicationManagementSortDirection::Asc,
                        page: index as i64 + 1,
                        page_size: 1,
                    },
                )
                .await
                .unwrap();
            assert_eq!(page.total, expected.len() as i64);
            assert_eq!(
                page.items.iter().map(|a| a.id).collect::<Vec<_>>(),
                expected.get(index).copied().into_iter().collect::<Vec<_>>()
            );
        }
    }
}
