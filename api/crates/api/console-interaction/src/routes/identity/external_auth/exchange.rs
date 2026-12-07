use super::*;
use crate::authentication_runtime::{
    fresh_authentication_store, AuthenticationProvider, AuthenticationRuntime,
};
use control_plane::auth::{
    AuthKernel, AuthenticationMethodsService, CompleteExternalLoginCommand, SessionIssuer,
};
use control_plane::ports::ExternalIdentityLifecycleRepository;
use extension_contracts::{
    AuthenticationExchangeBinding, AuthenticationExchangeError, AuthenticationExchangeFuture,
    AuthenticationExchangeOutcomeKind as Outcome, AuthenticationExchangePort,
    AuthenticationExchangeRequest, AuthenticationExchangeResponse,
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Mutex,
};

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub(super) struct Snapshot {
    login_entry_id: Uuid,
    connection_id: Uuid,
    entry_fingerprint: String,
    connection_fingerprint: String,
    installation_id: Uuid,
    contribution_id: String,
    provider_fingerprint: String,
    authority_namespace: String,
}
pub(super) async fn snapshot(
    runtime: &AuthenticationRuntime,
    entry: &LoginEntryRecord,
) -> Result<(AuthenticationProvider, Snapshot), ApiError> {
    validate_entry(entry)?;
    let connection = runtime
        .store
        .find_authentication_connection(entry.connection_id)
        .await?
        .ok_or_else(transaction::denied)?;
    if connection.auth_type != entry.auth_type {
        return Err(transaction::denied());
    }
    let provider = crate::authentication_runtime::provider(runtime, &entry.auth_type).await?;
    let snapshot = Snapshot {
        login_entry_id: entry.id,
        connection_id: entry.connection_id,
        entry_fingerprint: fingerprint(entry)?,
        connection_fingerprint: fingerprint(&connection)?,
        installation_id: provider.installation_id,
        contribution_id: provider.descriptor.contribution_id.as_str().into(),
        provider_fingerprint: provider.fingerprint.clone(),
        authority_namespace: provider.authority_namespace.clone(),
    };
    Ok((provider, snapshot))
}
pub(super) struct Exchange {
    state: Arc<ApiState>,
    headers: HeaderMap,
    snapshot: Snapshot,
    required_intent: Option<String>,
    consumed: AtomicBool,
    session: Mutex<Option<domain::SessionRecord>>,
}
pub(super) async fn forward(
    state: Arc<ApiState>,
    headers: HeaderMap,
    entry: LoginEntryRecord,
    request: AuthenticationRequest,
) -> Result<PublicOutput, ApiError> {
    let runtime = AuthenticationRuntime::from_state(&state);
    let (provider, snapshot) = snapshot(&runtime, &entry).await?;
    Exchange::new(state, headers, snapshot, None)
        .invoke(&runtime, &entry, provider, request)
        .await
}
impl Exchange {
    pub(super) fn new(
        state: Arc<ApiState>,
        headers: HeaderMap,
        snapshot: Snapshot,
        required_intent: Option<String>,
    ) -> Self {
        Self {
            state,
            headers,
            snapshot,
            required_intent,
            consumed: AtomicBool::new(false),
            session: Mutex::new(None),
        }
    }

    pub(super) async fn invoke(
        self,
        runtime: &AuthenticationRuntime,
        entry: &LoginEntryRecord,
        provider: AuthenticationProvider,
        request: AuthenticationRequest,
    ) -> Result<PublicOutput, ApiError> {
        let port = Arc::new(self);
        let response = provider
            .invoke(runtime, entry, request, Some(port.clone()))
            .await?;
        let session = port
            .session
            .lock()
            .map_err(|_| transaction::denied())?
            .take();
        Ok(PublicOutput { response, session })
    }
}
impl AuthenticationExchangePort for Exchange {
    fn execute<'a>(
        &'a self,
        binding: &'a AuthenticationExchangeBinding,
        request: AuthenticationExchangeRequest,
    ) -> AuthenticationExchangeFuture<'a> {
        Box::pin(async move {
            let security = request.intent_ticket.is_some();
            self.settle(binding, request).await.map_err(|err| {
                let path = if security {
                    security_failure_redirect(&err)
                } else {
                    failure_redirect(&err)
                };
                AuthenticationExchangeError {
                    code: path.split_once('=').expect("host failure path").1.into(),
                    redirect_path: path.into(),
                }
            })
        })
    }
}
impl Exchange {
    async fn settle(
        &self,
        binding: &AuthenticationExchangeBinding,
        request: AuthenticationExchangeRequest,
    ) -> Result<AuthenticationExchangeResponse, ApiError> {
        if self.consumed.swap(true, Ordering::AcqRel)
            || self
                .required_intent
                .as_ref()
                .is_some_and(|ticket| Some(ticket) != request.intent_ticket.as_ref())
            || binding.installation_id != self.snapshot.installation_id.to_string()
            || binding.contribution_id != self.snapshot.contribution_id
            || request.issuer.trim().is_empty()
            || !request.profile.is_object()
        {
            return Err(transaction::denied());
        }
        let auth = ExternalAuthentication::from_state(&self.state);
        let store = fresh_authentication_store(&self.state.store);
        let entry = store
            .find_login_entry(self.snapshot.login_entry_id)
            .await?
            .ok_or_else(transaction::denied)?;
        let (provider, current) = snapshot(&auth.runtime, &entry).await?;
        if current != self.snapshot {
            return Err(transaction::denied());
        }
        let lease = provider.authorize_completion(&auth.runtime, &entry).await?;
        let identity: VerifiedExternalIdentity = domain::ExternalIdentityClaim {
            connection_id: entry.connection_id,
            subject_type: request.subject_type,
            subject_value: request.subject_value,
            issuer: Some(request.issuer),
            realm: request.realm,
            profile: request.profile,
            verified: true,
            metadata: serde_json::json!({"installation_id":current.installation_id,"contribution_id":current.contribution_id}),
        }.try_into().map_err(|_|transaction::denied())?;
        let identity = identity
            .with_authority_namespace(current.authority_namespace.clone())
            .map_err(|_| transaction::denied())?;
        let (outcome, path, issued_session) = if let Some(ticket) = request.intent_ticket {
            let now = time::OffsetDateTime::now_utc().unix_timestamp();
            let intent = transaction::claim(auth.cache.as_ref(), &ticket, now).await?;
            let session =
                crate::middleware::require_session::require_session(&self.state, &self.headers)
                    .await?;
            if intent.snapshot != current
                || !transaction::binding_matches(
                    &intent.binding,
                    session.cookie_session()?,
                    &session.actor,
                    now,
                )
            {
                return Err(transaction::denied());
            }
            match intent.purpose {
                transaction::Purpose::Bind => {
                    AuthenticationMethodsService::new(store)
                        .bind(
                            &session.actor,
                            &entry,
                            &identity,
                            &[current.authority_namespace],
                        )
                        .await?;
                    (Outcome::Bound, "/me/security?auth_bound=true", None)
                }
                transaction::Purpose::PasswordSetup => {
                    crate::routes::me_authentication_methods::issue_password_proof(
                        &auth,
                        &session.actor,
                        intent.binding.session_hash,
                        entry.id,
                        &identity,
                    )
                    .await?;
                    (
                        Outcome::PasswordVerified,
                        "/me/security?auth_verified=true&security_tab=password",
                        None,
                    )
                }
            }
        } else {
            let registration_eligible = request.registration_eligible
                && store
                    .find_external_identity_binding(&identity)
                    .await?
                    .is_none()
                && (entry
                    .options
                    .pointer("/extension_config/self_registration_enabled")
                    .and_then(serde_json::Value::as_bool)
                    == Some(true)
                    || auth
                        .workspace_policy
                        .public_onboarding_mode()
                        .await?
                        .is_some());
            let kernel = AuthKernel::new(
                store.clone(),
                SessionIssuer::new(
                    self.state.session_store.clone(),
                    self.state.session_ttl_days,
                ),
            )
            .with_workspace_policy(auth.workspace_policy.identity_context(store));
            let login = kernel
                .complete_external_login(CompleteExternalLoginCommand {
                    login_entry_id: entry.id,
                    identity,
                    registration_eligible,
                    invitation_token: request.invitation_token,
                })
                .await?;
            (Outcome::SignedIn, "/", Some(login.session))
        };
        lease.release().await?;
        if let Some(session) = issued_session {
            *self.session.lock().map_err(|_| transaction::denied())? = Some(session);
        }
        Ok(AuthenticationExchangeResponse {
            outcome,
            redirect_path: path.into(),
        })
    }
}
