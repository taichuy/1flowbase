use std::sync::Arc;

use axum::{
    extract::{Path, State},
    http::HeaderMap,
    Json,
};
use control_plane::agent_logs::AgentLogsService;
use interface_runtime::{InterfaceContract, UserPrincipal};
use serde::Serialize;
use serde_json::json;
use storage_durable_postgres::MainDurableStore;
use uuid::Uuid;

use crate::routes::console_interface::{
    self, ConsoleInterfaceDeclaration, ConsoleInterfaceFuture, ConsoleInterfacePort,
    ConsoleInterfaceTargetError,
};
use crate::{
    app_state::ApiState,
    error_response::ApiError,
    extension_bus::managed_projection as mp,
    openapi_interface::contract::{ApiInput, ApiOperationContext, ApiOutput},
    response::ApiSuccess,
};
use control_plane::{
    agent_logs::AgentLogsRepriceSummary, application::ApplicationOperation,
    errors::ControlPlaneError,
};

struct RepriceInput {
    application_id: Uuid,
}
impl InterfaceContract for RepriceInput {
    const CONTRACT_ID: &'static str = "console-application-log-reprice-input";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(mp::object_schema([("application_id", mp::text_schema())]))
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        Some(json!({"application_id":self.application_id}))
    }
}
impl ApiInput for RepriceInput {
    fn project_document_input(
        &self,
        operation: &ApiOperationContext,
    ) -> Result<serde_json::Value, Arc<str>> {
        Ok(
            crate::routes::applications_group::event_projection::request(
                operation,
                json!({"application_id":self.application_id}),
                json!({}),
                json!({}),
            ),
        )
    }
}
#[derive(Serialize)]
#[serde(transparent)]
pub(crate) struct RepriceOutput(AgentLogsRepriceSummary);
impl RepriceOutput {
    fn counters_schema() -> serde_json::Value {
        mp::object_schema(
            [
                "records",
                "usage_events",
                "changed_events",
                "rated_events",
                "unmatched_events",
                "incomplete_events",
                "skipped_events",
            ]
            .map(|key| (key, mp::count_schema())),
        )
    }
}
impl InterfaceContract for RepriceOutput {
    const CONTRACT_ID: &'static str = "console-application-log-reprice-output";
    const CONTRACT_VERSION: &'static str = "1";
    fn managed_projection_schema() -> Option<serde_json::Value> {
        Some(Self::counters_schema())
    }
    fn project_for_managed_hook(&self) -> Option<serde_json::Value> {
        serde_json::to_value(self).ok()
    }
}
impl utoipa::ToSchema for RepriceOutput {}
impl utoipa::PartialSchema for RepriceOutput {
    fn schema() -> utoipa::openapi::RefOr<utoipa::openapi::schema::Schema> {
        serde_json::from_value(Self::counters_schema()).expect("reprice counters schema")
    }
}
impl ApiOutput for RepriceOutput {
    fn project_document_output(
        &self,
        _: &ApiOperationContext,
    ) -> Result<serde_json::Value, Arc<str>> {
        crate::openapi_interface::contract::to_value(self)
    }
}
struct Adapter(MainDurableStore);
impl ConsoleInterfacePort<RepriceInput, RepriceOutput> for Adapter {
    fn execute<'a>(
        &'a self,
        principal: &'a UserPrincipal,
        input: RepriceInput,
    ) -> ConsoleInterfaceFuture<'a, RepriceOutput> {
        Box::pin(async move {
            let actor = principal.actor();
            let app = super::application_for_operation(
                &self.0,
                actor,
                input.application_id,
                ApplicationOperation::ApplicationsLogsReprice,
            )
            .await
            .map_err(ConsoleInterfaceTargetError)?;
            if app.application_type != domain::ApplicationType::AgentLogs {
                return Err(ConsoleInterfaceTargetError(
                    ControlPlaneError::InvalidInput("agent_logs_application_type").into(),
                ));
            }
            AgentLogsService::new(self.0.for_actor(actor.clone()))
                .reprice_all(input.application_id, app.workspace_id)
                .await
                .map(RepriceOutput)
                .map_err(|err| ConsoleInterfaceTargetError(err.into()))
        })
    }
}
pub fn compile_registry(
    store: MainDurableStore,
) -> Result<
    Arc<interface_runtime::CompiledInterfaceRegistry>,
    interface_runtime::RegistryCompilationError,
> {
    console_interface::compile_registry(
        "api-server.console-application-log-reprice",
        "graph:console-application-log-reprice-v1",
        &[ConsoleInterfaceDeclaration {
            interface_id: "applications.logs.reprice",
            binding_id: "http.console.applications.logs.reprice.v1",
            method: "POST",
            path: "/api/console/applications/:id/logs/reprice",
            mutating: true,
        }],
        Arc::new(Adapter(store)),
    )
}
#[utoipa::path(post,operation_id="applications.logs.reprice",path="/api/console/applications/{id}/logs/reprice",summary="Reprice imported agent logs",description="Recalculate imported estimates using one server time. Records commit individually; retry after partial completion. No ledger or transcript is changed.",params(("id"=Uuid,Path)),responses((status=200,body=RepriceOutput)))]
pub(crate) async fn reprice(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path(application_id): Path<Uuid>,
) -> Result<Json<ApiSuccess<RepriceOutput>>, ApiError> {
    let output = console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.logs.reprice.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::ProtocolWithCsrf { state, headers },
        RepriceInput { application_id },
    )
    .await?;
    Ok(Json(ApiSuccess::new(output)))
}
