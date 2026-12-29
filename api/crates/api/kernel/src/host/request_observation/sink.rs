//! Consume completed observations under the selected installation's live data grants.
//! No detached task per request and no direct SQL or independent database credentials.
use super::*;
use crate::{
    external_endpoint_catalog::ExternalEndpointCatalog,
    managed_services::ManagedServiceRegistration,
};
use control_plane::{plugin_management::ManagedPluginDataService, ports::McpManagementRepository};
use extension_contracts::{
    PluginDataBinding, PluginDataFilter, PluginDataFilterOperator as Cmp,
    PluginDataOperation as Op, PluginDataOperationResult as ResultRow, PluginDataPermission,
    PluginDataPort, PluginDataRequest, PluginDataTarget, PluginDataValue as Data,
};
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Weak,
};
use time::OffsetDateTime;
use tokio::time::{interval, MissedTickBehavior};

const CONFIG: &str = "observer_config";
const LOGS: &str = "request_logs";
// Same operation bound as plugin_data/v1, irrespective of total records.
const BATCH: usize = 64;
fn target(name: &str) -> PluginDataTarget {
    PluginDataTarget::OwnedCollection {
        collection_code: name.to_owned(),
    }
}
fn filter(operator: Cmp, key: &str) -> PluginDataFilter {
    PluginDataFilter {
        field: "config_key".into(),
        operator,
        value: Some(Data::String(key.into())),
    }
}
struct Destination {
    store: ManagedPluginDataService,
    binding: PluginDataBinding,
}
impl Destination {
    async fn open(state: &ApiState, service: &ManagedServiceRegistration) -> Option<Self> {
        let boot = state.extension_boot_snapshot.as_ref()?;
        let snapshot = if boot.has_pinned_managed_snapshots() {
            boot.managed_snapshot(domain::SYSTEM_SCOPE_ID)
        } else {
            state
                .provider_runtime
                .managed_composition()
                .ok()?
                .snapshot(domain::SYSTEM_SCOPE_ID)
                .await
        }?;
        let id = format!("{}.settings_update", service.plugin_code);
        let binding = snapshot
            .bindings
            .values()
            .find(|b| b.handle.identity().subject().contribution_id().as_str() == id)?;
        let owner = &binding.installation;
        if owner.id != service.installation_id
            || owner.scope_id != domain::SYSTEM_SCOPE_ID
            || owner.organization != service.publisher_namespace
            || owner.provider_code != service.plugin_code
            || owner.plugin_version != service.plugin_version
            || owner.verification_status != domain::PluginVerificationStatus::Valid
            || owner.signature_status != domain::ExtensionSignatureStatus::Verified
        {
            return None;
        }
        let store = Arc::new(state.store.clone());
        Some(Self {
            store: ManagedPluginDataService::new(store.clone(), store),
            binding: PluginDataBinding {
                managed_subject: Some(binding.handle.identity().subject().clone()),
                record_permissions: None,
                publisher_namespace: owner.organization.clone(),
                plugin_code: owner.provider_code.clone(),
                plugin_version: owner.plugin_version.clone(),
                storage_binding: "main".into(),
                workspace_id: domain::SYSTEM_SCOPE_ID.to_string(),
                actor_id: None,
                provider_instance_id: owner.id.to_string(),
                permissions: [PluginDataPermission::Read, PluginDataPermission::Write].into(),
                deadline_unix_ms: 0,
            },
        })
    }
    async fn execute(&mut self, operations: Vec<Op>) -> Result<Vec<ResultRow>, String> {
        self.binding.deadline_unix_ms =
            (OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000) as i64 + 2000;
        self.store
            .execute(
                &self.binding,
                &PluginDataRequest {
                    idempotency_key: None,
                    operations,
                },
            )
            .await
            .map(|r| r.results)
            .map_err(|e| e.code)
    }
    async fn load(&mut self) -> Result<Option<Policy>, String> {
        let mut rows = self
            .execute(vec![Op::FindOne {
                target: target(CONFIG),
                fields: vec!["definition".into()],
                filters: vec![filter(Cmp::Equal, "settings")],
            }])
            .await?;
        Ok(resolve_loaded_policy(rows.pop()))
    }
    async fn publish(
        &mut self,
        catalog: &ExternalEndpointCatalog,
        host: &ApiState,
    ) -> Result<(), String> {
        let mut keys = BTreeSet::new();
        for row in catalog.rows() {
            match &row.identity {
                ExternalEndpointIdentity::Http {
                    method,
                    route_template,
                    ..
                } => {
                    if super::capture::is_cleanup(method, route_template)
                        || !route_template.starts_with(&format!(
                            "/api/console/managed-services/{}",
                            self.binding.plugin_code
                        )) && route_template != "/api/mcp/{}"
                    {
                        keys.insert(format!("{method} {route_template}"));
                    }
                }
                ExternalEndpointIdentity::Mcp {
                    protocol_method, ..
                } => {
                    keys.insert(format!("MCP {protocol_method}"));
                }
            }
        }
        for t in ["mcp_list", "mcp_get", "mcp_call", "mcp_result"] {
            keys.insert(format!("MCP tools/call {t}"));
        }
        let instances = host
            .store
            .list_mcp_instances(host.bootstrap_workspace_id)
            .await
            .map_err(|_| "instance_catalog")?;
        for instance in instances {
            keys.insert(format!("MCP /api/mcp/{}", instance.instance_id));
        }
        let tools = host
            .store
            .list_mcp_tools(host.bootstrap_workspace_id)
            .await
            .map_err(|_| "tool_catalog")?;
        for tool in tools {
            if capture::safe_tool(&tool.tool_id) {
                keys.insert(format!("MCP tools/call {}", tool.tool_id));
            }
        }
        let mut operations = vec![Op::Delete {
            target: target(CONFIG),
            filters: vec![
                filter(Cmp::GreaterThanOrEqual, "targets:"),
                filter(Cmp::LessThan, "targets;"),
            ],
        }];
        for (i, chunk) in keys.into_iter().collect::<Vec<_>>().chunks(512).enumerate() {
            operations.push(Op::Insert {
                target: target(CONFIG),
                values: BTreeMap::from([
                    ("config_key".into(), Data::String(format!("targets:{i:05}"))),
                    ("definition".into(), Data::Json(serde_json::json!(chunk))),
                ]),
            });
        }
        self.execute(operations).await.map(|_| ())
    }
}
fn insert(record: Value) -> Option<Op> {
    let Value::Object(record) = record else {
        return None;
    };
    let mut values = BTreeMap::new();
    for (key, v) in record {
        if v.is_null() {
            continue;
        }
        let value = match key.as_str() {
            "requested_at" => Data::Datetime(v.as_str()?.into()),
            "duration_ms" | "status_code" => Data::Number(v.as_u64()?.to_string()),
            "request_payload" | "response_payload" | "capture_metadata" => Data::Json(v),
            _ => Data::String(v.as_str()?.into()),
        };
        value.validate().ok()?;
        values.insert(key, value);
    }
    Some(Op::Insert {
        target: target(LOGS),
        values,
    })
}

pub(super) async fn run(
    state: Weak<ApiState>,
    service: ManagedServiceRegistration,
    catalog: Arc<ExternalEndpointCatalog>,
    shared: Arc<Shared>,
    mut recv: mpsc::Receiver<(Arc<Policy>, Value)>,
) {
    let sources = service
        .data_models
        .iter()
        .flat_map(|m| &m.owned_collections)
        .any(|c| {
            c.collection_code == LOGS && c.fields.iter().any(|f| f.field_code == "source_type")
        });
    let mut refresh = interval(Duration::from_secs(2));
    refresh.set_missed_tick_behavior(MissedTickBehavior::Skip);
    let mut published = false;
    let mut destination = None;
    let mut batch = Vec::with_capacity(BATCH);
    let mut warned = false;
    loop {
        tokio::select! {
            biased;
            _ = refresh.tick() => {
                let lost = shared.lost.swap(0, Ordering::Relaxed);
                if lost > 0 {
                    tracing::warn!(lost, "request observation events dropped");
                }
                let Some(host) = state.upgrade() else { break };
                if destination.is_none() {
                    destination = Destination::open(&host, &service).await;
                }
                let Some(dest) = destination.as_mut() else {
                    if !warned {
                        tracing::warn!("request observation needs a verified active system service");
                        warned = true;
                    }
                    continue;
                };
                match dest.load().await {
                    Ok(policy) => {
                        shared.replace(policy);
                        warned = false;
                    }
                    Err(code) => {
                        shared.replace(None);
                        if !warned {
                            tracing::warn!(%code, "request observation disabled");
                            warned = true;
                        }
                        continue;
                    }
                }
                // Publish the picker once per router generation, never in the request path.
                if !published {
                    match tokio::time::timeout(Duration::from_secs(2), dest.publish(&catalog,&host)).await {
                        Ok(Ok(())) => published = true,
                        Ok(Err(code)) => tracing::warn!(%code, "cannot publish observation catalog"),
                        Err(_) => tracing::warn!("observation catalog timed out"),
                    }
                }
            }
            n = recv.recv_many(&mut batch, BATCH) => {
                if n == 0 { break; }
                let current = shared.current.read().ok().and_then(|p| p.clone());
                let ids:BTreeSet<_>=batch.iter().filter_map(|(_,r)|uuid::Uuid::parse_str(r["source_id"].as_str()?).ok()).collect();
                let mut names=BTreeMap::new();
                if sources && !ids.is_empty() {
                    if let Some(host)=state.upgrade() {
                        let ids:Vec<_>=ids.into_iter().collect();
                        if let Ok(Ok(rows))=tokio::time::timeout(Duration::from_secs(1),host.store.request_source_names(&ids)).await {
                            names.extend(rows.into_iter().map(|(id,name)|(id.to_string(),name)));
                        }
                    }
                }
                // Never write an in-flight debug payload under a more restrictive policy.
                let operations: Vec<_> = batch.drain(..).filter_map(|(policy, mut record)| {
                    if !Arc::ptr_eq(&policy, current.as_ref()?) { return None; }
                    if !sources {
                        // Older installations do not yet declare the optional columns.
                        for key in ["source_id","source_name","source_type","source_run_id"] {record.as_object_mut()?.remove(key);}
                    } else if let Some(name)=record["source_id"].as_str().and_then(|id|names.get(id)) {
                        record["source_name"]=Value::String(name.clone());
                    }
                    insert(record)
                }).collect();
                shared.lost.fetch_add((n - operations.len()) as u64, Ordering::Relaxed);
                let count = operations.len();
                if count == 0 { continue; }
                if let Some(dest) = destination.as_mut() {
                    if let Err(code) = dest.execute(operations).await {
                        shared.lost.fetch_add(count as u64, Ordering::Relaxed);
                        tracing::warn!(%code, "request observation batch failed");
                        shared.replace(None);
                    }
                }
            }
        }
    }
    shared.replace(None);
}

pub(super) fn resolve_loaded_policy(row: Option<ResultRow>) -> Option<Policy> {
    match row {
        Some(ResultRow::OptionalRow { row: Some(mut row) }) => {
            match row.values.remove("definition") {
                Some(Data::Json(v)) => Policy::compile(v),
                _ => None,
            }
        }
        Some(ResultRow::OptionalRow { row: None }) => Policy::compile(serde_json::json!({
            "enabled": true,
            "debug": false,
            "request_type": "all",
            "filter_mode": "all",
            "allowlist": [],
            "denylist": []
        })),
        _ => None,
    }
}
