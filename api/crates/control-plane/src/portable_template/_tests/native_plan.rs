use super::*;
use std::collections::BTreeSet;
use TemplateMergeDecision::*;

fn history(package: &PortableTemplatePackage) -> Vec<TemplateResourceBaseline> {
    project_template_resources(package, &BTreeMap::new())
        .unwrap()
        .into_iter()
        .map(|item| TemplateResourceBaseline {
            key: item.key,
            target_id: item.target_id,
            generation: 7,
            applied_fingerprint: Some(item.fingerprint),
            pending: None,
            committed_operation_id: None,
            committed_fingerprint: None,
        })
        .collect()
}

fn plan(
    source: &PortableTemplatePackage,
    target: &PortableTemplatePackage,
    baselines: &[TemplateResourceBaseline],
) -> Vec<PlannedTemplateResource> {
    plan_native_template(
        source,
        target,
        &BTreeMap::new(),
        baselines,
        &BTreeMap::new(),
        &BTreeSet::new(),
    )
    .unwrap()
}

fn tab() -> PortableTab {
    serde_json::from_value(json!({
        "id": Uuid::from_u128(20), "title": null, "rank": "a", "is_default": true,
        "route_segment": null, "document_root_uid": "root", "document_payload": {},
        "blocks": [{"block_id":"child", "parent_block_id":null, "rank":"a",
            "presentation":"inline", "title":null, "description":null, "code_ref":"code",
            "schema_version":1, "input_mapping":{}, "output_mapping":{},
            "runtime_descriptor":{}, "source_code":""}]
    }))
    .unwrap()
}

#[test]
fn native_plan_reverse_chain_preserves_projection_order_and_metadata() {
    let mut source = snapshot();
    source.pages = (1..=256)
        .rev()
        .map(|id| group(id, (id > 1).then_some(id - 1)))
        .collect();
    let baselines = history(&source);
    let result = plan(&source, &snapshot(), &baselines[255..]);
    let desired = project_template_resources(&source, &BTreeMap::new()).unwrap();
    for (index, (item, projection)) in result.iter().zip(desired).enumerate() {
        assert_eq!(item.decision, SkipUserDeleted);
        assert_eq!(item.desired.key, projection.key);
        assert_eq!(item.desired.fingerprint, projection.fingerprint);
        assert_eq!(item.desired.value, projection.value);
        assert_eq!(item.current_fingerprint, None);
        assert_eq!(item.baseline_generation, (index == 255).then_some(7));
        assert!(item.write_intent(Uuid::nil()).is_none());
    }
    assert_eq!(result.len(), 256);
}

#[test]
fn native_plan_cycles_require_a_seed_and_keep_existing_skip_reasons() {
    let mut source = snapshot();
    source.pages = vec![group(1, Some(2)), group(2, Some(1)), group(3, Some(1))];
    assert!(plan(&source, &snapshot(), &[])
        .iter()
        .all(|p| p.decision == Initialize));
    let mut target = source.clone();
    target.pages.remove(0);
    let baselines = history(&source);
    let result = plan(&source, &target, &baselines[..2]);
    // Existing unchanged page 2 becomes unavailable, but page 3 keeps its reason.
    assert_eq!(
        result
            .iter()
            .map(|p| p.decision.clone())
            .collect::<Vec<_>>(),
        vec![SkipUserDeleted, SkipUserDeleted, SkipUnknownBaseline]
    );

    let mut target = source.clone();
    target.pages[0].title = Some("local".into());
    target.pages.truncate(1);
    let result = plan(&source, &target, &baselines[..1]);
    assert_eq!(
        result
            .iter()
            .map(|p| p.decision.clone())
            .collect::<Vec<_>>(),
        vec![SkipUserModified, Initialize, Initialize]
    );
    assert!(plan(&source, &source, &baselines)
        .iter()
        .all(|p| p.decision == Unchanged));
}

#[test]
fn native_plan_shared_tab_source_propagates_pending_document_without_overwriting_tab() {
    let mut source = snapshot();
    source.pages = vec![group(1, None)];
    source.pages[0].tabs.push(tab());
    let mut baselines = history(&source);
    let document = baselines
        .iter_mut()
        .find(|b| b.key.kind == "tab_document")
        .unwrap();
    document.pending = Some(TemplateWriteIntent {
        operation_id: Uuid::from_u128(100),
        target_id: document.target_id.clone(),
        expected_fingerprint: None,
        desired_fingerprint: document.applied_fingerprint.clone().unwrap(),
    });
    // Mapping only the document's baseline cannot remove a document independently
    // from its tab DTO, so make both absent and leave only the document pending.
    let result = plan(&source, &snapshot(), &baselines[2..3]);
    assert_eq!(
        result
            .iter()
            .map(|p| p.decision.clone())
            .collect::<Vec<_>>(),
        vec![Initialize, Initialize, SkipPendingWrite, SkipUserDeleted]
    );
}

#[test]
fn native_plan_fields_and_visibility_follow_sources_but_not_role_codes() {
    let mut source = snapshot();
    source.pages = vec![group(1, None), group(2, None)];
    source.pages[1].tabs.push(tab());
    source.pages[1].visibility_rules = vec![
        PortablePageVisibilityRule {
            role_code: Uuid::from_u128(1).to_string(),
            tab_id: None,
            visibility: domain::frontstage::FrontstagePageVisibility::Visible,
        },
        PortablePageVisibilityRule {
            role_code: "reader".into(),
            tab_id: Some(Uuid::from_u128(20)),
            visibility: domain::frontstage::FrontstagePageVisibility::Visible,
        },
    ];
    let mut model = model(1, "model");
    model.fields.push(
        serde_json::from_value(json!({
            "id":Uuid::from_u128(30), "code":"field", "title":"Field", "field_kind":"string",
            "is_system":false, "is_required":false, "api_required":false, "is_unique":false,
            "display_options":{}, "relation_options":{}
        }))
        .unwrap(),
    );
    source.data_models.push(model);
    let baselines = history(&source);
    let seeds: Vec<_> = baselines
        .into_iter()
        .filter(|b| {
            (b.key.kind == "page" && b.key.source_id == Uuid::from_u128(1).to_string())
                || b.key.kind == "tab_document"
        })
        .collect();
    let result = plan(&source, &snapshot(), &seeds);
    let decisions: Vec<_> = result
        .iter()
        .map(|p| (p.desired.key.kind.as_str(), p.decision.clone()))
        .collect();
    assert_eq!(
        decisions,
        vec![
            ("page", SkipUserDeleted),
            ("page", Initialize),
            ("page_visibility", Initialize),
            ("page_visibility", SkipUserDeleted),
            ("tab", Initialize),
            ("tab_document", SkipUserDeleted),
            ("block", SkipUserDeleted),
            ("data_model", Initialize),
            ("model_field", SkipUserDeleted),
        ]
    );
}

#[test]
fn native_identity_fields_choose_first_or_match_and_read_prior_writes() {
    let field = |id, code: &str| {
        serde_json::from_value::<PortableModelField>(json!({
            "id":Uuid::from_u128(id), "code":code, "title":"Field", "field_kind":"string",
            "is_system":false, "is_required":false, "api_required":false, "is_unique":false,
            "display_options":{}, "relation_options":{}
        }))
        .unwrap()
    };
    let mut target = snapshot();
    let mut builtin = model(2, "builtin");
    builtin.builtin = true;
    builtin.fields = vec![field(11, "early"), field(12, "late"), field(13, "early")];
    // A non-builtin code match must not hide the later builtin match.
    target.data_models = vec![model(1, "builtin"), builtin.clone(), model(2, "duplicate")];
    let mut source = snapshot();
    builtin.id = Uuid::from_u128(3);
    builtin.fields = vec![field(12, "early"), field(12, "absent")];
    source.data_models = vec![builtin.clone(), builtin];
    let mut ids = BTreeMap::new();
    map_existing_template_identities(&source, &target, &mut ids);
    assert_eq!(
        ids,
        BTreeMap::from([
            (
                Uuid::from_u128(3).to_string(),
                Uuid::from_u128(2).to_string()
            ),
            (
                Uuid::from_u128(12).to_string(),
                Uuid::from_u128(11).to_string()
            ),
        ])
    );
}

#[test]
fn native_identity_default_tabs_preserve_first_match_and_mapping_presence() {
    let mut source = snapshot();
    source.pages = vec![group(1, None)];
    let mut source_tab = tab();
    source_tab.id = Uuid::from_u128(21);
    source_tab.document_root_uid = "source-root".into();
    source_tab.blocks[0].code_ref = "source-code".into();
    source_tab.blocks[0].runtime_descriptor = json!({
        "contribution":{"pluginId":"p", "pluginVersion":"1", "code":"c"},
        "catalog":{"installationId":"source-install"}
    });
    source.pages[0].tabs.push(source_tab);
    let mut target = source.clone();
    target.pages[0].tabs[0].id = Uuid::from_u128(20);
    target.pages[0].tabs[0].document_root_uid = "target-root".into();
    target.pages[0].tabs[0].blocks[0].code_ref = "target-code".into();
    target.pages[0].tabs[0].blocks[0].runtime_descriptor["catalog"]["installationId"] =
        json!("target-install");
    let mut duplicate = target.pages[0].tabs[0].clone();
    duplicate.document_root_uid = "wrong-root".into();
    target.pages[0].tabs.push(duplicate);
    source.pages.push(source.pages[0].clone());

    let mut ids = BTreeMap::from([(Uuid::from_u128(21).to_string(), "invalid-uuid".into())]);
    map_existing_template_identities(&source, &target, &mut ids);
    assert!(!ids.contains_key("source-root"));
    ids.clear();
    map_existing_template_identities(&source, &target, &mut ids);
    assert_eq!(
        ids.get("source-root").map(String::as_str),
        Some("target-root")
    );
    assert_eq!(
        ids.get("source-code").map(String::as_str),
        Some("target-code")
    );
    assert_eq!(
        ids.get("source-install").map(String::as_str),
        Some("target-install")
    );
    assert_eq!(
        ids.get(&Uuid::from_u128(21).to_string()),
        Some(&Uuid::from_u128(20).to_string())
    );
    ids.clear();
    target.pages[0].tabs[0].blocks[0].runtime_descriptor["contribution"]["code"] = json!("other");
    map_existing_template_identities(&source, &target, &mut ids);
    assert!(!ids.contains_key("source-install"));
}

#[test]
fn native_model_code_binding_requires_an_unoccupied_compatible_superset() {
    let mut source = snapshot();
    let mut required = model(1, "orders");
    required.fields.push(
        serde_json::from_value(json!({
            "id": Uuid::from_u128(10), "code": "label", "title": "Label", "field_kind": "string",
            "is_system": false, "is_required": false, "api_required": false, "is_unique": false,
            "display_options": {}, "relation_options": {}
        }))
        .unwrap(),
    );
    source.data_models.push(required.clone());
    let mut compatible = required.clone();
    compatible.id = Uuid::from_u128(2);
    compatible.fields[0].id = Uuid::from_u128(20);
    compatible.fields.push(PortableModelField {
        id: Uuid::from_u128(21),
        code: "extra".into(),
        ..compatible.fields[0].clone()
    });
    let mut target = snapshot();
    target.data_models.push(compatible.clone());
    let mut ids = BTreeMap::new();
    let reference_only_fields = map_existing_template_identities(&source, &target, &mut ids);
    assert_eq!(ids[&required.id.to_string()], compatible.id.to_string());
    assert_eq!(
        ids[&required.fields[0].id.to_string()],
        compatible.fields[0].id.to_string()
    );
    let plan = plan_native_template(
        &source,
        &target,
        &ids,
        &[],
        &BTreeMap::new(),
        &reference_only_fields,
    )
    .unwrap();
    let preview = preview_portable_template_with_merge_plan(&source, &target, &ids, &plan);
    assert!(preview.valid, "{:?}", preview.failures);
    assert_eq!(plan.len(), 2);
    assert!(plan.iter().all(|item| item.decision == SkipUnknownBaseline));
    let mut field_history = history(&target)
        .into_iter()
        .find(|b| b.target_id == compatible.fields[0].id.to_string())
        .unwrap();
    field_history.key.source_id = required.fields[0].id.to_string();
    source.data_models[0].fields[0].title = "Upstream changed".into();
    let plan = plan_native_template(
        &source,
        &target,
        &ids,
        &[field_history],
        &BTreeMap::new(),
        &reference_only_fields,
    )
    .unwrap();
    assert!(plan.iter().all(|item| item.decision == SkipUnknownBaseline));

    target.data_models[0].fields[0].is_system = true;
    let plan = plan_native_template(
        &source,
        &target,
        &ids,
        &[],
        &BTreeMap::new(),
        &reference_only_fields,
    )
    .unwrap();
    assert!(plan.iter().all(|item| item.decision == SkipUnknownBaseline));

    let cases: [fn(&mut PortableDataModel); 4] = [
        |model| model.fields.clear(),
        |model| model.fields[0].field_kind = domain::ModelFieldKind::Boolean,
        |model| model.template_code = "other".into(),
        |model| model.builtin = true,
    ];
    for change in cases {
        target.data_models[0] = compatible.clone();
        change(&mut target.data_models[0]);
        let mut ids = BTreeMap::new();
        let reference_only_fields = map_existing_template_identities(&source, &target, &mut ids);
        assert!(ids.is_empty());
        let plan = plan_native_template(
            &source,
            &target,
            &ids,
            &[],
            &BTreeMap::new(),
            &reference_only_fields,
        )
        .unwrap();
        let preview = preview_portable_template_with_merge_plan(&source, &target, &ids, &plan);
        assert!(preview
            .failures
            .iter()
            .any(|failure| failure == "portable_template_model_code_conflict:orders"));
    }

    target.data_models[0] = compatible.clone();
    source
        .data_models
        .push(model(compatible.id.as_u128(), "other"));
    let mut ids = BTreeMap::new();
    map_existing_template_identities(&source, &target, &mut ids);
    assert!(!ids.contains_key(&required.id.to_string()));
}

#[test]
fn portable_roles_require_v4_and_explicit_group_scoped_grants() {
    let mut package = snapshot();
    let group = domain::ConsolePolicyGroup::other("other.frontend-blocks").unwrap();
    let grant =
        |id: &str, enabled| domain::ConsoleOperationPolicy::simple(id.try_into().unwrap(), enabled);
    let custom = |ops| domain::RoleConsoleGroupPolicy::custom(group.clone(), ops);
    let read = grant("frontend_blocks.view", true);
    package.roles.push(PortableRole {
        code: "example_developer".into(),
        name: "Developer".into(),
        introduction: String::new(),
        groups: vec![custom(vec![read.clone()])],
        own_application_kinds: vec![domain::ApplicationKind::AgentFlow],
        shared_application_kinds: None,
    });
    assert!(!validate_portable_template(&package).is_empty());
    package.schema_version = PORTABLE_TEMPLATE_ROLE_SCHEMA_VERSION.into();
    assert!(validate_portable_template(&package).is_empty());
    let preview = preview_portable_template(&package, &snapshot());
    assert!(preview.valid);
    assert_eq!(preview.effects.len(), 1);
    assert_eq!(preview.effects[0].kind, "role");
    assert_eq!(preview.effects[0].action, "create");
    assert!(!preview_portable_template(&package, &package).valid);
    let kind = domain::ApplicationKind::AgentFlow;
    package.roles[0].shared_application_kinds = Some(vec![kind]);
    validate_portable_roles(&package).unwrap();
    package.roles[0].shared_application_kinds = Some(vec![kind, kind]);
    assert!(validate_portable_roles(&package).is_err());
    package.roles[0].shared_application_kinds = None;
    for code in ["root", "admin", "member", " ADMIN ", ""] {
        let mut invalid = package.clone();
        invalid.roles[0].code = code.into();
        assert!(validate_portable_roles(&invalid).is_err());
    }
    for policy in [
        domain::RoleConsoleGroupPolicy::full(group.clone()),
        custom(vec![]),
        custom(vec![read.clone()]).with_enabled(false),
        custom(vec![read.clone(), read.clone()]),
        custom(vec![grant("frontend_blocks.view", false)]),
        custom(vec![grant("roles.create", true)]),
        custom(vec![grant("frontstage.blocks.update", true)]),
        custom(vec![grant("create_application", true)]),
    ] {
        let mut invalid = package.clone();
        invalid.roles[0].groups = vec![policy];
        assert!(validate_portable_roles(&invalid).is_err());
    }
    package.roles.push(package.roles[0].clone());
    assert!(validate_portable_roles(&package).is_err());
}

#[test]
fn portable_role_grants_match_expanded_operation_kind_and_group() {
    use domain::{
        ConsoleOperationPolicy as Op, ConsoleOperationRowScope as Scope,
        ConsolePolicyGroup as Group, RoleConsoleGroupPolicy as Policy,
    };
    let mut package = snapshot();
    package.schema_version = PORTABLE_TEMPLATE_ROLE_SCHEMA_VERSION.into();
    let app = Group::settings_feature("system.applications").unwrap();
    let ui = Group::settings_feature("system.ui-management").unwrap();
    let view = Op::row("list_applications".try_into().unwrap(), Scope::Own);
    let simple = |id: &str| Op::simple(id.try_into().unwrap(), true);
    package.roles.push(PortableRole {
        code: "workflow_editor".into(),
        name: "Editor".into(),
        introduction: String::new(),
        groups: vec![
            Policy::custom(
                app.clone(),
                vec![view.clone(), simple("create_application")],
            ),
            Policy::custom(ui.clone(), vec![simple("get_frontstage_block_node")]),
        ],
        own_application_kinds: vec![],
        shared_application_kinds: None,
    });
    validate_portable_roles(&package).unwrap();
    for (group, operation) in [
        (app.clone(), simple("list_applications")),
        (
            app.clone(),
            Op::row("list_applications".try_into().unwrap(), Scope::Disabled),
        ),
        (app, simple("roles.update")),
        (ui.clone(), simple("save_frontstage_block_node_code")),
        (ui, view),
        (
            Group::plugin("system.applications").unwrap(),
            simple("create_application"),
        ),
        (
            Group::settings_feature("system.roles").unwrap(),
            simple("roles.update"),
        ),
    ] {
        package.roles[0].groups = vec![Policy::custom(group, vec![operation])];
        assert!(validate_portable_roles(&package).is_err());
    }
}
