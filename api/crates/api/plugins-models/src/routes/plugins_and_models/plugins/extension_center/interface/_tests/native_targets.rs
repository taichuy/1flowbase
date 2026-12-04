use super::NativeTargetIndex;
use domain::{ExtensionCategory, ExtensionInstallationIdentity, NativePluginTarget};
use uuid::Uuid;

fn first<'a>(
    rows: &'a [NativePluginTarget],
    key: &ExtensionInstallationIdentity,
) -> Option<&'a NativePluginTarget> {
    rows.iter().find(|t| {
        t.category == key.category
            && t.organization == key.organization
            && t.artifact_id == key.artifact_id
    })
}

fn contains(rows: &[NativePluginTarget], id: Uuid) -> bool {
    rows.iter().any(|t| t.installation_id == id)
}

fn row(
    category: ExtensionCategory,
    org: &str,
    artifact: &str,
    id: u128,
    enabled: bool,
) -> NativePluginTarget {
    NativePluginTarget {
        category,
        organization: org.into(),
        artifact_id: artifact.into(),
        installation_id: Uuid::from_u128(id),
        enabled,
        scope_id: Uuid::from_u128(id),
        selection_revision: id as i64,
        application_generation: 1,
    }
}

fn key(t: &NativePluginTarget) -> ExtensionInstallationIdentity {
    ExtensionInstallationIdentity {
        category: t.category,
        organization: t.organization.clone(),
        artifact_id: t.artifact_id.clone(),
        version: "not-in-key".into(),
    }
}

#[test]
fn native_target_lookups_match_ordered_scan() {
    use ExtensionCategory::{HostExtensions as H, RuntimeExtensions as R};
    let alphabet = [
        row(H, "a", "b", 1, false),
        row(H, "a", "b", 2, true),
        row(H, "A", "b", 3, true),
        row(H, "a", "B", 1, true),
        row(R, "a", "b", 4, false),
    ];
    let keys = alphabet.each_ref().map(key);
    // All ordered words of length 0..=3 include both duplicate orders, empty/missing
    // families and IDs present only on a disabled, shadowed, or unrelated row.
    for len in 0..=3 {
        for mut word in 0..alphabet.len().pow(len) {
            let rows: Vec<_> = (0..len)
                .map(|_| {
                    let t = alphabet[word % alphabet.len()].clone();
                    word /= alphabet.len();
                    t
                })
                .collect();
            let index = NativeTargetIndex::new(&rows);
            for k in &keys {
                assert_eq!(index.first_for_family(k), first(&rows, k));
            }
            for id in (0..=4).map(Uuid::from_u128) {
                assert_eq!(index.contains_installation(id), contains(&rows, id));
            }
        }
    }
}
