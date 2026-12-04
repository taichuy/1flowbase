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
    group_installed_extension_families, AssignPluginCommand, ExtensionArtifactInstallOutcome,
    ExtensionInstallationService, ExtensionRiskOverride, InstallExtensionArtifactCommand,
    InstallExtensionNodePluginCommand, InstalledExtensionFamily, SwitchPluginVersionCommand,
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
use contribution_authority::*;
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
use managed_schema::{prepare_managed_schema, retain_managed_schema, ManagedSchemaDeclaration};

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

fn to_local_inventory_family(
    entry: domain::ExtensionInstallationRecord,
    installed_versions: Vec<domain::ExtensionInstallationRecord>,
) -> Result<LocalExtensionInventoryEntryResponse, ApiError> {
    Ok(LocalExtensionInventoryEntryResponse {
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

fn to_local_inventory_family_entry(
    family: InstalledExtensionFamily,
) -> Result<LocalExtensionInventoryEntryResponse, ApiError> {
    to_local_inventory_family(family.current, family.installed_versions)
}

fn clean_display_text(value: &str) -> Option<String> {
    let trimmed = value.trim().trim_matches('"').trim();
    (!trimmed.is_empty()).then(|| trimmed.to_string())
}

fn normalize_host_requirement(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return None;
    }
    if trimmed.starts_with(">=") || trimmed == "*" {
        Some(trimmed.to_string())
    } else {
        Some(format!(">={trimmed}"))
    }
}

const CANONICAL_PACKAGE_ICON_PATH: &str = "_assets/icon.svg";
const MAX_PACKAGE_ICON_BYTES: u64 = 128 * 1024;

fn encode_svg_bytes_as_data_uri(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() || bytes.len() as u64 > MAX_PACKAGE_ICON_BYTES {
        return None;
    }
    let svg_text = std::str::from_utf8(bytes).ok()?;
    if !svg_text.contains("<svg") {
        return None;
    }
    use base64::Engine as _;
    Some(format!(
        "data:image/svg+xml;base64,{}",
        base64::engine::general_purpose::STANDARD.encode(bytes)
    ))
}

async fn read_canonical_package_icon_data_uri(
    dir: &str,
    declared_icon: Option<&str>,
) -> Option<String> {
    if declared_icon.and_then(clean_display_text).as_deref() != Some(CANONICAL_PACKAGE_ICON_PATH) {
        return None;
    }
    let icon_path = std::path::Path::new(dir).join(CANONICAL_PACKAGE_ICON_PATH);
    let metadata = tokio::fs::symlink_metadata(&icon_path).await.ok()?;
    if !metadata.file_type().is_file() || metadata.len() > MAX_PACKAGE_ICON_BYTES {
        return None;
    }
    let bytes = tokio::fs::read(&icon_path).await.ok()?;
    encode_svg_bytes_as_data_uri(&bytes)
}

async fn read_installed_collector_icon_data_uri(
    current: &domain::ExtensionInstallationRecord,
) -> Option<String> {
    if let Some(cached) = current
        .receipt
        .get("client_collector_icon")
        .and_then(serde_json::Value::as_str)
        .and_then(clean_display_text)
        .filter(|value| value.starts_with("data:image/svg+xml;base64,"))
    {
        return Some(cached);
    }
    let manifest = serde_json::from_value::<domain::ClientCollectorManifest>(
        current.receipt.get("client_collector")?.clone(),
    )
    .ok()?;
    if manifest.icon.as_deref() != Some("icon.svg") {
        return None;
    }
    let archive_path = current.local_path.clone()?;
    tokio::task::spawn_blocking(move || {
        if !std::fs::symlink_metadata(&archive_path).ok()?.is_file() {
            return None;
        }
        let file = std::fs::File::open(archive_path).ok()?;
        control_plane::plugin_management::extract_client_collector_icon_data_uri(file, &manifest)
            .ok()
            .flatten()
    })
    .await
    .ok()
    .flatten()
}

pub(super) async fn populate_installed_entry_metadata(
    response: &mut LocalExtensionInventoryEntryResponse,
    current: &domain::ExtensionInstallationRecord,
    plugin: Option<&domain::PluginInstallationRecord>,
    artifact_local_path: Option<&str>,
    catalog_fallback: Option<&OfficialExtensionCatalogEntry>,
    locale: &str,
) {
    if let Some(plugin) = plugin {
        let package_dir = artifact_local_path.or(current.local_path.as_deref());
        let mut declared_icon = plugin
            .metadata_json
            .get("icon")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text);
        response.display_name = clean_display_text(&plugin.display_name);
        response.protocol = clean_display_text(&plugin.protocol);
        response.plugin_type = plugin
            .metadata_json
            .get("plugin_type")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text);
        response.description = plugin
            .metadata_json
            .get("description")
            .and_then(serde_json::Value::as_str)
            .or_else(|| {
                plugin
                    .metadata_json
                    .pointer("/managed_service/feature/description")
                    .and_then(serde_json::Value::as_str)
            })
            .and_then(clean_display_text);
        if let Some(slots) = plugin
            .metadata_json
            .get("slot_codes")
            .and_then(serde_json::Value::as_array)
        {
            response.slot_codes = slots
                .iter()
                .filter_map(serde_json::Value::as_str)
                .filter_map(clean_display_text)
                .collect();
        } else if let Some(slot) = plugin
            .metadata_json
            .get("slot_code")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text)
        {
            response.slot_codes = vec![slot];
        } else if response.plugin_type.as_deref() == Some("model_provider") {
            response.slot_codes = vec!["model_provider".to_string()];
        }
        response.host_version_requirement = plugin
            .metadata_json
            .get("minimum_host_version")
            .and_then(serde_json::Value::as_str)
            .and_then(normalize_host_requirement);
        response.settings_path = plugin
            .metadata_json
            .pointer("/managed_service/feature/path")
            .and_then(serde_json::Value::as_str)
            .and_then(clean_display_text)
            .or_else(|| {
                (response.plugin_type.as_deref() == Some("network_egress_provider"))
                    .then(|| "/settings/network-center/proxy-types".to_string())
            });

        if declared_icon.is_none()
            || response.description.is_none()
            || response.host_version_requirement.is_none()
            || (response.slot_codes.is_empty()
                && response.plugin_type.as_deref() != Some("model_provider"))
        {
            if let Some(dir) = package_dir {
                let manifest_path = std::path::Path::new(dir).join("manifest.yaml");
                if let Ok(raw) = tokio::fs::read_to_string(manifest_path).await {
                    if let Ok(manifest) = plugin_framework::parse_plugin_manifest(&raw) {
                        if response.display_name.is_none() {
                            response.display_name = clean_display_text(&manifest.display_name);
                        }
                        if response.description.is_none() {
                            response.description = clean_display_text(&manifest.description);
                        }
                        if declared_icon.is_none() {
                            declared_icon = manifest.icon.as_deref().and_then(clean_display_text);
                        }
                        if response.slot_codes.is_empty() && !manifest.slot_codes.is_empty() {
                            response.slot_codes = manifest.slot_codes.clone();
                        }
                        if response.host_version_requirement.is_none() {
                            response.host_version_requirement =
                                normalize_host_requirement(&manifest.minimum_host_version);
                        }
                        if response.settings_path.is_none() {
                            response.settings_path = manifest
                                .managed_service
                                .as_ref()
                                .and_then(|ms| ms.feature.as_ref())
                                .and_then(|feature| clean_display_text(&feature.path));
                        }
                    }
                }
            }
        }
        if let Some(dir) = package_dir {
            response.icon =
                read_canonical_package_icon_data_uri(dir, declared_icon.as_deref()).await;
        } else {
            response.icon = None;
        }
    } else if domain::is_client_collector_receipt(&current.receipt) {
        if let Some(collector) = current.receipt.get("client_collector") {
            response.display_name = collector
                .get("display_name")
                .and_then(serde_json::Value::as_str)
                .and_then(clean_display_text);
            response.description = collector.get("description").and_then(|descriptions| {
                [locale, runtime_profile::FALLBACK_LOCALE]
                    .into_iter()
                    .find_map(|key| descriptions.get(key)?.as_str().and_then(clean_display_text))
            });
            response.protocol = collector
                .get("protocol_version")
                .and_then(serde_json::Value::as_str)
                .and_then(clean_display_text);
        }
        response.icon = read_installed_collector_icon_data_uri(current).await;
        response.plugin_type = Some("client_collector".to_string());
        if response.slot_codes.is_empty() {
            response.slot_codes = vec!["client_collector".to_string()];
        }
    }

    if let Some(catalog) = catalog_fallback {
        if response.display_name.is_none() {
            response.display_name = clean_display_text(&catalog.name);
        }
        if response.description.is_none() {
            response.description = clean_display_text(&catalog.description);
        }
        if response.host_version_requirement.is_none() {
            response.host_version_requirement =
                clean_display_text(&catalog.host_version_requirement);
        }
        if response.slot_codes.is_empty() && !catalog.slot_codes.is_empty() {
            response.slot_codes = catalog.slot_codes.clone();
        }
    }
}

pub(super) fn installed_entry_matches_slot(
    entry: &LocalExtensionInventoryEntryResponse,
    slot: &str,
) -> bool {
    if entry.slot_codes.iter().any(|candidate| candidate == slot)
        || entry.plugin_type.as_deref() == Some(slot)
    {
        return true;
    }
    let is_collector = entry.plugin_type.as_deref() == Some("client_collector")
        || entry.slot_codes.iter().any(|s| s == "client_collector");
    match slot {
        "client_collector" => is_collector,
        "gateway_network" => {
            entry.slot_codes.iter().any(|s| {
                matches!(
                    s.as_str(),
                    "network_egress_provider" | "provider_distribution_rule" | "privacy_masking"
                )
            }) || matches!(
                entry.plugin_type.as_deref(),
                Some("network_egress_provider" | "provider_distribution_rule")
            ) || entry.artifact_id.contains("privacy-masking")
        }
        "managed_service" => {
            matches!(
                entry.category.as_str(),
                "runtime-extensions" | "capability-plugins" | "host-extensions"
            ) && !is_collector
                && !matches!(
                    entry.plugin_type.as_deref(),
                    Some("model_provider" | "other")
                )
                && !entry.slot_codes.iter().any(|s| {
                    matches!(
                        s.as_str(),
                        "model_provider"
                            | "network_egress_provider"
                            | "provider_distribution_rule"
                            | "other"
                    )
                })
                && !entry.artifact_id.contains("privacy-masking")
        }
        "other" => !matches!(
            entry.category.as_str(),
            "runtime-extensions"
                | "capability-plugins"
                | "host-extensions"
                | "agent-flow"
                | "mcp"
                | "i18n"
                | "applications-demo"
        ),
        _ => false,
    }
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

pub(super) fn installed_entry_matches_source(
    entry: &LocalExtensionInventoryEntryResponse,
    source_filter: &str,
) -> bool {
    match source_filter {
        "official" => matches!(
            entry.source_kind.as_str(),
            "official" | "official_repository" | "official_registry" | "builtin"
        ),
        "mirror" => entry.source_kind == "mirror",
        "uploaded" => matches!(entry.source_kind.as_str(), "uploaded" | "local"),
        other => entry.source_kind == other,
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
    params(LocalExtensionInventoryQuery),
    operation_id = "extension_center_list_installed",
    responses((status = 200, body = LocalExtensionInventoryPageResponse), (status = 401, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody))
)]
pub async fn list_local_extension_inventory(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(query): Query<LocalExtensionInventoryQuery>,
) -> Result<Json<ApiSuccess<LocalExtensionInventoryPageResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.installed.v1",
        interface::ExtensionCenterInput::ListInstalled(query),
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
    operation_id = "extension_center_delete_installed_version",
    summary = "Remove a locally installed extension artifact",
    description = "Runtime extensions and capability plugins unload their complete plugin family while preserving durable data. Other extension categories retain the legacy version deletion rules.",
    responses((status = 200, body = LocalExtensionInventoryEntryResponse), (status = 404, body = crate::error_response::ErrorBody), (status = 409, body = crate::error_response::ErrorBody))
)]
pub async fn delete_local_extension_installation(
    State(state): State<Arc<ApiState>>,
    Path(installation_id): Path<Uuid>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<LocalExtensionInventoryEntryResponse>>, ApiError> {
    let output = invoke_interface(
        state,
        headers,
        "http.console.extension-center.delete.v1",
        interface::ExtensionCenterInput::Delete(installation_id),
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
    managed_schema: Option<ManagedSchemaDeclaration>,
}

test_support_item! { , [#[derive(Debug)]
]
struct UploadedExtensionArtifact {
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
    managed_schema: Option<ManagedSchemaDeclaration>,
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
    let managed_schema = ManagedSchemaDeclaration::from_manifest(&manifest)?;
    let catalog_plugin_type = control_plane::plugin_management::catalog_plugin_type(&manifest)?;
    let artifact_id = manifest.plugin_code()?.to_string();
    let category = match manifest.consumption_kind {
        PluginConsumptionKind::HostExtension => ExtensionCatalogCategory::HostExtensions,
        PluginConsumptionKind::RuntimeExtension => ExtensionCatalogCategory::RuntimeExtensions,
        PluginConsumptionKind::CapabilityPlugin => ExtensionCatalogCategory::CapabilityPlugins,
    };
    let inspection = NodePluginInspection {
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
        managed_schema,
    };
    let _ = tokio::fs::remove_dir_all(&intake.extracted_root).await;
    Ok(inspection)
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/install",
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
    Ok(project_install_outcome(outcome))
}

#[utoipa::path(
    post,
    path = "/api/console/settings/extension-center/update",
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
    Ok(project_install_outcome(outcome))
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
