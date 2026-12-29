use super::{header, Body, HeaderMap, HttpBody, Value, LIMIT};
use regex::Regex;
use serde_json::json;
use std::sync::LazyLock;

const MASK: &str = "[REDACTED]";

#[derive(Clone, Copy, Debug)]
pub(super) enum Format {
    Json,
    Form,
    Text,
}

impl Format {
    pub(super) fn select(headers: &HeaderMap, body: &Body) -> Result<Self, &'static str> {
        if headers.contains_key(header::CONTENT_ENCODING) || body.is_end_stream() {
            return Err("skipped");
        }
        if body.size_hint().lower() > LIMIT as u64 {
            return Err("too_large");
        }
        let mime = headers
            .get(header::CONTENT_TYPE)
            .and_then(|v| v.to_str().ok())
            .and_then(|v| v.split(';').next())
            .unwrap_or_default()
            .trim()
            .to_ascii_lowercase();
        match mime.as_str() {
            "application/x-www-form-urlencoded" => Ok(Self::Form),
            "text/plain" => Ok(Self::Text),
            "application/json" => Ok(Self::Json),
            _ if mime.ends_with("+json") => Ok(Self::Json),
            _ => Err("skipped"),
        }
    }

    pub(super) fn decode(self, bytes: &[u8]) -> Result<Value, &'static str> {
        if bytes.len() > LIMIT {
            return Err("too_large");
        }
        let mut value = match self {
            Self::Json => serde_json::from_slice(bytes).map_err(|_| "invalid_json")?,
            Self::Text => Value::String(
                std::str::from_utf8(bytes)
                    .map_err(|_| "invalid_text")?
                    .to_owned(),
            ),
            Self::Form => {
                let mut fields = json!({});
                for (name, value) in form_urlencoded::parse(bytes) {
                    let field = &mut fields[name.as_ref()];
                    let value = Value::String(value.into_owned());
                    match field {
                        Value::Null => *field = value,
                        Value::Array(values) => values.push(value),
                        _ => *field = Value::Array(vec![field.take(), value]),
                    }
                }
                fields
            }
        };
        redact(&mut value);
        Ok(value)
    }
}

pub(super) fn sensitive_key(name: &str) -> bool {
    let normalized: String = name
        .bytes()
        .filter(u8::is_ascii_alphanumeric)
        .map(|b| b.to_ascii_lowercase() as char)
        .collect();
    [
        "password",
        "passwd",
        "pwd",
        "secret",
        "token",
        "auth",
        "cookie",
        "credential",
        "key",
        "signature",
        "session",
        "otp",
        "header",
        "bearer",
        "csrf",
        "nonce",
        "passphrase",
        "privatepem",
        "verificationcode",
        "securitycode",
        "accesscode",
        "connectionstring",
    ]
    .iter()
    .any(|part| normalized.contains(*part))
        || matches!(
            normalized.as_str(),
            "code" | "sig" | "pin" | "jwt" | "dsn" | "sas"
        )
}

// Treat serialized JSON, embedded credentials and signed URLs as opaque. Do not
// recursively decode arbitrary strings or keep a prefix of a sensitive value.
pub(super) fn sensitive_text(text: &str) -> bool {
    static PATTERN: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r#"(?ix)
        [\{\[] | -----BEGIN | \b(?:bearer|basic)\s+\S+ | ://[^/\s]+@ |
        \b(?:sk-|gh[pousr]_|github_pat_|AKIA|eyJ)[\w.-]+ | \b[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,}\.[A-Za-z0-9_-]{8,} |
        (?:token|secret|pass(?:word|wd|phrase)?|pwd|authorization|cookie|credential|key|signature|session|otp|csrf|nonce|jwt|pin|\bsig|\bcode)[\w.-]*["'\s]*[:=] |
        /(?:signed|tokens?|secrets?|reset|invite|access-links?)/
    "#).expect("static credential pattern")
    });
    PATTERN.is_match(text)
        || (text.contains('%')
            && form_urlencoded::parse(text.as_bytes())
                .any(|(k, v)| PATTERN.is_match(&k) || PATTERN.is_match(&v) || sensitive_key(&k)))
}

pub(super) fn redact(value: &mut Value) {
    match value {
        Value::Object(fields) => {
            fields.retain(|key, _| !sensitive_text(key));
            let sensitive_pair = ["name", "key", "field"].iter().any(|key| {
                fields
                    .get(*key)
                    .and_then(Value::as_str)
                    .is_some_and(sensitive_key)
            });
            for (name, field) in fields {
                if sensitive_key(name) || (sensitive_pair && name.eq_ignore_ascii_case("value")) {
                    *field = json!(MASK);
                } else {
                    redact(field);
                }
            }
        }
        Value::Array(items) => items.iter_mut().for_each(redact),
        Value::String(text) if sensitive_text(text) => *value = json!(MASK),
        _ => {}
    }
}
