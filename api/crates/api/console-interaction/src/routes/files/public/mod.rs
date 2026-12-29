use std::sync::Arc;

use axum::{
    extract::{Query, State},
    response::Response,
};
use interface_runtime::{
    InterfaceInvocationError, InterfaceInvocationKernel, InterfaceProtocol, PublicPrincipal,
};
use serde::Deserialize;

use crate::{app_state::ApiState, error_response::ApiError};

test_support_item! { pub(crate), []
mod interface;
}
use super::{
    ApiSuccess, HeaderMap, Json, Multipart, StatusCode, UploadFileMultipartBody,
    UploadedFileResponse,
};
use control_plane::file_management::{
    FileUploadKey, FileUploadService, FileUploadTarget, UploadFileCommand,
};
use interface::*;

#[derive(Deserialize)]
pub struct TemporaryFileQuery {
    token: String,
    #[serde(default)]
    preview: bool,
}

pub fn route_assembly() -> crate::external_route_assembly::ExternalRouteAssembly<Arc<ApiState>> {
    crate::external_route_assembly::ExternalRouteAssembly::new()
        .route(
            "/api/public/files/content",
            crate::external_route_assembly::get(read_temporary_file),
        )
        .route(
            "/api/public/files/upload",
            crate::external_route_assembly::post(upload_temporary_file),
        )
}

struct TemporaryFileAdapter {
    uploads: FileUploadService<storage_durable_postgres::MainDurableStore>,
    grants: Arc<dyn control_plane::ports::EphemeralKvStore>,
    service: control_plane::file_management::FileAccessService<
        storage_durable_postgres::MainDurableStore,
    >,
}

impl TemporaryFilePort for TemporaryFileAdapter {
    fn upload(
        &self,
        input: TemporaryUploadInput,
    ) -> TemporaryFileFuture<'_, TemporaryUploadOutput> {
        Box::pin(async move {
            let TemporaryUploadInput(key, file) = input;
            let (actor, table) = self
                .uploads
                .claim_upload(self.grants.as_ref(), key, file.file_table_id.as_deref())
                .await
                .map_err(super::map_runtime_error)?;
            let uploaded = self
                .uploads
                .upload(UploadFileCommand {
                    actor,
                    target: FileUploadTarget::Table(table),
                    original_filename: file.original_filename,
                    content_type: file.content_type,
                    bytes: file.bytes,
                })
                .await
                .map_err(super::map_runtime_error)?;
            Ok(TemporaryUploadOutput(UploadedFileResponse {
                file_table_id: uploaded.file_table_id.to_string(),
                storage_id: uploaded.storage_id.to_string(),
                record: uploaded.record,
            }))
        })
    }
    fn download(&self, input: TemporaryFileInput) -> TemporaryFileFuture<'_> {
        Box::pin(async move {
            self.service
                .read_temporary_with_preview(input.0, input.1)
                .await
                .map(TemporaryFileOutput)
                .map_err(|error| TemporaryFileTargetError(super::map_runtime_error(error)))
        })
    }
}

pub fn compile_registry(
    state: &ApiState,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    interface::compile_registry(Arc::new(TemporaryFileAdapter {
        uploads: FileUploadService::new(
            state.store.clone(),
            state.file_storage_registry.clone(),
            state.runtime_engine.clone(),
        ),
        grants: state.infrastructure.ephemeral_kv_store(),
        service: control_plane::file_management::FileAccessService::new(
            state.store.clone(),
            state.file_storage_registry.clone(),
            state.runtime_engine.clone(),
            state.infrastructure.ephemeral_kv_store(),
        ),
    }))
}

#[utoipa::path(get, path = "/api/public/files/content", params(("token" = String, Query, description = "Temporary file capability"), ("preview" = Option<bool>, Query, description = "Serve a supported image inline")), responses((status = 200, body = inline(crate::openapi::OpenApiBinaryBody), content_type = "application/octet-stream"), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody)))]
pub async fn read_temporary_file(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<TemporaryFileQuery>,
) -> Result<Response, ApiError> {
    let key = control_plane::file_management::FileAccessKey::from_token(&query.token)
        .map_err(super::map_runtime_error)?;
    let output: TemporaryFileOutput =
        invoke(&state, BINDING_ID, TemporaryFileInput(key, query.preview)).await?;
    super::content_response(output.0)
}

#[derive(Deserialize)]
pub struct UploadQuery {
    token: String,
}

#[utoipa::path(
    post,
    operation_id = "public.files.temporary.upload",
    path = "/api/public/files/upload",
    params(("token" = String, Query, description = "Single-use upload capability")),
    request_body(content = inline(UploadFileMultipartBody), content_type = "multipart/form-data"),
    responses((status = 201, body = UploadedFileResponse), (status = 400, body = crate::error_response::ErrorBody), (status = 403, body = crate::error_response::ErrorBody), (status = 404, body = crate::error_response::ErrorBody), (status = 409, body = crate::error_response::ErrorBody))
)]
pub async fn upload_temporary_file(
    State(state): State<Arc<ApiState>>,
    Query(query): Query<UploadQuery>,
    multipart: Multipart,
) -> Result<
    (
        StatusCode,
        HeaderMap,
        Json<ApiSuccess<UploadedFileResponse>>,
    ),
    ApiError,
> {
    let key = FileUploadKey::from_token(&query.token).map_err(super::map_runtime_error)?;
    let file = super::parse_multipart(multipart).await?;
    let output: TemporaryUploadOutput =
        invoke(&state, UPLOAD_BINDING_ID, TemporaryUploadInput(key, file)).await?;
    Ok(super::created_no_store(output.0))
}
async fn invoke<
    I: interface_runtime::InterfaceContract,
    O: interface_runtime::InterfaceContract,
>(
    state: &ApiState,
    binding: &'static str,
    input: I,
) -> Result<O, ApiError> {
    let boot = state
        .extension_boot_snapshot
        .as_ref()
        .ok_or_else(|| anyhow::anyhow!("extension boot snapshot unavailable"))?;
    let snapshot = boot
        .interface_registry()
        .ok_or_else(|| anyhow::anyhow!("interface registry unavailable"))?
        .snapshot();
    let binding = interface_runtime::BindingId::new(binding).expect("static binding");
    let authenticated = boot
        .authenticate_invocation::<_, PublicPrincipal>(
            snapshot.clone(),
            &binding,
            InterfaceProtocol::Http,
            crate::extension_bus::PublicAuthenticationCredential,
        )
        .await?;
    let outcome = InterfaceInvocationKernel::new(Arc::new(TemporaryFileAuthorization))
        .invoke::<I, O, TemporaryFileTargetError>(snapshot, authenticated.into_envelope(input))
        .await
        .map_err(|failure| match failure.into_error() {
            InterfaceInvocationError::TargetFailed(error) => error
                .into_source::<TemporaryFileTargetError>()
                .map(|error| error.0)
                .unwrap_or_else(|| anyhow::anyhow!("temporary file access failed").into()),
            error => anyhow::anyhow!(error.to_string()).into(),
        })?;
    let _receipt = outcome.receipt().clone().projected();
    Ok(outcome.into_value())
}
