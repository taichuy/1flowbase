use super::*;

#[tokio::test]
async fn map_resource_to_model_rejects_foreign_instance_workspace() {
    let repository = InMemoryDataSourceRepository::default();
    let service = data_source_service(
        repository.clone(),
        StubDataSourceRuntime::ready(),
        "test-master-key",
    );
    let created = service
        .create_instance(CreateDataSourceInstanceCommand {
            actor_user_id: user_id(),
            workspace_id: workspace_id(),
            installation_id: installation_id(),
            source_code: "acme_hubspot_source".into(),
            display_name: "HubSpot".into(),
            config_json: json!({ "client_id": "abc" }),
            secret_json: json!({}),
        })
        .await
        .unwrap();

    let error = service
        .map_resource_to_model(MapDataSourceResourceToModelCommand {
            actor_user_id: user_id(),
            workspace_id: Uuid::from_u128(0x999),
            instance_id: created.instance.id,
            resource_key: "contacts".into(),
            template_provider: "acme_hubspot_source".into(),
            template_code: "contacts".into(),
            template_version: "v1".into(),
        })
        .await
        .unwrap_err();

    assert!(error.to_string().contains("workspace_id"));
    assert!(repository.mapped_models().await.is_empty());
}
