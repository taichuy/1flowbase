//! A generation-local, read-only request observer. No database or plugin callbacks on ingress.
#[cfg(test)]
mod _tests;
mod capture;
mod mcp;
mod sink;
use crate::{app_state::ApiState, external_endpoint_catalog::ExternalEndpointIdentity};
use mcp::scope_mcp;
pub use mcp::{fail_mcp, identify_mcp, ModelCall};
use serde::Deserialize;
use serde_json::Value;
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicU64, Ordering},
        Arc, RwLock,
    },
    time::Duration,
};
use tokio::sync::mpsc;

#[derive(Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
enum Mode {
    All,
    Allowlist,
    Denylist,
}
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
    request_type: RequestType,
    enabled: bool,
    debug: bool,
    filter_mode: Mode,
    allowlist: Vec<String>,
    denylist: Vec<String>,
}
#[derive(PartialEq, Eq)]
struct Policy {
    request_type: RequestType,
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
        if !c.enabled {
            return None;
        }
        let list = match c.filter_mode {
            Mode::All => vec![],
            Mode::Allowlist => c.allowlist,
            Mode::Denylist => c.denylist,
        };
        Some(Self {
            request_type: c.request_type,
            debug: c.debug,
            mode: c.filter_mode,
            keys: list.iter().map(|s| canonical(s)).collect(),
        })
    }
    fn accepts_type(&self, is_mcp: bool) -> bool {
        match self.request_type {
            RequestType::All => true,
            RequestType::Http => !is_mcp,
            RequestType::Mcp => is_mcp,
        }
    }
    fn matches_mcp(&self, path: &str, key: &str) -> bool {
        self.accepts(|| {
            self.keys.contains(key)
                || (key.starts_with("MCP tools/call ") && self.keys.contains("MCP tools/call"))
                || self.keys.contains(&format!("MCP {path}"))
        })
    }
    fn matches(&self, key: &str) -> bool {
        self.accepts(|| {
            let normalized = canonical(key);
            self.keys.contains(&normalized)
                || normalized.split_once(' ').is_some_and(|(method, path)| {
                    method != "MCP" && self.keys.contains(&format!("ANY {path}"))
                })
        })
    }
    fn accepts(&self, hit: impl FnOnce() -> bool) -> bool {
        self.mode == Mode::All || (self.mode == Mode::Allowlist) == hit()
    }
}

#[derive(Default)]
struct Shared {
    current: RwLock<Option<Arc<Policy>>>,
    lost: AtomicU64,
}
impl Shared {
    fn replace(&self, next: Option<Policy>) {
        let mut slot = self.current.write().unwrap_or_else(|p| p.into_inner());
        if slot.as_deref() != next.as_ref() {
            *slot = next.map(Arc::new)
        }
    }
}
#[derive(Clone)]
pub struct Observer {
    shared: Arc<Shared>,
    send: mpsc::Sender<(Arc<Policy>, Value)>,
}
impl Observer {
    fn policy(&self) -> Option<Arc<Policy>> {
        if self.send.is_closed() {
            return None;
        }
        self.shared.current.try_read().ok()?.clone()
    }
    fn submit(&self, policy: &Arc<Policy>, record: Value) {
        if self.send.try_send((policy.clone(), record)).is_err() {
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
        let (send, recv) = mpsc::channel(128);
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
