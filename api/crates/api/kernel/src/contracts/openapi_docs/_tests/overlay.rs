use super::*;

#[tokio::test]
async fn overlay_matches_full_merge_and_shares_native_allocations() {
    let raw = json!({"openapi":"3.1.0", "info":{"title":"Test","version":"1"}, "components":{"schemas":{"Payload":{"type":"integer"}}, "responses":{"Answer":{"description":"ok","content":{"application/json":{"schema":{"$ref":"#/components/schemas/Payload"}}}}}}, "paths":{
        "/api/console/native":{"get":{"operationId":"native"}}, "/health":{"get":{"operationId":"health"}}, "/api/console/old":{"post":{"operationId":"old"}}
    }});
    let base = build_api_docs_registry_with_cookie_name(raw.clone(), "custom").unwrap();
    let services = [
        json!({"/api/console/native":{"post":{"operationId":"added","responses":{"200":{"$ref":"#/components/responses/Answer"}}}}}),
        json!({"/api/console/old":{"post":{"operationId":"replacement"}},"/api/extra/stream":{"get":{"operationId":"stream.upgrade","responses":{"101":{"description":"upgrade"}}},"post":{"operationId":"stream"}}}),
    ];
    for count in 0..=services.len() {
        let mut merged = raw.clone();
        let mut paths = Map::new();
        for patch in &services[..count] {
            for (path, item) in patch.as_object().unwrap() {
                for (method, op) in item.as_object().unwrap() {
                    merged["paths"][path][method] = op.clone();
                }
                paths.insert(path.clone(), item.clone());
            }
        }
        let shared = base.with_overlay_paths(paths).unwrap();
        let oracle = build_api_docs_registry_with_cookie_name(merged, "custom").unwrap();
        assert!(Arc::ptr_eq(&base.canonical.base, &shared.canonical.base));
        assert!(Arc::ptr_eq(
            &base.operation_plans["native"],
            &shared.operation_plans["native"]
        ));
        assert!(Arc::ptr_eq(
            &base.category_plans["single:health"],
            &shared.category_plans["single:health"]
        ));
        assert_eq!(shared.operation("old").is_none(), count == 2);
        assert!(Arc::ptr_eq(
            &shared.category_operations["single:health"],
            &base.category_operations["single:health"]
        ));
        assert_eq!(json!(shared.catalog()), json!(oracle.catalog()));
        for category in &oracle.catalog().categories {
            let id = &category.id;
            assert_eq!(
                json!(shared.category_operations(id)),
                json!(oracle.category_operations(id))
            );
            assert_eq!(shared.category_spec(id), oracle.category_spec(id));
            assert_eq!(
                shared
                    .cached_category_spec(id)
                    .await
                    .unwrap()
                    .document_value()
                    .unwrap(),
                oracle.category_spec(id).unwrap()
            );
            for op in &oracle.category_operations(id).unwrap().operations {
                assert_eq!(
                    json!(shared.operation(&op.id)),
                    json!(oracle.operation(&op.id))
                );
                assert_eq!(shared.operation_spec(&op.id), oracle.operation_spec(&op.id));
                let view = shared.operation_spec_view(&op.id).unwrap();
                let expected = oracle.operation_spec_view(&op.id).unwrap();
                assert_eq!(
                    view.source()["paths"][&op.path],
                    expected.source()["paths"][&op.path]
                );
                assert_eq!(view.security(), expected.security());
                for pointer in [
                    "/components/schemas/Payload",
                    "/components/responses/Answer",
                    "/components/securitySchemes/sessionCookie",
                ] {
                    assert_eq!(
                        view.resolve_pointer(pointer),
                        expected.resolve_pointer(pointer)
                    );
                }
                assert_eq!(
                    shared
                        .cached_operation_spec(&op.id)
                        .await
                        .unwrap()
                        .document_value()
                        .unwrap(),
                    oracle.operation_spec(&op.id).unwrap()
                );
            }
        }
    }
}
