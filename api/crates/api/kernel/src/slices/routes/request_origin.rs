//! Request-local links only. OAuth issuer validation is intentionally stricter.
use axum::http::uri::Authority;
use url::Url;

pub fn explicit_origin(value: &str) -> Option<Url> {
    let (scheme, host) = value.split_once("://")?;
    let host = host.strip_suffix('/').unwrap_or(host);
    if !matches!(scheme, "http" | "https") || host.contains([',', '@']) {
        return None;
    }
    host.parse::<Authority>().ok()?;
    let url = Url::parse(value).ok()?;
    (url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none())
    .then_some(url)
}

#[cfg(test)]
#[path = "_tests/request_origin.rs"]
mod tests;
