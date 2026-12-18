use super::*;

fn descriptor() -> NotificationTypeDescriptor {
    let mut descriptor = system_notification_descriptor();
    descriptor.log = None;
    descriptor.type_code = "example/notification/private".into();
    descriptor.authorization = Some(
        serde_json::from_value(json!({
            "actions":[{"code":"qr","label":"Scan","kind":"qr_code"}],
            "managed_secret_keys":["token","user_id"]
        }))
        .unwrap(),
    );
    descriptor
}

fn types(old: &NotificationTypeDescriptor, new: &NotificationTypeDescriptor) -> Vec<String> {
    compatible_notification_migration_types(
        &json!({"notification_types":[old]}),
        &json!({"notification_types":[new]}),
    )
    .unwrap()
}

#[test]
fn migration_ignores_presentation_and_secret_key_order() {
    let old = descriptor();
    let mut new = old.clone();
    new.display_name = "New display name".into();
    new.description = "New description".into();
    let authorization = new.authorization.as_mut().unwrap();
    authorization.actions[0].label = "扫码".into();
    authorization.managed_secret_keys.reverse();
    assert_eq!(types(&old, &new), vec![old.type_code]);
}

#[test]
fn migration_keeps_channel_configuration_compatible_when_log_mapping_changes() {
    let legacy = descriptor();
    let mut mapped = legacy.clone();
    mapped.log = Some(
        serde_json::from_value(json!({
            "title":"/title", "content":"/content",
            "extra":{"recipient_count":{"source":"result","pointer":"/recipient_count"}}
        }))
        .unwrap(),
    );
    let mut changed = mapped.clone();
    changed.log = Some(
        serde_json::from_value(json!({
            "content":"/content",
            "extra":{"notification_ids":{"source":"result","pointer":"/notification_ids"}}
        }))
        .unwrap(),
    );
    for (old, new) in [(&legacy, &mapped), (&mapped, &changed), (&changed, &legacy)] {
        old.validate().unwrap();
        new.validate().unwrap();
        assert_eq!(types(old, new), vec![legacy.type_code.clone()]);
    }
}

#[test]
fn migration_rejects_changed_type_config_payload_or_authority() {
    let old = descriptor();
    let mut candidates = vec![];
    let mut changed = old.clone();
    changed.type_code = "example/notification/other".into();
    candidates.push(changed);
    let mut changed = old.clone();
    changed.config_schema = json!({"type":"object","properties":{"mode":{"type":"string"}}});
    candidates.push(changed);
    let mut changed = old.clone();
    changed.input_schema["additionalProperties"] = json!(true);
    candidates.push(changed);
    let mut changed = old.clone();
    changed
        .authorization
        .as_mut()
        .unwrap()
        .managed_secret_keys
        .remove(0);
    candidates.push(changed);
    let mut changed = old.clone();
    changed.authorization = None;
    candidates.push(changed);
    for changed in candidates {
        assert!(types(&old, &changed).is_empty());
    }
}

#[test]
fn migration_rejects_ambiguous_metadata_and_removed_types() {
    let old = descriptor();
    let metadata = json!({"notification_types":[old]});
    assert!(
        compatible_notification_migration_types(&metadata, &json!({}))
            .unwrap()
            .is_empty()
    );
    assert!(compatible_notification_migration_types(
        &metadata,
        &json!({"notification_types":[old,old]})
    )
    .is_err());
    assert!(compatible_notification_migration_types(
        &metadata,
        &json!({"notification_types":null})
    )
    .is_err());
}

#[test]
fn migration_preserves_receive_identity_while_allowing_tool_contract_updates() {
    let mut old = descriptor();
    let mcp_tools = ["history_messages", "history_files", "read_file"].map(|name| {
        json!({
            "name":name,"description":name,"operation":name,"input_schema":{"type":"object"}
        })
    });
    old.receive = Some(
        serde_json::from_value(json!({
            "contribution_id":"example.notification.receive",
            "default_system_prompt":"Reply to the current conversation",
            "mcp_tools":mcp_tools
        }))
        .unwrap(),
    );
    let mut new = old.clone();
    new.receive.as_mut().unwrap().default_system_prompt = "Updated default".into();
    new.receive.as_mut().unwrap().mcp_tools[2].input_schema = json!({
        "type":"object","properties":{"message_id":{"type":"string"}},"required":["message_id"]
    });
    assert_eq!(types(&old, &new), vec![old.type_code.clone()]);
    new.receive.as_mut().unwrap().contribution_id =
        ContributionId::new("example.other.receive").unwrap();
    assert!(types(&old, &new).is_empty());
    new.receive = None;
    assert!(types(&old, &new).is_empty());
    assert_eq!(types(&new, &old), vec![old.type_code]);
}

#[test]
fn migration_rejects_secret_visibility_and_send_contribution_changes() {
    let mut old = descriptor();
    old.config_schema = json!({"type":"object","properties":{"password":{"type":"string"}}});
    old.config_form = serde_json::from_value(json!({"schema_version":"1.0.0","fields":[
        {"key":"password","label":"Password","type":"string","control":"password"}
    ]}))
    .unwrap();
    let mut new = old.clone();
    new.config_form = serde_json::from_value(json!({"schema_version":"1.0.0","fields":[
        {"key":"password","label":"Password","type":"string"}
    ]}))
    .unwrap();
    assert!(types(&old, &new).is_empty());
    let mut new = old.clone();
    new.contribution_id = ContributionId::new("example.other.send").unwrap();
    assert!(types(&old, &new).is_empty());
}

#[test]
fn migration_allows_additive_private_cache_keys_without_dropping_account_keys() {
    let old = descriptor();
    let mut new = old.clone();
    new.authorization
        .as_mut()
        .unwrap()
        .managed_secret_keys
        .extend([
            "typing_ticket".to_owned(),
            "typing_ticket_expires_at_ms".to_owned(),
        ]);
    assert_eq!(types(&old, &new), vec![old.type_code.clone()]);
    assert!(
        types(&new, &old).is_empty(),
        "removing declared fields needs an explicit migration"
    );
}

fn migration_fixture() -> [NotificationTypeDescriptor; 3] {
    ["zulu", "alpha", "beta"].map(|name| {
        let mut item = descriptor();
        item.type_code = format!("example/notification/{name}");
        item
    })
}

#[test]
fn migration_matches_ordered_intersection_for_target_permutations_and_subsets() {
    let current = migration_fixture();
    let metadata = json!({"notification_types":current});
    let [a, b, c] = current.each_ref();
    for order in [
        [a, b, c],
        [a, c, b],
        [b, a, c],
        [b, c, a],
        [c, a, b],
        [c, b, a],
    ] {
        for len in 0..=order.len() {
            let target = &order[..len];
            // Only the codes differ, so a linear membership scan is the oracle.
            let expected: Vec<_> = current
                .iter()
                .filter(|old| target.iter().any(|new| old.type_code == new.type_code))
                .map(|old| old.type_code.clone())
                .collect();
            assert_eq!(
                compatible_notification_migration_types(
                    &metadata,
                    &json!({"notification_types":target}),
                )
                .unwrap(),
                expected
            );
        }
    }
}

#[test]
fn migration_skips_only_the_incompatible_match_in_current_order() {
    let [a, mut b, c] = migration_fixture();
    let current = json!({"notification_types":[a,b,c]});
    b.authorization = None;
    let target = json!({"notification_types":[c,b,a]});
    assert_eq!(
        compatible_notification_migration_types(&current, &target).unwrap(),
        vec![a.type_code, c.type_code]
    );
}

#[test]
fn migration_rejects_duplicate_codes_even_when_the_other_side_is_empty() {
    use control_plane_contracts::ControlPlaneContractError;

    let original = descriptor();
    let mut changed = original.clone();
    changed.authorization = None;
    let duplicate = json!({"notification_types":[original,changed]});
    let empty = json!({"notification_types":[]});
    for (current, target) in [(&duplicate, &empty), (&empty, &duplicate)] {
        let error = compatible_notification_migration_types(current, target).unwrap_err();
        assert_eq!(
            error.downcast_ref::<ControlPlaneContractError>(),
            Some(&ControlPlaneContractError::Conflict(
                "notification_type_metadata"
            ))
        );
    }
}
