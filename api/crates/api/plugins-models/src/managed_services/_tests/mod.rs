mod stream_ticket;

#[test]
fn frozen_operations_share_the_registration_and_projection_but_not_a_replacement() {
    use std::sync::Arc;
    let service = super::support::fixture();
    let mut replacement = service.clone();
    let original = &super::event_projection::policies(&service)[0];
    assert!(Arc::ptr_eq(
        original,
        &super::event_projection::policies(&replacement)[0]
    ));
    assert!(std::ptr::eq(
        &***original,
        &service.declaration.operations[0]
    ));
    replacement.declaration.operations[0].output_schema = serde_json::json!({"secret":true});
    let changed = &super::event_projection::policies(&replacement)[0];
    assert!(!Arc::ptr_eq(original, changed));
    assert_ne!(original.output_schema, changed.output_schema);
    let weak = Arc::downgrade(original);
    drop(service);
    assert!(
        weak.upgrade().is_none(),
        "operation must not own its plan table"
    );
}
