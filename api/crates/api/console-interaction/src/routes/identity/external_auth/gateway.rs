use super::*;
use axum::{body::Bytes, extract::Path, http::StatusCode};
use base64::{engine::general_purpose::STANDARD, Engine};
use extension_contracts::{AuthenticationCookie, AUTHENTICATION_PLUGIN_COOKIE_PREFIX as PREFIX};

pub(super) fn location(value: String) -> Result<String, ApiError> {
    if header::HeaderValue::from_str(&value).is_err()
        || value.chars().any(char::is_control)
        || value.contains('\\')
        || value.trim() != value
    {
        return Err(transaction::denied());
    }
    if value.starts_with('/') && !value.starts_with("//") {
        return Ok(value);
    }
    let url = url::Url::parse(&value).map_err(|_| transaction::denied())?;
    if !url.username().is_empty()
        || url.password().is_some()
        || !(value.starts_with("https://") && url.host().is_some()
            || value.starts_with("http://")
                && matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]")))
    {
        return Err(transaction::denied());
    }
    Ok(value)
}
pub(super) fn cookies(
    id: Uuid,
    secure: bool,
    values: Vec<AuthenticationCookie>,
) -> Result<CookieJar, ApiError> {
    let mut jar = CookieJar::new();
    for value in values {
        if !value.name.starts_with(PREFIX)
            || header::HeaderName::from_bytes(value.name.as_bytes()).is_err()
            || !value
                .value
                .bytes()
                .all(|b| matches!(b,0x21|0x23..=0x2b|0x2d..=0x3a|0x3c..=0x5b|0x5d..=0x7e))
        {
            return Err(transaction::denied());
        }
        let removal = value.max_age_seconds == Some(0) || value.value.is_empty();
        let mut c = Cookie::build((value.name, value.value))
            .http_only(true)
            .same_site(SameSite::Lax)
            .secure(secure || value.secure)
            .path(format!("/api/public/auth/entries/{id}"))
            .build();
        if removal {
            c.make_removal();
        } else if let Some(age) = value.max_age_seconds {
            c.set_max_age(time::Duration::seconds(age));
        }
        jar = jar.add(c);
    }
    Ok(jar)
}
pub(super) fn plugin_cookies(headers: &HeaderMap) -> BTreeMap<String, String> {
    CookieJar::from_headers(headers)
        .iter()
        .filter(|c| c.name().starts_with(PREFIX))
        .map(|c| (c.name().to_owned(), c.value().to_owned()))
        .collect()
}
async fn forward(
    state: Arc<ApiState>,
    path: EntryPath,
    request: axum::extract::Request,
    binding: &str,
    method: &str,
) -> Response {
    use axum::extract::FromRequest;
    let result = async {
        let Path((id, action)) = path.map_err(|_| transaction::denied())?;
        let raw = request.uri().query().map(str::to_owned);
        let headers = request.headers().clone();
        let body = Bytes::from_request(request, &state)
            .await
            .map_err(|_| transaction::denied())?;
        let action = action.trim_start_matches('/');
        if action.is_empty() || action.contains("..") {
            return Err(transaction::denied());
        }
        let request = AuthenticationRequest {
            login_entry_id: id.to_string(),
            method: method.into(),
            action: action.into(),
            query: unique_query(raw.as_deref())?,
            cookies: plugin_cookies(&headers),
            content_type: headers
                .get(header::CONTENT_TYPE)
                .map(|v| v.to_str().map(str::to_owned))
                .transpose()
                .map_err(|_| transaction::denied())?,
            body_base64: (!body.is_empty()).then(|| STANDARD.encode(body)),
        };
        let out = interface::invoke_public(
            &state,
            binding,
            PublicInput {
                state: state.clone(),
                id,
                headers,
                request,
            },
        )
        .await?;
        let (set_cookies, response) = match out.response {
            AuthenticationResponse::Redirect {
                location: target,
                set_cookies,
            } => (
                set_cookies,
                Redirect::to(&location(target)?).into_response(),
            ),
            AuthenticationResponse::Json {
                status,
                body,
                set_cookies,
            } => (
                set_cookies,
                (
                    StatusCode::from_u16(status).map_err(|_| transaction::denied())?,
                    Json(body),
                )
                    .into_response(),
            ),
        };
        let mut jar = cookies(id, state.cookie_secure, set_cookies)?;
        if let Some(session) = out.session {
            jar = jar.add(
                Cookie::build((state.cookie_name.clone(), session.session_id))
                    .http_only(true)
                    .same_site(SameSite::Lax)
                    .secure(state.cookie_secure)
                    .path("/")
                    .build(),
            );
        }
        Ok((jar, response).into_response())
    }
    .await;
    let mut response = result.unwrap_or_else(|error| {
        if method == "GET" {
            Redirect::to(failure_redirect(&error)).into_response()
        } else {
            error.into_response()
        }
    });
    no_store(&mut response);
    response
}
type EntryPath = Result<Path<(Uuid, String)>, axum::extract::rejection::PathRejection>;
#[utoipa::path(get,path="/api/public/auth/entries/{login_entry_id}/{action}", operation_id="public.auth.entries.get", params(("login_entry_id"=Uuid,Path),("action"=String,Path)), responses((status=303),(status=200)))]
pub async fn entry_get(
    State(state): State<Arc<ApiState>>,
    path: EntryPath,
    request: axum::extract::Request,
) -> Response {
    forward(state, path, request, interface::GET_BINDING, "GET").await
}
#[utoipa::path(post,path="/api/public/auth/entries/{login_entry_id}/{action}", operation_id="public.auth.entries.post", params(("login_entry_id"=Uuid,Path),("action"=String,Path)), responses((status=303),(status=200)))]
pub async fn entry_post(
    State(state): State<Arc<ApiState>>,
    path: EntryPath,
    request: axum::extract::Request,
) -> Response {
    forward(state, path, request, interface::POST_BINDING, "POST").await
}

#[cfg(test)]
#[path = "_tests/gateway.rs"]
mod tests;
