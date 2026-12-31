use crate::ManagedServiceManifest;
use serde_json::json;

#[test]
fn companion_requires_owned_post_and_cannot_enable_itself() {
    let path = "/api/console/managed-services/demo/batch";
    let mut template = json!({"scope":"system", "root_workspace_only":true,
        "operations":[{"interface_id":"demo.batch","contribution_id":"demo.batch","method":"POST","path":path,"summary":"batch","description":"batch","input_schema":{},"output_schema":{}}],
        "application_contributions":[{"code":"cleanup","name":"Cleanup","description":"demo","cron":"0 3 * * *","input_payload":{},
        "flow_document":{"schemaVersion":"1flowbase.flow/v2","graph":{"nodes":[{"type":"http_request","config":{"method":"POST","url":path},"bindings":{"headers":{"value":[{"name":"Authorization","value":{"kind":"templated_text","value":"Bearer {{ sys.executor_credential }}"}}]}}}]}}}]});
    let check = |v| {
        serde_json::from_value::<ManagedServiceManifest>(v)
            .unwrap()
            .validate_applications("demo")
    };
    check(template.clone()).unwrap();
    for field in [
        "/config/url",
        "/config/method",
        "/bindings/headers/value/0/value/value",
        "/type",
    ] {
        let mut bad = template.clone();
        *bad.pointer_mut(&format!(
            "/application_contributions/0/flow_document/graph/nodes/0{field}"
        ))
        .unwrap() = json!("other");
        assert!(check(bad).is_err());
    }
    let duplicate = template["application_contributions"][0].clone();
    template["application_contributions"]
        .as_array_mut()
        .unwrap()
        .push(duplicate);
    assert!(check(template.clone()).is_err());
    template["application_contributions"][0]["enabled"] = json!(true);
    assert!(serde_json::from_value::<ManagedServiceManifest>(template).is_err());
}
