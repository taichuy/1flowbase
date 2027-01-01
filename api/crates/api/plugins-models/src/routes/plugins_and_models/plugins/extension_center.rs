use std::{
    collections::{BTreeSet, HashMap},
    io::{Cursor, Read},
    sync::Arc,
};

use access_control::ConsoleRouteOwnership::ConsoleOperation;
use axum::{
    extract::{DefaultBodyLimit, Multipart, Path, Query, State},
    handler::Handler,
    http::{HeaderMap, StatusCode},
    middleware,
    response::{IntoResponse, Response},
    Json,
};
use control_plane::plugin_management::{
    group_installed_extension_families, ExtensionArtifactInstallOutcome,
    ExtensionInstallationService, ExtensionRiskOverride, InstallExtensionArtifactCommand,
    InstallExtensionNodePluginCommand, InstalledExtensionFamily,
};
use plugin_framework::{intake_package_bytes, PackageIntakePolicy, PluginConsumptionKind};
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    official_extension_catalog::{
        DownloadedOfficialExtensionArtifact, LocatedOfficialExtensionCatalogEntry,
        OfficialExtensionArtifactDescriptor, OfficialExtensionArtifactError,
        OfficialExtensionCatalogEntry,
    },
    response::ApiSuccess,
    routes::console_route_assembly::{
        console_delete, console_get, console_post, ConsoleRouteAssembly,
    },
};

use super::{enforce_plugin_upload_limit, format_time, to_task_response, PluginTaskResponse};

#[derive(Clone)]
pub struct ExtensionCenterDependencies {
    pub store: storage_durable_postgres::MainDurableStore,
    pub provider_runtime: Arc<crate::provider_runtime::ApiRuntimeServices>,
    pub official_plugin_source: Arc<dyn control_plane::ports::OfficialPluginSourcePort>,
    pub official_mcp_bundle_source:
        Arc<dyn crate::official_mcp_bundles::OfficialMcpBundleSourcePort>,
    pub official_extension_catalog_source:
        Arc<dyn crate::official_extension_catalog::OfficialExtensionCatalogSourcePort>,
    pub cache_store: Arc<dyn crate::host_infrastructure::CacheStore>,
    pub provider_install_root: String,
    pub api_node_id: String,
    pub allow_uploaded_host_extensions: bool,
}

pub(super) async fn installed_catalog_id(
    store: &storage_durable_postgres::MainDurableStore,
    node: &str,
    id: Uuid,
) -> Result<String, ApiError> {
    let installation =
        control_plane::ports::ExtensionInstallationRepository::find_extension_installation_by_id(
            store, node, id,
        )
        .await?
        .ok_or(control_plane::errors::ControlPlaneError::NotFound(
            "extension_installation",
        ))?;
    Ok(installation.identity.catalog_id())
}

pub(super) async fn run_owned<T: Send + 'static>(
    store: &storage_durable_postgres::MainDurableStore,
    work: impl std::future::Future<Output = Result<T, ApiError>> + Send + 'static,
) -> Result<T, ApiError> {
    let permit = store
        .managed_operation_lifetime()
        .admit(control_plane_contracts::ports::ManagedOwnedOperation::Candidate)?;
    tokio::spawn(async move {
        let _permit = permit;
        work.await
    })
    .await
    .map_err(anyhow::Error::from)?
}

async fn invoke_interface(
    state: Arc<ApiState>,
    headers: HeaderMap,
    binding_id: &'static str,
    input: interface::ExtensionCenterInput,
    mutating: bool,
) -> Result<interface::ExtensionCenterOutput, ApiError> {
    let snapshot_state = Arc::clone(&state);
    let credential = if mutating {
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers }
    } else {
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers }
    };
    crate::routes::console_interface::invoke(snapshot_state, binding_id, credential, input).await
}

mod builtin_mcp;
test_support_item! { , []
mod catalog_page;
}
pub mod contribution_authority;
mod dto;
mod installed_metadata;
use contribution_authority::*;
use installed_metadata::populate_installed_entry_metadata;
pub mod interface;
pub mod managed_execution;
test_support_item! { , []
mod managed_schema;
}
mod official_install;
use managed_execution::*;
use official_install::install_or_update_official_extension;

use builtin_mcp::builtin_frontstage_catalog_entry;
pub(crate) use builtin_mcp::BUILTIN_FRONTSTAGE_CATALOG_ID;
use catalog_page::load_catalog_page;
pub use dto::*;
use managed_schema::retain_managed_schema;
#[cfg(any(test, feature = "test-support"))]
use managed_schema::{prepare_managed_schema, ManagedSchemaDeclaration};

pub(super) fn route_assembly(
    plugin_upload_max_bytes: usize,
) -> ConsoleRouteAssembly<Arc<ApiState>> {
    ConsoleRouteAssembly::new()
        .route("/settings/extension-center/installed/:installation_id/managed-execution", console_get(view_managed_execution, ConsoleOperation("extension_center.managed_execution.view".to_string())))
        .route("/settings/extension-center/installed/:installation_id/lifecycle-deliveries/resume", console_post(resume_managed_delivery, ConsoleOperation("extension_center.lifecycle_deliveries.resume".to_string())))
        .route("/settings/extension-center/installed/:installation_id/managed-executions/retire", console_post(retire_managed_execution, ConsoleOperation("extension_center.managed_executions.retire".to_string())))
        .route(
            "/settings/extension-center/installed/:installation_id/contribution-authorizations",
            console_post(grant_contribution_authorizations,
                ConsoleOperation("extension_center.contribution_authorizations.grant".to_string())),
        )
        .route(
            "/settings/extension-center/installed/:installation_id/contribution-authorizations/revoke",
            console_post(revoke_contribution_authorizations,
                ConsoleOperation("extension_center.contribution_authorizations.revoke".to_string())),
        )
        .route(
            "/settings/extension-center/installed/:installation_id/contribution-authorizations",
            console_get(view_contribution_authorizations,
                ConsoleOperation("extension_center.contribution_authorizations.view".to_string())),
        )

        .route(
            "/settings/extension-center/installed",
            console_get(
                list_local_extension_inventory,
                ConsoleOperation("extension_center.installed.view".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/installed/:installation_id/select",
            console_post(
                select_local_extension_installation,
                ConsoleOperation("extension_center.installed.select".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/installed/:installation_id/enable",
            console_post(
                enable_installed_plugin,
                ConsoleOperation("extension_center.installed.enable".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/installed/:installation_id/disable",
            console_post(
                disable_installed_plugin,
                ConsoleOperation("extension_center.installed.disable".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/installed/:installation_id",
            console_delete(
                delete_local_extension_installation,
                ConsoleOperation("extension_center.installed.delete".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/catalog/:category",
            console_get(
                list_extension_catalog_gateway,
                ConsoleOperation("extension_center.catalog.view".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/catalog/:category/:catalog_id",
            console_get(
                get_extension_catalog_entry,
                ConsoleOperation("extension_center.catalog.detail".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/update-check",
            console_post(
                check_extension_catalog_updates,
                ConsoleOperation("extension_center.update_check".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/install",
            console_post(
                install_official_extension,
                ConsoleOperation("extension_center.install".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/update",
            console_post(
                update_official_extension,
                ConsoleOperation("extension_center.update".to_string()),
            ),
        )
        .route(
            "/settings/extension-center/install-upload",
            console_post(
                install_uploaded_extension
                    .layer(DefaultBodyLimit::max(plugin_upload_max_bytes))
                    .layer(middleware::from_fn(move |request, next| {
                        enforce_plugin_upload_limit(plugin_upload_max_bytes, request, next)
                    })),
                ConsoleOperation("extension_center.install.upload".to_string()),
            ),
        )
}

fn service(
    dependencies: &ExtensionCenterDependencies,
    actor: &domain::ActorContext,
    operation_id: &'static str,
) -> crate::app_state::ApiPluginManagementService {
    api_host_kernel::plugin_execution::with_managed_activation(
        control_plane::plugin_management::PluginManagementService::new(
            dependencies.store.for_actor(actor.clone()),
            crate::provider_runtime::ApiProviderRuntime::new(dependencies.provider_runtime.clone()),
            dependencies.official_plugin_source.clone(),
            dependencies.provider_install_root.clone(),
        )
        .with_node_id(dependencies.api_node_id.clone()),
    )
    .with_allow_uploaded_host_extensions(dependencies.allow_uploaded_host_extensions)
    .with_model_routing_cache_store(dependencies.cache_store.clone())
    .for_extension_center_console_operation(operation_id)
}

fn extension_installation_service(
    dependencies: &ExtensionCenterDependencies,
) -> crate::app_state::ApiExtensionInstallationService {
    let service = ExtensionInstallationService::new(
        dependencies.store.clone(),
        &dependencies.provider_install_root,
    );
    match dependencies.provider_runtime.managed_composition() {
        Ok(composition) => service.with_managed_removal_guard(composition),
        Err(_) => service, // Managed removal fails closed when the host is not configured.
    }
}

fn to_risk_warnings(
    warnings: &[domain::ExtensionIntegrityWarning],
) -> Vec<ExtensionRiskWarningResponse> {
    warnings
        .iter()
        .map(|warning| ExtensionRiskWarningResponse {
            message: warning.message.clone(),
            code: warning.code.clone(),
            overridable: warning.overridable,
        })
        .collect()
}

fn to_installed_version(
    entry: &domain::ExtensionInstallationRecord,
) -> Result<LocalExtensionInstalledVersionResponse, ApiError> {
    Ok(LocalExtensionInstalledVersionResponse {
        desired_state: None,
        runtime_status: None,
        availability_status: None,
        artifact_status: None,
        last_error: None,
        quarantine_reason_code: None,
        quarantine_fault_domain: None,
        contract_version: entry.contract_version.clone(),
        id: entry.id.to_string(),
        version: entry.identity.version.clone(),
        source_kind: entry.source_kind.clone(),
        trust_level: entry.trust_level.clone(),
        warnings: to_risk_warnings(&entry.warnings),
        local_path: entry.local_path.clone(),
        expected_checksum: entry.expected_checksum.clone(),
        local_checksum: entry.local_checksum.clone(),
        signature_status: entry.signature_status.as_str().to_string(),
        signature_algorithm: entry.signature_algorithm.clone(),
        signing_key_id: entry.signing_key_id.clone(),
        status: entry.status.as_str().to_string(),
        is_current: entry.is_current,
        deletable: false,
        delete_reasons: Vec::new(),
        created_by: entry.created_by.to_string(),
        created_at: format_time(entry.created_at)?,
        updated_at: format_time(entry.updated_at)?,
    })
}

fn project_current_state(response: &mut LocalExtensionInventoryEntryResponse) {
    if let Some(version) = response
        .installed_versions
        .iter()
        .find(|v| v.id == response.id)
    {
        response.desired_state.clone_from(&version.desired_state);
        response.runtime_status.clone_from(&version.runtime_status);
        response
            .availability_status
            .clone_from(&version.availability_status);
        response
            .artifact_status
            .clone_from(&version.artifact_status);
        response.last_error.clone_from(&version.last_error);
        response
            .quarantine_reason_code
            .clone_from(&version.quarantine_reason_code);
        response
            .quarantine_fault_domain
            .clone_from(&version.quarantine_fault_domain);
    }
}

fn project_version_state(
    version: &mut LocalExtensionInstalledVersionResponse,
    desired: domain::PluginDesiredState,
    category: domain::ExtensionCategory,
    has_target: bool,
    artifact: Option<&domain::PluginArtifactInstanceRecord>,
) {
    version.desired_state = has_target.then(|| desired.as_str().into());
    let Some(artifact) = artifact else {
        return;
    };
    let fault = domain::PluginFaultDiagnosis::from_artifact_state(
        desired,
        artifact.artifact_status,
        artifact.runtime_status,
        artifact.last_error.as_deref(),
    );
    version.artifact_status = Some(artifact.artifact_status.as_str().into());
    version.last_error.clone_from(&artifact.last_error);
    version.quarantine_reason_code = fault.as_ref().map(|f| f.reason_code.as_str().into());
    version.quarantine_fault_domain = fault.map(|f| f.fault_domain.as_str().into());
    version.runtime_status = has_target.then(|| artifact.runtime_status.as_str().into());
    // A native startup failure is not a missing artifact.
    let availability_status = if has_target
        && category == domain::ExtensionCategory::HostExtensions
        && artifact.artifact_status != domain::PluginArtifactInstanceStatus::LoadFailed
    {
        control_plane::plugin_lifecycle::derive_availability_status(
            desired,
            if artifact.artifact_status.is_ready() {
                domain::PluginArtifactStatus::Ready
            } else {
                domain::PluginArtifactStatus::Missing
            },
            artifact.runtime_status,
        )
    } else {
        artifact.availability_status
    };
    version.availability_status = Some(availability_status.as_str().into());
}

fn to_local_inventory_family(
    entry: domain::ExtensionInstallationRecord,
    installed_versions: Vec<domain::ExtensionInstallationRecord>,
) -> Result<LocalExtensionInventoryEntryResponse, ApiError> {
    Ok(LocalExtensionInventoryEntryResponse {
        os_isolation_mode: None,
        artifact_status: None,
        last_error: None,
        quarantine_reason_code: None,
        quarantine_fault_domain: None,
        contract_version: entry.contract_version,
        id: entry.id.to_string(),
        catalog_id: entry.identity.catalog_id(),
        category: entry.identity.category.as_str().to_string(),
        organization: entry.identity.organization,
        artifact_id: entry.identity.artifact_id,
        display_name: None,
        description: None,
        icon: None,
        protocol: None,
        plugin_type: None,
        slot_group: None,
        slot_codes: Vec::new(),
        host_version_requirement: None,
        settings_path: None,
        version: entry.identity.version,
        node_id: entry.node_id,
        source_kind: entry.source_kind,
        trust_level: entry.trust_level,
        warnings: to_risk_warnings(&entry.warnings),
        local_path: entry.local_path,
        expected_checksum: entry.expected_checksum,
        local_checksum: entry.local_checksum,
        signature_status: entry.signature_status.as_str().to_string(),
        signature_algorithm: entry.signature_algorithm,
        signing_key_id: entry.signing_key_id,
        status: entry.status.as_str().to_string(),
        is_current: entry.is_current,
        desired_state: None,
        runtime_status: None,
        availability_status: None,
        application_action: entry.application_action.as_str().to_string(),
        application_status: default_application_status(entry.application_action).to_string(),
        created_by: entry.created_by.to_string(),
        created_at: format_time(entry.created_at)?,
        updated_at: format_time(entry.updated_at)?,
        installed_versions: installed_versions
            .iter()
            .map(to_installed_version)
            .collect::<Result<Vec<_>, _>>()?,
    })
}

fn to_local_inventory_entry(
    entry: domain::ExtensionInstallationRecord,
) -> Result<LocalExtensionInventoryEntryResponse, ApiError> {
    to_local_inventory_family(entry.clone(), vec![entry])
}

// The snapshot belongs to the local worker host, not to an installed version.
// Never attach it to native in-process extensions, client collectors or resources.
fn uses_worker_host(record: &domain::ExtensionInstallationRecord) -> bool {
    is_runtime_uninstall_category(record.identity.category)
        && !domain::is_client_collector_receipt(&record.receipt)
}

async fn worker_isolation_mode(
    deps: &ExtensionCenterDependencies,
) -> Option<runtime_core::runtime_backend::OsIsolationMode> {
    match deps.provider_runtime.runtime_backend().snapshot().await {
        Ok(snapshot) => Some(snapshot.os_isolation_mode),
        Err(error) => {
            // An observation failure must not turn a committed install into a failed request.
            tracing::warn!(%error, "worker isolation snapshot unavailable");
            None
        }
    }
}

/// Mutation responses must project committed node state, not the pre-switch install receipt.
async fn committed_inventory_entry(
    deps: &ExtensionCenterDependencies,
    record: domain::ExtensionInstallationRecord,
) -> Result<LocalExtensionInventoryEntryResponse, ApiError> {
    use control_plane::ports::PluginRepository;
    let id = record.id;
    let category = record.identity.category;
    let worker = uses_worker_host(&record);
    let node_plugin = worker
        || (category == domain::ExtensionCategory::HostExtensions
            && !domain::is_client_collector_receipt(&record.receipt));
    let mut response = to_local_inventory_entry(record)?;
    if node_plugin {
        if let Some(plugin) = deps.store.get_installation(id).await? {
            let artifact = deps
                .store
                .get_artifact_instance(&deps.api_node_id, id)
                .await?;
            let has_target = category != domain::ExtensionCategory::HostExtensions
                || deps
                    .store
                    .list_native_plugin_targets()
                    .await?
                    .iter()
                    .any(|target| target.installation_id == id);
            for version in &mut response.installed_versions {
                project_version_state(
                    version,
                    plugin.desired_state,
                    category,
                    has_target,
                    artifact.as_ref(),
                );
            }
            project_current_state(&mut response);
            if worker && response.runtime_status.is_some() {
                response.os_isolation_mode = worker_isolation_mode(deps).await;
            }
        }
    }
    Ok(response)
}

fn to_local_inventory_family_entry(
    family: InstalledExtensionFamily,
) -> Result<LocalExtensionInventoryEntryResponse, ApiError> {
    to_local_inventory_family(family.current, family.installed_versions)
}

pub(super) fn installed_entry_matches_slot(
    entry: &LocalExtensionInventoryEntryResponse,
    slot: &str,
) -> bool {
    crate::official_extension_catalog::matches_slot_group(
        entry.slot_group.as_deref(),
        &entry.slot_codes,
        entry.plugin_type.as_deref(),
        slot,
    )
}

pub(super) fn installed_entry_matches_query(
    entry: &LocalExtensionInventoryEntryResponse,
    needle: &str,
) -> bool {
    [
        Some(entry.catalog_id.as_str()),
        Some(entry.organization.as_str()),
        Some(entry.artifact_id.as_str()),
        entry.display_name.as_deref(),
        entry.description.as_deref(),
        entry.protocol.as_deref(),
        entry.plugin_type.as_deref(),
    ]
    .into_iter()
    .flatten()
    .chain(entry.slot_codes.iter().map(String::as_str))
    .any(|text| text.to_lowercase().contains(needle))
}

pub(super) fn installed_source_matches(source: &str, source_filter: &str) -> bool {
    match source_filter {
        "official" => matches!(
            source,
            "official" | "official_repository" | "official_registry" | "builtin"
        ),
        "uploaded" => matches!(source, "uploaded" | "local"),
        other => source == other,
    }
}

test_support_item! { , []
fn paginate_installed_families(
    families: Vec<InstalledExtensionFamily>,
    cursor: Option<&str>,
    limit: usize,
) -> (usize, Option<String>, Vec<InstalledExtensionFamily>) {
    let start = cursor
        .and_then(|cursor| {
            families
                .iter()
                .position(|family| family.catalog_id() == cursor)
        })
        .map_or(0, |index| index.saturating_add(1));
    let total_entries = families.len();
    let page_entries = families
        .into_iter()
        .skip(start)
        .take(limit)
        .collect::<Vec<_>>();
    let next_cursor = (start.saturating_add(page_entries.len()) < total_entries)
        .then(|| {
            page_entries
                .last()
                .map(InstalledExtensionFamily::catalog_id)
        })
        .flatten();
    (total_entries, next_cursor, page_entries)
}
}

#[utoipa::path(
    get,
    path = "/api/console/settings/extension-center/installed",
    summary = "View extension center installed",
    description = "List extensions installed on this system.",
    params(LocalExtensionInventoryQuery),
    operation_id = "extension_center_list_installed",
    responses((status = 200, body = LocalExtensionInventoryPageResponse), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn list_local_extension_inventory(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(query): Query<LocalExtensionInventoryQuery>,
) -> Result<Json<ApiSuccess<LocalExtensionInventoryPageResponse>>, ApiError> {
    let locale = crate::routes::console_interface::ConsoleLocaleHints::from_headers(&headers);
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.installed.v1",
        interface::ExtensionCenterInput::ListInstalled(query, locale),
        false,
    )
    .await?;
    let interface::ExtensionCenterOutput::Installed(page) = output else {
        unreachable!("extension inventory binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(page)))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/installed/{installation_id}/enable",
    description = "Enable the identified installed extension.",
    operation_id = "extension_center.installed.enable",
    summary = "Enable an installed executable extension",
    responses((status = 200, body = PluginTaskResponse), (status = 409, body = crate::error_response::ErrorBody))
)]
pub async fn enable_installed_plugin(
    State(state): State<Arc<ApiState>>,
    Path(installation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<PluginTaskResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.enable.v1",
        interface::ExtensionCenterInput::Enable(installation_id),
        true,
    )
    .await?;
    let interface::ExtensionCenterOutput::Task(task) = output else {
        unreachable!("extension enable binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(task)))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/installed/{installation_id}/disable",
    description = "Disable the identified installed extension.",
    operation_id = "extension_center.installed.disable",
    summary = "Disable an installed executable extension",
    responses((status = 200, body = PluginTaskResponse), (status = 409, body = crate::error_response::ErrorBody))
)]
pub async fn disable_installed_plugin(
    State(state): State<Arc<ApiState>>,
    Path(installation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<PluginTaskResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.disable.v1",
        interface::ExtensionCenterInput::Disable(installation_id),
        true,
    )
    .await?;
    let interface::ExtensionCenterOutput::Task(task) = output else {
        unreachable!("extension disable binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(task)))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/installed/{installation_id}/select",
    operation_id = "extension_center_select_installed_version",
    summary = "Select an installed extension version",
    description = "Selects one locally installed version as the database current version for its extension family.",
    responses((status = 200, body = LocalExtensionInventoryEntryResponse), (status = 404, body = crate::error_response::ErrorBody))
)]
pub async fn select_local_extension_installation(
    State(state): State<Arc<ApiState>>,
    Path(installation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<LocalExtensionInventoryEntryResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.select.v1",
        interface::ExtensionCenterInput::Select(installation_id),
        true,
    )
    .await?;
    let interface::ExtensionCenterOutput::Installation(installation) = output else {
        unreachable!("extension select binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(installation)))
}

#[utoipa::path(
    delete,
    path = "/api/console/settings/extension-center/installed/{installation_id}",
    params(DeleteInstalledExtensionQuery),
    operation_id = "extension_center_delete_installed_version",
    summary = "Remove a locally installed extension artifact",
    description = "Runtime extensions and capability plugins unload their complete plugin family while preserving durable data by default. Pass scope=version to delete only a single inactive historical version. Other extension categories retain the single-version deletion rules.",
    responses((status = 200, body = LocalExtensionInventoryEntryResponse), (status = 400, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody), (status = 409, body = crate::error_response::ErrorBody))
)]
pub async fn delete_local_extension_installation(
    State(state): State<Arc<ApiState>>,
    Path(installation_id): Path<Uuid>,
    Query(query): Query<DeleteInstalledExtensionQuery>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<LocalExtensionInventoryEntryResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.delete.v1",
        interface::ExtensionCenterInput::Delete(installation_id, query.scope),
        true,
    )
    .await?;
    let interface::ExtensionCenterOutput::Installation(installation) = output else {
        unreachable!("extension delete binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(installation)))
}

test_support_item! { , []
fn is_runtime_uninstall_category(category: domain::ExtensionCategory) -> bool {
    matches!(
        category,
        domain::ExtensionCategory::RuntimeExtensions | domain::ExtensionCategory::CapabilityPlugins
    )
}
}

test_support_item! { , [#[derive(Debug, Clone)]
]
struct InstalledCatalogJoin {
    installation_id: Uuid,
    current_version: String,
    source: String,
    trust: String,
    status: InstalledCatalogJoinStatus,
}
}

test_support_item! { , [#[derive(Debug, Clone, Copy, PartialEq, Eq)]
]
enum InstalledCatalogJoinStatus {
    Installed,
    Uninstalled,
}
}

impl InstalledCatalogJoinStatus {
    const fn as_str(self) -> &'static str {
        match self {
            Self::Installed => "installed",
            Self::Uninstalled => "uninstalled",
        }
    }
}

#[utoipa::path(
    get,
    path = "/api/console/settings/extension-center/catalog/{category}",
    summary = "View extension center catalog",
    description = "List extension catalog entries in the selected category.",
    params(ExtensionCatalogGatewayQuery),
    operation_id = "extension_center_list_catalog",
    responses((status = 200, body = ExtensionCatalogGatewayPageResponse), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn list_extension_catalog_gateway(
    State(state): State<Arc<ApiState>>,
    Path(category): Path<String>,
    headers: HeaderMap,
    Query(query): Query<ExtensionCatalogGatewayQuery>,
) -> Result<Json<ApiSuccess<ExtensionCatalogGatewayPageResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.catalog.v1",
        interface::ExtensionCenterInput::ListCatalog { category, query },
        false,
    )
    .await?;
    let interface::ExtensionCenterOutput::Catalog(page) = output else {
        unreachable!("extension catalog binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(page)))
}

#[utoipa::path(
    get,
    path = "/api/console/settings/extension-center/catalog/{category}/{catalog_id}",
    summary = "Extension center catalog detail",
    description = "Read one extension catalog entry within its category.",
    params(ExtensionCatalogGatewayQuery),
    operation_id = "extension_center_get_catalog_entry",
    responses((status = 200, body = ExtensionCatalogGatewayEntryResponse), (status = 404, body = crate::error_response::ErrorBody))
)]
pub async fn get_extension_catalog_entry(
    State(state): State<Arc<ApiState>>,
    Path((category, catalog_id)): Path<(String, String)>,
    headers: HeaderMap,
    Query(_query): Query<ExtensionCatalogGatewayQuery>,
) -> Result<Json<ApiSuccess<ExtensionCatalogGatewayEntryResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.catalog-entry.v1",
        interface::ExtensionCenterInput::GetCatalog {
            category,
            catalog_id,
        },
        false,
    )
    .await?;
    let interface::ExtensionCenterOutput::CatalogEntry(entry) = output else {
        unreachable!("extension catalog entry binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(entry)))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/update-check",
    summary = "Check extension center update",
    description = "Check whether an extension update is available without installing it.",
    operation_id = "extension_center_check_updates",
    request_body = ExtensionUpdateCheckBody,
    responses((status = 200, body = ExtensionUpdateCheckResponse), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn check_extension_catalog_updates(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<ExtensionUpdateCheckBody>,
) -> Result<Json<ApiSuccess<ExtensionUpdateCheckResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.update-check.v1",
        interface::ExtensionCenterInput::CheckUpdates(body),
        true,
    )
    .await?;
    let interface::ExtensionCenterOutput::Updates(updates) = output else {
        unreachable!("extension update check binding returned a different output")
    };
    Ok(Json(ApiSuccess::new(updates)))
}

#[derive(Debug)]
struct NodePluginInspection {
    bundled_warnings: Vec<String>,
    category: ExtensionCatalogCategory,
    organization: String,
    artifact_id: String,
    plugin_id: String,
    catalog_plugin_type: &'static str,
    version: String,
    minimum_host_version: String,
    signature_status: domain::ExtensionSignatureStatus,
    signature_algorithm: Option<String>,
    signing_key_id: Option<String>,
    application_action: domain::ExtensionApplicationAction,
}

test_support_item! { , [#[derive(Debug)]
]
struct UploadedExtensionArtifact {
    bundled_warnings: Vec<String>,
    category: ExtensionCatalogCategory,
    organization: String,
    artifact_id: String,
    version: String,
    minimum_host_version: Option<String>,
    node_plugin: bool,
    signature_status: domain::ExtensionSignatureStatus,
    signature_algorithm: Option<String>,
    signing_key_id: Option<String>,
    application_action: domain::ExtensionApplicationAction,
}
}

#[derive(Default)]
pub(crate) struct ExtensionUploadFields {
    file_name: Option<String>,
    artifact_bytes: Option<Vec<u8>>,
    category: Option<String>,
    organization: Option<String>,
    artifact_id: Option<String>,
    version: Option<String>,
    risk_override: Option<PluginRiskOverrideBody>,
    compatibility_override: Option<PluginCompatibilityOverrideBody>,
}

pub(crate) enum ExtensionInstallOutcome {
    Existing(ExtensionInstallResponse),
    Created(ExtensionInstallResponse),
    Challenge(ExtensionRiskChallengeResponse),
}

fn project_install_outcome(outcome: ExtensionInstallOutcome) -> Response {
    match outcome {
        ExtensionInstallOutcome::Existing(response) => {
            (StatusCode::OK, Json(ApiSuccess::new(response))).into_response()
        }
        ExtensionInstallOutcome::Created(response) => {
            (StatusCode::CREATED, Json(ApiSuccess::new(response))).into_response()
        }
        ExtensionInstallOutcome::Challenge(risk_challenge) => (
            StatusCode::CONFLICT,
            Json(ExtensionRiskChallengeErrorResponse {
                status: StatusCode::CONFLICT.as_u16(),
                code: "extension_risk_confirmation_required".to_string(),
                message: "Extension installation requires risk confirmation.".to_string(),
                risk_challenge,
            }),
        )
            .into_response(),
    }
}

test_support_item! { , []
enum PreflightDecision {
    Challenge,
    Accepted(Option<serde_json::Value>),
}
}

fn extension_identity(
    category: ExtensionCatalogCategory,
    organization: &str,
    artifact_id: &str,
    version: &str,
    node_id: &str,
) -> Result<domain::ExtensionInstallationIdentity, ApiError> {
    let category = domain::ExtensionCategory::parse(category.as_str()).ok_or(
        control_plane::errors::ControlPlaneError::InvalidInput("extension_catalog_category"),
    )?;
    if !valid_extension_segment(organization)
        || !valid_extension_segment(artifact_id)
        || !valid_extension_segment(version)
        || node_id.trim().is_empty()
    {
        return Err(control_plane::errors::ControlPlaneError::InvalidInput(
            "extension_catalog_identity",
        )
        .into());
    }
    Ok(domain::ExtensionInstallationIdentity {
        category,
        organization: organization.to_string(),
        artifact_id: artifact_id.to_string(),
        version: version.to_string(),
    })
}

fn valid_extension_segment(value: &str) -> bool {
    !value.is_empty()
        && value.trim() == value
        && !matches!(value, "." | "..")
        && !value.contains([':', '/', '\\', '\0'])
}

test_support_item! { , []
fn requested_installation_identity(
    category: ExtensionCatalogCategory,
    catalog_id: &str,
    version: &str,
    node_id: &str,
) -> Result<domain::ExtensionInstallationIdentity, ApiError> {
    let catalog_identity = catalog_identity(category, catalog_id)?;
    extension_identity(
        category,
        catalog_identity.organization(),
        catalog_identity.artifact_id(),
        version,
        node_id,
    )
}
}

fn catalog_identity(
    category: ExtensionCatalogCategory,
    catalog_id: &str,
) -> Result<domain::ExtensionCatalogIdentity, ApiError> {
    let domain_category = domain::ExtensionCategory::parse(category.as_str()).ok_or(
        control_plane::errors::ControlPlaneError::InvalidInput("extension_catalog_category"),
    )?;
    domain::ExtensionCatalogIdentity::parse(domain_category, catalog_id).ok_or_else(|| {
        control_plane::errors::ControlPlaneError::InvalidInput("extension_catalog_identity").into()
    })
}

fn is_node_plugin_category(category: ExtensionCatalogCategory) -> bool {
    matches!(
        category,
        ExtensionCatalogCategory::HostExtensions
            | ExtensionCatalogCategory::RuntimeExtensions
            | ExtensionCatalogCategory::CapabilityPlugins
    )
}

fn bundled_warning(code: &str) -> ExtensionRiskWarningResponse {
    risk_warning(
        code,
        &format!("Root approval required to execute bundled subprocess: {code}"),
    )
}

fn risk_warning(code: &str, message: &str) -> ExtensionRiskWarningResponse {
    ExtensionRiskWarningResponse {
        code: code.to_string(),
        message: message.to_string(),
        overridable: true,
    }
}

test_support_item! { , []
fn artifact_preflight_challenge(
    entry: &OfficialExtensionCatalogEntry,
    descriptor: &OfficialExtensionArtifactDescriptor,
    trusted_key_ids: &[String],
) -> ExtensionRiskChallengeResponse {
    let mut warnings = Vec::new();
    if descriptor.expected_checksum.is_none() {
        warnings.push(risk_warning(
            "checksum_missing",
            "The artifact does not include an expected checksum.",
        ));
    }
    let signing_key_id = if matches!(
        entry.category.as_str(),
        "host-extensions" | "runtime-extensions" | "capability-plugins"
    ) {
        descriptor
            .signature
            .as_ref()
            .and_then(|signature| signature.get("key_id"))
            .and_then(serde_json::Value::as_str)
    } else {
        complete_artifact_signature(descriptor).map(|(_, key_id, _)| key_id)
    };
    match signing_key_id {
        None => warnings.push(risk_warning(
            "signature_missing",
            "The artifact does not include a verifiable signature.",
        )),
        Some(key_id) if !trusted_key_ids.iter().any(|trusted| trusted == key_id) => {
            warnings.push(risk_warning(
                "signing_key_unknown",
                "The artifact was signed by a key that is not configured as trusted.",
            ));
        }
        Some(_) => {}
    }
    warnings.sort_by(|left, right| left.code.cmp(&right.code));
    ExtensionRiskChallengeResponse {
        warnings,
        compatibility: catalog_entry_compatibility(entry),
    }
}
}

test_support_item! { , []
fn validate_preflight_overrides(
    challenge: &ExtensionRiskChallengeResponse,
    risk_override: Option<&PluginRiskOverrideBody>,
    compatibility_override: Option<&PluginCompatibilityOverrideBody>,
) -> Result<PreflightDecision, ApiError> {
    // A hard minimum must never be presented as an operator confirmation.
    if let Some(compatibility) = &challenge.compatibility {
        control_plane::plugin_management::ensure_plugin_host_minimum(
            &compatibility.minimum_host_version,
            &compatibility.current_host_version,
        )?;
    }
    if !challenge.warnings.is_empty() {
        let Some(risk_override) = risk_override else {
            return Ok(PreflightDecision::Challenge);
        };
        let acknowledged = risk_override
            .acknowledged_warnings
            .iter()
            .cloned()
            .collect::<BTreeSet<_>>();
        if risk_override.reason.trim().is_empty()
            || challenge
                .warnings
                .iter()
                .any(|warning| !acknowledged.contains(&warning.code))
        {
            return Err(control_plane::errors::ControlPlaneError::InvalidInput(
                "extension_risk_override",
            )
            .into());
        }
    }
    if let Some(compatibility) = challenge.compatibility.as_ref() {
        let Some(override_value) = compatibility_override else {
            return Ok(PreflightDecision::Challenge);
        };
        if override_value.reason != compatibility.reason
            || override_value.acknowledged_current_host_version
                != compatibility.current_host_version
            || override_value.acknowledged_minimum_host_version
                != compatibility.minimum_host_version
        {
            return Err(control_plane::errors::ControlPlaneError::InvalidInput(
                "extension_compatibility_override",
            )
            .into());
        }
    } else if compatibility_override.is_some() {
        return Err(control_plane::errors::ControlPlaneError::InvalidInput(
            "extension_compatibility_override",
        )
        .into());
    }
    let receipt = (risk_override.is_some() || compatibility_override.is_some()).then(|| {
        serde_json::json!({
            "risk_override": risk_override,
            "compatibility_override": compatibility_override,
        })
    });
    Ok(PreflightDecision::Accepted(receipt))
}
}

fn domain_challenge(
    challenge: domain::ExtensionRiskChallenge,
    compatibility: Option<ExtensionCompatibilityWarningResponse>,
) -> ExtensionRiskChallengeResponse {
    ExtensionRiskChallengeResponse {
        warnings: challenge
            .warnings
            .into_iter()
            .map(|warning| ExtensionRiskWarningResponse {
                code: warning.code,
                message: warning.message,
                overridable: warning.overridable,
            })
            .collect(),
        compatibility,
    }
}

fn signature_status_from_descriptor(
    descriptor: &OfficialExtensionArtifactDescriptor,
    trusted_key_ids: &[String],
) -> domain::ExtensionSignatureStatus {
    match complete_artifact_signature(descriptor).map(|(_, key_id, _)| key_id) {
        None => domain::ExtensionSignatureStatus::Missing,
        Some(key_id) if trusted_key_ids.iter().any(|trusted| trusted == key_id) => {
            domain::ExtensionSignatureStatus::Verified
        }
        Some(_) => domain::ExtensionSignatureStatus::UnknownKey,
    }
}

fn complete_artifact_signature(
    descriptor: &OfficialExtensionArtifactDescriptor,
) -> Option<(&str, &str, &str)> {
    let signature = descriptor.signature.as_ref()?;
    Some((
        signature.get("algorithm")?.as_str()?.trim(),
        signature.get("key_id")?.as_str()?.trim(),
        signature.get("signature")?.as_str()?.trim(),
    ))
    .filter(|(algorithm, key_id, signature)| {
        !algorithm.is_empty() && !key_id.is_empty() && !signature.is_empty()
    })
}

test_support_item! { , []
fn verify_trusted_artifact_signature(
    downloaded: &DownloadedOfficialExtensionArtifact,
    trusted_public_keys: &[plugin_framework::TrustedPublicKey],
) -> Result<(), ApiError> {
    let Some((algorithm, key_id, signature)) = complete_artifact_signature(&downloaded.descriptor)
    else {
        return Ok(());
    };
    if !trusted_public_keys
        .iter()
        .any(|key| key.key_id == key_id && key.algorithm == algorithm)
    {
        return Ok(());
    }
    let Some(checksum) = downloaded.descriptor.expected_checksum.as_deref() else {
        return Err(OfficialExtensionArtifactError::ChecksumMismatch.into());
    };
    plugin_framework::verify_trusted_ed25519_artifact(
        &downloaded.artifact_bytes,
        checksum,
        algorithm,
        key_id,
        signature,
        trusted_public_keys,
    )
    .map_err(|_| OfficialExtensionArtifactError::SignatureInvalid.into())
}
}

fn signature_status_from_intake(status: &str) -> domain::ExtensionSignatureStatus {
    match status {
        "verified" => domain::ExtensionSignatureStatus::Verified,
        "unsigned" => domain::ExtensionSignatureStatus::Missing,
        "unknown_key" => domain::ExtensionSignatureStatus::UnknownKey,
        _ => domain::ExtensionSignatureStatus::Invalid,
    }
}

async fn inspect_node_plugin(
    dependencies: &ExtensionCenterDependencies,
    file_name: &str,
    artifact_bytes: &[u8],
    source_kind: &str,
) -> Result<NodePluginInspection, ApiError> {
    let intake = intake_package_bytes(
        artifact_bytes,
        &PackageIntakePolicy {
            source_kind: source_kind.to_string(),
            trust_mode: "allow_unsigned".to_string(),
            expected_artifact_sha256: None,
            trusted_public_keys: dependencies.official_plugin_source.trusted_public_keys(),
            original_filename: Some(file_name.to_string()),
        },
    )
    .await?;
    let manifest = intake.manifest.clone();
    let catalog_plugin_type = control_plane::plugin_management::catalog_plugin_type(&manifest)?;
    let artifact_id = manifest.plugin_code()?.to_string();
    let category = match manifest.consumption_kind {
        PluginConsumptionKind::HostExtension => ExtensionCatalogCategory::HostExtensions,
        PluginConsumptionKind::RuntimeExtension => ExtensionCatalogCategory::RuntimeExtensions,
        PluginConsumptionKind::CapabilityPlugin => ExtensionCatalogCategory::CapabilityPlugins,
    };
    let inspection = NodePluginInspection {
        bundled_warnings: manifest.permissions.bundled_subprocess_warnings(),
        category,
        organization: manifest.publisher_namespace,
        artifact_id,
        plugin_id: manifest.plugin_id,
        catalog_plugin_type,
        version: manifest.version,
        minimum_host_version: manifest.minimum_host_version,
        signature_status: signature_status_from_intake(&intake.signature_status),
        signature_algorithm: intake.signature_algorithm,
        signing_key_id: intake.signing_key_id,
        application_action: if manifest
            .slot_codes
            .iter()
            .any(|slot| slot == "model_provider")
        {
            domain::ExtensionApplicationAction::ConfigureModelProvider
        } else {
            domain::ExtensionApplicationAction::None
        },
    };
    let _ = tokio::fs::remove_dir_all(&intake.extracted_root).await;
    control_plane::plugin_management::ensure_plugin_host_minimum(
        &inspection.minimum_host_version,
        &control_plane::plugin_management::current_plugin_host_version(),
    )?;
    Ok(inspection)
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/install",
    summary = "Install extension center",
    description = "Install the selected extension catalog entry.",
    operation_id = "extension_center_install",
    request_body = InstallOfficialExtensionBody,
    responses((status = 201, body = ExtensionInstallResponse), (status = 409, body = ExtensionRiskChallengeErrorResponse))
)]
pub async fn install_official_extension(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<InstallOfficialExtensionBody>,
) -> Result<Response, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.install.v1",
        interface::ExtensionCenterInput::InstallOfficial(body),
        true,
    )
    .await?;
    let interface::ExtensionCenterOutput::Install(outcome) = output else {
        unreachable!("extension install binding returned a different output")
    };
    Ok(project_install_outcome(*outcome))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/update",
    summary = "Update extension center",
    description = "Apply an update to the selected extension.",
    operation_id = "extension_center_update",
    request_body = InstallOfficialExtensionBody,
    responses((status = 201, body = ExtensionInstallResponse), (status = 409, body = ExtensionRiskChallengeErrorResponse))
)]
pub async fn update_official_extension(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<InstallOfficialExtensionBody>,
) -> Result<Response, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.update.v1",
        interface::ExtensionCenterInput::UpdateOfficial(body),
        true,
    )
    .await?;
    let interface::ExtensionCenterOutput::Install(outcome) = output else {
        unreachable!("extension update binding returned a different output")
    };
    Ok(project_install_outcome(*outcome))
}

pub mod upload;
pub use upload::install_uploaded_extension;
mod application;
#[cfg(not(any(test, feature = "test-support")))]
use application::{catalog_application_action, default_application_status};

#[cfg(any(test, feature = "test-support"))]
#[path = "extension_center/_tests/support/mod.rs"]
mod support;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use support::apply_fixture_managed_schema;

#[path = "extension_center/catalog_projection.rs"]
mod catalog_projection;

use catalog_projection::*;

#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use super::{PluginCompatibilityOverrideBody, PluginRiskOverrideBody};
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use application::{catalog_application_action, default_application_status};
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use catalog_projection::{
    extension_update_status, project_catalog_entry, project_installed_catalog_joins,
};
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use control_plane::plugin_management::ExtensionCatalogCategory;

#[cfg(not(any(test, feature = "test-support")))]
use super::{PluginCompatibilityOverrideBody, PluginRiskOverrideBody};
#[cfg(not(any(test, feature = "test-support")))]
use control_plane::plugin_management::ExtensionCatalogCategory;

use application::workspace_application_status;

#[cfg(any(test, feature = "test-support"))]
#[path = "extension_center/_tests/support/accessors.rs"]
mod test_accessors;
#[cfg(any(test, feature = "test-support"))]
#[doc(hidden)]
pub use test_accessors::{
    UploadedExtensionArtifactTestIdentity, UploadedExtensionArtifactTestSignature,
};

#[cfg(test)]
#[path = "extension_center/_tests/icon_protocol_tests.rs"]
mod icon_protocol_tests;
