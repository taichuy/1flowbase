use std::{collections::BTreeMap, convert::Infallible, sync::Arc};

use axum::{
    body::{Body, Bytes},
    extract::{Path, Query, State},
    http::{header, HeaderMap, HeaderValue, StatusCode},
    response::Response,
    Json,
};
use control_plane::{
    errors::ControlPlaneError,
    system_recovery::{recovery_plan_digest, RecoveryPlan},
};
use domain::{BackupJobId, BackupSetId, ContentDigest, RecoveryJobId};
use futures_util::{stream, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use utoipa::{IntoParams, ToSchema};
use uuid::Uuid;

use crate::{
    app_state::ApiState,
    error_response::ApiError,
    response::ApiSuccess,
    routes::console_route_assembly::{console_get, console_post, ConsoleRouteAssembly},
};

const CATALOG: &str = "system_backups.catalog";
const CREATE: &str = "system_backups.create";
const DELETE: &str = "system_backups.delete";
const DETAIL: &str = "system_backups.detail";
const DOWNLOAD: &str = "system_backups.download";
const IMPORT: &str = "system_backups.import";
const LIST: &str = "system_backups.list";
const STATUS: &str = "system_backups.status";
const RECOVERY_INTENT: &str = "system_backups.recovery.intent";
const RECOVERY_PREFLIGHT: &str = "system_backups.recovery.preflight";
const RECOVERY_REAUTH: &str = "system_backups.recovery.reauth";
const RECOVERY_STATUS: &str = "system_backups.recovery.status";
const VERIFY: &str = "system_backups.verify";
const BACKUP_PASSWORD_HEADER: &str = "x-system-backup-password";

pub mod interface;

fn owned(operation: &str) -> access_control::ConsoleRouteOwnership {
    access_control::ConsoleRouteOwnership::ConsoleOperation(operation.to_owned())
}

pub fn route_assembly() -> ConsoleRouteAssembly<Arc<ApiState>> {
    ConsoleRouteAssembly::new()
        .route(
            "/settings/system-backups",
            console_get(list_backups, owned(LIST))
                .post(create_backup, owned(CREATE))
                .coordinator_control(),
        )
        .route(
            "/settings/system-backups/catalog",
            console_get(get_catalog, owned(CATALOG)),
        )
        .route(
            "/settings/system-backups/import",
            console_post(import_backup, owned(IMPORT)),
        )
        .route(
            "/settings/system-backups/recovery/reauth",
            console_post(reauthenticate_recovery, owned(RECOVERY_REAUTH)).coordinator_control(),
        )
        .route(
            "/settings/system-backups/recovery/status",
            console_get(get_recovery_status, owned(RECOVERY_STATUS)),
        )
        .route(
            "/settings/system-backups/jobs/status/:backup_job_id",
            console_get(get_backup_job_status, owned(STATUS)),
        )
        .route(
            "/settings/system-backups/:backup_set_id",
            console_get(get_backup, owned(DETAIL)).delete(delete_backup, owned(DELETE)),
        )
        .route(
            "/settings/system-backups/:backup_set_id/verify",
            console_post(verify_backup, owned(VERIFY)),
        )
        .route(
            "/settings/system-backups/:backup_set_id/download",
            console_get(download_backup, owned(DOWNLOAD)),
        )
        .route(
            "/settings/system-backups/:backup_set_id/recovery/preflight",
            console_post(preflight_recovery, owned(RECOVERY_PREFLIGHT)).coordinator_control(),
        )
        .route(
            "/settings/system-backups/:backup_set_id/recovery/intents",
            console_post(create_recovery_intent, owned(RECOVERY_INTENT)).coordinator_control(),
        )
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupSetSummaryResponse {
    pub backup_kind: String,
    pub backup_set_id: BackupSetId,
    pub exact_backup_name: String,
    pub created_at: String,
    pub availability: domain::BackupSetAvailability,
    pub total_size_bytes: u64,
    pub envelope_digest: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupSetListResponse {
    pub items: Vec<BackupSetSummaryResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupSetDetailResponse {
    pub backup_set_id: BackupSetId,
    pub exact_backup_name: String,
    pub created_at: String,
    pub content: BackupContentSummaryResponse,
    pub components: Vec<BackupComponentDetailResponse>,
    pub compatibility: BackupCompatibilityResponse,
    pub verification: BackupVerificationDetailResponse,
    pub creation_journal: Vec<BackupCreationJournalEntryResponse>,
    pub recovery_history: Vec<BackupRecoveryHistoryEntryResponse>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupContentSummaryResponse {
    pub component_count: u64,
    pub postgresql_count: u64,
    pub business_object_count: u64,
    pub extension_artifact_count: u64,
    pub mcp_artifact_count: u64,
    pub embedded_component_count: u64,
    pub identity_only_component_count: u64,
    pub total_size_bytes: u64,
    #[schema(value_type = Vec<String>)]
    pub excluded_domains: Vec<domain::BackupExcludedDomain>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupComponentDetailResponse {
    pub component_id: String,
    pub kind: domain::BackupComponentKind,
    pub source_identity: String,
    pub content_type: String,
    pub size_bytes: u64,
    pub content_digest: String,
    pub disposition: domain::BackupComponentDisposition,
    pub rebuildability: domain::ArtifactRebuildability,
    pub restore_target: domain::BackupComponentRestoreTarget,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupCompatibilityResponse {
    pub compatible: bool,
    pub failures: Vec<domain::BackupIncompatibility>,
    pub format_version: u32,
    pub application_build: String,
    pub migration_head: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupVerificationDetailResponse {
    pub verified: Option<bool>,
    pub checked_at: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupCreationJournalEntryResponse {
    pub sequence: u64,
    pub occurred_at: String,
    pub state: Option<domain::BackupJobState>,
    pub component_id: Option<String>,
    pub failure_code: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupRecoveryHistoryEntryResponse {
    pub recovery_job_id: RecoveryJobId,
    pub status: Option<domain::RecoveryJobState>,
    pub started_at: String,
    pub updated_at: String,
    pub failure_code: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupMutationResponse {
    pub backup_set_id: BackupSetId,
    pub exact_backup_name: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct QueuedBackupResponse {
    pub backup_job_id: BackupJobId,
    pub backup_set_id: BackupSetId,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupJobStatusResponse {
    pub backup_job_id: BackupJobId,
    pub backup_set_id: BackupSetId,
    pub status: domain::BackupJobState,
    pub failure_code: Option<String>,
    pub sealed_components: u64,
}

#[derive(Debug, Deserialize, ToSchema)]
#[serde(deny_unknown_fields)]
pub struct BackupSelectionRequest {
    #[schema(value_type = Vec<Object>)]
    pub features: Vec<control_plane_contracts::system_backup::selective::SelectiveBackupSelection>,
    pub include_file_bytes: bool,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateBackupRequest {
    pub selection: BackupSelectionRequest,
    /// Optional user-chosen password. Omit it for the default portable, unprotected backup.
    pub backup_password: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupVerificationResponse {
    pub backup_set_id: BackupSetId,
    pub verified: bool,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecoveryPreflightResponse {
    #[serde(skip_serializing_if = "Option::is_none")]
    #[schema(value_type = Option<Object>)]
    pub selective:
        Option<control_plane_contracts::system_backup::selective::SelectiveBackupPreview>,
    pub backup_set_id: BackupSetId,
    pub plan_digest: String,
    pub compatible: bool,
    pub required_space_bytes: u64,
    pub available_space_bytes: u64,
    #[schema(value_type = Object)]
    pub impact: serde_json::Value,
    pub failures: Vec<String>,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct RecoveryReauthRequest {
    pub backup_set_id: BackupSetId,
    pub exact_backup_name: String,
    pub plan_digest: String,
    pub password: String,
    pub backup_password: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecoveryReauthResponse {
    pub challenge_token: Uuid,
    pub expires_at: String,
}

#[derive(Debug, Deserialize, ToSchema)]
pub struct CreateRecoveryIntentRequest {
    #[serde(default)]
    pub confirm_missing_plugins: bool,
    pub challenge_token: Uuid,
    pub exact_backup_name: String,
    pub plan_digest: String,
    pub backup_password: Option<String>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecoveryIntentResponse {
    pub restart_required: bool,
    pub intent_id: Uuid,
    pub recovery_job_id: RecoveryJobId,
    pub backup_set_id: BackupSetId,
    pub status: String,
    pub expires_at: String,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct RecoveryStatusResponse {
    pub phase: String,
    pub recovery_job_id: Option<RecoveryJobId>,
    pub active_write_count: u64,
    pub started_at: Option<String>,
    pub target_backup_set_id: Option<BackupSetId>,
    pub safety_backup_set_id: Option<BackupSetId>,
    pub plan_digest: Option<String>,
    pub journal_state: Option<domain::RecoveryJobState>,
    #[schema(value_type = Vec<Object>)]
    pub journal_events: Vec<serde_json::Value>,
}

#[derive(Debug, Deserialize, IntoParams)]
#[into_params(parameter_in = Query)]
pub struct RecoveryStatusQuery {
    pub recovery_job_id: Option<Uuid>,
}

#[derive(Debug, Serialize, ToSchema)]
pub struct BackupCatalogResponse {
    #[schema(value_type = Vec<Object>)]
    pub items: Vec<control_plane_contracts::system_backup::selective::SelectiveBackupCategory>,
}

#[utoipa::path(get, path = "/api/console/settings/system-backups/catalog",
    summary = "System backups catalog",
    description = "Read the catalog of system backup resources.", responses((status = 200, body = BackupCatalogResponse)))]
pub async fn get_catalog(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<BackupCatalogResponse>>, ApiError> {
    let interface::SystemBackupsOutput::Catalog(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.catalog.get.v1",
        interface::SystemBackupsInput::Catalog,
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(get, path = "/api/console/settings/system-backups",
    summary = "List system backups",
    description = "List backup sets known to the system.", responses((status = 200, body = BackupSetListResponse)))]
pub async fn list_backups(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
) -> Result<Json<ApiSuccess<BackupSetListResponse>>, ApiError> {
    let interface::SystemBackupsOutput::Listed(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.list.get.v1",
        interface::SystemBackupsInput::List,
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(post, path = "/api/console/settings/system-backups",
    summary = "Create system backups",
    description = "Start creation of a new system backup set.", request_body = CreateBackupRequest, responses((status = 202, body = QueuedBackupResponse)))]
pub async fn create_backup(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(request): Json<CreateBackupRequest>,
) -> Result<(StatusCode, Json<ApiSuccess<QueuedBackupResponse>>), ApiError> {
    let interface::SystemBackupsOutput::Created(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.create.v1",
        interface::SystemBackupsInput::Create {
            backup_password: request.backup_password,
            selection: request.selection,
        },
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok((StatusCode::ACCEPTED, Json(ApiSuccess::new(response))))
}

#[utoipa::path(get, path = "/api/console/settings/system-backups/jobs/status/{backup_job_id}",
    summary = "System backups status",
    description = "Read the status of a backup job by job ID.", params(("backup_job_id" = Uuid, Path)), responses((status = 200, body = BackupJobStatusResponse)))]
pub async fn get_backup_job_status(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(backup_job_id): Path<Uuid>,
) -> Result<Json<ApiSuccess<BackupJobStatusResponse>>, ApiError> {
    let interface::SystemBackupsOutput::JobStatus(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.job-status.get.v1",
        interface::SystemBackupsInput::GetJobStatus { backup_job_id },
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(get, path = "/api/console/settings/system-backups/{backup_set_id}",
    summary = "System backups detail",
    description = "Inspect a backup set by its set ID.", params(("backup_set_id" = Uuid, Path)), responses((status = 200, body = BackupSetDetailResponse)))]
pub async fn get_backup(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(backup_set_id): Path<Uuid>,
) -> Result<Json<ApiSuccess<BackupSetDetailResponse>>, ApiError> {
    let interface::SystemBackupsOutput::Detail(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.detail.get.v1",
        interface::SystemBackupsInput::GetDetail { backup_set_id },
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(delete, path = "/api/console/settings/system-backups/{backup_set_id}",
    summary = "Delete system backups",
    description = "Remove the identified backup set.", params(("backup_set_id" = Uuid, Path)), responses((status = 204)))]
pub async fn delete_backup(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(backup_set_id): Path<Uuid>,
) -> Result<StatusCode, ApiError> {
    let interface::SystemBackupsOutput::Deleted = invoke(
        state,
        headers,
        "http.console.settings.system-backups.delete.v1",
        interface::SystemBackupsInput::Delete { backup_set_id },
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(post, path = "/api/console/settings/system-backups/{backup_set_id}/verify",
    summary = "System backups verify",
    description = "Verify the specified system backup set before use.", params(("backup_set_id" = Uuid, Path)), responses((status = 200, body = BackupVerificationResponse)))]
pub async fn verify_backup(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(backup_set_id): Path<Uuid>,
) -> Result<Json<ApiSuccess<BackupVerificationResponse>>, ApiError> {
    let backup_password = headers
        .get(BACKUP_PASSWORD_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let interface::SystemBackupsOutput::Verified(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.verify.v1",
        interface::SystemBackupsInput::Verify {
            backup_set_id,
            backup_password,
        },
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(post, path = "/api/console/settings/system-backups/import",
    summary = "Import system backups",
    description = "Import a previously exported system backup.", request_body(content = String, content_type = "application/octet-stream"), responses((status = 200, body = BackupMutationResponse)))]
pub async fn import_backup(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    body: Body,
) -> Result<Json<ApiSuccess<BackupMutationResponse>>, ApiError> {
    if headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        != Some("application/octet-stream")
    {
        return Err(ControlPlaneError::InvalidInput("backup_content_type").into());
    }
    let backup_password = headers
        .get(BACKUP_PASSWORD_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let byte_count = headers
        .get(header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<u64>().ok());
    let (reader, mut writer) = tokio::io::duplex(256 * 1024);
    let (start, started) = tokio::sync::oneshot::channel();
    tokio::spawn(async move {
        if started.await.is_err() {
            return;
        }
        let mut chunks = body.into_data_stream();
        while let Some(chunk) = chunks.next().await {
            let Ok(chunk) = chunk else {
                return;
            };
            if writer.write_all(&chunk).await.is_err() {
                return;
            }
        }
        let _ = writer.shutdown().await;
    });
    let interface::SystemBackupsOutput::Imported(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.import.v1",
        interface::SystemBackupsInput::Import {
            reader,
            start,
            byte_count,
            backup_password,
        },
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(get, path = "/api/console/settings/system-backups/{backup_set_id}/download",
    summary = "System backups download",
    description = "Download the selected system backup set.", params(("backup_set_id" = Uuid, Path)), responses((status = 200, content_type = "application/octet-stream", body = String)))]
pub async fn download_backup(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(backup_set_id): Path<Uuid>,
) -> Result<Response<Body>, ApiError> {
    let interface::SystemBackupsOutput::Download(download) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.download.get.v1",
        interface::SystemBackupsInput::Download { backup_set_id },
        false,
    )
    .await?
    else {
        unreachable!()
    };
    let stream = stream::unfold(download.reader, |mut reader| async move {
        let mut buffer = vec![0_u8; 64 * 1024];
        match reader.read(&mut buffer).await {
            Ok(0) => None,
            Ok(read) => {
                buffer.truncate(read);
                Some((Ok::<Bytes, Infallible>(Bytes::from(buffer)), reader))
            }
            Err(_) => None,
        }
    });
    let status = StatusCode::from_u16(download.status)
        .map_err(|_| ControlPlaneError::InvalidInput("backup_download_status"))?;
    let mut response = Response::new(Body::from_stream(stream));
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static(download.content_type),
    );
    response.headers_mut().insert(
        header::CONTENT_DISPOSITION,
        HeaderValue::from_str(&download.content_disposition)
            .map_err(|_| ControlPlaneError::InvalidInput("backup_set_id"))?,
    );
    Ok(response)
}

#[utoipa::path(post, path = "/api/console/settings/system-backups/{backup_set_id}/recovery/preflight",
    summary = "System backups recovery preflight",
    description = "Check recovery prerequisites for the selected backup set.", params(("backup_set_id" = Uuid, Path)), responses((status = 200, body = RecoveryPreflightResponse)))]
pub async fn preflight_recovery(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(backup_set_id): Path<Uuid>,
) -> Result<Json<ApiSuccess<RecoveryPreflightResponse>>, ApiError> {
    let backup_password = headers
        .get(BACKUP_PASSWORD_HEADER)
        .and_then(|value| value.to_str().ok())
        .map(str::to_owned);
    let interface::SystemBackupsOutput::RecoveryPreflight(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.recovery-preflight.v1",
        interface::SystemBackupsInput::RecoveryPreflight {
            backup_set_id,
            backup_password,
        },
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(post, path = "/api/console/settings/system-backups/recovery/reauth",
    summary = "System backups recovery reauth",
    description = "Reauthenticate the caller for a system recovery operation.", request_body = RecoveryReauthRequest, responses((status = 200, body = RecoveryReauthResponse)))]
pub async fn reauthenticate_recovery(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Json(body): Json<RecoveryReauthRequest>,
) -> Result<Json<ApiSuccess<RecoveryReauthResponse>>, ApiError> {
    let interface::SystemBackupsOutput::RecoveryReauth(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.recovery-reauth.v1",
        interface::SystemBackupsInput::RecoveryReauth { request: body },
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

#[utoipa::path(post, path = "/api/console/settings/system-backups/{backup_set_id}/recovery/intents",
    summary = "System backups recovery intent",
    description = "Create a recovery intent targeting the selected backup set.", params(("backup_set_id" = Uuid, Path)), request_body = CreateRecoveryIntentRequest, responses((status = 202, body = RecoveryIntentResponse)))]
pub async fn create_recovery_intent(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(backup_set_id): Path<Uuid>,
    Json(body): Json<CreateRecoveryIntentRequest>,
) -> Result<(StatusCode, Json<ApiSuccess<RecoveryIntentResponse>>), ApiError> {
    let interface::SystemBackupsOutput::RecoveryIntent(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.recovery-intent.v1",
        interface::SystemBackupsInput::RecoveryIntent {
            backup_set_id,
            request: body,
        },
        true,
    )
    .await?
    else {
        unreachable!()
    };
    Ok((StatusCode::ACCEPTED, Json(ApiSuccess::new(response))))
}

#[utoipa::path(get, path = "/api/console/settings/system-backups/recovery/status",
    summary = "System backups recovery status",
    description = "Read the current state of system recovery.", params(RecoveryStatusQuery), responses((status = 200, body = RecoveryStatusResponse)))]
pub async fn get_recovery_status(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Query(query): Query<RecoveryStatusQuery>,
) -> Result<Json<ApiSuccess<RecoveryStatusResponse>>, ApiError> {
    let interface::SystemBackupsOutput::RecoveryStatus(response) = invoke(
        state,
        headers,
        "http.console.settings.system-backups.recovery-status.get.v1",
        interface::SystemBackupsInput::GetRecoveryStatus {
            recovery_job_id: query.recovery_job_id,
        },
        false,
    )
    .await?
    else {
        unreachable!()
    };
    Ok(Json(ApiSuccess::new(response)))
}

async fn invoke(
    state: Arc<ApiState>,
    headers: HeaderMap,
    binding_id: &'static str,
    input: interface::SystemBackupsInput,
    mutating: bool,
) -> Result<interface::SystemBackupsOutput, ApiError> {
    let snapshot_state = Arc::clone(&state);
    let credential = if mutating {
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers }
    } else {
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers }
    };
    crate::routes::console_interface::invoke_non_create(
        snapshot_state,
        binding_id,
        credential,
        input,
    )
    .await
}

fn canonical_backup_name(id: BackupSetId) -> String {
    id.as_uuid().to_string()
}

fn detail_response(
    backup_set_id: BackupSetId,
    detail: crate::system_backup::SystemBackupDetail,
) -> BackupSetDetailResponse {
    let manifest = detail.sealed.manifest();
    let mut content = BackupContentSummaryResponse {
        component_count: manifest.components().len() as u64,
        postgresql_count: 0,
        business_object_count: 0,
        extension_artifact_count: 0,
        mcp_artifact_count: 0,
        embedded_component_count: 0,
        identity_only_component_count: 0,
        total_size_bytes: manifest.total_size_bytes(),
        excluded_domains: manifest.excluded_domains().iter().copied().collect(),
    };
    let components = manifest
        .components()
        .iter()
        .map(|component| {
            match component.kind {
                domain::BackupComponentKind::PostgreSql => content.postgresql_count += 1,
                domain::BackupComponentKind::BusinessObject => content.business_object_count += 1,
                domain::BackupComponentKind::ExtensionArtifact => {
                    content.extension_artifact_count += 1
                }
                domain::BackupComponentKind::McpArtifact => content.mcp_artifact_count += 1,
            }
            match component.disposition {
                domain::BackupComponentDisposition::Embedded => {
                    content.embedded_component_count += 1
                }
                domain::BackupComponentDisposition::IdentityOnly => {
                    content.identity_only_component_count += 1
                }
            }
            BackupComponentDetailResponse {
                component_id: component.component_id.as_str().to_owned(),
                kind: component.kind,
                source_identity: component.source_identity.as_str().to_owned(),
                content_type: component.content_type.clone(),
                size_bytes: component.size_bytes,
                content_digest: component.content_digest.as_str().to_owned(),
                disposition: component.disposition,
                rebuildability: component.rebuildability,
                restore_target: component.restore_target.clone(),
            }
        })
        .collect();
    let creation_journal = detail
        .creation_journal
        .into_iter()
        .map(|event| {
            let (state, component_id, failure_code) = match event.event {
                domain::BackupJournalEventKind::BackupStateChanged { state } => {
                    (Some(state), None, None)
                }
                domain::BackupJournalEventKind::ComponentSealed { component_id } => {
                    (None, Some(component_id.as_str().to_owned()), None)
                }
                domain::BackupJournalEventKind::TerminalFailure { code } => {
                    (None, None, Some(code))
                }
                _ => (None, None, None),
            };
            BackupCreationJournalEntryResponse {
                sequence: event.sequence,
                occurred_at: event.occurred_at.to_string(),
                state,
                component_id,
                failure_code,
            }
        })
        .collect();
    let mut recovery_history = BTreeMap::<RecoveryJobId, BackupRecoveryHistoryEntryResponse>::new();
    for event in detail.recovery_history {
        let domain::BackupJournalSubject::Recovery(recovery_job_id) = event.subject else {
            continue;
        };
        let entry = recovery_history.entry(recovery_job_id).or_insert_with(|| {
            BackupRecoveryHistoryEntryResponse {
                recovery_job_id,
                status: None,
                started_at: event.occurred_at.to_string(),
                updated_at: event.occurred_at.to_string(),
                failure_code: None,
            }
        });
        entry.updated_at = event.occurred_at.to_string();
        match event.event {
            domain::BackupJournalEventKind::RecoveryStateChanged { state } => {
                entry.status = Some(state)
            }
            domain::BackupJournalEventKind::TerminalFailure { code } => {
                entry.failure_code = Some(code)
            }
            _ => {}
        }
    }
    let verification = detail.verification;
    BackupSetDetailResponse {
        backup_set_id,
        exact_backup_name: canonical_backup_name(backup_set_id),
        created_at: manifest.created_at().to_string(),
        content,
        components,
        compatibility: BackupCompatibilityResponse {
            compatible: detail.compatibility_failures.is_empty(),
            failures: detail.compatibility_failures,
            format_version: manifest.format_version(),
            application_build: manifest.application_build().as_str().to_owned(),
            migration_head: manifest.migration_head().as_str().to_owned(),
        },
        verification: BackupVerificationDetailResponse {
            verified: verification.as_ref().map(|receipt| receipt.verified),
            checked_at: verification.map(|receipt| receipt.checked_at.to_string()),
        },
        creation_journal,
        recovery_history: recovery_history.into_values().collect(),
    }
}

fn validate_exact_name(id: BackupSetId, actual: &str) -> Result<(), ApiError> {
    if actual != canonical_backup_name(id) {
        return Err(ControlPlaneError::InvalidInput("exact_backup_name").into());
    }
    Ok(())
}

fn require_compatible_digest(
    plan: &RecoveryPlan,
    supplied: &str,
) -> Result<ContentDigest, ApiError> {
    if !plan.is_compatible() {
        return Err(ControlPlaneError::Conflict("recovery_preflight").into());
    }
    let digest = recovery_plan_digest(plan)
        .map_err(|_| ControlPlaneError::Conflict("recovery_plan_digest"))?;
    if digest.as_str() != supplied {
        return Err(ControlPlaneError::Conflict("recovery_plan_changed").into());
    }
    Ok(digest)
}

fn preflight_response(plan: &RecoveryPlan) -> Result<RecoveryPreflightResponse, ApiError> {
    let digest = recovery_plan_digest(plan)
        .map_err(|_| ControlPlaneError::Conflict("recovery_plan_digest"))?;
    Ok(RecoveryPreflightResponse {
        selective: plan.selective.clone(),
        backup_set_id: plan.backup_set_id,
        plan_digest: digest.as_str().to_owned(),
        compatible: plan.is_compatible(),
        required_space_bytes: plan.required_space_bytes,
        available_space_bytes: plan.available_space_bytes,
        impact: serde_json::to_value(&plan.impact)?,
        failures: plan
            .failures
            .iter()
            .map(|failure| format!("{failure:?}").to_ascii_lowercase())
            .collect(),
    })
}

fn mutation_response(id: BackupSetId) -> BackupMutationResponse {
    BackupMutationResponse {
        backup_set_id: id,
        exact_backup_name: canonical_backup_name(id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_confirmation_uses_the_canonical_backup_identifier() {
        let id = BackupSetId::new();
        assert!(validate_exact_name(id, &id.as_uuid().to_string()).is_ok());
        assert!(validate_exact_name(id, "daily backup").is_err());
    }
}
