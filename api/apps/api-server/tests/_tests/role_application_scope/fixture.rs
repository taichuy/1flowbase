use std::sync::Arc;

use api_server::{
    app_state::ApiState,
    app_with_state_and_config,
    test_support::support::{
        create_member, create_role, get_json, login_and_capture_cookie, replace_member_roles,
        test_api_state_with_database_url, test_config,
    },
};
use axum::{
    body::{to_bytes, Body},
    http::{Method, Request, StatusCode},
    Router,
};
use control_plane::ports::CreateApplicationInput;
use serde_json::{json, Value};
use tower::ServiceExt;
use uuid::Uuid;

pub(super) struct Session {
    pub cookie: String,
    pub csrf: String,
}

impl Session {
    async fn login(app: &Router, account: &str, password: &str) -> Self {
        let (cookie, csrf) = login_and_capture_cookie(app, account, password).await;
        Self { cookie, csrf }
    }
}

pub(super) struct Fixture {
    pub state: Arc<ApiState>,
    pub app: Router,
    pub root: Session,
    pub root_id: Uuid,
    pub database_url: String,
}

impl Fixture {
    pub async fn new() -> Self {
        let (state, database_url) = test_api_state_with_database_url().await;
        let config = test_config();
        let app = app_with_state_and_config(state.clone(), &config);
        let root = Session::login(
            &app,
            &config.bootstrap_root_account,
            &config.bootstrap_root_password,
        )
        .await;
        let session = get_json(&app, "/api/console/session", &root.cookie).await;
        let root_id = serde_json::from_value(session["data"]["actor"]["id"].clone()).unwrap();
        Self {
            state,
            app,
            root,
            root_id,
            database_url,
        }
    }

    pub async fn role(&self, code: &str) {
        create_role(&self.app, &self.root.cookie, &self.root.csrf, code).await;
    }

    pub async fn member(&self, account: &str, role: &str) -> Session {
        let password = "scope-test-password";
        let id = create_member(
            &self.app,
            &self.root.cookie,
            &self.root.csrf,
            account,
            password,
        )
        .await;
        replace_member_roles(&self.app, &self.root.cookie, &self.root.csrf, &id, &[role]).await;
        Session::login(&self.app, account, password).await
    }

    pub async fn policy(&self, role: &str, group: &str, operations: Value) {
        let path = format!("/api/console/settings/roles/{role}/console-policy");
        let policy = json!({ "groups": [{
            "kind": "settings_feature", "group_id": group, "enabled": true,
            "strategy": "custom", "operations": operations
        }] });
        request(
            &self.app,
            Method::PUT,
            &path,
            Some(&self.root),
            Some(policy),
            StatusCode::NO_CONTENT,
        )
        .await;
    }

    pub async fn application(
        &self,
        workspace: Uuid,
        kind: domain::ApplicationType,
        name: &str,
    ) -> Uuid {
        self.state
            .store
            .create_application(&CreateApplicationInput {
                actor_user_id: self.root_id,
                workspace_id: workspace,
                application_type: kind,
                workflow_trigger_type: None,
                workflow_trigger_config: None,
                name: name.into(),
                description: format!("{name} description"),
                icon: None,
                icon_type: None,
                icon_background: None,
            })
            .await
            .unwrap()
            .id
    }
}

pub(super) fn scope_path(role: &str) -> String {
    format!("/api/console/settings/roles/{role}/application-scope")
}

pub(super) fn scope_body(kind: &str, mode: &str, ids: &[Uuid]) -> Value {
    json!({"rules":[{"kind":kind,"mode":mode, "application_ids":ids}]})
}

/// Exercise the composed router, including session, CSRF, binding and policy middleware.
/// Axum's malformed-JSON-field rejection is text, not the API's normal JSON error envelope.
pub(super) async fn request(
    app: &Router,
    method: Method,
    path: &str,
    login: Option<&Session>,
    body: Option<Value>,
    expected: StatusCode,
) -> Value {
    let mut builder = Request::builder().method(method.clone()).uri(path);
    if let Some(login) = login {
        builder = builder.header("cookie", &login.cookie);
        if method != Method::GET {
            builder = builder.header("x-csrf-token", &login.csrf);
        }
    }
    let body = match body {
        Some(value) => {
            builder = builder.header("content-type", "application/json");
            Body::from(value.to_string())
        }
        None => Body::empty(),
    };
    let response = app
        .clone()
        .oneshot(builder.body(body).unwrap())
        .await
        .unwrap();
    let status = response.status();
    let bytes = to_bytes(response.into_body(), 1024 * 1024).await.unwrap();
    assert_eq!(
        status,
        expected,
        "{method} {path}: {}",
        String::from_utf8_lossy(&bytes)
    );
    if bytes.is_empty() || status == StatusCode::UNPROCESSABLE_ENTITY {
        Value::Null
    } else {
        serde_json::from_slice(&bytes).unwrap()
    }
}

pub(super) async fn page(f: &Fixture, role: &str, kind: &str) -> Value {
    request(
        &f.app,
        Method::GET,
        &format!("{}/applications?kind={kind}", scope_path(role)),
        Some(&f.root),
        None,
        StatusCode::OK,
    )
    .await
}
