//! Real-Postgres integration tests for Privacy Masking runtime policies, atomic lifecycle fencing,
//! workspace isolation, keyset log pagination, and zero-plaintext audit guarantees (AC-001 ~ AC-004).
use std::sync::Arc;

use control_plane::{
    audit::audit_log,
    plugin_management::ManagedPrivacyMaskingService,
    ports::{
        CommitPluginFamilyUninstallInput, GrantContributionAuthorizationInput,
        ListPrivacyMaskingLogsQuery, PluginContributionAuthorityRepository, PluginRepository,
        PrivacyMaskingInvalidationObserver, PrivacyMaskingRepository,
        RevokeContributionAuthorizationInput, UpdatePluginDesiredStateInput,
        UpsertPluginArtifactInstanceInput, UpsertPluginInstallationInput,
    },
    privacy_masking::{
        list_builtin_rule_descriptors, PrivacyInvocationContext, PrivacyMaskingKernel,
        BUILTIN_EMAIL,
    },
};
use domain::{
    ContributionResourceScope, ExtensionCategory, ExtensionSignatureStatus,
    PluginArtifactInstanceStatus, PluginAvailabilityStatus, PluginDesiredState,
    PluginRuntimeStatus, PluginVerificationStatus,
};
use extension_contracts::provider_contract::{
    ProviderInvocationInput, ProviderMessage, ProviderMessageRole,
};
use extension_contracts::{
    PrivacyMaskingBinding, PrivacyMaskingCallerDto, PrivacyMaskingPort, PrivacyMaskingRequest,
    PrivacyMaskingResponse, PrivacyMaskingRuleDto, PrivacyMaskingRuleKind, PrivacyMaskingRuleMode,
    PrivacyMaskingSubjectBindingDto, PrivacyMaskingSubjectKind, PrivacyMaskingWorkspacePolicyDto,
    PRIVACY_MASKING_CONTRACT_ID, PRIVACY_POLICY_SYNC_PERMISSION,
};
use serde_json::json;
use storage_durable_postgres::{run_migrations, PgControlPlaneStore};
use time::OffsetDateTime;
use uuid::Uuid;

#[path = "privacy_masking_integration/debug_fixture.rs"]
mod debug_fixture;

fn database_url() -> String {
    std::env::var("DATABASE_URL")
        .unwrap_or_else(|_| "postgres://postgres:1flowbase@127.0.0.1:35432/1flowbase".into())
}

async fn setup_store_and_workspaces() -> (
    PgControlPlaneStore,
    Arc<PrivacyMaskingKernel>,
    Uuid,
    Uuid,
    Uuid,
) {
    let schema = postgres_test_support::PostgresTestSchema::create(&database_url())
        .await
        .expect("isolated schema should be available");
    let pool = schema.connect().await.expect("schema should connect");
    run_migrations(&pool)
        .await
        .expect("migrations should apply");
    let base_store = PgControlPlaneStore::new(pool);
    let kernel = Arc::new(
        PrivacyMaskingKernel::new(Arc::new(base_store.clone()), "pg-integration-master-key-v1")
            .expect("kernel init"),
    );
    let store = base_store.with_privacy_masking_invalidation_observer(
        kernel.clone() as Arc<dyn PrivacyMaskingInvalidationObserver>
    );

    let tenant = store.upsert_root_tenant().await.expect("tenant");
    let ws_a = store
        .upsert_workspace(tenant.id, "privacy-ws-a")
        .await
        .expect("ws_a");
    let ws_b = store
        .upsert_workspace(tenant.id, "privacy-ws-b")
        .await
        .expect("ws_b");
    store
        .upsert_login_entry(&domain::LoginEntryRecord {
            id: domain::BUILTIN_PASSWORD_LOGIN_ENTRY_ID,
            connection_id: domain::PASSWORD_LOCAL_CONNECTION_ID,
            auth_type: "password-local".into(),
            title: "Password".into(),
            enabled: true,
            is_builtin: true,
            sort_order: 0,
            public_ui_block: String::new(),
            options: json!({}),
        })
        .await
        .expect("login entry");
    let actor = store
        .upsert_root_user(
            ws_a.id,
            "privacy-root",
            "privacy-root@example.com",
            "$argon2id$v=19$m=19456,t=2,p=1$test$test",
            "Privacy",
            "Root",
        )
        .await
        .expect("root user");

    (store, kernel, actor.id, ws_a.id, ws_b.id)
}

async fn seed_active_privacy_plugin(
    store: &PgControlPlaneStore,
    actor_id: Uuid,
    version: &str,
) -> (Uuid, domain::PluginContributionAuthoritySnapshot) {
    seed_privacy_plugin(
        store,
        actor_id,
        version,
        PluginDesiredState::ActiveRequested,
    )
    .await
}

async fn seed_privacy_plugin(
    store: &PgControlPlaneStore,
    actor_id: Uuid,
    version: &str,
    desired_state: PluginDesiredState,
) -> (Uuid, domain::PluginContributionAuthoritySnapshot) {
    seed_policy_provider(
        store,
        actor_id,
        version,
        desired_state,
        "1flowbase",
        "privacy-masking",
    )
    .await
}

async fn seed_policy_provider(
    store: &PgControlPlaneStore,
    actor_id: Uuid,
    version: &str,
    desired_state: PluginDesiredState,
    publisher: &str,
    code: &str,
) -> (Uuid, domain::PluginContributionAuthoritySnapshot) {
    let installation_id = Uuid::now_v7();
    let installed = PluginRepository::upsert_installation(
        store,
        &UpsertPluginInstallationInput {
            installation_id,
            category: ExtensionCategory::RuntimeExtensions,
            organization: publisher.to_string(),
            provider_code: code.to_string(),
            plugin_id: format!("{code}@{version}"),
            plugin_version: version.to_string(),
            contract_version: "1flowbase.extension-bus/v1".to_string(),
            protocol: "stdio_json_worker".to_string(),
            display_name: "Privacy Masking".to_string(),
            source_kind: "uploaded".to_string(),
            trust_level: "verified_official".to_string(),
            verification_status: PluginVerificationStatus::Valid,
            desired_state,
            expected_checksum: None,
            signature_status: ExtensionSignatureStatus::Missing,
            signature_algorithm: None,
            signing_key_id: None,
            metadata_json: json!({
                "binding_targets": ["system"],
                "managed_service": { "scope": "system" },
                "managed": {
                    "module": {
                        "bus_version": "v1",
                        "module_id": code,
                        "module_version": version,
                        "module_kind": "runtime",
                        "contributions": [{
                            "contribution_id": format!("{code}.service"),
                            "contributor_module_id": code,
                            "point_id": plugin_framework::MANAGED_SERVICE_POINT,
                            "contract_version": "1",
                            "mode": "append",
                            "required_permissions": [PRIVACY_POLICY_SYNC_PERMISSION]
                        }]
                    },
                    "execution_bindings": []
                }
            }),
            is_system_reserved: false,
            actor_user_id: actor_id,
        },
    )
    .await
    .expect("installation upsert");

    let snapshot = PluginContributionAuthorityRepository::grant_contribution_authorization(
        store,
        &GrantContributionAuthorizationInput {
            candidate_node_id: None,
            expected_installation_updated_at: installed.updated_at,
            installation_id,
            workspace_id: domain::SYSTEM_SCOPE_ID,
            contribution_id: format!("{code}.service"),
            point_id: plugin_framework::MANAGED_SERVICE_POINT.to_string(),
            permission: PRIVACY_POLICY_SYNC_PERMISSION.to_string(),
            resource_scope: ContributionResourceScope::System,
            permission_contract_id: PRIVACY_MASKING_CONTRACT_ID.to_string(),
            permission_contract_version: "1".to_string(),
            actor_user_id: actor_id,
            audit_log: audit_log(
                None,
                Some(actor_id),
                "plugin_contribution_authorization",
                Some(installation_id),
                "grant",
                json!({}),
            ),
        },
    )
    .await
    .expect("grant privacy.policy.sync");

    (installation_id, snapshot)
}

fn sample_policy_for_instance(
    instance_id: Uuid,
    restore_output: bool,
) -> PrivacyMaskingWorkspacePolicyDto {
    let email_desc = list_builtin_rule_descriptors()
        .into_iter()
        .find(|d| d.builtin_code == BUILTIN_EMAIL)
        .expect("email builtin exists");
    PrivacyMaskingWorkspacePolicyDto {
        enabled: true,
        allowlist: vec![],
        rules: vec![PrivacyMaskingRuleDto {
            rule_id: email_desc.builtin_code.clone(),
            name: email_desc.display_name_zh,
            kind: PrivacyMaskingRuleKind::Builtin,
            builtin_code: Some(email_desc.builtin_code),
            placeholder_kind: email_desc.placeholder_kind,
            pattern: None,
            enabled: true,
            priority: 1,
        }],
        output_bindings: vec![],
        subject_bindings: vec![PrivacyMaskingSubjectBindingDto {
            binding_id: format!("bind-{instance_id}"),
            subject_kind: PrivacyMaskingSubjectKind::ModelProviderInstance,
            subject_id: instance_id.to_string(),
            subject_name: "Prod Model".to_string(),
            enabled: true,
            restore_output,
            rule_mode: PrivacyMaskingRuleMode::AllEnabled,
            rule_ids: vec![],
        }],
    }
}

async fn create_privacy_fixture_app(
    store: &PgControlPlaneStore,
    workspace_id: Uuid,
    actor_user_id: Uuid,
) -> domain::ApplicationRecord {
    use control_plane::ports::CreateApplicationInput;
    store
        .create_application(&CreateApplicationInput {
            actor_user_id,
            workspace_id,
            application_type: domain::ApplicationType::AgentFlow,
            workflow_trigger_type: None,
            workflow_trigger_config: None,
            name: "Privacy fixture".into(),
            description: String::new(),
            icon: None,
            icon_type: None,
            icon_background: None,
        })
        .await
        .unwrap()
}

// Include test items at the crate root so existing libtest filters (including --exact) stay valid.
include!("privacy_masking_integration/workspace_isolation.rs");
include!("privacy_masking_integration/policy_lifecycle.rs");
include!("privacy_masking_integration/run_conversation_restore.rs");
include!("privacy_masking_integration/debug_event_sidecars.rs");

include!("privacy_masking_integration/agent_logs.rs");
