//! A generation-local, read-only request observer. No database or plugin callbacks on ingress.
#[cfg(test)]
mod _tests;
mod capture;
mod mcp;
mod queue;
mod sink;
use crate::{app_state::ApiState, external_endpoint_catalog::ExternalEndpointIdentity};

pub use mcp::{fail_mcp, identify_mcp, ModelCall};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, RwLock,
    },
    time::Duration,
};

use extension_contracts::protocol_tap::{TapMode as Mode, TapProtocol};
#[derive(Default, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum RequestType {
    #[default]
    All,
    Http,
    Mcp,
}

#[derive(Deserialize)]
struct Configuration {
    #[serde(default)]
    source_types: HashSet<String>,
    #[serde(default)]
    source_ids: HashSet<String>,
    #[serde(default)]
    request_type: RequestType,
    enabled: bool,
    debug: bool,
    filter_mode: Mode,
    allowlist: Vec<String>,
    denylist: Vec<String>,
}
#[derive(PartialEq, Eq)]
struct Policy {
    source_types: HashSet<String>,
    source_ids: HashSet<String>,
    protocols: std::collections::BTreeSet<TapProtocol>,
    debug: bool,
    mode: Mode,
    keys: HashSet<String>,
}
fn canonical(key: &str) -> String {
    if let Some((method, path)) = key.split_once(' ') {
        if method != "MCP" {
            // The catalog still uses *slug; Axum exposes {*slug} on the actual request.
            let wildcard;
            let path = if let Some((prefix, _)) = path.rsplit_once("/*") {
                wildcard = format!("{prefix}/{{}}");
                &wildcard
            } else {
                path
            };
            if let ExternalEndpointIdentity::Http {
                method,
                route_template,
                ..
            } = ExternalEndpointIdentity::http(method, path)
            {
                return format!("{method} {route_template}");
            }
        }
    }
    key.to_owned()
}
impl Policy {
    fn compile(value: Value) -> Option<Self> {
        let c: Configuration = serde_json::from_value(value).ok()?;
        if !c.enabled
            || c.source_types
                .iter()
                .any(|s| !matches!(s.as_str(), "application" | "workflow" | "model" | "unknown"))
        {
            return None;
        }
        let list = match c.filter_mode {
            Mode::All => vec![],
            Mode::Allowlist => c.allowlist,
            Mode::Denylist => c.denylist,
        };
        Some(Self {
            source_types: c.source_types,
            source_ids: c.source_ids,
            protocols: match c.request_type {
                RequestType::All => [TapProtocol::Http, TapProtocol::Mcp].into(),
                RequestType::Http => [TapProtocol::Http].into(),
                RequestType::Mcp => [TapProtocol::Mcp].into(),
            },
            debug: c.debug,
            mode: c.filter_mode,
            keys: list.iter().map(|s| canonical(s)).collect(),
        })
    }
    fn accepts_type(&self, is_mcp: bool) -> bool {
        self.protocols.contains(&if is_mcp {
            TapProtocol::Mcp
        } else {
            TapProtocol::Http
        })
    }
    fn matches_mcp(&self, path: &str, key: &str) -> bool {
        let parent = self.keys.contains(&format!("MCP {path}"));
        if parent {
            self.mode != Mode::Denylist
        } else {
            self.matches(key)
        }
    }
    fn matches(&self, key: &str) -> bool {
        if self.mode == Mode::All {
            return true;
        }
        let normalized = canonical(key);
        let found = self.keys.contains(&normalized)
            || normalized.split_once(' ').is_some_and(|(method, path)| {
                method != "MCP" && self.keys.contains(&format!("ANY {path}"))
            })
            || (key.starts_with("MCP tools/call ") && self.keys.contains("MCP tools/call"));
        (self.mode == Mode::Allowlist) == found
    }
}

#[derive(Default)]
struct Shared {
    enabled: AtomicBool,
    current: RwLock<Option<Arc<Policy>>>,
    lost: AtomicU64,
}
impl Shared {
    fn replace(&self, next: Option<Policy>) {
        let mut slot = self.current.write().unwrap_or_else(|p| p.into_inner());
        if slot.as_deref() != next.as_ref() {
            *slot = next.map(Arc::new);
            self.enabled.store(slot.is_some(), Ordering::Release);
        }
    }
}
#[derive(Clone)]
pub struct Observer {
    shared: Arc<Shared>,
    send: queue::Sender,
}
impl Observer {
    fn policy(&self) -> Option<Arc<Policy>> {
        if !self.shared.enabled.load(Ordering::Acquire) || self.send.is_closed() {
            return None;
        }
        self.shared.current.try_read().ok()?.clone()
    }
    fn submit(&self, policy: &Arc<Policy>, record: Value) {
        if !self
            .policy()
            .is_some_and(|active| Arc::ptr_eq(&active, policy))
        {
            return;
        }
        if !self.send.try_send(policy, record) {
            self.shared.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The host chooses authorized sinks at composition time; an uploaded manifest cannot
/// grant itself access to traffic merely by declaring a collection or a hook.
pub fn attach(
    router: axum::Router,
    state: &Arc<ApiState>,
    publisher: &str,
    code: &str,
) -> axum::Router {
    let Some(boot) = state.extension_boot_snapshot.as_ref() else {
        return router;
    };
    let Some(service) = state
        .console_surface_registry
        .managed_services()
        .iter()
        .find(|s| {
            s.publisher_namespace == publisher && s.plugin_code == code && s.root_workspace_only
        })
    else {
        return router;
    };
    let Some(catalog) = boot.external_endpoint_catalog() else {
        return router;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return router;
    };
    let observer = boot.request_observer.get_or_init(|| {
        let (send, recv) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
        let shared = Arc::new(Shared::default());
        let state = Arc::downgrade(state);
        let catalog = catalog.clone();
        let service = service.clone();
        let worker = shared.clone();
        runtime.spawn(async move {
            sink::run(state, service, catalog, worker, recv).await;
        });
        Observer { shared, send }
    });
    router.layer(axum::middleware::from_fn_with_state(
        observer.clone(),
        capture::observe,
    ))
}

#[derive(Clone, Copy)]
struct Source {
    kind: &'static str,
    app: Option<uuid::Uuid>,
    run: Option<uuid::Uuid>,
}
impl Source {
    fn matches(self, policy: &Policy) -> bool {
        (policy.source_types.is_empty() || policy.source_types.contains(self.kind))
            && (policy.source_ids.is_empty()
                || self
                    .app
                    .is_some_and(|id| policy.source_ids.contains(&id.to_string())))
    }
    fn write(self, record: &mut Value) {
        record["source_type"] = self.kind.into();
        if let Some(id) = self.app {
            record["source_id"] = id.to_string().into();
        }
        if let Some(id) = self.run {
            record["source_run_id"] = id.to_string().into();
        }
    }
}
tokio::task_local! {

    static WORKFLOW: std::cell::RefCell<Option<(Observer,Source)>>;
}
/// Only called after the public gateway has resolved a trusted application.
pub fn identify_application(app: uuid::Uuid, run: Option<uuid::Uuid>) {
    mcp::identify_application(Source {
        kind: "application",
        app: Some(app),
        run,
    });
}
/// Scope the validated delegation, not the entire workflow or its virtual MCP dispatches.
pub async fn observe_workflow<F: std::future::Future>(
    boot: Option<&crate::extension_bus::ExtensionBootSnapshot>,
    app: uuid::Uuid,
    run: uuid::Uuid,
    future: F,
) -> F::Output {
    let pair = boot.and_then(|b| b.request_observer.get()).map(|observer| {
        (
            observer.clone(),
            Source {
                kind: "workflow",
                app: Some(app),
                run: Some(run),
            },
        )
    });
    WORKFLOW.scope(std::cell::RefCell::new(pair), future).await
}
pub fn workflow_router(router: axum::Router) -> axum::Router {
    router.layer(axum::middleware::from_fn(workflow_entry))
}
async fn workflow_entry(
    mut req: axum::extract::Request,
    next: axum::middleware::Next,
) -> axum::response::Response {
    let Some((observer, source)) = WORKFLOW.try_with(|slot| slot.take()).ok().flatten() else {
        return next.run(req).await;
    };
    req.extensions_mut().insert(source);
    capture::observe(axum::extract::State(observer), req, next).await
}
