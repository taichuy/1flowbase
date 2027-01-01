pub mod workflow;
use super::*;
use control_plane::ports::{
    ProviderTrajectoryBody, ProviderTrajectoryPage, ProviderTrajectoryView,
};

#[derive(Debug, Default, Deserialize, serde::Serialize)]
pub struct ProviderTrajectoryQuery {
    pub request_id: Option<Uuid>,
    pub focus_event_id: Option<Uuid>,
    pub cursor: Option<i64>,
    pub limit: Option<i64>,
    #[serde(default)]
    pub view: ProviderTrajectoryView,
}

/// List recorded Native and historical supplier semantic trajectory summaries.
/// Returns a bounded page without reading protocol bodies, scoped to the visible application and exact node execution.
#[utoipa::path(get, path = "/api/console/applications/{id}/logs/runs/{run_id}/nodes/{node_run_id}/trajectory",
    summary = "List provider trajectory",
    description = "List provider trajectory events associated with a node execution.",
    params(("id" = Uuid, Path), ("run_id" = Uuid, Path), ("node_run_id" = Uuid, Path),
        ("cursor" = Option<i64>, Query), ("limit" = Option<i64>, Query), ("request_id" = Option<Uuid>, Query), ("focus_event_id" = Option<Uuid>, Query), ("view" = Option<String>, Query, description = "semantic (default) or protocol")),
    responses((status = 200, body = serde_json::Value)))]
pub async fn list_provider_trajectory(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, run_id, node_run_id)): Path<(Uuid, Uuid, Uuid)>,
    Query(query): Query<ProviderTrajectoryQuery>,
) -> Result<Json<ApiSuccess<ProviderTrajectoryPage>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.trajectory.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::TrajectoryPage {
            application_id,
            run_id,
            node_run_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::TrajectoryPage(page) = output
    else {
        unreachable!("trajectory page binding output")
    };
    Ok(Json(ApiSuccess::new(page)))
}

/// Read Native step details or explicitly selected supplier protocol evidence.
/// Resolves only the selected durable event within the authorized run and node execution.
#[utoipa::path(get, path = "/api/console/applications/{id}/logs/runs/{run_id}/nodes/{node_run_id}/trajectory/{event_id}",
    summary = "Get provider trajectory body",
    description = "Retrieve one provider event body for the specified node execution.",
    params(("id" = Uuid, Path), ("run_id" = Uuid, Path), ("node_run_id" = Uuid, Path), ("event_id" = Uuid, Path), ("cursor" = Option<i64>, Query), ("limit" = Option<i64>, Query), ("request_id" = Option<Uuid>, Query), ("focus_event_id" = Option<Uuid>, Query), ("view" = Option<String>, Query, description = "semantic (default) or protocol")),
    responses((status = 200, body = serde_json::Value)))]
pub async fn get_provider_trajectory_body(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, run_id, node_run_id, event_id)): Path<(Uuid, Uuid, Uuid, Uuid)>,
    Query(query): Query<ProviderTrajectoryQuery>,
) -> Result<Json<ApiSuccess<ProviderTrajectoryBody>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.trajectory.body.get.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::TrajectoryBody {
            application_id,
            run_id,
            node_run_id,
            event_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::TrajectoryBody(body) = output
    else {
        unreachable!("trajectory body binding output")
    };
    Ok(Json(ApiSuccess::new(body)))
}

/// List the run-wide Native and historical supplier trajectory.
/// Reads bounded step summaries across all nodes in the authorized run without loading event bodies.
#[utoipa::path(get, path = "/api/console/applications/{id}/logs/runs/{run_id}/trajectory",
    summary = "List run trajectory",
    description = "List trajectory entries for a logged application run.",
    params(("id" = Uuid, Path), ("run_id" = Uuid, Path), ("cursor" = Option<i64>, Query), ("limit" = Option<i64>, Query), ("request_id" = Option<Uuid>, Query), ("focus_event_id" = Option<Uuid>, Query)),
    responses((status = 200, body = serde_json::Value)))]
pub async fn list_run_trajectory(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, run_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<ProviderTrajectoryQuery>,
) -> Result<Json<ApiSuccess<ProviderTrajectoryPage>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.run.trajectory.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::RunTrajectoryPage {
            application_id,
            run_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::TrajectoryPage(page) = output
    else {
        unreachable!("run trajectory binding output")
    };
    Ok(Json(ApiSuccess::new(page)))
}

/// Read one selected run input or output payload.
/// Loads only the requested flow field, preserving original JSON and existing debug artifact references.
#[utoipa::path(get, path = "/api/console/applications/{id}/logs/runs/{run_id}/payloads/{section}",
    summary = "Get run payload",
    description = "Read the requested section of the run payload.",
    params(("id" = Uuid, Path), ("run_id" = Uuid, Path), ("section" = String, Path, description = "input_payload or output_payload")),
    responses((status = 200, body = serde_json::Value)))]
pub async fn get_run_payload(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, run_id, section)): Path<(
        Uuid,
        Uuid,
        control_plane::ports::ApplicationRunPayloadSection,
    )>,
) -> Result<Json<ApiSuccess<serde_json::Value>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.run.payload.get.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::RunPayload {
            application_id,
            run_id,
            section,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::RunPayload(payload) = output else {
        unreachable!("run payload binding output")
    };
    Ok(Json(ApiSuccess::new(payload)))
}

#[derive(Debug, Default, Deserialize, serde::Serialize)]
pub struct ClientTrajectoryQuery {
    pub index_only: Option<bool>,
    pub category: Option<String>,
    pub keyword: Option<String>,
    pub from: Option<String>,
    pub to: Option<String>,
    pub request_id: Option<Uuid>,
    pub focus_step_id: Option<Uuid>,
    pub node_run_id: Option<Uuid>,
    pub cursor: Option<i64>,
    pub limit: Option<i64>,
    pub section: Option<String>,
}

/// List original client Responses trajectory summaries.
/// Reads bounded metadata within the authorized application and run without loading protocol bodies.
#[utoipa::path(get, path = "/api/console/applications/{id}/logs/runs/{run_id}/client-trajectory",
    summary = "List client trajectory",
    description = "List client trajectory steps belonging to the selected run.",
    params(("id" = Uuid, Path), ("run_id" = Uuid, Path), ("node_run_id" = Option<Uuid>, Query), ("cursor" = Option<i64>, Query), ("limit" = Option<i64>, Query), ("request_id" = Option<Uuid>, Query), ("focus_step_id" = Option<Uuid>, Query), ("index_only" = Option<bool>, Query), ("category" = Option<String>, Query), ("keyword" = Option<String>, Query), ("from" = Option<String>, Query), ("to" = Option<String>, Query)),
    responses((status = 200, body = serde_json::Value)))]
pub async fn list_client_trajectory(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, run_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<ClientTrajectoryQuery>,
) -> Result<Json<ApiSuccess<control_plane::ports::ClientTrajectoryPage>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.client-trajectory.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::ClientTrajectoryPage {
            application_id,
            run_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::ClientTrajectoryPage(page) = output
    else {
        unreachable!("client trajectory page binding output")
    };
    Ok(Json(ApiSuccess::new(page)))
}

/// Read one selected client protocol trajectory section.
/// Loads only the requested section of a step scoped to the authorized application, run and optional node.
#[utoipa::path(get, path = "/api/console/applications/{id}/logs/runs/{run_id}/client-trajectory/{step_id}",
    summary = "Get client trajectory section",
    description = "Read the specified client trajectory step within this run.",
    params(("id" = Uuid, Path), ("run_id" = Uuid, Path), ("step_id" = Uuid, Path), ("node_run_id" = Option<Uuid>, Query), ("section" = Option<String>, Query), ("cursor" = Option<i64>, Query), ("limit" = Option<i64>, Query), ("request_id" = Option<Uuid>, Query), ("focus_step_id" = Option<Uuid>, Query)),
    responses((status = 200, body = serde_json::Value)))]
pub async fn get_client_trajectory_section(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, run_id, step_id)): Path<(Uuid, Uuid, Uuid)>,
    Query(query): Query<ClientTrajectoryQuery>,
) -> Result<Json<ApiSuccess<control_plane::ports::ClientTrajectorySection>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.client-trajectory.section.get.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::ClientTrajectorySection {
            application_id,
            run_id,
            step_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::ClientTrajectorySection(section) =
        output
    else {
        unreachable!("client trajectory section binding output")
    };
    Ok(Json(ApiSuccess::new(section)))
}

#[derive(Debug, Default, Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct RecordConversationQuery {
    pub before: Option<Uuid>,
    pub after: Option<Uuid>,
    pub limit: Option<i64>,
}

/// List source-neutral business turns around a selected log record.
/// Returns projected user and final assistant messages with opaque record cursors
/// isolated to the application and source session. Native records can also include
/// system context; imported instructions require a separate read grant. The opening page ends at the selected
/// imported main turn; an explicit cursor traverses its session. Child anchors resolve to their canonical main conversation.
#[utoipa::path(get,path="/api/console/applications/{id}/logs/records/{record_id}/conversation/messages",params(("id"=Uuid,Path),("record_id"=Uuid,Path),("before"=Option<Uuid>,Query),("after"=Option<Uuid>,Query),("limit"=Option<i64>,Query)),responses((status=200,body=super::log_query::schemas::RecordConversationPageSchema)))]
pub async fn list_record_conversation_messages(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, record_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<RecordConversationQuery>,
) -> Result<Json<ApiSuccess<control_plane::ports::ApplicationLogRecordConversationPage>>, ApiError>
{
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.record.conversation.messages.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::RecordConversationPage {
            application_id,
            record_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::RecordConversationPage(page) =
        output
    else {
        unreachable!("record conversation binding output")
    };
    Ok(Json(ApiSuccess::new(page)))
}

/// Get a source-neutral log record.
/// Returns the current question and persisted final answer for the authorized
/// application. Native records can also include projected system context and
/// provisional output state; imported summaries omit system context.
#[utoipa::path(get,path="/api/console/applications/{id}/logs/records/{record_id}",
    summary = "Get log record",
    description = "Read one log record belonging to this application.",params(("id"=Uuid,Path),("record_id"=Uuid,Path)),responses((status=200,body=super::log_query::schemas::RecordOverviewSchema)))]
pub async fn get_log_record(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, record_id)): Path<(Uuid, Uuid)>,
) -> Result<Json<ApiSuccess<control_plane::ports::ApplicationLogRecordOverview>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.record.get.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::GetRecord {
            application_id,
            record_id,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::Record(record) = output else {
        unreachable!("record binding output")
    };
    Ok(Json(ApiSuccess::new(record)))
}
#[derive(Debug, Default, Deserialize, serde::Serialize)]
pub struct RecordClientTrajectoryQuery {
    pub cursor: Option<String>,
    pub limit: Option<i64>,
}

/// List recorded client trajectory for a source-neutral log record.
/// Reads bounded client occurrence summaries for Native and imported records without loading source bodies.
#[utoipa::path(get,path="/api/console/applications/{id}/logs/records/{record_id}/client-trajectory",
    summary = "List record client trajectory",
    description = "List client trajectory steps for the specified log record.",params(("id"=Uuid,Path),("record_id"=Uuid,Path),("cursor"=Option<String>,Query),("limit"=Option<i64>,Query)),responses((status=200,body=super::log_query::schemas::RecordTrajectoryPageSchema)))]
pub async fn list_record_client_trajectory(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, record_id)): Path<(Uuid, Uuid)>,
    Query(query): Query<RecordClientTrajectoryQuery>,
) -> Result<Json<ApiSuccess<control_plane::ports::RecordClientTrajectoryPage>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.record.client-trajectory.list.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::RecordClientTrajectoryPage {
            application_id,
            record_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::RecordClientTrajectoryPage(page) =
        output
    else {
        unreachable!("record trajectory binding output")
    };
    Ok(Json(ApiSuccess::new(page)))
}
/// Get one recorded client trajectory section.
/// Resolves the selected body from the existing client section store within the authorized log record.
#[utoipa::path(get,path="/api/console/applications/{id}/logs/records/{record_id}/client-trajectory/{step_id}",
    summary = "Get record client trajectory section",
    description = "Retrieve one client trajectory step by log record and step ID.",params(("id"=Uuid,Path),("record_id"=Uuid,Path),("step_id"=Uuid,Path),("section"=Option<String>,Query),("cursor"=Option<i64>,Query),("limit"=Option<i64>,Query)),responses((status=200,body=super::log_query::schemas::TrajectorySectionSchema)))]
pub async fn get_record_client_trajectory_section(
    State(state): State<Arc<ApiState>>,
    headers: HeaderMap,
    Path((application_id, record_id, step_id)): Path<(Uuid, Uuid, Uuid)>,
    Query(query): Query<ClientTrajectoryQuery>,
) -> Result<Json<ApiSuccess<control_plane::ports::ClientTrajectorySection>>, ApiError> {
    let output = crate::routes::console_interface::invoke_non_create(
        Arc::clone(&state),
        "http.console.applications.runtime.record.client-trajectory.section.get.v1",
        crate::extension_bus::ConsoleAuthenticationCredential::Protocol { state, headers },
        interface_runtime_reads::ApplicationRuntimeReadsInput::RecordClientTrajectorySection {
            application_id,
            record_id,
            step_id,
            query,
        },
    )
    .await?;
    let interface_runtime_reads::ApplicationRuntimeReadsOutput::ClientTrajectorySection(section) =
        output
    else {
        unreachable!("record section binding output")
    };
    Ok(Json(ApiSuccess::new(section)))
}
