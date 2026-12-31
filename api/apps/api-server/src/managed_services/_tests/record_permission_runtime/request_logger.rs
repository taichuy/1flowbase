//! AC005: real ingress -> observer -> managed multiplex worker -> durable PluginData.
//! Linux procfs identifies the installed executable, not other local request loggers.
use super::*;
use extension_contracts::{
    protocol_tap::*, ManagedContributionSubject, ManagedInstallationId, ManagedWorkspaceId,
    PluginDataBinding, PluginDataFuture, PluginDataOperation, PluginDataPort, PluginDataRequest,
    PluginDataTarget,
};
use futures_util::FutureExt;
use std::{fs, sync::OnceLock, time::Instant};
use tokio::{
    sync::{mpsc, Notify},
    time::timeout,
};

struct Probe {
    inner: ManagedPluginDataService,
    receiver: OnceLock<(ManagedContributionSubject, PathBuf)>,
    entered: Notify,
    release: Notify,
    first: std::sync::atomic::AtomicBool,
    committed: mpsc::UnboundedSender<(u32, String, usize)>,
}

fn worker_pid(executable: &Path) -> u32 {
    let mut pids = std::collections::BTreeSet::new();
    for thread in fs::read_dir("/proc/self/task").unwrap().flatten() {
        let Ok(children) = fs::read_to_string(thread.path().join("children")) else {
            continue;
        };
        for pid in children.split_whitespace() {
            if fs::read_link(format!("/proc/{pid}/exe")).as_deref().ok() == Some(executable) {
                pids.insert(pid.parse::<u32>().unwrap());
            }
        }
    }
    assert_eq!(
        pids.len(),
        1,
        "expected one installed logger child: {pids:?}"
    );
    *pids.first().unwrap()
}

impl PluginDataPort for Probe {
    fn execute<'a>(
        &'a self,
        binding: &'a PluginDataBinding,
        request: &'a PluginDataRequest,
    ) -> PluginDataFuture<'a> {
        Box::pin(async move {
            let Some((_, executable)) = self
                .receiver
                .get()
                .filter(|(subject, _)| binding.managed_subject.as_ref() == Some(subject))
            else {
                return self.inner.execute(binding, request).await;
            };
            let mut inserts = request.operations.iter().filter_map(|op| match op {
                PluginDataOperation::Insert {
                    target: PluginDataTarget::OwnedCollection { collection_code },
                    ..
                } => Some(collection_code),
                _ => None,
            });
            let Some(collection) = inserts.next() else {
                return self.inner.execute(binding, request).await;
            };
            let rows = 1 + inserts.filter(|code| *code == collection).count();
            let pid = worker_pid(executable);
            if self.first.swap(false, std::sync::atomic::Ordering::AcqRel) {
                self.entered.notify_one();
                self.release.notified().await;
            }
            let result = self.inner.execute(binding, request).await?;
            assert!(!result.replayed);
            let _ = self.committed.send((pid, collection.clone(), rows));
            Ok(result)
        })
    }
}

async fn health(app: Router) -> u128 {
    let start = Instant::now();
    let response = app
        .oneshot(Request::get("/health").body(Body::empty()).unwrap())
        .await
        .unwrap();
    assert_eq!(response.status(), StatusCode::OK);
    assert!(!to_bytes(response.into_body(), 65536)
        .await
        .unwrap()
        .is_empty());
    start.elapsed().as_micros()
}

async fn pressure(
    app: Router,
    probe: &Probe,
    mut commits: mpsc::UnboundedReceiver<(u32, String, usize)>,
    pool: &sqlx::PgPool,
    owner: &str,
) {
    const BURST: usize = 128;
    // Hold a real callback open. No latency comparison against a quiet machine is needed.
    let lead = tokio::spawn(health(app.clone()));
    timeout(Duration::from_secs(10), probe.entered.notified())
        .await
        .expect("no ingest insert from logger");
    let start = Instant::now();
    let mut latencies = timeout(Duration::from_secs(5), async {
        lead.await.unwrap();
        let mut requests = tokio::task::JoinSet::new();
        for _ in 0..BURST {
            requests.spawn(health(app.clone()));
        }
        let mut times = Vec::new();
        while let Some(done) = requests.join_next().await {
            times.push(done.unwrap());
        }
        times
    })
    .await
    .expect("HTTP waited on the blocked telemetry sink");
    let http = start.elapsed();
    assert!(commits.is_empty());
    probe.release.notify_one();
    let drain = Instant::now();
    let mut batches = Vec::new();
    let mut rows = 0;
    let mut identity = None;
    while rows < BURST + 1 {
        let (pid, collection, n) = commits.recv().await.unwrap();
        let current = (pid, collection);
        assert_eq!(
            identity.get_or_insert_with(|| current.clone()),
            &current,
            "worker or collection changed"
        );
        batches.push(n);
        rows += n;
    }
    let elapsed = drain.elapsed();
    let (pid, collection) = identity.unwrap();
    assert_eq!(rows, BURST + 1);
    assert_eq!(batches[0], 1);
    assert!(
        batches.iter().any(|&n| n > 1),
        "no multi-row PluginData callback"
    );
    // Read back committed rows using the host's physical mapping, independently of callbacks.
    let table: String = sqlx::query_scalar(
        "select quote_ident(physical_table) from plugin_schema_ownership
         where active and object_kind='owned_collection' and owner_id=$1 and logical_name=$2",
    )
    .bind(owner)
    .bind(collection)
    .fetch_one(pool)
    .await
    .unwrap();
    let sql = format!(
        "select count(*), count(distinct r.xmin::text) from {table} r
         where scope_id=$1 and exists (
             select 1 from jsonb_each_text(to_jsonb(r)) f where f.value='/health'
         )"
    );
    let (stored, transactions): (i64, i64) = sqlx::query_as(sqlx::AssertSqlSafe(sql))
        .bind(domain::SYSTEM_SCOPE_ID)
        .fetch_one(pool)
        .await
        .unwrap();
    latencies.sort_unstable();
    let percentile = |p: usize| latencies[(BURST * p).div_ceil(100) - 1];
    eprintln!(
        "AC005 {PROTOCOL_TAP_V1} pid={pid} burst={BURST} http_rps={:.1} \
         http_p50_us={} http_p95_us={} http_p99_us={} http_max_us={} \
         drain_ms={:.2} stored={stored} transactions={transactions} insert_batches={batches:?}",
        BURST as f64 / http.as_secs_f64(),
        percentile(50),
        percentile(95),
        percentile(99),
        percentile(100),
        elapsed.as_secs_f64() * 1000.0,
    );
    assert_eq!(stored, rows as i64);
    assert_eq!(transactions, batches.len() as i64);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore = "requires REQUEST_LOGGER_PACKAGE (real Linux .1flowbasepkg), procfs and API_DATABASE_URL"]
async fn ac005_request_logger_protocol_tap_pressure() {
    let package =
        fs::read(std::env::var_os("REQUEST_LOGGER_PACKAGE").expect("set REQUEST_LOGGER_PACKAGE"))
            .unwrap();
    std::env::var("API_DATABASE_URL")
        .expect("set API_DATABASE_URL for the isolated test database factory");
    // LISTEN, authority lease, subscription write and concurrent refresh.
    let (initial, _) =
        test_api_state_with_database_pool_capacity(std::num::NonZeroU32::new(4).unwrap()).await;
    let (committed, commits) = mpsc::unbounded_channel();
    let probe = Arc::new(Probe {
        inner: ManagedPluginDataService::new(
            Arc::new(initial.store.clone()),
            Arc::new(initial.store.clone()),
        ),
        receiver: OnceLock::new(),
        first: true.into(),
        entered: Notify::new(),
        release: Notify::new(),
        committed,
    });
    let assembly = crate::extension_bus::assemble_extension_graph_input(
        crate::api_workspace_root().unwrap(),
        crate::extension_bus::DEFAULT_PLUGIN_SET_PATH,
        vec![],
    )
    .unwrap();
    let host = Arc::new(
        RuntimeExtensionHost::new_with_artifact_resolver_and_plugin_data(
            time::OffsetDateTime::now_utc(),
            Arc::new(ExactResolver {
                store: initial.store.clone(),
                node: initial.api_node_id.clone(),
                root: PathBuf::from(&initial.provider_install_root),
                installed: ApiRuntimeArtifactResolver::new(
                    initial.store.clone(),
                    &initial.api_node_id,
                    &initial.provider_install_root,
                ),
            }),
            probe.clone(),
        )
        .unwrap()
        .with_protocol_tap(initial.infrastructure.protocol_tap.clone()),
    );
    let outcome = std::panic::AssertUnwindSafe(async {
        host.mark_ready().unwrap();
        let (services, composition) = crate::managed_runtime_assembly::bind_managed_runtime(
            crate::provider_runtime::services_for_current_cfg(
                ApiRuntimeServices::new_with_runtime_backend(
                    host.clone(),
                    Arc::new(assembly.compile_graph().unwrap()),
                )
                .unwrap(),
            ),
            initial.store.clone(),
            initial.api_node_id.clone(),
            assembly.module_descriptors().to_vec(),
        );
        let services = Arc::new(services);
        let mut owned = (*initial).clone();
        owned.provider_runtime = services.clone();
        let state = Arc::new(owned);
        let initial_app = crate::app_with_state(state.clone());
        let publisher =
            ManagedGenerationPublisher::new(&state, test_config(), vec![], initial_app).unwrap();
        composition
            .attach_generation_publisher(Arc::downgrade(&publisher))
            .unwrap();
        let app = publisher.ingress();
        let account = std::env::var("BOOTSTRAP_ROOT_ACCOUNT").unwrap_or_else(|_| "root".into());
        let password =
            std::env::var("BOOTSTRAP_ROOT_PASSWORD").unwrap_or_else(|_| "change-me".into());
        let (cookie, csrf) = login_and_capture_cookie(&app, &account, &password).await;
        let root = Credential {
            cookie,
            csrf,
            token: String::new(),
        };
        let context = crate::middleware::require_session::require_session(&state, &root.headers())
            .await
            .unwrap();
        let management = PluginManagementService::new(
            state.store.clone(),
            ApiProviderRuntime::new(services),
            state.official_plugin_source.clone(),
            &state.provider_install_root,
        )
        .with_node_id(&state.api_node_id)
        .with_managed_activation();
        let installed = management
            .install_uploaded_plugin(InstallUploadedPluginCommand {
                actor_user_id: context.actor.user_id,
                file_name: "request-logger.1flowbasepkg".into(),
                package_bytes: package,
            })
            .await
            .unwrap();
        let installation = installed.installation.id;
        management
            .enable_plugin(EnablePluginCommand {
                actor_user_id: context.actor.user_id,
                installation_id: installation,
            })
            .await
            .unwrap();
        let record = &installed.installation;
        assert_eq!(record.provider_code.replace('_', "-"), "request-logger");
        let manifest: plugin_framework::ManagedManifest =
            serde_json::from_value(record.metadata_json["managed"].clone()).unwrap();
        let ingest = manifest
            .execution_bindings
            .iter()
            .find(|op| op.handler == TELEMETRY_INGEST_BATCH)
            .unwrap();
        let subject = |id| {
            ManagedContributionSubject::new(
                ManagedInstallationId::new(installation.to_string()).unwrap(),
                ManagedWorkspaceId::new(domain::SYSTEM_SCOPE_ID.to_string()).unwrap(),
                id,
            )
        };
        let root = Path::new(installed.local_artifact.local_path.as_ref().unwrap())
            .canonicalize()
            .unwrap();
        let executable = root.join(&ingest.runtime.entry).canonicalize().unwrap();
        assert!(executable.starts_with(&root));
        probe
            .receiver
            .set((subject(ingest.contribution_id.clone()), executable))
            .unwrap();
        // Only provision the subscription here; use the real grant check, epoch and refresh.
        let caller = manifest
            .module
            .contributions
            .iter()
            .find(|c| {
                c.required_permissions
                    .iter()
                    .any(|p| p.as_str() == PROTOCOL_TAP_READ)
            })
            .expect("missing tap permission");
        let binding = ProtocolTapBinding {
            subject: subject(caller.contribution_id.clone()),
            publisher_namespace: record.organization.clone(),
            plugin_code: record.provider_code.clone(),
            plugin_version: record.plugin_version.clone(),
            can_capture_payload: false,
            deadline_unix_ms: (time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000)
                as i64
                + 10000,
        };
        let current = publisher.current_generation().unwrap();
        let request = ProtocolTapRequest::SetSubscription {
            subscription: Some(ProtocolTapSubscription {
                source_types: Default::default(),
                source_ids: Default::default(),
                protocols: [TapProtocol::Http].into(),
                mode: TapMode::Allowlist,
                route_keys: ["GET /health".to_owned()].into(),
                capture_payload: false,
                exclude_self: true,
            }),
        };
        current
            .infrastructure
            .protocol_tap
            .execute(&binding, &request)
            .await
            .unwrap();
        let owner = format!("{}/{}", record.organization, record.provider_code);
        timeout(
            Duration::from_secs(35),
            pressure(app, &probe, commits, current.store.pool(), &owner),
        )
        .await
        .expect("logger did not drain all HTTP spans");
    })
    .catch_unwind()
    .await;
    probe.release.notify_one();
    host.stop().await.expect("stop managed workers");
    if let Err(panic) = outcome {
        std::panic::resume_unwind(panic);
    }
}
