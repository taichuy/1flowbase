use super::*;

#[test]
fn mcp_page_queries_preserve_defaults_clamping_and_the_last_valid_page() {
    for (query, expected) in [
        (String::new(), (1, 20)),
        ("page=0&page_size=0".into(), (1, 1)),
        (format!("page={}&page_size=101", u32::MAX), (u32::MAX, 100)),
    ] {
        let uri = format!("/?{query}").parse().unwrap();
        let Query(instances) = Query::<McpInstancePageHttpQuery>::try_from_uri(&uri).unwrap();
        let Query(tools) = Query::<McpToolPageHttpQuery>::try_from_uri(&uri).unwrap();
        for request in [
            management_page(instances.page, instances.page_size),
            management_page(tools.page, tools.page_size),
        ] {
            assert_eq!((request.page, request.page_size), expected);
        }
    }
}

#[test]
fn mcp_page_queries_reject_values_outside_the_page_request_domain() {
    let max = u64::from(u32::MAX);
    let first_overflowing_page = (i64::MAX as u64) / 100 + 2;
    for query in [
        format!("page={}", max + 1),
        format!("page_size={}", max + 1),
        format!("page={first_overflowing_page}&page_size=100"),
    ] {
        let uri = format!("/?{query}").parse().unwrap();
        let instances = Query::<McpInstancePageHttpQuery>::try_from_uri(&uri).unwrap_err();
        let tools = Query::<McpToolPageHttpQuery>::try_from_uri(&uri).unwrap_err();
        assert_eq!(instances.into_response().status(), StatusCode::BAD_REQUEST);
        assert_eq!(tools.into_response().status(), StatusCode::BAD_REQUEST);
    }
}
