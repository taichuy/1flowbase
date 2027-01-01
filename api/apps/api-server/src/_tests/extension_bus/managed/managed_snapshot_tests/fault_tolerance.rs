use super::*;
use domain::{
    PluginArtifactInstanceStatus as Artifact, PluginDesiredState as Desired,
    PluginRuntimeStatus as Runtime,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

struct Boot {
    state: Arc<crate::app_state::ApiState>,
    database_url: String,
    runtime: RuntimeFixture,
    actor: domain::ActorContext,
}

impl Boot {
    async fn new() -> Self {
        let (state, database_url) =
            crate::_tests::support::test_api_state_with_database_url().await;
        let actor_id = sqlx::query_scalar("select id from users where account='root'")
            .fetch_one(state.store.pool())
            .await
            .unwrap();
        let actor = AuthRepository::load_actor_context_for_user(&state.store, actor_id)
            .await
            .unwrap();
        let runtime = RuntimeFixture::new(&state);
        Self {
            state,
            database_url,
            runtime,
            actor,
        }
    }

    fn management(&self) -> PluginManagementService<MainDurableStore, ApiProviderRuntime> {
        management_for_snapshot(&self.state, &self.runtime)
    }

    // Seed durable boot intent directly: interactive enable must not be asked to admit a cycle.
    // Artifacts, assignments and scoped grants still go through real package intake and authority.
    async fn candidate(&self, name: &str, configure: impl FnOnce(&mut Value)) -> Uuid {
        let mut m = manifest(name);
        m["managed"]["module"]["contributions"][0]["point_id"] = MANAGED_CREATE_EVENT_POINT.into();
        configure(&mut m);
        let installed = self
            .management()
            .stage_uploaded_plugin_for_test(InstallUploadedPluginCommand {
                actor_user_id: self.actor.user_id,
                file_name: format!("{name}.1flowbasepkg"),
                package_bytes: package(&m),
            })
            .await
            .unwrap();
        let id = installed.installation.id;
        self.management()
            .assign_plugin(AssignPluginCommand {
                actor_user_id: self.actor.user_id,
                installation_id: id,
            })
            .await
            .unwrap();
        let declaration = &m["managed"]["module"]["contributions"][0];
        let authority = PluginContributionAuthorityService::new(
            self.runtime.store.clone(),
            HostContributionGrantPolicy::root_composition(),
        )
        .with_node_id(&self.state.api_node_id);
        for permission in declaration["required_permissions"].as_array().unwrap() {
            let mut request = grant(name, permission.as_str().unwrap());
            request.contribution_id = declaration["contribution_id"].as_str().unwrap().into();
            authority.grant(&self.actor, id, request).await.unwrap();
        }
        sqlx::query(
            "update extension_installations set desired_state='active_requested' where id=$1",
        )
        .bind(id)
        .execute(self.state.store.pool())
        .await
        .unwrap();
        id
    }

    async fn restart(&mut self) {
        self.runtime.host.stop().await.unwrap();
        self.runtime = RuntimeFixture::new(&self.state);
        self.management()
            .reconcile_all_installations()
            .await
            .unwrap();
        self.runtime
            .composition
            .reconcile_boot_scopes()
            .await
            .unwrap();
    }

    async fn local(&self, id: Uuid) -> domain::LocalPluginInstallationRecord {
        self.runtime
            .store
            .get_local_installation(&self.state.api_node_id, id)
            .await
            .unwrap()
            .unwrap()
    }

    async fn fresh_deliveries(&self) -> Vec<LifecycleOutboxRecord> {
        create(
            &self.runtime.store,
            self.actor.user_id,
            self.actor.current_workspace_id,
        )
        .await;
        self.runtime
            .store
            .claim_lifecycle_facts(Uuid::now_v7(), 32, time::Duration::minutes(1))
            .await
            .unwrap()
    }

    async fn expect_worker_ack(&self, id: Uuid, fact: &LifecycleOutboxRecord) {
        self.runtime.delivery.deliver(fact).await.unwrap();
        let root = PathBuf::from(self.local(id).await.artifact.local_path.unwrap());
        let trace = tokio::fs::read_to_string(root.join("bin/worker.trace"))
            .await
            .unwrap();
        let frame: ManagedEventHostFrame =
            serde_json::from_str(trace.lines().last().unwrap()).unwrap();
        assert_eq!(frame.delivery.event_id, fact.event_id.to_string());
        assert_eq!(
            frame.execution_identity.installation_id().as_str(),
            id.to_string()
        );
    }

    async fn partition(&self, live: &[Uuid], rejected: &[(Uuid, Artifact, &str)]) {
        let snapshot = self
            .runtime
            .composition
            .snapshot(self.actor.current_workspace_id)
            .await;
        let actual: BTreeSet<_> = snapshot
            .iter()
            .flat_map(|s| s.bindings.values().map(|b| b.installation.id))
            .collect();
        assert_eq!(actual, live.iter().copied().collect());
        for &id in live {
            let row = self.local(id).await;
            assert_eq!(row.installation.desired_state, Desired::ActiveRequested);
            assert_eq!(row.artifact.runtime_status, Runtime::Active);
            assert!(row.artifact.last_error.is_none());
        }
        for &(id, status, prefix) in rejected {
            let row = self.local(id).await;
            assert_eq!(row.installation.desired_state, Desired::ActiveRequested);
            assert_eq!(row.artifact.artifact_status, status);
            assert_eq!(row.artifact.runtime_status, Runtime::LoadFailed);
            let fault = row
                .artifact
                .last_error
                .as_deref()
                .expect("persist canonical fault");
            assert_eq!(
                fault.split(':').take(3).collect::<Vec<_>>().join(":"),
                prefix
            );
        }
    }
}

fn subscriber<'a>(facts: &'a [LifecycleOutboxRecord], name: &str) -> &'a LifecycleOutboxRecord {
    let suffix = format!(".acme.composition-{name}.events");
    facts
        .iter()
        .find(|r| r.subscriber_id.ends_with(&suffix))
        .expect("real outbox delivery for admitted subscriber")
}

fn depends(m: &mut Value, name: &str) {
    m["managed"]["module"]["dependencies"] =
        json!([{"module_id":format!("acme.composition-{name}"),"required_version":"1.0.0"}]);
}
fn claim(m: &mut Value, id: &str) {
    m["managed"]["module"]["contributions"][0]["contribution_id"] = id.into();
    m["managed"]["execution_bindings"][0]["contribution_id"] = id.into();
}

#[tokio::test]
async fn boot_quarantines_a_cycle_without_dropping_an_independent_subscriber() {
    let mut f = Boot::new().await;
    let a = f.candidate("a", |m| depends(m, "b")).await;
    let b = f.candidate("b", |m| depends(m, "a")).await;
    let c = f.candidate("c", |_| {}).await;
    f.restart().await;
    f.partition(
        &[c],
        &[
            (a, Artifact::Ready, "plugin_fault:graph:dependency_cycle"),
            (b, Artifact::Ready, "plugin_fault:graph:dependency_cycle"),
        ],
    )
    .await;
    f.runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn boot_excludes_both_peer_claimants_their_consumer_and_a_host_key_claimant() {
    let mut f = Boot::new().await;
    let assembly = crate::extension_bus::assemble_extension_graph_input(
        crate::api_workspace_root().unwrap(),
        crate::extension_bus::DEFAULT_PLUGIN_SET_PATH,
        vec![],
    )
    .unwrap();
    let graph = assembly.compile_graph().unwrap();
    let host_key = graph
        .contribution_receipts()
        .first()
        .expect("host contribution")
        .descriptor()
        .contribution_id
        .as_str();
    let a = f.candidate("a", |m| claim(m, "acme.shared.events")).await;
    let b = f.candidate("b", |m| claim(m, "acme.shared.events")).await;
    let c = f.candidate("c", |_| {}).await;
    let d = f.candidate("d", |m| depends(m, "a")).await;
    let e = f.candidate("e", |m| claim(m, host_key)).await;
    f.restart().await;
    f.partition(
        &[c],
        &[
            (a, Artifact::Ready, "plugin_fault:graph:resource_conflict"),
            (b, Artifact::Ready, "plugin_fault:graph:resource_conflict"),
            (
                d,
                Artifact::Ready,
                "plugin_fault:graph:dependency_quarantined",
            ),
            (e, Artifact::Ready, "plugin_fault:graph:resource_conflict"),
        ],
    )
    .await;
    f.runtime.host.stop().await.unwrap();
}

async fn replace_author_manifest(root: &std::path::Path, m: &Value) {
    let raw = serde_yaml::to_string(m).unwrap();
    let marker = root.join(".1flowbase-artifact.json");
    let mut info: Value = serde_json::from_slice(&tokio::fs::read(&marker).await.unwrap()).unwrap();
    info["manifest_fingerprint"] =
        plugin_framework::canonical_manifest_fingerprint(raw.as_bytes()).into();
    tokio::fs::write(root.join("manifest.yaml"), raw)
        .await
        .unwrap();
    tokio::fs::write(marker, serde_json::to_vec(&info).unwrap())
        .await
        .unwrap();
}

#[tokio::test]
async fn incompatible_authentication_manifest_does_not_prevent_live_event_delivery() {
    let mut f = Boot::new().await;
    let good = f.candidate("c", |_| {}).await;
    // A previously installed auth provider declares the obsolete verification permission. Check
    // the control manifest first so an unrelated YAML/identity error cannot satisfy the test.
    let mut auth = manifest("b");
    auth["binding_targets"] = json!(["system"]);
    auth["runtime"]["protocol"] = "stdio_json_multiplex_v1".into();
    auth["authentication_providers"] = json!([{"auth_type":"github","display_name":"GitHub","config_schema":[{"key":"client_id","label":"Client ID","type":"string"}],"public_variable_keys":["client_id"],"default_public_ui_block":"github-login","contribution_id":"acme.composition-b.events"}]);
    let decl = &mut auth["managed"]["module"]["contributions"][0];
    decl["point_id"] = "1flowbase.authentication.provider".into();
    decl["required_permissions"] = json!(["authentication.exchange", "network.http.request"]);
    let binding = &mut auth["managed"]["execution_bindings"][0];
    binding["runtime"]["protocol"] = "stdio_json_multiplex_v1".into();
    binding["handler"] = "authenticate".into();
    binding["payload"] = json!({"kind":"authentication_provider","auth_type":"github"});
    let installed = f
        .management()
        .stage_uploaded_plugin_for_test(InstallUploadedPluginCommand {
            actor_user_id: f.actor.user_id,
            file_name: "auth.1flowbasepkg".into(),
            package_bytes: package(&auth),
        })
        .await
        .unwrap();
    let bad = installed.installation.id;
    let path = PathBuf::from(installed.local_artifact.local_path.unwrap());
    let valid =
        plugin_framework::parse_plugin_manifest(&serde_yaml::to_string(&auth).unwrap()).unwrap();
    PluginContributionAuthorityService::new(
        f.runtime.store.clone(),
        HostContributionGrantPolicy::root_composition(),
    )
    .with_node_id(&f.state.api_node_id)
    .prepare_activation_authority(&f.actor, bad, &valid)
    .await
    .unwrap();
    sqlx::query("update extension_installations set desired_state='active_requested' where id=$1")
        .bind(bad)
        .execute(f.state.store.pool())
        .await
        .unwrap();
    auth["managed"]["module"]["contributions"][0]["required_permissions"][0] =
        "authentication.verify".into();
    let rejection = plugin_framework::parse_plugin_manifest(&serde_yaml::to_string(&auth).unwrap())
        .expect_err("current parser must reject obsolete authentication.verify");
    let expected = domain::PluginFaultDiagnosis {
        fault_domain: domain::PluginFaultDomain::Contract,
        reason_code: domain::PluginQuarantineReasonCode::ManifestIncompatible,
        detail: Some(rejection.to_string()),
    }
    .encode_last_error();
    replace_author_manifest(&path, &auth).await;
    f.restart().await;
    f.partition(
        &[good],
        &[(
            bad,
            Artifact::Corrupted,
            "plugin_fault:contract:manifest_incompatible",
        )],
    )
    .await;
    assert_eq!(
        f.local(bad).await.artifact.last_error.as_deref(),
        Some(expected.as_str())
    );
    let facts = f.fresh_deliveries().await;
    f.expect_worker_ack(good, subscriber(&facts, "c")).await;
    f.runtime.host.stop().await.unwrap();
    // Exercise startup_assembly too: a raw ActiveRequested system-service query here would
    // reload the incompatible manifest and prevent ingress construction.
    let mut config = crate::_tests::support::default_test_config();
    config.database_url = f.database_url.clone();
    config.provider_install_root = f.state.provider_install_root.clone();
    config.host_extension_dropin_root = f.state.host_extension_dropin_root.clone();
    config.api_node_id = f.state.api_node_id.clone();
    let data = PathBuf::from(&config.provider_install_root).join("isolated-boot");
    config.business_file_local_root = data.join("business-files").display().to_string();
    config.system_backup_repository_root = data.join("backup").display().to_string();
    config.mcp_template_library_root = data.join("mcp-templates").display().to_string();
    config.application_template_auto_update = false;
    let (router, shutdown) = crate::app_and_runtime_host_from_config(&config)
        .await
        .unwrap();
    use tower::ServiceExt;
    let response = router
        .oneshot(
            axum::http::Request::builder()
                .uri("/health")
                .body(axum::body::Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    let published = shutdown
        .services
        .managed_composition()
        .unwrap()
        .snapshot(f.actor.current_workspace_id)
        .await
        .expect("production boot published the healthy workspace");
    let live = published
        .bindings
        .values()
        .any(|b| b.installation.id == good);
    let rejected = f.local(bad).await;
    shutdown.stop().await.unwrap();
    assert_eq!(response.status(), axum::http::StatusCode::OK);
    assert!(live);
    assert_eq!(
        rejected.installation.desired_state,
        Desired::ActiveRequested
    );
    assert_eq!(
        rejected.artifact.last_error.as_deref(),
        Some(expected.as_str())
    );
}

#[tokio::test]
async fn broken_source_with_no_snapshot_switches_despite_broken_peer_then_peer_disables() {
    let mut f = Boot::new().await;
    let current = f.candidate("a", |_| {}).await;
    let peer = f.candidate("b", |_| {}).await;
    let target = install_event_candidate(&f.runtime, &f.management(), &f.actor, "a", "2.0.0").await;
    for id in [current, peer] {
        let root = PathBuf::from(f.local(id).await.artifact.local_path.unwrap());
        tokio::fs::remove_file(root.join(".1flowbase-artifact.json"))
            .await
            .unwrap();
    }
    f.restart().await;
    f.partition(
        &[],
        &[
            (
                current,
                Artifact::Missing,
                "plugin_fault:node:artifact_missing",
            ),
            (
                peer,
                Artifact::Missing,
                "plugin_fault:node:artifact_missing",
            ),
        ],
    )
    .await;
    // Start a fresh composition without any previously published generation (not even an empty one).
    f.runtime.host.stop().await.unwrap();
    f.runtime = RuntimeFixture::new(&f.state);
    assert!(f
        .runtime
        .composition
        .snapshot(f.actor.current_workspace_id)
        .await
        .is_none());
    f.management()
        .for_plugin_console_operation(
            domain::ConsolePolicyGroup::other("other.plugins").unwrap(),
            "plugins.families.switch",
        )
        .switch_version(SwitchPluginVersionCommand {
            actor_user_id: f.actor.user_id,
            provider_code: "acme.composition-a".into(),
            target_installation_id: target,
        })
        .await
        .unwrap();
    assert_eq!(
        f.local(current).await.installation.desired_state,
        Desired::Disabled
    );
    assert_eq!(
        f.runtime
            .store
            .list_assignments(f.actor.current_workspace_id)
            .await
            .unwrap()
            .iter()
            .find(|a| a.provider_code == "acme.composition-a")
            .unwrap()
            .installation_id,
        target
    );
    f.partition(
        &[target],
        &[(
            peer,
            Artifact::Missing,
            "plugin_fault:node:artifact_missing",
        )],
    )
    .await;
    f.management()
        .disable_plugin(DisablePluginCommand {
            actor_user_id: f.actor.user_id,
            installation_id: peer,
        })
        .await
        .unwrap();
    assert_eq!(
        f.local(peer).await.installation.desired_state,
        Desired::Disabled
    );
    f.partition(&[target], &[]).await;
    f.runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn hard_host_minimum_blocks_uploaded_and_previously_installed_packages() {
    let f = Boot::new().await;
    let mut m = manifest("a");
    m["minimum_host_version"] = "99.0.0".into();
    let error = f
        .management()
        .install_uploaded_plugin(InstallUploadedPluginCommand {
            actor_user_id: f.actor.user_id,
            file_name: "a.1flowbasepkg".into(),
            package_bytes: package(&m),
        })
        .await
        .expect_err("incompatible uploads must not be installed");
    assert!(error.to_string().contains("99.0.0"), "{error:#}");

    // Simulate an artifact present on an older node with stale installation metadata.
    let id = install_event_candidate(&f.runtime, &f.management(), &f.actor, "a", "1.0.0").await;
    let path = PathBuf::from(f.local(id).await.artifact.local_path.unwrap());
    replace_author_manifest(&path, &m).await;
    let error = f
        .management()
        .enable_plugin(EnablePluginCommand {
            actor_user_id: f.actor.user_id,
            installation_id: id,
        })
        .await
        .expect_err("enable must check the actual manifest");
    assert!(error.to_string().contains("99.0.0"), "{error:#}");
    assert_eq!(
        f.local(id).await.installation.desired_state,
        Desired::Disabled
    );
    f.runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn hard_host_minimum_rejects_exact_acknowledgement_on_reconstruction() {
    let mut f = Boot::new().await;
    let good = f.candidate("e", |_| {}).await;
    let current = current_plugin_host_version();
    let minimum = "99.0.0";
    let mut rejected = Vec::new();
    for (name, acknowledged) in [
        ("b", None),
        ("c", Some(current.as_str())),
        ("d", Some(minimum)),
    ] {
        // Simulate a downgrade. The current installer must not admit an incompatible archive.
        let id = f.candidate(name, |_| {}).await;
        let path = PathBuf::from(f.local(id).await.artifact.local_path.unwrap());
        let mut m: Value =
            serde_yaml::from_slice(&tokio::fs::read(path.join("manifest.yaml")).await.unwrap())
                .unwrap();
        m["minimum_host_version"] = minimum.into();
        replace_author_manifest(&path, &m).await;
        if let Some(host) = acknowledged {
            let acknowledgement = json!({
                "reason":"below_minimum_host_version",
                "acknowledged_current_host_version":host,
                "acknowledged_minimum_host_version":minimum,
            });
            sqlx::query("update extension_installations set metadata_json=jsonb_set(metadata_json,'{compatibility_override}',$2) where id=$1")
                .bind(id).bind(acknowledgement).execute(f.state.store.pool()).await.unwrap();
        }
        rejected.push((
            id,
            Artifact::Ready,
            "plugin_fault:node:host_version_incompatible",
        ));
    }
    f.restart().await;
    f.partition(&[good], &rejected).await;
    f.runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn quarantined_slot_repair_between_preparation_and_lease_aborts_publication() {
    let mut f = Boot::new().await;
    let good = f.candidate("c", |_| {}).await;
    let bad = f.candidate("b", |m| depends(m, "absent")).await;
    f.restart().await;
    f.partition(
        &[good],
        &[(
            bad,
            Artifact::Ready,
            "plugin_fault:graph:dependency_missing",
        )],
    )
    .await;
    let before = f
        .runtime
        .composition
        .snapshot(f.actor.current_workspace_id)
        .await
        .unwrap();
    f.runtime
        .composition
        .attach_interface_module(
            plugin_framework::extension_bus::compile_managed_interface_module([
                "notifications.instances.list",
            ])
            .unwrap(),
        )
        .unwrap();
    let state = f.state.clone();
    let repaired = Arc::new(std::sync::OnceLock::new());
    let writer = repaired.clone();
    let result=f.runtime.composition.refresh_boot_snapshots_with_event_catalog_and_pin(move |selected|Box::pin(async move {
        let changed=sqlx::query("update extension_artifact_instances set manifest_fingerprint='sha256:repaired' where installation_id=$1 and node_id=$2").bind(bad).bind(&state.api_node_id).execute(state.store.pool()).await?;
        assert_eq!(changed.rows_affected(),1);
        let catalog=crate::event_center::persistence::snapshot(&state,&selected).await?;
        writer.set(()).unwrap();
        Ok(catalog)
    }),|_|panic!("stale partition reached ingress pin")).await;
    assert!(repaired.get().is_some());
    let error = result
        .err()
        .expect("repair of Q must invalidate the candidate just like replacement of S");
    assert!(
        format!("{error:#}").contains("managed quarantine slot changed during preparation"),
        "{error:#}"
    );
    assert!(Arc::ptr_eq(
        &before,
        &f.runtime
            .composition
            .snapshot(f.actor.current_workspace_id)
            .await
            .unwrap()
    ));
    f.runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn boot_propagates_host_catalog_and_database_failures_without_pinning() {
    let mut f = Boot::new().await;
    let id = f.candidate("c", |_| {}).await;
    f.restart().await;
    f.partition(&[id], &[]).await;
    let before = f
        .runtime
        .composition
        .snapshot(f.actor.current_workspace_id)
        .await
        .unwrap();
    f.runtime
        .composition
        .attach_interface_module(
            plugin_framework::extension_bus::compile_managed_interface_module([
                "notifications.instances.list",
            ])
            .unwrap(),
        )
        .unwrap();
    let state = f.state.clone();
    let error = f
        .runtime
        .composition
        .refresh_boot_snapshots_with_event_catalog_and_pin(
            |snapshots| Box::pin(async move {
                use crate::host_extensions::console::resolve_linked_host_extension_console_contribution;
                let manifest=plugin_framework::parse_host_extension_contribution_manifest(include_str!("../../../../../../../plugins/fixtures/northwind.settings-page/host-extension.yaml"))?;
                let first=resolve_linked_host_extension_console_contribution(manifest.clone(), &[])?;
                let second=resolve_linked_host_extension_console_contribution(manifest,&[])?;
                crate::app_state::compile_console_boot_plan([first,second])?;
                crate::event_center::persistence::snapshot(&state,&snapshots).await
            }),
            |_| panic!("failed host catalog pinned"),
        )
        .await
        .err()
        .expect("host errors must not be treated as plugin faults");
    assert!(
        format!("{error:#}").contains("duplicate feature_id northwind.settings-page.settings"),
        "{error:#}"
    );
    assert!(error.downcast_ref::<sqlx::Error>().is_none());
    f.partition(&[id], &[]).await;
    assert!(Arc::ptr_eq(
        &before,
        &f.runtime
            .composition
            .snapshot(f.actor.current_workspace_id)
            .await
            .unwrap()
    ));
    // Remove the candidate inventory relation only in this test's private schema.
    sqlx::query("alter table plugin_assignments rename to unavailable_assignments")
        .execute(f.state.store.pool())
        .await
        .unwrap();
    let error = f
        .runtime
        .composition
        .reconcile_boot_scopes()
        .await
        .unwrap_err();
    let sql = error
        .downcast_ref::<sqlx::Error>()
        .expect("inventory read error must reach caller");
    assert_eq!(
        sql.as_database_error().unwrap().code().as_deref(),
        Some("42P01")
    );
    assert!(Arc::ptr_eq(
        &before,
        &f.runtime
            .composition
            .snapshot(f.actor.current_workspace_id)
            .await
            .unwrap()
    ));
    f.runtime.host.stop().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn activation_failure_prunes_dependents_and_a_real_spawn_failure_does_not_stop_a_peer() {
    use std::os::unix::fs::PermissionsExt;
    let mut f = Boot::new().await;
    let unmountable = f.candidate("b", |_| {}).await;
    let dependent = f.candidate("d", |m| depends(m, "b")).await;
    let good = f.candidate("c", |_| {}).await;
    let unspawnable = f.candidate("e", |_| {}).await;
    let worker = |path: String| PathBuf::from(path).join("bin/worker.py");
    // Leave the manifest and marker valid. Mount, not manifest intake, resolves the executable.
    tokio::fs::remove_file(worker(
        f.local(unmountable).await.artifact.local_path.unwrap(),
    ))
    .await
    .unwrap();
    f.restart().await;
    f.partition(
        &[good, unspawnable],
        &[
            (
                unmountable,
                Artifact::Ready,
                "plugin_fault:node:runtime_activation_failed",
            ),
            (
                dependent,
                Artifact::Ready,
                "plugin_fault:graph:dependency_quarantined",
            ),
        ],
    )
    .await;
    // Process-per-call activation mounts a handle; exec occurs only on delivery. Keep the
    // executable's bytes readable and identical so the failure comes from spawn, not its hash.
    // Positive control: the exact installation and executable ACKed on this generation
    // before removing execute permission. A permanently misconfigured worker is not a witness.
    let before = f.fresh_deliveries().await;
    let first = subscriber(&before, "e");
    f.expect_worker_ack(unspawnable, first).await;
    let executable = worker(f.local(unspawnable).await.artifact.local_path.unwrap());
    tokio::fs::set_permissions(&executable, std::fs::Permissions::from_mode(0o644))
        .await
        .unwrap();
    let facts = f.fresh_deliveries().await;
    let failed = subscriber(&facts, "e");
    assert_ne!(failed.event_id, first.event_id);
    let error = f.runtime.delivery.deliver(failed).await.unwrap_err();
    assert!(
        format!("{error:#}").contains("managed event worker could not start"),
        "{error:#}"
    );
    let served = subscriber(&facts, "c");
    assert_eq!(served.event_id, failed.event_id);
    f.expect_worker_ack(good, served).await;
    let trace = tokio::fs::read_to_string(executable.with_extension("trace"))
        .await
        .unwrap();
    assert_eq!(
        trace.lines().count(),
        1,
        "failed spawn must not enter the worker"
    );
    assert_eq!(f.local(good).await.artifact.runtime_status, Runtime::Active);
    f.runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn admitted_grant_revocation_after_preparation_rejects_publication() {
    let mut f = Boot::new().await;
    let good = f.candidate("c", |_| {}).await;
    let rejected = f.candidate("b", |m| depends(m, "absent")).await;
    f.restart().await;
    f.partition(
        &[good],
        &[(
            rejected,
            Artifact::Ready,
            "plugin_fault:graph:dependency_missing",
        )],
    )
    .await;
    let scope = f.actor.current_workspace_id;
    let before = f.runtime.composition.snapshot(scope).await.unwrap();
    f.runtime
        .composition
        .attach_interface_module(
            plugin_framework::extension_bus::compile_managed_interface_module([
                "notifications.instances.list",
            ])
            .unwrap(),
        )
        .unwrap();
    let authority = PluginContributionAuthorityService::new(
        f.runtime.store.clone(),
        HostContributionGrantPolicy::root_composition(),
    )
    .with_node_id(&f.state.api_node_id);
    let actor = f.actor.clone();
    let state = f.state.clone();
    let result = f
        .runtime
        .composition
        .refresh_boot_snapshots_with_event_catalog_and_pin(
            move |prepared| {
                Box::pin(async move {
                    assert!(prepared[&scope]
                        .bindings
                        .values()
                        .any(|binding| binding.installation.id == good));
                    let grants = authority.query(&actor, good).await?;
                    let id = grants
                        .authorizations
                        .iter()
                        .find(|g| g.permission == "event.subscribe")
                        .unwrap()
                        .id;
                    let revoked = authority
                        .revoke(
                            &actor,
                            good,
                            RevokeContributionPermission {
                                authorization_id: id,
                                expected_revision: grants.revision,
                            },
                        )
                        .await?;
                    assert!(revoked.revision > grants.revision);
                    assert!(revoked.authorizations.iter().any(|g| g.id == id
                        && g.status == domain::ContributionAuthorizationStatus::Revoked));
                    crate::event_center::persistence::snapshot(&state, &prepared).await
                })
            },
            |_| panic!("revoked candidate reached ingress pin"),
        )
        .await;
    let error = result
        .err()
        .expect("the prepared authority revision is stale");
    assert!(
        format!("{error:#}")
            .contains("managed candidate authority or installation revision changed"),
        "{error:#}"
    );
    assert!(Arc::ptr_eq(
        &before,
        &f.runtime.composition.snapshot(scope).await.unwrap()
    ));
    f.runtime.host.stop().await.unwrap();
}

#[tokio::test]
async fn direct_family_uninstall_retires_selected_corrupt_artifact_and_keeps_peer_serving() {
    let mut f = Boot::new().await;
    let bad = f.candidate("a", |_| {}).await;
    let good = f.candidate("c", |_| {}).await;
    let root = PathBuf::from(f.local(bad).await.artifact.local_path.unwrap());
    tokio::fs::write(root.join(".1flowbase-artifact.json"), b"{")
        .await
        .unwrap();
    f.restart().await;
    f.partition(
        &[good],
        &[(
            bad,
            Artifact::Corrupted,
            "plugin_fault:node:artifact_corrupted",
        )],
    )
    .await;
    assert!(f
        .runtime
        .store
        .list_assignments(f.actor.current_workspace_id)
        .await
        .unwrap()
        .iter()
        .any(|a| a.installation_id == bad));
    let task = f
        .management()
        .delete_family(DeletePluginFamilyCommand {
            actor_user_id: f.actor.user_id,
            provider_code: "acme.composition-a".into(),
        })
        .await
        .unwrap();
    let receipt = f.runtime.store.get_task(task.id).await.unwrap().unwrap();
    assert_eq!(receipt.status, domain::PluginTaskStatus::Succeeded);
    assert_eq!(receipt.installation_id, Some(bad));
    assert_eq!(receipt.detail_json["cleanup_pending_count"], 0);
    // Uninstall retains installation history, not an executable artifact.
    let retired = f.local(bad).await;
    assert_eq!(retired.installation.desired_state, Desired::Disabled);
    assert_eq!(retired.artifact.artifact_status, Artifact::Missing);
    assert_eq!(retired.artifact.runtime_status, Runtime::Inactive);
    assert!(
        !retired.artifact.is_current
            && retired.artifact.local_path.is_none()
            && retired.artifact.package_path.is_none()
    );
    assert!(!root.try_exists().unwrap());
    f.partition(&[good], &[]).await;
    let facts = f.fresh_deliveries().await;
    f.expect_worker_ack(good, subscriber(&facts, "c")).await;
    f.runtime.host.stop().await.unwrap();
}
