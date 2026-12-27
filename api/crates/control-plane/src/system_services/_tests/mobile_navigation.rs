use super::*;
use control_plane_contracts::ports::MobileShortcut;

fn sample() -> MobileNavigation {
    MobileNavigation {
        home_page_id: Some(Uuid::from_u128(2)),
        home_icon: Some("HomeOutlined".into()),
        shortcuts: [3, 2, 1]
            .map(|id| MobileShortcut {
                page_id: Uuid::from_u128(id),
                icon: None,
                label: None,
            })
            .into(),
    }
}

#[test]
fn visibility_is_stable_ordered_and_idempotent() {
    let allowed = [Uuid::from_u128(1), Uuid::from_u128(3)].into();
    let result = project(sample(), &allowed);
    assert_eq!(result.home_page_id, None);
    assert_eq!(
        result
            .shortcuts
            .iter()
            .map(|s| s.page_id.as_u128())
            .collect::<Vec<_>>(),
        [3, 1]
    );
    assert_eq!(project(result.clone(), &allowed), result);
}

#[test]
fn rejects_duplicates_and_non_icon_values() {
    let mut draft = sample();
    assert!(validate(&draft).is_ok());
    draft.shortcuts.push(draft.shortcuts[0].clone());
    assert!(validate(&draft).is_err());
    draft.shortcuts.pop();
    draft.home_icon = Some("https://example.com".into());
    assert!(validate(&draft).is_err());
}
