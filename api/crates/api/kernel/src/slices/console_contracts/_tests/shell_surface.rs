use super::*;
use crate::console_surface_registry::ConsoleSurfaceRegistry;
use uuid::Uuid;

fn fixture(code: &str) -> RegisteredShellSurface {
    RegisteredShellSurface {
        installation_id: Uuid::nil(),
        surface_id: format!("fixture:{code}"),
        plugin_code: "fixture".into(),
        plugin_version: "1".into(),
        contribution_code: code.into(),
        slot: "global_overlay".into(),
        title: "Fixture".into(),
        title_zh: None,
        menu_entry: None,
        required_roles: vec!["admin".into(), "member".into()],
        required_permissions: vec!["one".into(), "two".into()],
        source: String::new(),
        language: "tsx".into(),
        source_sha256: String::new(),
        code_modules: vec![],
        package_root: PathBuf::new(),
    }
}

#[test]
fn roles_are_alternatives_but_every_permission_is_required() {
    let s = fixture("overlay");
    let scoped = |role, permissions: &[&str]| {
        ActorContext::scoped(
            Uuid::nil(),
            Uuid::nil(),
            role,
            permissions.iter().map(|p| (*p).to_owned()),
        )
    };
    assert!(!s.allows_actor(&scoped("member", &["one"])));
    assert!(s.allows_actor(&scoped("admin", &["one", "two"])));
    assert!(!s.allows_actor(&scoped("guest", &["one", "two"])));
    assert!(s.allows_actor(&ActorContext::root(Uuid::nil(), Uuid::nil(), "root")));
}

#[test]
fn generation_has_ordered_unique_surface_ids() {
    let registry = ConsoleSurfaceRegistry::default()
        .with_shell_surfaces(vec![fixture("b"), fixture("a")])
        .unwrap();
    assert_eq!(registry.shell_surfaces()[0].surface_id, "fixture:a");
    let duplicate = fixture("x");
    assert!(registry
        .with_shell_surfaces(vec![duplicate.clone(), duplicate])
        .is_err());
}
