use super::*;

fn role() -> PortableRole {
    PortableRole {
        code: "custom_editor".into(),
        name: "Editor".into(),
        introduction: String::new(),
        groups: vec![],
        own_application_kinds: vec![domain::ApplicationKind::AgentFlow],
        shared_application_kinds: None,
    }
}

#[test]
fn application_scope_is_total_and_local_grants_are_not_template_content() {
    let mut role = role();
    let initial = scope_rules(&role, &[]);
    assert_eq!(initial.len(), domain::ApplicationKind::ALL.len());
    for (rule, kind) in initial.iter().zip(domain::ApplicationKind::ALL) {
        assert_eq!(rule.kind, kind);
        assert_eq!(
            rule.mode,
            if kind == domain::ApplicationKind::AgentFlow {
                OwnPlusAllowlist
            } else {
                Allowlist
            }
        );
        assert!(rule.application_ids.is_empty());
    }
    let mut edited = initial.clone();
    for (i, rule) in edited.iter_mut().enumerate() {
        rule.application_ids.push(Uuid::from_u128(1 + i as u128));
    }
    let hash = |rules: &[ReplaceRoleApplicationKindScopeRule]| {
        fingerprint("Editor", "", &[], rules).unwrap()
    };
    edited.reverse();
    assert_eq!(hash(&initial), hash(&edited));
    role.own_application_kinds.clear();
    let upgraded = scope_rules(&role, &edited);
    assert_ne!(hash(&initial), hash(&upgraded));
    for rule in &upgraded {
        assert_eq!(rule.mode, Allowlist);
        assert_eq!(
            rule.application_ids,
            edited
                .iter()
                .find(|r| r.kind == rule.kind)
                .unwrap()
                .application_ids
        );
    }
    assert_eq!(scope_rules(&role, &upgraded), upgraded);
}

#[test]
fn role_ownership_requires_a_receipt_for_the_same_native_uuid_and_code() {
    let id = Uuid::from_u128(23);
    let mut baseline = TemplateResourceBaseline {
        key: TemplateResourceKey {
            kind: "role".into(),
            source_id: "custom_editor".into(),
        },
        target_id: id.to_string(),
        generation: 1,
        applied_fingerprint: Some("applied".into()),
        pending: None,
        committed_operation_id: None,
        committed_fingerprint: None,
    };
    assert!(ensure_owned_role("custom_editor", id, None).is_err());
    assert!(ensure_owned_role("custom_editor", id, Some(&baseline)).is_ok());
    assert!(ensure_owned_role("custom_editor", Uuid::from_u128(24), Some(&baseline)).is_err());
    assert!(ensure_owned_role("other", id, Some(&baseline)).is_err());
    baseline.applied_fingerprint = None;
    assert!(ensure_owned_role("custom_editor", id, Some(&baseline)).is_err());
}

#[test]
fn role_import_requires_root_even_without_visibility_rules() {
    let mut actor = domain::ActorContext::root(Uuid::nil(), Uuid::nil(), "root");
    let mut package: PortableTemplatePackage = serde_json::from_value(serde_json::json!({
        "schema_version": PORTABLE_TEMPLATE_ROLE_SCHEMA_VERSION, "roles": [role()],
        "pages": [], "applications": [], "data_models": [], "plugins": []
    }))
    .unwrap();
    assert!(authorize_roles(&actor, &package).is_ok());
    actor.is_root = false;
    assert!(authorize_roles(&actor, &package).is_err());
    package.roles.clear();
    assert!(authorize_roles(&actor, &package).is_ok());
}

#[test]
fn omitted_shared_preset_preserves_local_flags_but_empty_clears_them() {
    let wire = serde_json::to_value(role()).unwrap();
    assert!(wire.get("shared_application_kinds").is_none());
    let mut preset: PortableRole = serde_json::from_value(wire).unwrap();
    let initial = scope_rules(&preset, &[]);
    assert!(initial.iter().all(|r| !r.include_shared));
    preset.shared_application_kinds = Some(preset.own_application_kinds.clone());
    let mut local = scope_rules(&preset, &initial);
    for rule in &local {
        assert_eq!(
            rule.include_shared,
            rule.kind == domain::ApplicationKind::AgentFlow
        );
    }
    local[0].application_ids.push(Uuid::from_u128(7));
    assert_eq!(scope_rules(&role(), &local), local);
    preset.shared_application_kinds = Some(vec![]);
    assert_eq!(
        serde_json::to_value(&preset).unwrap()["shared_application_kinds"],
        serde_json::json!([])
    );
    let cleared = scope_rules(&preset, &local);
    for rule in &mut local {
        rule.include_shared = false;
    }
    assert_eq!(cleared, local);
}

#[test]
fn shared_only_change_updates_v24_role_and_detects_local_drift() {
    let mut rules = scope_rules(&role(), &[]);
    let modes: BTreeMap<_, _> = rules
        .iter()
        .map(|r| (r.kind.as_str(), r.mode.as_str()))
        .collect();
    let old = template_resource_fingerprint(&serde_json::json!(["Editor", "", [], modes])).unwrap();
    let hash = |rules: &[ReplaceRoleApplicationKindScopeRule]| {
        fingerprint("Editor", "", &[], rules).unwrap()
    };
    assert_eq!(hash(&rules), old);
    rules[0].include_shared = true;
    let new = hash(&rules);
    rules.reverse();
    assert_eq!(hash(&rules), new);
    let baseline = TemplateResourceBaseline {
        key: TemplateResourceKey {
            kind: "role".into(),
            source_id: role().code,
        },
        target_id: Uuid::nil().to_string(),
        generation: 1,
        applied_fingerprint: Some(old.clone()),
        pending: None,
        committed_operation_id: None,
        committed_fingerprint: None,
    };
    assert_eq!(
        decide_template_resource(Some(&old), &new, Some(&baseline), false).action(),
        "update"
    );
    assert_eq!(
        decide_template_resource(Some(&new), &old, Some(&baseline), false),
        TemplateMergeDecision::SkipUserModified
    );
}
