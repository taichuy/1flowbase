use super::*;

#[test]
fn inherited_expired_deadline_is_never_refreshed() {
    let now = OffsetDateTime::now_utc();
    let expired = unix_millis(now) - 1;
    let mut input = ProviderInvocationInput::default();
    input
        .run_context
        .insert("task_deadline_unix_ms".into(), json!(expired));
    assert_eq!(recovery_absolute_deadline(&input, now), expired);
}

#[test]
fn absent_deadline_gets_one_initial_window() {
    let now = OffsetDateTime::now_utc();
    assert_eq!(
        recovery_absolute_deadline(&ProviderInvocationInput::default(), now),
        unix_millis(now + time::Duration::minutes(30))
    );
}

#[test]
fn client_create_and_persisted_internal_retry_have_distinct_send_authority() {
    let client = json!({"semantic_rebuild":true, "client_reissue":true});
    let internal =
        json!({"semantic_rebuild":true, "remaining_attempts":1,"absolute_deadline_unix_ms":1});
    for configured in [1, 2, 3] {
        assert_eq!(
            inference_round_budget(configured, Some(&client), true).unwrap(),
            1
        );
        assert_eq!(
            inference_round_budget(configured, Some(&internal), true).unwrap(),
            u32::from(configured > 2)
        );
        assert_eq!(
            inference_round_budget(configured, None, false).unwrap(),
            configured as u32
        );
    }
    for invalid in [
        None,
        Some(json!({"client_reissue":true})),
        Some(json!({"semantic_rebuild":true})),
        Some(json!({"semantic_rebuild":true,"client_reissue":true,"remaining_attempts":1})),
        Some(json!({"semantic_rebuild":true,"client_reissue":true,"absolute_deadline_unix_ms":1})),
    ] {
        assert!(inference_round_budget(1, invalid.as_ref(), true).is_err());
    }
}
