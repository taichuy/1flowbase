use super::*;
use crate::extension_bus::ExtensionBootSnapshot;
use serde_json::json;
use std::{cell::RefCell, future::Future, time::Instant};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

pub(super) struct McpIdentity {
    pub method: String,
    pub tool: Option<String>,
    pub failed: bool,
}
#[derive(Default)]
struct ActiveProtocolSpan {
    identity: RefCell<Option<McpIdentity>>,
    application: std::cell::Cell<Option<Source>>,
}
// Presence is the nonzero depth state. Nested console dispatch never pushes
// another frame; a cancelled future restores the parent scope automatically.
tokio::task_local! {static ACTIVE:ActiveProtocolSpan;}
pub(super) fn active() -> bool {
    ACTIVE.try_with(|_| ()).is_ok()
}
pub(super) fn identify_application(source: Source) {
    let _ = ACTIVE.try_with(|span| span.application.set(Some(source)));
}
pub(super) async fn scope_protocol<F: Future>(
    future: F,
) -> (F::Output, Option<McpIdentity>, Option<Source>) {
    ACTIVE
        .scope(Default::default(), async move {
            let output = future.await;
            ACTIVE.with(|span| (output, span.identity.take(), span.application.get()))
        })
        .await
}
fn tool_name<'a>(name: &'a str, arguments: &'a Value) -> &'a str {
    if name == "mcp_call" {
        arguments
            .get("tool_id")
            .and_then(Value::as_str)
            .filter(|s| !s.is_empty())
            .unwrap_or(name)
    } else {
        name
    }
}
/// Annotate an existing inbound request after protocol decoding, never emit a second event.
pub fn identify_mcp(method: &str, params: &Value) {
    let _ = ACTIVE.try_with(|span| {
        let tool = if method == "tools/call" {
            params
                .get("name")
                .and_then(Value::as_str)
                .map(|s| tool_name(s, &params["arguments"]))
                .filter(|s| s.len() <= 256)
                .map(str::to_owned)
        } else {
            None
        };
        span.identity.replace(Some(McpIdentity {
            method: if method.len() <= 128 {
                method
            } else {
                "<invalid>"
            }
            .into(),
            tool,
            failed: false,
        }));
    });
}
pub fn fail_mcp() {
    let _ = ACTIVE.try_with(|span| {
        if let Some(identity) = span.identity.borrow_mut().as_mut() {
            identity.failed = true;
        }
    });
}

/// The runtime invoker does not traverse the network router. Observe one logical
/// invocation here, not the downstream services or virtual HTTP dispatch.
pub struct ModelCall {
    observer: Observer,
    policy: Arc<Policy>,
    start: Instant,
    record: Value,
}
impl ModelCall {
    pub async fn scope<F: Future>(call: Option<&Self>, future: F) -> F::Output {
        if call.is_some() {
            ACTIVE.scope(Default::default(), future).await
        } else {
            future.await
        }
    }

    pub fn begin(
        boot: &ExtensionBootSnapshot,
        instance: &str,
        name: &str,
        arguments: &Value,
    ) -> Option<Self> {
        Self::begin_for_run(boot, instance, name, arguments, None)
    }
    pub fn begin_for_run(
        boot: &ExtensionBootSnapshot,
        instance: &str,
        name: &str,
        arguments: &Value,
        source: Option<(uuid::Uuid, uuid::Uuid)>,
    ) -> Option<Self> {
        let observer = boot.request_observer.get()?;
        Self::begin_observed(observer, instance, name, arguments, source)
    }

    pub(super) fn begin_observed(
        observer: &Observer,
        instance: &str,
        name: &str,
        arguments: &Value,
        source: Option<(uuid::Uuid, uuid::Uuid)>,
    ) -> Option<Self> {
        let source = Source {
            kind: "model",
            app: source.map(|s| s.0),
            run: source.map(|s| s.1),
        };
        let policy = observer
            .policy()
            .filter(|p| p.accepts_type(true) && source.matches(p))?;
        let tool = tool_name(name, arguments);
        let path = format!("/api/mcp/{instance}");
        let tool = if capture::safe_tool(tool) {
            tool
        } else {
            "<invalid>"
        };
        if !policy.matches_mcp(&path, &format!("MCP tools/call {tool}")) {
            return None;
        }
        let mut record = json!({
            "request_type":"mcp", "path":path, "route_template":"/api/mcp/{instance_id}",
            "mcp_method":"tools/call", "mcp_tool":tool,
            "capture_mode":if policy.debug {"debug"} else {"basic"},
            "requested_at":OffsetDateTime::now_utc().format(&Rfc3339).ok()?,
            "capture_metadata":{"origin":"model"}
        });
        source.write(&mut record);
        if policy.debug {
            sample(&mut record, "request", arguments);
        }
        Some(Self {
            observer: observer.clone(),
            policy,
            start: Instant::now(),
            record,
        })
    }
    pub fn finish(mut self, content: Option<&Value>, failed: bool) {
        if self.policy.debug {
            if let Some(content) = content {
                sample(&mut self.record, "response", content);
            }
        }
        self.record["outcome"] = json!(if failed { "error" } else { "success" });
    }
}
impl Drop for ModelCall {
    fn drop(&mut self) {
        if self.record.get("outcome").is_none() {
            self.record["outcome"] = json!("interrupted");
        }
        self.record["duration_ms"] = json!(self.start.elapsed().as_millis() as u64);
        self.observer.submit(&self.policy, self.record.take());
    }
}
fn sample(record: &mut Value, direction: &str, value: &Value) {
    let mut bytes = vec![0; capture::LIMIT];
    let mut writer = &mut bytes[..];
    if serde_json::to_writer(&mut writer, value).is_err() {
        record["capture_metadata"][direction] = json!("too_large");
        return;
    }
    let mut copy = value.clone();
    capture::redact(&mut copy);
    record[format!("{direction}_payload")] = copy;
    record["capture_metadata"][direction] = json!("captured");
}
