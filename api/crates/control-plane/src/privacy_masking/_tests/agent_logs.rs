use super::*;
use crate::ports::AgentLogPrivacy;

#[tokio::test]
async fn agent_logs_default_deny_content_union_and_no_fail_open() {
    let repo = Arc::new(InMemoryPrivacyRepo::default());
    let kernel = PrivacyMaskingKernel::new(repo.clone(), "test-agent-log-key").unwrap();
    let ws = Uuid::now_v7();
    let mut dto: PrivacyMaskingWorkspacePolicyDto = serde_json::from_value(json!({
        "enabled":true,
        "rules":[{"rule_id":"g","name":"test","kind":"custom_regex","placeholder_kind":"CONTACT","pattern":"abc|public"},
                 {"rule_id":"s","name":"test","kind":"custom_regex","placeholder_kind":"SECRET","pattern":"bcde|private"}],
        "allowlist":["public"],
        "subject_bindings":[{"binding_id":"g","subject_kind":"agent_logs","subject_id":"all","restore_output":false,"rule_mode":"selected_rules","rule_ids":["g","s"]}]
    })).unwrap();
    kernel
        .sync_workspace_policy(Uuid::now_v7(), ws, None, &dto)
        .await
        .unwrap();
    let mask = kernel.prepare_agent_log_mask(ws).await.unwrap().unwrap();
    let mut event = json!({"event_id":"abc", "content":"abcde public", "name":"private", "new_field":["private"],"raw":{"event_id":"abc","usage":[{"text":"abcde"}]},"usage":{"total_tokens":12,"extra":"private"}});
    mask(&mut event).unwrap();
    assert_eq!(event["event_id"], "abc");
    assert_eq!(event["usage"]["total_tokens"], 12);
    assert!(event["content"].as_str().unwrap().ends_with(" public"));
    event.as_object_mut().unwrap().remove("event_id");
    for needle in ["abc", "cde", "private"] {
        assert!(!event.to_string().contains(needle));
    }
    let mask = kernel.prepare_agent_log_mask(ws).await.unwrap().unwrap();
    // Only immediate metadata on a root usage object is exempt.
    let masked = &event["usage"]["extra"];
    assert!(masked.is_string() && masked != "private");
    let mut usage = json!({
        "usage": {"response_id":"private", "basis":"private", "extra":{"basis":"private"}},
        "raw": {"usage":{"response_id":"private", "basis":"private"}}
    });
    mask(&mut usage).unwrap();
    assert_eq!(usage["usage"]["response_id"], "private");
    assert_eq!(usage["usage"]["basis"], "private");
    assert_eq!(&usage["usage"]["extra"]["basis"], masked);
    assert_eq!(&usage["raw"]["usage"]["response_id"], masked);
    assert_eq!(&usage["raw"]["usage"]["basis"], masked);
    for (value, expected) in [
        (json!("private"), masked.clone()),
        (
            json!([{"response_id":"private"}]),
            json!([{"response_id":masked}]),
        ),
    ] {
        let mut event = json!({"usage":value});
        mask(&mut event).unwrap();
        assert_eq!(event["usage"], expected);
    }
    assert!(mask(&mut json!([])).is_err());
    let mut other = json!({"content":"abc private"});
    mask(&mut other).unwrap();
    assert!(!other.to_string().contains("private"));
    assert!(kernel
        .prepare_agent_log_mask(Uuid::now_v7())
        .await
        .unwrap()
        .is_none());
    dto.subject_bindings[0].restore_output = true;
    assert!(CompiledWorkspacePolicy::compile(None, 1, &dto).is_err());
    *repo.fail_reads.lock().unwrap() = true;
    assert!(kernel.prepare_agent_log_mask(Uuid::now_v7()).await.is_err());
}
