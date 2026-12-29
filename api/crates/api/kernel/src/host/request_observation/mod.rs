//! A generation-local, read-only request observer. No database or plugin callbacks on ingress.
#[cfg(test)]
mod _tests;
mod capture;
mod mcp;
mod queue;
mod service;
mod sink;
pub use service::TapService;
mod metadata;
mod predicate;
use crate::{app_state::ApiState, external_endpoint_catalog::ExternalEndpointIdentity};
use extension_contracts::protocol_tap::ProtocolTapSubscription;
pub use metadata::SensitivePayload;
use predicate::CompiledTapPredicate;

pub use mcp::{fail_mcp, identify_mcp, ModelCall};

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
#[derive(PartialEq, Eq)]
struct Policy {
    source_types: HashSet<String>,
    source_ids: HashSet<String>,
    exclude_self: bool,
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
    fn accepts_type(&self, is_mcp: bool) -> bool {
        self.protocols.contains(&if is_mcp {
            TapProtocol::Mcp
        } else {
            TapProtocol::Http
        })
    }
    fn matches_mcp(&self, path: &str, key: &str) -> bool {
        self.mode == Mode::All
            || (self.mode == Mode::Allowlist)
                == (self.keys.contains(key)
                    || (key.starts_with("MCP tools/call ") && self.keys.contains("MCP tools/call"))
                    || self.keys.contains(&format!("MCP {path}")))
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
    current: RwLock<Arc<CompiledTapPredicate>>,
    refresh: tokio::sync::Mutex<()>,
    sensitive: HashSet<String>,
    targets: std::collections::HashMap<String, uuid::Uuid>,
    lost: AtomicU64,
    listener_guard: std::sync::OnceLock<AbortOnDrop>,
}
impl Shared {
    fn publish(&self, next: CompiledTapPredicate) {
        let mut slot = self.current.write().unwrap_or_else(|p| p.into_inner());
        if **slot != next {
            *slot = Arc::new(next);
            self.enabled
                .store(!slot.subscribers.is_empty(), Ordering::Release);
        }
    }
}
struct AbortOnDrop(tokio::task::JoinHandle<()>);
impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(Clone)]
pub struct Observer {
    shared: Arc<Shared>,
    send: queue::Sender,
}
impl Observer {
    fn policy(&self) -> Option<Arc<CompiledTapPredicate>> {
        if !self.shared.enabled.load(Ordering::Acquire) || self.send.is_closed() {
            return None;
        }
        Some(self.shared.current.try_read().ok()?.clone())
    }
    fn submit(&self, policy: &Arc<CompiledTapPredicate>, record: Value) {
        if !self
            .policy()
            .is_some_and(|active| Arc::ptr_eq(&active, policy))
        {
            self.shared.lost.fetch_add(1, Ordering::Relaxed);
            return;
        }
        if !self.send.try_send(policy, record) {
            self.shared.lost.fetch_add(1, Ordering::Relaxed);
        }
    }
}

/// The host chooses authorized sinks at composition time; an uploaded manifest cannot
/// grant itself access to traffic merely by declaring a collection or a hook.
pub fn attach(router: axum::Router, state: &Arc<ApiState>) -> axum::Router {
    let Some(boot) = state.extension_boot_snapshot.as_ref() else {
        return router;
    };
    let Ok(runtime) = tokio::runtime::Handle::try_current() else {
        return router;
    };
    let services = state.console_surface_registry.managed_services();
    if !services.iter().any(|s| s.root_workspace_only) {
        return router;
    }
    let observer = boot.request_observer.get_or_init(|| {
        let targets = services
            .iter()
            .flat_map(|s| {
                s.declaration.operations.iter().map(move |op| {
                    (
                        canonical(&format!("{} {}", op.method, op.path)),
                        s.installation_id,
                    )
                })
            })
            .collect();
        let sensitive = services
            .iter()
            .flat_map(|s| s.declaration.operations.iter())
            .filter(|op| op.sensitive_payload)
            .map(|op| canonical(&format!("{} {}", op.method, op.path)))
            .collect();
        let shared = Arc::new(Shared {
            sensitive,
            targets,
            ..Default::default()
        });
        let (send, recv) = queue::channel(extension_contracts::MULTIPLEX_CALL_EVENT_BUDGET_BYTES);
        let weak = Arc::downgrade(state);
        state.infrastructure.protocol_tap.bind(weak.clone());
        runtime.spawn(sink::run(weak.clone(), shared.clone(), recv));
        let _ = shared.listener_guard.set(AbortOnDrop(
            runtime.spawn(service::listen(weak, Arc::downgrade(&shared))),
        ));
        Observer { shared, send }
    });
    router.layer(axum::middleware::from_fn_with_state(
        observer.clone(),
        capture::observe,
    ))
}

#[derive(Clone, Copy)]
struct Source(&'static str, Option<uuid::Uuid>, Option<uuid::Uuid>);
impl Source {
    fn write(self, row: &mut Value) {
        row["source_type"] = self.0.into();
        if let Some(app) = self.1 {
            let id = app.to_string();
            row["application_id"] = id.clone().into();
            row["source_id"] = id.into();
        }
        if let Some(run) = self.2 {
            row["flow_run_id"] = run.to_string().into();
        }
    }
}
pub fn identify_application(app: uuid::Uuid, run: Option<uuid::Uuid>) {
    mcp::identify_source(Source("application", Some(app), run));
}
tokio::task_local! { static WORKFLOW: std::cell::RefCell<Option<(Observer,Source)>>; }
/// Scope the validated delegation, not the entire workflow or its virtual MCP dispatches.
pub async fn observe_workflow<F: std::future::Future>(
    boot: Option<&crate::extension_bus::ExtensionBootSnapshot>,
    app: uuid::Uuid,
    run: uuid::Uuid,
    future: F,
) -> F::Output {
    let pair = boot
        .and_then(|b| b.request_observer.get())
        .map(|o| (o.clone(), Source("workflow", Some(app), Some(run))));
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
