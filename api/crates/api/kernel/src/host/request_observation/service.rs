use super::*;
use anyhow::{ensure, Context, Result};
use control_plane::ports::{McpManagementRepository, PluginContributionAuthorityRepository};
use domain::SYSTEM_SCOPE_ID as SYSTEM;
use extension_contracts::{protocol_tap::*, HostServiceError};
use std::{collections::BTreeSet, sync::Weak};
use uuid::Uuid;
async fn targets(host: &ApiState) -> Result<Vec<String>> {
    let catalog = host
        .extension_boot_snapshot
        .as_ref()
        .and_then(|b| b.external_endpoint_catalog())
        .context("tap catalog unavailable")?;
    let mut keys = BTreeSet::new();
    for row in catalog.rows() {
        match &row.identity {
            ExternalEndpointIdentity::Http {
                method,
                route_template,
                ..
            } => {
                if route_template != "/api/mcp/{}" {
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
        .await?;
    for instance in instances {
        keys.insert(format!("MCP /api/mcp/{}", instance.instance_id));
    }
    let tools = host
        .store
        .list_mcp_tools(host.bootstrap_workspace_id)
        .await?;
    for tool in tools {
        if capture::safe_tool(&tool.tool_id) {
            keys.insert(format!("MCP tools/call {}", tool.tool_id));
        }
    }
    Ok(keys.into_iter().collect())
}
#[derive(Default)]
pub struct TapService(RwLock<Weak<ApiState>>);
impl TapService {
    pub(super) fn bind(&self, state: Weak<ApiState>) {
        *self.0.write().expect("tap binding poisoned") = state;
    }
}
impl ProtocolTapPort for TapService {
    fn execute<'a>(
        &'a self,
        b: &'a ProtocolTapBinding,
        request: &'a ProtocolTapRequest,
    ) -> ProtocolTapFuture<'a> {
        Box::pin(async move {
            let host = self
                .0
                .read()
                .expect("tap binding poisoned")
                .upgrade()
                .ok_or_else(|| HostServiceError::new("protocol_tap_inactive"))?;
            let ms = i128::from(b.deadline_unix_ms)
                - time::OffsetDateTime::now_utc().unix_timestamp_nanos() / 1_000_000;
            let budget =
                u64::try_from(ms).map_err(|_| HostServiceError::new("protocol_tap_deadline"))?;
            tokio::time::timeout(Duration::from_millis(budget), execute(&host, b, request))
                .await
                .map_err(|_| HostServiceError::new("protocol_tap_deadline"))?
                .map_err(|error| {
                    tracing::warn!(%error,"tap subscription rejected");
                    HostServiceError::new("protocol_tap_subscription_failed")
                })
        })
    }
}
async fn execute(
    host: &ApiState,
    b: &ProtocolTapBinding,
    request: &ProtocolTapRequest,
) -> Result<ProtocolTapResponse> {
    let id = Uuid::parse_str(b.subject.installation_id().as_str())?;
    ensure!(
        b.subject.workspace_id().as_str() == SYSTEM.to_string()
            && host
                .console_surface_registry
                .managed_services()
                .iter()
                .any(|s| s.root_workspace_only && s.installation_id == id),
        "not a system service"
    );
    let lease = host
        .store
        .lock_managed_callback_authority(&b.subject)
        .await?;
    let owner = lease.installation(id).context("installation missing")?;
    ensure!(
        owner.organization == b.publisher_namespace
            && owner.provider_code == b.plugin_code
            && owner.plugin_version == b.plugin_version
            && owner.desired_state == domain::PluginDesiredState::ActiveRequested
            && owner.verification_status == domain::PluginVerificationStatus::Valid,
        "inactive tap owner"
    );
    let manifest: plugin_framework::ManagedManifest =
        serde_json::from_value(owner.metadata_json["managed"].clone())?;
    let contribution = manifest
        .module
        .contributions
        .iter()
        .find(|c| c.contribution_id == *b.subject.contribution_id())
        .context("unknown tap caller")?;
    let grants = control_plane::plugin_management::HostContributionGrantPolicy::root_composition()
        .effective_permissions(owner, SYSTEM, contribution, lease.snapshot())?;
    let allows = |permission: &str| grants.iter().any(|p| p.as_str() == permission);
    ensure!(allows(PROTOCOL_TAP_READ), "tap grant missing");
    let pool = host.store.pool();
    let revision = lease.snapshot().revision;
    let subscription = match request {
        ProtocolTapRequest::GetSubscription {} => {
            sqlx::query_scalar::<_, Value>(
                "select subscription from protocol_tap_subscriptions where installation_id=$1 and authority_revision=$2",
            ).bind(id).bind(revision).fetch_optional(pool).await?
              .map(serde_json::from_value).transpose()?
        }
        ProtocolTapRequest::SetSubscription { subscription } => {
            if let Some(s) = subscription {
                ensure!(!s.capture_payload || (b.can_capture_payload && allows(PROTOCOL_TAP_PAYLOAD)), "payload grant missing");
                ensure!(manifest.execution_bindings.iter().any(|b| b.handler == TELEMETRY_INGEST_BATCH), "no ingest operation");
                sqlx::query("insert into protocol_tap_subscriptions (installation_id,workspace_id,authority_revision,subscription)
                             values ($1,$2,$3,$4) on conflict(installation_id) do update set
                             authority_revision=excluded.authority_revision, subscription=excluded.subscription,
                             policy_epoch=nextval('protocol_tap_policy_epoch')")
                    .bind(id).bind(SYSTEM).bind(revision).bind(serde_json::to_value(s)?)
                    .execute(pool).await?;
            } else {
                sqlx::query("delete from protocol_tap_subscriptions where installation_id=$1")
                    .bind(id).execute(pool).await?;
            }
            subscription.clone()
        }
    };
    drop(lease);
    let targets = match request {
        ProtocolTapRequest::GetSubscription {} => targets(host).await?,
        ProtocolTapRequest::SetSubscription { .. } => {
            let observer = host
                .extension_boot_snapshot
                .as_ref()
                .and_then(|b| b.request_observer.get())
                .context("tap observer missing")?;
            refresh(host, &observer.shared).await?;
            Vec::new()
        }
    };
    Ok(ProtocolTapResponse {
        subscription,
        targets,
    })
}

pub(super) const CACHE: &str = "protocol_tap:policy_epoch";
async fn refresh(host: &ApiState, shared: &Shared) -> Result<()> {
    let _guard = shared.refresh.lock().await;
    let cache = host.infrastructure.ephemeral_kv_store();
    cache.delete(CACHE).await?;
    let mut next = CompiledTapPredicate::default();
    let rows = sqlx::query_as::<_, (Uuid, i64, Value)>(
        "select s.installation_id,s.policy_epoch,s.subscription from protocol_tap_subscriptions s
         join extension_installations i on i.id=s.installation_id
         where s.workspace_id=$1 and i.desired_state='active_requested'",
    )
    .bind(SYSTEM)
    .fetch_all(host.store.pool())
    .await?;
    for (id, epoch, value) in rows {
        if host
            .console_surface_registry
            .managed_services()
            .iter()
            .any(|s| s.root_workspace_only && s.installation_id == id)
        {
            next.epochs.insert(id, epoch.try_into()?);
            next.subscribers.insert(
                id,
                Policy::from(serde_json::from_value::<ProtocolTapSubscription>(value)?),
            );
        }
    }
    cache
        .set_json(
            CACHE,
            serde_json::to_value(&next.epochs)?,
            Some(time::Duration::minutes(5)),
        )
        .await?;
    shared.publish(next);
    Ok(())
}

async fn watch(state: &Weak<ApiState>, shared: &Weak<Shared>) -> Result<()> {
    let Some(options) = state
        .upgrade()
        .map(|h| (*h.store.pool().connect_options()).clone())
    else {
        return Ok(());
    };
    // Keep LISTEN on its own single-connection pool so it never starves a small request pool.
    let listener_pool = sqlx::postgres::PgPoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;
    let mut listener = sqlx::postgres::PgListener::connect_with(&listener_pool).await?;
    // LISTEN before loading the snapshot: a concurrent commit is either visible or queued.
    listener.listen("protocol_tap_policy").await?;
    loop {
        {
            let (Some(host), Some(shared)) = (state.upgrade(), shared.upgrade()) else {
                return Ok(());
            };
            refresh(&host, &shared).await?;
        }
        tokio::select! {
            event=listener.try_recv()=>{event?.context("tap notification stream lost")?;},
            _=tokio::time::sleep(Duration::from_secs(300))=>{}
        }
    }
}

pub(super) async fn listen(state: Weak<ApiState>, shared: Weak<Shared>) {
    while let Err(error) = watch(&state, &shared).await {
        let Some(active) = shared.upgrade() else {
            return;
        };
        active.publish(Default::default());
        tracing::warn!(%error,"tap policy disconnected");
        tokio::time::sleep(Duration::from_secs(5)).await;
    }
}
