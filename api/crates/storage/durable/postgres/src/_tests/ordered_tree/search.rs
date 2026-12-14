use super::{
    many_to_many::{add_field, general, refreshed},
    queries::{add_search_field, create_model, insert_node_in_partition, record_id, TestNode},
    *,
};
use crate::ordered_tree::queries::search_ordered_tree_prefix_in_snapshot;
use serde_json::json;
use sqlx::{Connection, PgConnection};
use std::collections::{HashMap, HashSet};
use storage_durable::runtime_record_repository::{
    OrderedTreeCreateInput, OrderedTreeCreatePosition, OrderedTreeNodeInput,
    OrderedTreeQueryRepository, OrderedTreeSearchInput, OrderedTreeSearchProjection,
    OrderedTreeStructureRepository, RuntimeRecordRepository,
};

#[tokio::test]
async fn prefix_pages_match_single_node_paths_in_first_seen_order() {
    let pool = isolated_database().await.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let scope = create_workspace(&store).await;
    let partition = Uuid::now_v7();
    let model = create_model(&store, scope, "paths").await;
    let (model, field) = add_search_field(&store, &model).await;
    let metadata = runtime_metadata(&model);
    // Two F hits tie across branches. The parent matches *after* its children;
    // neither UUID sort nor match order alone gives the projected node order.
    let [root, parent, shared, first, second, other, third] =
        [90, 80, 70, 20, 10, 60, 30].map(Uuid::from_u128);
    for node in [
        TestNode::new(root, None, "z", "Root"),
        TestNode::new(parent, Some(root), "y", r"Hi%_\parent"),
        TestNode::new(shared, Some(parent), "x", "Shared"),
        TestNode::new(first, Some(shared), "F", r"HI%_\first"),
        TestNode::new(second, Some(shared), "U", r"hi%_\second"),
        TestNode::new(other, None, "k", "Other"),
        TestNode::new(third, Some(other), "F", r"hi%_\third"),
        TestNode::new(Uuid::now_v7(), Some(first), "B", r"hiX_\percent"),
        TestNode::new(Uuid::now_v7(), Some(first), "C", r"hi%X\underscore"),
        TestNode::new(Uuid::now_v7(), Some(first), "D", r"not-hi%_\substring"),
    ] {
        insert_node_in_partition(&store, &model, &field, scope, partition, node).await;
    }
    for (foreign_scope, foreign_partition) in [
        (create_workspace(&store).await, partition),
        (scope, Uuid::now_v7()),
    ] {
        insert_node_in_partition(
            &store,
            &model,
            &field,
            foreign_scope,
            foreign_partition,
            TestNode::new(Uuid::now_v7(), None, "A", r"hi%_\foreign"),
        )
        .await;
    }

    // Reference: the public single-node API supplies each root-to-parent chain.
    // Mark membership against only this page, not the lookahead or earlier pages.
    let hits = [first, third, second, parent];
    let mut paths = HashMap::new();
    for node_id in hits {
        let ancestors = store
            .list_ordered_tree_ancestors(
                &metadata,
                OrderedTreeNodeInput {
                    scope_id: scope,
                    tree_partition_id: partition,
                    node_id,
                },
            )
            .await
            .unwrap();
        let node = store
            .get_record(&metadata, Some(scope), None, &node_id.to_string())
            .await
            .unwrap()
            .unwrap();
        let mut path: Vec<_> = ancestors.into_iter().map(|item| item.record).collect();
        path.push(node);
        paths.insert(node_id, path);
    }
    assert_eq!(
        paths[&first].iter().map(record_id).collect::<Vec<_>>(),
        [root, parent, shared, first]
    );
    for limit in 1..=hits.len() + 1 {
        let mut cursor = None;
        for chunk in hits.chunks(limit) {
            let page = store
                .search_ordered_tree_prefix(
                    &metadata,
                    OrderedTreeSearchInput {
                        scope_id: scope,
                        tree_partition_id: partition,
                        prefix: r"  hI%_\  ".into(),
                        match_limit: limit as u32,
                        cursor,
                    },
                )
                .await
                .unwrap();
            let mut seen = HashSet::new();
            let expected: Vec<_> = chunk
                .iter()
                .flat_map(|id| &paths[id])
                .filter(|record| seen.insert(record_id(record)))
                .map(|record| OrderedTreeSearchProjection {
                    record: record.clone(),
                    is_match: chunk.contains(&record_id(record)),
                })
                .collect();
            assert_eq!(page.items, expected, "limit={limit} hits={chunk:?}");
            let more = chunk.last() != hits.last();
            assert_eq!(page.has_more, more);
            assert_eq!(page.next_cursor.is_some(), more);
            cursor = page.next_cursor;
        }
    }
}

// Count uses, not distinct SQL shapes: replaying the same prepared statement N
// times increments the sum by N. This is session-local, without extension/reset.
async fn statement_uses(conn: &mut PgConnection) -> i64 {
    sqlx::query_scalar(
        "select coalesce(sum(generic_plans + custom_plans), 0)::bigint
         from pg_prepared_statements where statement not like '%pg_prepared_statements%'",
    )
    .fetch_one(conn)
    .await
    .unwrap()
}

#[tokio::test]
async fn prefix_search_sql_budget_and_relation_snapshot() {
    let database = isolated_database().await;
    // Dedicated session: no unrelated cached statements to evict while measuring.
    let mut conn = PgConnection::connect(database.database_url())
        .await
        .unwrap();
    let pool = database.connect().await.unwrap();
    run_migrations(&pool).await.unwrap();
    let store = PgControlPlaneStore::new(pool);
    let scope = create_workspace(&store).await;
    let partition = Uuid::now_v7();
    let tags = runtime_metadata(&general(&store, scope, "tags").await);
    let model = create_ordered_tree_model(&store, scope).await;
    add_field(&store, model.id, "title", None).await;
    let plain = refreshed(&store, model.id).await;
    add_field(&store, model.id, "tags", Some(tags.model_id)).await;
    let tree = refreshed(&store, model.id).await;
    let tag = store
        .create_record(&tags, Uuid::nil(), scope, json!({}))
        .await
        .unwrap()["id"]
        .clone();
    let create = |parent_id, payload| OrderedTreeCreateInput {
        actor_user_id: Uuid::nil(),
        scope_id: scope,
        tree_partition_id: partition,
        payload,
        position: OrderedTreeCreatePosition {
            parent_id,
            before_id: None,
            after_id: None,
        },
    };
    let root = store
        .create_ordered_tree_node(&tree, create(None, json!({"title":"Before", "tags":[tag]})))
        .await
        .unwrap()
        .node_id;
    for i in 0..8 {
        let links = if i % 2 == 0 { json!([tag]) } else { json!([]) };
        store
            .create_ordered_tree_node(
                &tree,
                create(Some(root), json!({"title":format!("Hit{i}"), "tags":links})),
            )
            .await
            .unwrap();
    }
    let mut tx = conn.begin().await.unwrap();
    sqlx::query("set transaction isolation level repeatable read read only")
        .execute(&mut *tx)
        .await
        .unwrap();
    let mut counts = Vec::new();
    for (metadata, prefix, limit, hits) in [
        (&plain, "Missing", 8, 0),
        (&plain, "Hit", 1, 1),
        (&plain, "Hit", 8, 8),
        (&tree, "Hit", 8, 8),
    ] {
        let before = statement_uses(&mut tx).await;
        let page = search_ordered_tree_prefix_in_snapshot(
            &mut tx,
            metadata,
            OrderedTreeSearchInput {
                scope_id: scope,
                tree_partition_id: partition,
                prefix: prefix.into(),
                match_limit: limit,
                cursor: None,
            },
        )
        .await
        .unwrap();
        counts.push(statement_uses(&mut tx).await - before);
        assert_eq!(page.items.iter().filter(|item| item.is_match).count(), hits);
        if hits == 0 {
            assert!(page.items.is_empty());
            // Commit on another connection after pinning the read snapshot. Both
            // the ancestor projection and its relation must still be the old ones.
            let latest = store
                .update_record(
                    &tree,
                    Uuid::nil(),
                    Some(scope),
                    None,
                    &root.to_string(),
                    json!({"title":"After", "tags":[]}),
                )
                .await
                .unwrap();
            assert_eq!(latest["title"], "After");
            assert_eq!(latest["tags"], json!([]));
            continue;
        }
        assert_eq!(page.items.len(), hits + 1);
        let context = &page.items[0];
        assert!(!context.is_match);
        assert_eq!(record_id(&context.record), root);
        assert_eq!(context.record["title"], "Before");
        if metadata.field_by_code("tags").is_some() {
            assert_eq!(context.record["tags"], json!([tag]));
            for item in &page.items[1..] {
                let title = item.record["title"].as_str().unwrap();
                let i: usize = title.strip_prefix("Hit").unwrap().parse().unwrap();
                assert_eq!(
                    item.record["tags"],
                    if i.is_multiple_of(2) {
                        json!([tag])
                    } else {
                        json!([])
                    }
                );
            }
        }
    }
    tx.commit().await.unwrap();
    conn.close().await.unwrap();
    // One page query, zero or one ancestor query, plus metadata + links once
    // per relation field. The pre-batch implementation gives [1, 2, 9, 27].
    eprintln!("ordered-tree search SQL uses [empty, one, eight, eight+tags]: {counts:?}");
    assert_eq!(counts, [1, 2, 2, 4]);
}
