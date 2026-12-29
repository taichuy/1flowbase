use super::*;
use serde_json::json;

fn contribution() -> ManagedApplicationContribution {
    ManagedApplicationContribution {
        code: "cleanup".into(),
        name: "Cleanup".into(),
        description: "Managed schedule".into(),
        cron: "5 4 * * *".into(),
        input_payload: json!({"inputs":{}}),
        flow_document: domain::default_flow_document_for_application(
            ApplicationType::Workflow,
            Uuid::nil(),
        ),
    }
}

#[test]
fn archive_uses_installer_and_defers_schedule_to_validated_replace() {
    let app = contribution();
    let actor = Uuid::from_u128(1);
    let command = archive_command(actor, &app);
    assert_eq!(command.actor_user_id, actor);
    assert!(command.source_extension_installation_id.is_none());
    let entry = command.entry;
    assert_eq!(entry.application.application_type, "workflow");
    assert_eq!(
        entry.application.workflow_trigger_type.as_deref(),
        Some("schedule")
    );
    assert_eq!(entry.application.name, app.name);
    assert_eq!(entry.application.description, app.description);
    assert_eq!(entry.flow_document, app.flow_document);
    assert!(entry.workflow_trigger_config.is_none());
}

#[cfg(feature = "test-support")]
#[tokio::test]
async fn archive_provision_binds_editor_flow_and_keeps_root_schedule_disabled() -> Result<()> {
    use control_plane_contracts::ports::{
        ApplicationPublicationRepository, PortableTemplateTransactionRepository,
        WorkflowScheduleTriggerRepository,
    };
    let (state, _) = crate::test_support::support::test_api_state_with_database_url().await;
    let actor: Uuid = sqlx::query_scalar("select id from users where account='root'")
        .fetch_one(state.store.pool())
        .await?;
    let app = contribution();
    let mut tx = state.store.begin_portable_template_transaction().await?;
    let store = &tx.repository;
    assert!(provision(&state, Uuid::nil(), &app, store).await.is_err());
    let mut unresolved = app.clone();
    unresolved.name = "unresolved companion".into();
    unresolved.flow_document["graph"]["nodes"][0]["type"] = json!("missing_builtin");
    let err = provision(&state, actor, &unresolved, store)
        .await
        .unwrap_err();
    assert!(
        err.to_string()
            .contains("unresolved companion workflow nodes"),
        "{err}"
    );
    let id = provision(&state, actor, &app, store).await?;
    let published = store
        .load_active_application_publication(id)
        .await?
        .unwrap();
    assert_eq!(published.workspace_id, state.bootstrap_workspace_id);
    assert_eq!(published.created_by, actor);
    assert_ne!(published.flow_id, Uuid::nil());
    assert!(!published.api_enabled);
    assert!(published.mapping_snapshot.extension.is_none());
    let mut expected = app.flow_document.clone();
    expected["meta"]["flowId"] = json!(published.flow_id);
    assert_eq!(published.document_snapshot, expected);
    assert_eq!(app.flow_document["meta"]["flowId"], json!(Uuid::nil()));
    let trigger = store.get_workflow_schedule_trigger(id).await?.unwrap();
    assert_eq!(trigger.created_by, actor);
    assert!(!trigger.enabled);
    assert_eq!(trigger.cron, app.cron);
    assert_eq!(trigger.input_payload, app.input_payload);
    let mut malformed = app.clone();
    malformed.name.push_str(" malformed");
    malformed.flow_document["meta"] = Value::Null;
    assert!(provision(&state, actor, &malformed, store).await.is_err());
    tx.guard.rollback().await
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
