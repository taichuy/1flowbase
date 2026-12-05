use super::*;
use control_plane::portable_template::TemplateResourceKey;

fn mapping(kind: &str, source: &str, target: &str) -> TemplateResourceBaseline {
    TemplateResourceBaseline {
        key: TemplateResourceKey {
            kind: kind.into(),
            source_id: source.into(),
        },
        target_id: target.into(),
        generation: 1,
        applied_fingerprint: None,
        pending: None,
        committed_operation_id: None,
        committed_fingerprint: None,
    }
}

#[test]
fn resolution_never_uses_a_provisional_or_wrong_kind_identity() {
    let mut page = mapping("page", "source", "workspace-page");
    assert_eq!(
        committed_target(std::slice::from_ref(&page), "page", "source"),
        None
    );
    page.committed_operation_id = Some(Uuid::from_u128(1));
    assert_eq!(
        committed_target(std::slice::from_ref(&page), "page", "source"),
        None
    );
    page.committed_fingerprint = Some("fingerprint".into());
    assert_eq!(
        committed_target(std::slice::from_ref(&page), "page", "source"),
        Some("workspace-page")
    );
    assert_eq!(
        committed_target(std::slice::from_ref(&page), "block", "source"),
        None
    );
    page.applied_fingerprint = page.committed_fingerprint.take();
    page.committed_operation_id = None;
    assert_eq!(
        committed_target(&[page], "page", "source"),
        Some("workspace-page")
    );
}
