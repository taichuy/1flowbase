//! The ingress selects one complete host generation. Candidate construction never mutates the
//! serving router, and publication contains no fallible work or await point.
use crate::extension_bus::SnapshotAssembly;
use std::{
    collections::BTreeMap,
    panic::AssertUnwindSafe,
    sync::{Arc, RwLock, Weak},
};

use axum::{extract::Request, Router};
use futures_util::FutureExt;
use plugin_framework::HostExtensionContributionManifest;
use tower::ServiceExt;
use uuid::Uuid;

use crate::{
    app_state::{compile_console_boot_plan_with_managed_services, ApiState},
    config::{ApiConfig, ApiEnvironment},
    extension_bus::ManagedWorkspaceSnapshot,
    host_extensions::console::{
        linked_host_console_route_sources, resolve_linked_host_extension_console_contribution,
    },
    managed_services::{ManagedConsoleContributions, ManagedServiceRegistration},
};

pub(crate) struct PreparedGeneration {
    #[cfg(feature = "test-support")]
    pub(crate) mounted: Vec<crate::external_endpoint_catalog::ExternalEndpointContribution>,
    router: Router,
    owner: Arc<crate::generation_dispatch::GenerationDispatch>,
    stream_generation: String,
    state: Weak<ApiState>,
    pub(crate) permission_catalog: control_plane_contracts::CompiledConsolePolicyCatalog,
    pub(crate) event_catalog: domain::event_center::EventCatalogSnapshot,
}

struct PublishedGeneration {
    router: Router,
    owner: Arc<crate::generation_dispatch::GenerationDispatch>,
    /// Router owns this exact state; Host adapters retain only a weak generation reference.
    state: Weak<ApiState>,
}

pub(crate) struct ManagedGenerationPublisher {
    current: RwLock<PublishedGeneration>,
    native_interfaces: Vec<String>,
    // This template has an empty, independent boot registry: it must not retain the first
    // generation's managed snapshots after that generation's last request completes.
    template: ApiState,
    config: ApiConfig,
    host_contributions: Vec<HostExtensionContributionManifest>,
}

impl ManagedGenerationPublisher {
    #[cfg(any(test, feature = "test-support"))]
    pub(crate) fn new(
        state: &Arc<ApiState>,
        config: ApiConfig,
        host_contributions: Vec<HostExtensionContributionManifest>,
        initial_router: Router,
    ) -> anyhow::Result<Arc<Self>> {
        let publisher =
            Self::from_host_template(state, config, host_contributions, initial_router)?;
        crate::managed_services::stream::publish_generation(
            crate::managed_services::stream_ticket::generation(state).map_err(|error| error.0)?,
        );
        Ok(publisher)
    }

    pub(crate) fn from_host_template(
        state: &Arc<ApiState>,
        config: ApiConfig,
        host_contributions: Vec<HostExtensionContributionManifest>,
        initial_router: Router,
    ) -> anyhow::Result<Arc<Self>> {
        let boot = state
            .extension_boot_snapshot
            .as_ref()
            .ok_or_else(|| anyhow::anyhow!("host generation requires a boot snapshot"))?;
        let owner = crate::generation_dispatch::GenerationDispatch::acquire(state)
            .map_err(|error| error.0)?;
        let mut template = state.as_ref().clone();
        // Every candidate rebuilds docs before wiring its handlers. Do not pin the initial
        // canonical document or its cache after the last old-generation request finishes.
        // Keep only restart-scoped native targets; shell sources and managed services belong
        // to the selected generation and must not be retained by the rebuild template.
        template.console_surface_registry = Arc::new(
            crate::console_surface_registry::ConsoleSurfaceRegistry::default()
                .with_native_targets(state.console_surface_registry.native_targets().to_vec()),
        );
        template.api_docs = Arc::new(crate::openapi_docs::ApiDocsRegistry::empty());
        template.extension_boot_snapshot = Some(Arc::new(boot.fork_generation(BTreeMap::new())?));
        let managed_interfaces = state
            .console_surface_registry
            .managed_services()
            .iter()
            .flat_map(|service| {
                service
                    .declaration
                    .operations
                    .iter()
                    .map(|op| op.interface_id.as_str())
            })
            .collect::<std::collections::BTreeSet<_>>();
        let native_interfaces = boot
            .interface_registry()
            .ok_or_else(|| anyhow::anyhow!("host generation requires an interface registry"))?
            .snapshot()
            .definitions()
            .filter(|definition| !managed_interfaces.contains(definition.interface_id().as_str()))
            .map(|definition| definition.interface_id().as_str().to_owned())
            .collect();
        Ok(Arc::new(Self {
            native_interfaces,
            current: RwLock::new(PublishedGeneration {
                router: initial_router,
                owner,
                state: Arc::downgrade(state),
            }),
            template,
            config,
            host_contributions,
        }))
    }

    pub(crate) fn current_generation(&self) -> Option<crate::generation_dispatch::GenerationLease> {
        let current = self
            .current
            .read()
            .unwrap_or_else(|poison| poison.into_inner());
        let state = current.state.upgrade()?;
        let owner = current.owner.clone();
        if state.extension_boot_snapshot.as_ref()?.generation_id() != owner.generation_id() {
            return None;
        }
        Some(crate::generation_dispatch::GenerationLease { state, owner })
    }

    #[cfg_attr(test, api_test_selection::group(core, contracts))]
    #[cfg(test)]
    pub(crate) fn current_state(&self) -> Option<Arc<ApiState>> {
        self.current_generation().map(|lease| lease.state)
    }

    pub(crate) fn interface_module(
        &self,
        registrations: &[ManagedServiceRegistration],
    ) -> anyhow::Result<plugin_framework::extension_bus::ModuleDescriptor> {
        let ids = self
            .native_interfaces
            .iter()
            .map(String::as_str)
            .chain(registrations.iter().flat_map(|service| {
                service
                    .declaration
                    .operations
                    .iter()
                    .map(|op| op.interface_id.as_str())
            }))
            .collect::<std::collections::BTreeSet<_>>();
        Ok(plugin_framework::extension_bus::compile_managed_interface_module(ids)?)
    }

    pub(crate) fn ingress(self: &Arc<Self>) -> Router {
        let publisher = self.clone();
        Router::new().fallback_service(tower::service_fn(move |request: Request| {
            // Select router and execution owner under the same publication lock.
            let (router, owner) = {
                let current = publisher
                    .current
                    .read()
                    .unwrap_or_else(|poison| poison.into_inner());
                (current.router.clone(), current.owner.clone())
            };
            async move {
                router
                    .oneshot(request)
                    .await
                    .map(|response| crate::generation_dispatch::bind_response(response, owner))
            }
        }))
    }

    #[cfg(any(test, feature = "test-support"))]
    pub(crate) async fn prepare(
        &self,
        registrations: Vec<ManagedServiceRegistration>,
        snapshots: BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>>,
    ) -> anyhow::Result<PreparedGeneration> {
        self.prepare_contributions(
            ManagedConsoleContributions {
                services: registrations,
                ..Default::default()
            },
            snapshots,
        )
        .await
    }

    pub(crate) async fn prepare_contributions(
        &self,
        registrations: ManagedConsoleContributions,
        snapshots: BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>>,
    ) -> anyhow::Result<PreparedGeneration> {
        // Axum rejects overlapping route declarations with a panic. Treat that as candidate
        // validation failure so package activation can roll back without disturbing ingress.
        AssertUnwindSafe(self.prepare_inner(registrations, snapshots))
            .catch_unwind()
            .await
            .map_err(|_| anyhow::anyhow!("host generation route assembly rejected candidate"))?
    }

    async fn prepare_inner(
        &self,
        registrations: ManagedConsoleContributions,
        snapshots: BTreeMap<Uuid, Arc<ManagedWorkspaceSnapshot>>,
    ) -> anyhow::Result<PreparedGeneration> {
        let started = std::time::Instant::now();
        let boot = Arc::new(
            self.template
                .extension_boot_snapshot
                .as_ref()
                .ok_or_else(|| anyhow::anyhow!("host generation template has no boot snapshot"))?
                .fork_generation(snapshots.clone())?,
        );
        let host_extensions = self
            .host_contributions
            .iter()
            .cloned()
            .map(|contribution| {
                resolve_linked_host_extension_console_contribution(
                    contribution,
                    linked_host_console_route_sources(),
                )
            })
            .collect::<anyhow::Result<Vec<_>>>()?;
        let registry = boot
            .interface_registry()
            .ok_or_else(|| anyhow::anyhow!("host generation has no interface registry"))?
            .snapshot();
        let plan = compile_console_boot_plan_with_managed_services(
            host_extensions,
            Some(registry.as_ref()),
            self.config.plugin_upload_max_bytes,
            registrations.services,
        )?;
        let mut state = self.template.clone();
        state.settings_feature_registry = plan.settings_feature_registry;
        state.console_operation_registry = plan.console_operation_registry;
        state.console_policy_projector =
            api_host_kernel::middleware::console_policy_projection::ConsolePolicyProjector::new(
                state.bootstrap_workspace_id,
                state.console_operation_registry.clone(),
                state.settings_feature_registry.clone(),
                state.console_policy_reader.clone(),
                control_plane::navigation_cache::NavigationCache(
                    state.infrastructure.cache_store(),
                ),
            );
        state.console_surface_registry = Arc::new(
            plan.console_surface_registry
                .as_ref()
                .clone()
                .with_shell_surfaces(registrations.shell_surfaces)?
                .with_native_targets(
                    self.template
                        .console_surface_registry
                        .native_targets()
                        .to_vec(),
                ),
        );
        state.extension_boot_snapshot = Some(boot.clone());
        let console_ready = std::time::Instant::now();
        let managed_paths =
            crate::openapi::managed_paths(state.console_surface_registry.managed_services());
        state.api_docs = Arc::new(crate::openapi_docs::managed_docs_registry(
            &self.config.cookie_name,
            managed_paths.clone(),
        )?);
        let state = Arc::new(state);
        let include_docs = self.config.env != ApiEnvironment::Production;
        let docs_ready = std::time::Instant::now();
        let (owner, (router, mounted)) = boot.publish_complete_catalog_and_routes(
            &state,
            include_docs,
            Some(plan.route_assembly),
        )?;
        let routes_ready = std::time::Instant::now();
        let document = crate::openapi::endpoint_catalog_document(&state, managed_paths)
            .await
            .map_err(|error| error.0)?;
        crate::publish_external_endpoint_catalog(&state, &mounted, include_docs, &document)?;
        let permission_catalog =
            control_plane::role::console_policy_migration::compiled_catalog_from_inventory(
                state.console_operation_registry.inventory(),
            )?;
        let event_catalog = crate::event_center::persistence::snapshot(&state, &snapshots).await?;
        tracing::debug!(
            generation = %boot.generation_id(),
            console_ms = (console_ready - started).as_millis(),
            docs_ms = (docs_ready - console_ready).as_millis(),
            registry_and_routes_ms = (routes_ready - docs_ready).as_millis(),
            catalogs_ms = routes_ready.elapsed().as_millis(),
            "prepared managed host generation"
        );
        Ok(PreparedGeneration {
            #[cfg(feature = "test-support")]
            mounted,
            event_catalog,
            owner,
            state: Arc::downgrade(&state),
            stream_generation: crate::managed_services::stream_ticket::generation(&state)
                .map_err(|error| error.0)?,
            permission_catalog,
            router: crate::configured_http_router(router, &self.config, &state),
        })
    }

    pub(crate) fn publish(&self, prepared: PreparedGeneration) {
        crate::managed_services::stream::publish_generation(prepared.stream_generation);
        let previous = {
            let mut current = self
                .current
                .write()
                .unwrap_or_else(|poison| poison.into_inner());
            std::mem::replace(
                &mut *current,
                PublishedGeneration {
                    router: prepared.router,
                    owner: prepared.owner,
                    state: prepared.state,
                },
            )
        };
        // Release the old router outside the publication lock; active requests own their clones.
        drop(previous);
        if let Some(lease) = self.current_generation() {
            crate::workers::companion::after_publication(&lease.state);
        }
    }
}

#[cfg_attr(test, api_test_selection::group(core))]
#[cfg(test)]
#[path = "_tests/generation_ownership.rs"]
mod generation_ownership;

impl api_host_kernel::resource_import_ports::CurrentGenerationSource
    for ManagedGenerationPublisher
{
    fn current_generation(&self) -> Option<crate::generation_dispatch::GenerationLease> {
        ManagedGenerationPublisher::current_generation(self)
    }
}
