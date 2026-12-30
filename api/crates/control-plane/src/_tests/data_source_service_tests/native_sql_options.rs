use super::*;
use std::{fs, path::PathBuf};

struct Package(PathBuf);

impl Package {
    fn new() -> Self {
        let path = std::env::temp_dir().join(Uuid::now_v7().to_string());
        fs::create_dir(&path).unwrap();
        Self(path)
    }

    fn enable_sql(&self) {
        fs::write(
            self.0.join("manifest.yaml"),
            include_str!("../fixtures/acme_data_source/manifest.yaml"),
        )
        .unwrap();
        fs::create_dir(self.0.join("datasource")).unwrap();
        fs::write(
            self.0.join("datasource/acme_hubspot_source.yaml"),
            "source_code: acme_hubspot_source\ncapabilities: [native_sql/v1]\n",
        )
        .unwrap();
    }
}

impl Drop for Package {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

async fn add_source(repo: &InMemoryDataSourceRepository, id: Uuid, name: &str) {
    repo.create_instance(&CreateDataSourceInstanceInput {
        instance_id: Uuid::now_v7(),
        workspace_id: workspace_id(),
        installation_id: id,
        source_code: seeded_installation().provider_code,
        display_name: name.into(),
        status: DataSourceInstanceStatus::Ready,
        config_json: json!({}),
        metadata_json: json!({}),
        defaults: Default::default(),
        created_by: user_id(),
    })
    .await
    .unwrap();
}

async fn install(repo: &InMemoryDataSourceRepository, path: Option<String>) -> Uuid {
    let id = Uuid::now_v7();
    repo.installations.write().await.insert(
        id,
        PluginInstallationRecord {
            id,
            ..seeded_installation()
        },
    );
    let artifact = PluginArtifactInstanceRecord {
        installation_id: id,
        local_path: path,
        ..seeded_artifact()
    };
    repo.artifact_instances
        .write()
        .await
        .insert((artifact.node_id.clone(), id), artifact);
    let mut assignments = repo.assignments.write().await;
    let template = assignments[0].clone();
    assignments.push(PluginAssignmentRecord {
        id: Uuid::now_v7(),
        installation_id: id,
        ..template
    });
    id
}

#[tokio::test]
async fn isolates_local_failures_once_per_installation_and_retries_next_request() {
    let repo = InMemoryDataSourceRepository::default();
    let service = data_source_service(repo.clone(), StubDataSourceRuntime::ready(), "key");
    let healthy = Package::new();
    healthy.enable_sql();
    let broken = Package::new();
    fs::write(broken.0.join("manifest.yaml"), "[").unwrap();
    let good = install(&repo, Some(healthy.0.display().to_string())).await;
    let bad = install(&repo, Some(broken.0.display().to_string())).await;
    let missing = install(&repo, Some(broken.0.join("absent").display().to_string())).await;
    let empty = Package::new();
    let no_manifest = install(&repo, Some(empty.0.display().to_string())).await;
    let unavailable = install(&repo, None).await;
    for (id, name) in [
        (good, "Z"),
        (bad, "B"),
        (missing, "missing"),
        (no_manifest, "no manifest"),
        (unavailable, "offline"),
        (bad, "C"),
        (good, "A"),
        (installation_id(), "no sql"),
        (Uuid::now_v7(), "unassigned"),
    ] {
        add_source(&repo, id, name).await;
    }
    for expected in [vec!["A", "Z"], vec!["A", "B", "C", "Z"]] {
        let options = service
            .list_native_sql_options(user_id(), workspace_id())
            .await
            .unwrap();
        assert_eq!(options[0].data_source_instance_id, "main");
        assert_eq!(
            options[1..]
                .iter()
                .map(|o| o.display_name.as_str())
                .collect::<Vec<_>>(),
            expected
        );
        let reads = std::mem::take(&mut *repo.installation_reads.write().await);
        let ids = [
            good,
            bad,
            missing,
            no_manifest,
            unavailable,
            installation_id(),
        ];
        assert_eq!(reads.len(), ids.len());
        for id in ids {
            assert!(reads.contains(&id));
        }
        if expected.len() == 2 {
            broken.enable_sql();
        }
    }
}

#[tokio::test]
async fn rejects_wrong_workspace_before_lookup_and_propagates_storage_failure() {
    let repo = InMemoryDataSourceRepository {
        fail_installation_read: true,
        ..Default::default()
    };
    add_source(&repo, installation_id(), "A").await;
    let service = data_source_service(repo.clone(), StubDataSourceRuntime::ready(), "key");
    assert!(service
        .list_native_sql_options(user_id(), Uuid::now_v7())
        .await
        .is_err());
    let mut member = actor();
    member.is_root = false;
    let denied = data_source_service(
        repo.for_actor(member),
        StubDataSourceRuntime::ready(),
        "key",
    )
    .list_native_sql_options(user_id(), workspace_id())
    .await
    .unwrap_err();
    assert!(matches!(
        denied.downcast_ref::<crate::errors::ControlPlaneError>(),
        Some(crate::errors::ControlPlaneError::PermissionDenied(_))
    ));
    assert!(repo.installation_reads.read().await.is_empty());
    let error = service
        .list_native_sql_options(user_id(), workspace_id())
        .await
        .unwrap_err();
    assert_eq!(error.to_string(), "installation storage unavailable");
}

#[tokio::test]
async fn missing_node_context_is_not_an_installation_failure() {
    let repo = InMemoryDataSourceRepository::default();
    add_source(&repo, installation_id(), "A").await;
    let service =
        DataSourceService::new(repo, Some(Box::new(StubDataSourceRuntime::ready())), "key");
    let error = service
        .list_native_sql_options(user_id(), workspace_id())
        .await
        .unwrap_err();
    assert!(matches!(
        error.downcast_ref::<crate::errors::ControlPlaneError>(),
        Some(crate::errors::ControlPlaneError::Conflict(
            "plugin_node_context_required"
        ))
    ));
}
