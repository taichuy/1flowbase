use std::sync::Arc;

use anyhow::Result;
use rand::rngs::SysRng;
use rand_core::{Rng, UnwrapErr};
use serde_json::json;
use time::{Duration, OffsetDateTime};
use tracing::warn;
use uuid::Uuid;

use crate::{
    application::{authorize_application_operation, ApplicationOperation},
    auth::hash_api_key_token,
    errors::ControlPlaneError,
    ports::{
        ApiKeyRepository, ApplicationRepository, AuthRepository, CacheStore, CreateApiKeyInput,
    },
};

#[derive(Debug, Clone)]
pub struct CreateApplicationApiKeyCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub name: String,
    pub expires_at: Option<OffsetDateTime>,
}

#[derive(Debug, Clone)]
pub struct ListApplicationApiKeysCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct RevokeApplicationApiKeyCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub api_key_id: Uuid,
}

#[derive(Debug, Clone)]
pub struct CreateApplicationApiKeyResult {
    pub api_key: domain::ApiKeyRecord,
    pub token: String,
}

#[derive(Debug, Clone)]
pub struct ApplicationApiKeyActor {
    pub api_key_id: Uuid,
    pub application_id: Uuid,
    pub creator_user_id: Uuid,
    pub tenant_id: Uuid,
    pub workspace_id: Uuid,
    pub actor: domain::ActorContext,
}

pub struct ApplicationApiKeyService<R> {
    repository: R,
    last_used_cache: Option<Arc<dyn CacheStore>>,
}

const API_KEY_SECRET_ALPHABET: &[u8] =
    b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789";
const API_KEY_SHORT_ID_LEN: usize = 12;
const API_KEY_SECRET_LEN: usize = 40;
const API_KEY_SECRET_ALPHABET_LEN: u8 = 62;
const LAST_USED_CACHE_TTL: Duration = Duration::seconds(60);

fn generate_application_api_key_token(key_id: Uuid) -> (String, String) {
    let key_id_hex = key_id.simple().to_string();
    let token_prefix = format!("sk-{}", &key_id_hex[..API_KEY_SHORT_ID_LEN]);
    let mut secret = String::with_capacity(API_KEY_SECRET_LEN);
    let unbiased_limit = u8::MAX - (u8::MAX % API_KEY_SECRET_ALPHABET_LEN);

    while secret.len() < API_KEY_SECRET_LEN {
        let random = UnwrapErr(SysRng).next_u32() as u8;
        if random >= unbiased_limit {
            continue;
        }
        let index = usize::from(random % API_KEY_SECRET_ALPHABET_LEN);
        secret.push(API_KEY_SECRET_ALPHABET[index] as char);
    }

    let token = format!("{token_prefix}-{secret}");
    (token_prefix, token)
}

impl<R> ApplicationApiKeyService<R>
where
    R: AuthRepository + ApiKeyRepository + ApplicationRepository,
{
    pub fn new(repository: R) -> Self {
        Self {
            repository,
            last_used_cache: None,
        }
    }

    pub fn with_last_used_cache(mut self, cache: Arc<dyn CacheStore>) -> Self {
        self.last_used_cache = Some(cache);
        self
    }

    pub async fn create_api_key(
        &self,
        command: CreateApplicationApiKeyCommand,
    ) -> Result<CreateApplicationApiKeyResult> {
        let actor =
            AuthRepository::load_actor_context_for_user(&self.repository, command.actor_user_id)
                .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::CreateApplicationApiKey,
        )
        .await?;
        ensure_application_api_keys_supported(&application)?;

        let key_id = Uuid::now_v7();
        let (token_prefix, token) = generate_application_api_key_token(key_id);
        let api_key = self
            .repository
            .create_api_key(&CreateApiKeyInput {
                id: key_id,
                name: command.name,
                token_hash: hash_api_key_token(&token),
                token_prefix,
                key_kind: domain::ApiKeyKind::ApplicationApiKey,
                application_id: Some(application.id),
                role_code: None,
                creator_user_id: command.actor_user_id,
                tenant_id: actor.tenant_id,
                scope_kind: domain::DataModelScopeKind::Workspace,
                scope_id: application.workspace_id,
                enabled: true,
                expires_at: command.expires_at,
            })
            .await?;

        Ok(CreateApplicationApiKeyResult { api_key, token })
    }

    pub async fn list_api_keys(
        &self,
        command: ListApplicationApiKeysCommand,
    ) -> Result<Vec<domain::ApiKeyRecord>> {
        let actor =
            AuthRepository::load_actor_context_for_user(&self.repository, command.actor_user_id)
                .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::ListApplicationApiKeys,
        )
        .await?;
        ensure_application_api_keys_supported(&application)?;

        self.repository
            .list_application_api_keys(command.application_id, command.actor_user_id)
            .await
    }

    pub async fn revoke_api_key(&self, command: RevokeApplicationApiKeyCommand) -> Result<()> {
        let actor =
            AuthRepository::load_actor_context_for_user(&self.repository, command.actor_user_id)
                .await?;
        let application = self
            .repository
            .get_application(actor.current_workspace_id, command.application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(
            &self.repository,
            &actor,
            &application,
            ApplicationOperation::RevokeApplicationApiKey,
        )
        .await?;
        ensure_application_api_keys_supported(&application)?;

        self.repository
            .revoke_application_api_key(
                command.api_key_id,
                command.application_id,
                command.actor_user_id,
            )
            .await
    }

    pub async fn authenticate_bearer_token(&self, token: &str) -> Result<ApplicationApiKeyActor> {
        if !token.starts_with("sk-") {
            return Err(ControlPlaneError::NotAuthenticated.into());
        }

        let api_key = self
            .repository
            .find_api_key_by_token_hash(&hash_api_key_token(token))
            .await?
            .ok_or(ControlPlaneError::NotAuthenticated)?;
        if api_key.key_kind != domain::ApiKeyKind::ApplicationApiKey
            || api_key.scope_kind != domain::DataModelScopeKind::Workspace
            || !api_key.enabled
            || api_key
                .expires_at
                .is_some_and(|expires_at| expires_at <= OffsetDateTime::now_utc())
        {
            return Err(ControlPlaneError::NotAuthenticated.into());
        }
        let application_id = api_key
            .application_id
            .ok_or(ControlPlaneError::NotAuthenticated)?;
        let application = self
            .repository
            .get_application_for_api_key(api_key.tenant_id, api_key.scope_id, application_id)
            .await?
            .ok_or(ControlPlaneError::NotAuthenticated)?;
        if application.workspace_id != api_key.scope_id
            || application.id != application_id
            || !matches!(
                application.application_type,
                domain::ApplicationType::AgentFlow | domain::ApplicationType::AgentLogs
            )
        {
            return Err(ControlPlaneError::NotAuthenticated.into());
        }
        self.authorize_key_holder(&api_key, &application).await?;
        self.record_api_key_used(&api_key).await;
        let actor = domain::ActorContext::scoped_in_scope(
            api_key.creator_user_id,
            api_key.tenant_id,
            application.workspace_id,
            "application_api_key",
            Vec::<String>::new(),
        );

        Ok(ApplicationApiKeyActor {
            api_key_id: api_key.id,
            application_id,
            creator_user_id: api_key.creator_user_id,
            tenant_id: api_key.tenant_id,
            workspace_id: application.workspace_id,
            actor,
        })
    }

    async fn authorize_key_holder(
        &self,
        key: &domain::ApiKeyRecord,
        application: &domain::ApplicationRecord,
    ) -> Result<()> {
        let user = self
            .repository
            .find_user_by_id(key.creator_user_id)
            .await?
            .filter(|user| user.status == domain::UserStatus::Active)
            .ok_or(ControlPlaneError::NotAuthenticated)?;
        let roles = user.effective_roles_in_workspace(key.scope_id);
        let is_root = roles.iter().any(|role| role.code == "root");
        self.repository
            .verify_workspace_access(user.id, key.tenant_id, key.scope_id, is_root)
            .await
            .map_err(|error| match error.downcast_ref::<ControlPlaneError>() {
                Some(ControlPlaneError::PermissionDenied(_)) => {
                    ControlPlaneError::NotAuthenticated.into()
                }
                _ => error,
            })?;

        // Personal keys have no selected console role. The repository rechecks the
        // binding for each code and loads its operation and scope in one snapshot.
        // Root bypasses policy only; admin uses its existing full console grant.
        if is_root {
            return Ok(());
        }
        for role in roles {
            let actor = domain::ActorContext::scoped_in_scope(
                user.id,
                key.tenant_id,
                key.scope_id,
                &role.code,
                [],
            );
            match authorize_application_operation(
                &self.repository,
                &actor,
                application,
                ApplicationOperation::CreateApplicationApiKey,
            )
            .await
            {
                Ok(()) => return Ok(()),
                Err(error)
                    if matches!(
                        error.downcast_ref::<ControlPlaneError>(),
                        Some(ControlPlaneError::PermissionDenied(_))
                    ) =>
                {
                    continue
                }
                Err(error) => return Err(error),
            }
        }
        Err(ControlPlaneError::NotAuthenticated.into())
    }

    async fn record_api_key_used(&self, api_key: &domain::ApiKeyRecord) {
        if let Some(cache) = &self.last_used_cache {
            let cache_key = format!("application-api-key-last-used:{}", api_key.id);
            match cache
                .set_if_absent_json(&cache_key, json!(true), Some(LAST_USED_CACHE_TTL))
                .await
            {
                Ok(true) => {}
                Ok(false) => return,
                Err(error) => {
                    warn!(
                        api_key_id = %api_key.id,
                        error = %error,
                        "application api key last_used_at cache throttle failed"
                    );
                    return;
                }
            }
        }

        if let Err(error) = self.repository.mark_api_key_used(api_key.id).await {
            warn!(
                api_key_id = %api_key.id,
                error = %error,
                "application api key last_used_at update failed"
            );
        }
    }
}

fn ensure_application_api_keys_supported(
    application: &domain::ApplicationRecord,
) -> Result<(), ControlPlaneError> {
    if matches!(
        application.application_type,
        domain::ApplicationType::AgentFlow | domain::ApplicationType::AgentLogs
    ) {
        Ok(())
    } else {
        Err(ControlPlaneError::InvalidInput(
            "application_api_key_application_type",
        ))
    }
}
