//! Real package declarations, schema compiler, PG tables and authenticated credentials.
//! Inventory is input to the pure resolver; this does not claim to run worker processes.
use super::{fixture::Fixture, preservation::value};
use anyhow::{ensure, Result};
use control_plane::{plugin_management::*, ports::*};
use control_plane_contracts::PluginCredentialRepository;
use domain::{PluginDesiredState, PluginInstallationRecord, SYSTEM_SCOPE_ID};
use extension_contracts::*;
use plugin_framework::{parse_plugin_manifest, PluginManifestV1, PluginSchemaOwner};
use serde_json::json;
use std::{collections::BTreeMap, path::PathBuf};
use storage_durable_postgres::PgPluginCredentialRepository;
use uuid::Uuid;

fn load(path: &str) -> Result<(PluginManifestV1, PluginInstallationRecord)> {
    let root = PathBuf::from(std::env::var("AC009_BUSINESS_ROOT")?);
    let raw = std::fs::read_to_string(
        root.join("runtime-extensions")
            .join(path)
            .join("manifest.yaml"),
    )?;
    let manifest = parse_plugin_manifest(&raw)?;
    let code = manifest.plugin_code()?.to_owned();
    let now = time::OffsetDateTime::now_utc();
    let record = PluginInstallationRecord {
        id: Uuid::now_v7(),
        scope_id: SYSTEM_SCOPE_ID,
        category: domain::ExtensionCategory::RuntimeExtensions,
        organization: manifest.publisher_namespace.clone(),
        provider_code: code.clone(),
        plugin_id: format!("{code}@{}", manifest.version),
        plugin_version: manifest.version.clone(),
        contract_version: manifest.contract_version.clone(),
        protocol: "stdio_json_multiplex_v1".into(),
        display_name: code,
        source_kind: "uploaded".into(),
        trust_level: "unverified".into(),
        verification_status: domain::PluginVerificationStatus::Valid,
        desired_state: PluginDesiredState::ActiveRequested,
        expected_checksum: None,
        signature_status: domain::ExtensionSignatureStatus::Missing,
        signature_algorithm: None,
        signing_key_id: None,
        legacy_manifest_compatibility: None,
        metadata_json: json!({"managed_service": manifest.managed_service, "data_models":manifest.data_models,
            "plugin_dependencies":manifest.plugin_dependencies,"resource_imports":manifest.resource_imports,
            "resource_exports":manifest.resource_exports}),
        is_system_reserved: false,
        created_by: Uuid::nil(),
        updated_by: None,
        created_at: now,
        updated_at: now,
    };
    Ok((manifest, record))
}

async fn seed(
    f: &Fixture,
    manifest: &PluginManifestV1,
    i: &PluginInstallationRecord,
    secrets: &PgPluginCredentialRepository,
    id: &str,
) -> Result<(PluginDataBinding, PluginCredentialBinding)> {
    validate_plugin_dependencies(i, &BTreeMap::new())?;
    let owner = PluginSchemaOwner {
        publisher_namespace: i.organization.clone(),
        plugin_code: i.provider_code.clone(),
        plugin_version: i.plugin_version.clone(),
    };
    let (plan, _) = prepare_managed_schema_plan(
        &f.store,
        f.root_actor.current_workspace_id,
        owner,
        &manifest.data_models,
    )
    .await?;
    f.store.apply_managed_schema(&plan).await?;
    let mut data = PluginDataBinding {
        managed_subject: None,
        record_permissions: None,
        publisher_namespace: i.organization.clone(),
        plugin_code: i.provider_code.clone(),
        plugin_version: i.plugin_version.clone(),
        storage_binding: "main".into(),
        workspace_id: SYSTEM_SCOPE_ID.to_string(),
        actor_id: Some(f.root_actor.user_id.to_string()),
        provider_instance_id: i.id.to_string(),
        permissions: [PluginDataPermission::Read, PluginDataPermission::Write].into(),
        deadline_unix_ms: i64::MAX,
    };
    for collection in manifest
        .data_models
        .iter()
        .flat_map(|m| &m.owned_collections)
    {
        let values = collection
            .fields
            .iter()
            .map(|field| {
                (
                    field.field_code.clone(),
                    value(field, &i.id.to_string(), id),
                )
            })
            .collect();
        let target = PluginDataTarget::OwnedCollection {
            collection_code: collection.collection_code.clone(),
        };
        f.store
            .execute(
                &data,
                &PluginDataRequest {
                    idempotency_key: None,
                    operations: vec![PluginDataOperation::Insert { target, values }],
                },
            )
            .await?;
    }
    data.record_permissions = Some(PluginDataRecordPermissionContext {
        actor_user_id: f.root_actor.user_id.to_string(),
        caller_workspace_id: f.root_actor.current_workspace_id.to_string(),
        active_role_code: f.root_actor.effective_display_role.clone(),
        is_root: true,
        resources: vec![PluginDataRecordResource {
            resource_code: "hosts".into(),
            collection_code: "ssh_hosts".into(),
            id_field: "host_id".into(),
            action_code: "view".into(),
            record_id: None,
        }],
    });
    let credential = PluginCredentialBinding {
        installation_id: i.id.to_string(),
        contribution_id: "hosts.test".into(),
        publisher_namespace: i.organization.clone(),
        plugin_code: i.provider_code.clone(),
        plugin_version: i.plugin_version.clone(),
        scope_id: SYSTEM_SCOPE_ID.to_string(),
        deadline_unix_ms: i64::MAX,
    };
    secrets
        .execute_plugin_credential(
            &credential,
            &PluginCredentialRequest::Put {
                credential_id: id.into(),
                value: json!({"owner":i.id}),
            },
        )
        .await?;
    Ok((data, credential))
}

pub async fn run(f: &Fixture) -> Result<()> {
    let (ssh_manifest, ssh) = load("@taichuy/ssh")?;
    let (monitor_manifest, mut monitor) = load("@IQLater/compute-monitor")?;
    ensure!(
        ssh_manifest.data_models == monitor_manifest.data_models
            && !ssh_manifest.data_models.is_empty()
    );
    let secrets = PgPluginCredentialRepository::new(f.pool.clone(), Uuid::now_v7().to_string())?;
    let id = Uuid::now_v7().to_string();
    let (ssh_data, ssh_secret) = seed(f, &ssh_manifest, &ssh, &secrets, &id).await?;
    let (local, credential) = seed(f, &monitor_manifest, &monitor, &secrets, &id).await?;
    let get = PluginCredentialRequest::Get { credential_id: id };
    let read = PluginDataRequest {
        idempotency_key: None,
        operations: vec![PluginDataOperation::Find {
            target: PluginDataTarget::OwnedCollection {
                collection_code: "ssh_hosts".into(),
            },
            fields: vec!["host_id".into()],
            filters: vec![],
            order: vec![],
            page: PluginDataPage {
                limit: 2,
                offset: 0,
            },
        }],
    };
    let ssh_rows = f.store.execute(&ssh_data, &read).await?;
    let local_rows = f.store.execute(&local, &read).await?;
    ensure!(ssh_rows != local_rows);
    let providers = BTreeMap::from([(ssh.id, ssh.clone())]);
    for external in [false, true, false] {
        monitor.metadata_json["resource_bindings"] = if external {
            json!({"ssh-hosts-v1":{"source_mode":"external","provider_installation_id":ssh.id}})
        } else {
            json!({"ssh-hosts-v1":{"source_mode":"local"}})
        };
        let data = resolve_plugin_data_binding(&monitor, &providers, &local, &read)?;
        let key = resolve_plugin_credential_binding(&monitor, &providers, &credential, &get)?;
        assert_eq!(
            &f.store.execute(&data, &read).await?,
            if external { &ssh_rows } else { &local_rows }
        );
        let owner = if external { ssh.id } else { monitor.id };
        ensure!(
            secrets.execute_plugin_credential(&key, &get).await?.value
                == Some(json!({"owner":owner}))
        );
    }
    // Withdraw each participant from the inventory; neither physical data set is removed.
    validate_plugin_dependencies(&monitor, &BTreeMap::new())?;
    validate_plugin_dependencies(&ssh, &BTreeMap::new())?;
    assert_eq!(f.store.execute(&ssh_data, &read).await?, ssh_rows);
    assert_eq!(f.store.execute(&local, &read).await?, local_rows);
    ensure!(
        secrets
            .execute_plugin_credential(&ssh_secret, &get)
            .await?
            .value
            == Some(json!({"owner":ssh.id}))
    );
    Ok(())
}
