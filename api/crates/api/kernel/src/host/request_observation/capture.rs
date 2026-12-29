use std::{
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, OnceLock},
    task::{Context, Poll},
    time::Instant,
};

use axum::{
    body::{Body, Bytes},
    extract::{ConnectInfo, MatchedPath, OriginalUri, Request, State},
    http::{header, HeaderMap, Method, Uri},
    middleware::Next,
    response::Response,
};
use http_body::{Body as HttpBody, Frame, SizeHint};
use serde_json::{json, Value};
use time::{format_description::well_known::Rfc3339, OffsetDateTime};

#[cfg(test)]
mod _tests;

// Bound each direction independently. Never retain a partial JSON document as text.
pub(super) const LIMIT: usize = 64 * 1024;

pub(super) fn is_cleanup(method: &str, path: &str) -> bool {
    let Some(tail) = path.strip_prefix("/api/console/managed-services/request-logger/logs/") else {
        return false;
    };
    match method {
        "POST" => matches!(tail, "purge" | "delete"),
        "DELETE" => matches!(tail, "{}" | "{id}" | ":id") || uuid::Uuid::parse_str(tail).is_ok(),
        _ => false,
    }
}
fn is_self(path: &str) -> bool {
    let mut segments = path.split('/').peekable();
    while let Some(segment) = segments.next() {
        if segment.eq_ignore_ascii_case("managed-services") {
            if let Some(owner) = segments.peek() {
                if owner.eq_ignore_ascii_case("request-logger")
                    || (owner.contains('%')
                        && form_urlencoded::parse(owner.as_bytes())
                            .any(|(key, _)| key.eq_ignore_ascii_case("request-logger")))
                {
                    return true;
                }
            }
        }
    }
    false
}

fn is_mcp(path: &str) -> bool {
    path.strip_prefix("/api/mcp/")
        .is_some_and(|id| !id.is_empty() && !id.contains('/'))
}

pub(super) fn safe_tool(name: &str) -> bool {
    identifier(name) && !payload::sensitive_text(name)
}

fn identifier(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 256
        && name
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"._-/:".contains(&c))
}

fn sensitive_route(path: &str) -> bool {
    path.split('/').any(sensitive_path_part)
}

fn sensitive_path_part(part: &str) -> bool {
    let lower = part.to_ascii_lowercase();
    [
        "token",
        "secret",
        "password",
        "credential",
        "session",
        "cookie",
        "auth",
        "key",
        "signed",
        "signature",
        "invite",
        "access-link",
        "reset",
        "bearer",
        "ticket",
        "sign-in",
        "sign-up",
        "login",
        "logout",
        "passwd",
        "passphrase",
        "otp",
        "verification",
        "magic-link",
        "nonce",
    ]
    .iter()
    .any(|word| lower.contains(*word))
        || matches!(lower.as_str(), "sig" | "sign" | "code" | "jwt")
}

// Only reveal simple identifiers in known route slots. A single ambiguous slot,
// signed query or template mismatch hides the entire concrete path.
fn display_path<'a>(uri: &'a Uri, template: &'a str) -> &'a str {
    let path = uri.path();
    if path == template {
        return template;
    }
    let mut actual = path.split('/');
    for slot in template.split('/') {
        let Some(value) = actual.next() else {
            return template;
        };
        if sensitive_path_part(slot) || sensitive_path_part(value) {
            return template;
        }
        if slot == value {
            continue;
        }
        let Some(name) = slot
            .strip_prefix(':')
            .or_else(|| slot.strip_prefix('{')?.strip_suffix('}'))
        else {
            return template;
        };
        if name.starts_with('*')
            || !(name == "id"
                || name.ends_with("_id")
                || name.ends_with("_code")
                || matches!(
                    name,
                    "version"
                        | "bundle_version"
                        | "chunk_index"
                        | "operation"
                        | "pid"
                        | "page"
                        | "category"
                        | "group"
                        | "section"
                        | "sha"
                ))
            || !identifier(value)
            || payload::sensitive_text(value)
            || value.matches('.').count() >= 2
        {
            return template;
        }
    }
    if actual.next().is_some()
        || uri.query().is_some_and(|q| {
            form_urlencoded::parse(q.as_bytes()).any(|(key, _)| sensitive_path_part(&key))
        })
    {
        template
    } else {
        path
    }
}

pub async fn observe(
    State(observer): State<super::Observer>,
    mut req: Request,
    next: Next,
) -> Response {
    let Some(policy) = observer.policy() else {
        return next.run(req).await;
    };
    let uri = req
        .extensions()
        .get::<OriginalUri>()
        .map_or(req.uri(), |uri| &uri.0);
    let path = uri.path();
    let route = req
        .extensions()
        .get::<MatchedPath>()
        .map(MatchedPath::as_str);
    let cleanup = is_cleanup(req.method().as_str(), path);
    if !cleanup
        && (is_self(path)
            || (path != req.uri().path() && is_self(req.uri().path()))
            || route.is_some_and(is_self))
    {
        return next.run(req).await;
    }
    let mcp = req.method() == Method::POST && is_mcp(path);
    let trusted = req.extensions().get::<super::Source>().copied();
    if !policy.accepts_type(mcp) || trusted.is_some_and(|s| !s.matches(&policy)) {
        return next.run(req).await;
    }
    let mcp_path = mcp.then(|| path.to_owned());
    let template = route.unwrap_or(if mcp {
        "/api/mcp/{instance_id}"
    } else {
        "<unmatched>"
    });
    let method = req.method().as_str();
    let http_key = format!("{method} {template}");
    if !mcp && !policy.matches(&http_key) {
        return next.run(req).await;
    }
    let start = Instant::now();
    let Ok(requested_at) = OffsetDateTime::now_utc().format(&Rfc3339) else {
        return next.run(req).await;
    };
    let source_ip = req
        .extensions()
        .get::<ConnectInfo<SocketAddr>>()
        .map(|peer| peer.0.ip());
    let debug = policy.debug && !cleanup;
    let mut record = json!({
        "requested_at":requested_at, "request_type":if mcp {"mcp"} else {"http"}, "method":method,
        "path":if route.is_some() {display_path(uri,template)} else {template},"route_template":route,"source_ip":source_ip,
        "capture_mode":if debug {"debug"} else {"basic"},
        "capture_metadata":{},
    });
    let capture = debug && route.is_some() && !sensitive_route(template) && !sensitive_route(path);
    if capture {
        if let Some(query) = uri.query() {
            match Format::Form.decode(query.as_bytes()) {
                Ok(fields) => record["capture_metadata"]["query"] = fields,
                Err(reason) => record["capture_metadata"]["query_status"] = json!(reason),
            }
        }
    }
    let request_format = if capture {
        Format::select(req.headers(), req.body())
    } else {
        Err("excluded")
    };
    let request_sample = if let Ok(format) = request_format {
        let sample = Arc::new(OnceLock::new());
        let slot = sample.clone();
        let (parts, body) = req.into_parts();
        req = Request::from_parts(
            parts,
            tee(format, body, move |value| {
                let _ = slot.set(value);
            }),
        );
        Some(sample)
    } else {
        None
    };
    let (response, identity, source) = if mcp {
        let (response, identity) = super::scope_mcp(next.run(req)).await;
        (response, identity, trusted)
    } else {
        super::APPLICATION
            .scope(std::cell::Cell::new(None), async move {
                let response = next.run(req).await;
                (
                    response,
                    None,
                    trusted.or_else(|| super::APPLICATION.with(|s| s.get())),
                )
            })
            .await
    };
    let source = source.unwrap_or(super::Source {
        kind: "unknown",
        app: None,
        run: None,
    });
    if !source.matches(&policy) {
        return response;
    }
    source.write(&mut record);
    let mut failed = response.status().is_client_error() || response.status().is_server_error();
    if let Some(identity) = identity {
        let method = if identifier(&identity.method) && !payload::sensitive_text(&identity.method) {
            identity.method.as_str()
        } else {
            "<invalid>"
        };
        let tool = identity.tool.as_deref().filter(|name| safe_tool(name));
        let key = match tool {
            Some(name) => format!("MCP {method} {name}"),
            None => format!("MCP {method}"),
        };
        if !policy.matches_mcp(mcp_path.as_deref().unwrap_or_default(), &key) {
            return response;
        }
        failed |= identity.failed;
        record["mcp_method"] = json!(method);
        record["mcp_tool"] = json!(tool);
    } else if mcp && !policy.matches_mcp(mcp_path.as_deref().unwrap_or_default(), "MCP unknown") {
        return response;
    }
    record["status_code"] = json!(response.status().as_u16());
    record["outcome"] = json!(if failed { "error" } else { "success" });

    let response_format = if capture {
        Format::select(response.headers(), response.body())
    } else {
        Err("excluded")
    };
    let finish = move |sample: Option<Sample>| {
        if debug {
            if let Some(request) = request_sample.as_deref().and_then(OnceLock::get) {
                record["request_payload"] = json!(request.payload);
                record["capture_metadata"]["request"] = json!(request.reason);
            } else {
                record["capture_metadata"]["request"] = json!(if request_sample.is_some() {
                    "incomplete"
                } else {
                    request_format.err().unwrap_or("skipped")
                });
            }
            if let Some(sample) = sample {
                if sample.reason == "interrupted" {
                    record["outcome"] = json!("interrupted");
                }
                record["response_payload"] = sample.payload.unwrap_or(Value::Null);
                record["capture_metadata"]["response"] = json!(sample.reason);
            } else {
                record["capture_metadata"]["response"] =
                    json!(response_format.err().unwrap_or("skipped"));
            }
        }
        record["duration_ms"] = json!(start.elapsed().as_millis() as u64);
        observer.submit(&policy, record);
    };
    if let Ok(format) = response_format {
        response.map(|body| tee(format, body, move |sample| finish(Some(sample))))
    } else {
        finish(None);
        response
    }
}

mod payload;
use payload::Format;

pub(super) fn redact(value: &mut Value) {
    payload::redact(value);
}

struct Sample {
    payload: Option<Value>,
    reason: &'static str,
}

struct Tee<F: FnOnce(Sample)> {
    body: Body,
    format: Format,
    bytes: Option<Vec<u8>>,
    finish: Option<F>,
}

fn tee(format: Format, body: Body, finish: impl FnOnce(Sample) + Send + Unpin + 'static) -> Body {
    Body::new(Tee {
        format,
        body,
        bytes: Some(Vec::new()),
        finish: Some(finish),
    })
}

impl<F: FnOnce(Sample)> Tee<F> {
    fn complete(&mut self, interrupted: bool) {
        let Some(finish) = self.finish.take() else {
            return;
        };
        let mut payload = None;
        let reason = if interrupted {
            "interrupted"
        } else if let Some(bytes) = self.bytes.take() {
            match self.format.decode(&bytes) {
                Ok(value) => {
                    payload = Some(value);
                    "captured"
                }
                Err(reason) => reason,
            }
        } else {
            "too_large"
        };
        finish(Sample { payload, reason });
    }
}

impl<F: FnOnce(Sample)> Drop for Tee<F> {
    fn drop(&mut self) {
        self.complete(true);
    }
}

impl<F: FnOnce(Sample) + Unpin> HttpBody for Tee<F> {
    type Data = Bytes;
    type Error = axum::Error;
    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }
    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
    fn poll_frame(
        self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Self::Error>>> {
        let this = self.get_mut();
        let frame = std::task::ready!(Pin::new(&mut this.body).poll_frame(cx));
        match &frame {
            Some(Ok(frame)) => {
                if let (Some(data), Some(bytes)) = (frame.data_ref(), this.bytes.as_mut()) {
                    if data.len() <= LIMIT - bytes.len() {
                        bytes.extend_from_slice(data);
                    } else {
                        this.bytes = None;
                    }
                }
                if this.body.is_end_stream() {
                    this.complete(false);
                }
            }
            Some(Err(_)) => this.complete(true),
            None => this.complete(false),
        }
        Poll::Ready(frame)
    }
}
