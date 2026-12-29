use super::*;
use serde_json::json;

#[test]
fn binds_only_the_editor_flow_id_without_modifying_signed_source() {
    let source =
        json!({"meta":{"flowId":"template","title":"template"},"nodes":[{"id":"template"}]});
    let flow_id = Uuid::from_u128(7);
    let document = bind_flow(&source, flow_id).unwrap();
    assert_eq!(source["meta"]["flowId"], "template");
    assert_eq!(
        document,
        json!({"meta":{"flowId":flow_id.to_string(),"title":"template"},"nodes":[{"id":"template"}]})
    );
    assert!(bind_flow(&json!({"meta":null}), flow_id).is_err());
}

#[test]
fn installation_neither_exposes_an_api_nor_starts_the_schedule() {
    let actor = Uuid::from_u128(1);
    let id = Uuid::from_u128(2);
    let payload = json!({"inputs":{"enabled":true,"limit":3}});
    let cron = "5 4 * * *";
    let (publish, schedule) = activation_commands(actor, id, cron, &payload);
    assert_eq!((publish.actor_user_id, publish.application_id), (actor, id));
    assert!(!publish.api_enabled);
    assert!(publish.mapping.extension.is_none());
    assert_eq!(
        (schedule.actor_user_id, schedule.application_id),
        (actor, id)
    );
    assert!(!schedule.enabled);
    assert_eq!(schedule.cron, cron);
    assert_eq!(schedule.input_payload, payload);
    assert!(schedule.timezone.is_empty());
}
