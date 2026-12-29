use super::{access_service::hex_digest, FileUploadService, FileUploadTarget};
use crate::{
    errors::ControlPlaneError,
    ports::{
        AuthRepository, EphemeralKvStore, FileManagementRepository, ModelDefinitionRepository,
    },
};
use anyhow::Result;
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use rand::rngs::SysRng;
use rand_core::TryRng;
use serde::{Deserialize, Serialize};
use time::{format_description::well_known::Rfc3339, Duration, OffsetDateTime};
use uuid::Uuid;

pub struct FileUploadKey(String);
fn denied() -> ControlPlaneError {
    ControlPlaneError::PermissionDenied("temporary_file_upload_invalid")
}
impl FileUploadKey {
    pub fn from_token(token: &str) -> Result<Self> {
        let bytes = URL_SAFE_NO_PAD.decode(token).map_err(|_| denied())?;
        if bytes.len() != 32 || URL_SAFE_NO_PAD.encode(bytes) != token {
            return Err(denied().into());
        }
        Ok(Self(format!("temporary-file-upload:{}", hex_digest(token))))
    }
}
#[derive(Serialize, Deserialize)]
struct TemporaryFileUploadGrant {
    file_table_id: Uuid,
    user_id: Uuid,
    tenant_id: Uuid,
    workspace_id: Uuid,
    active_role_code: String,
    session_version: i64,
    #[serde(with = "time::serde::rfc3339")]
    expires_at: OffsetDateTime,
}
pub struct FileUploadLink {
    pub file_table_id: Uuid,
    pub upload_path: String,
    pub expires_at: String,
}

impl<R: FileManagementRepository + ModelDefinitionRepository + AuthRepository + Clone>
    FileUploadService<R>
{
    pub async fn create_upload_link(
        &self,
        grants: &dyn EphemeralKvStore,
        actor: domain::ActorContext,
        target: FileUploadTarget,
        seconds: i64,
    ) -> Result<FileUploadLink> {
        let invalid = || ControlPlaneError::InvalidInput("expires_in_seconds");
        if seconds <= 0 {
            return Err(invalid().into());
        }
        let ttl = Duration::seconds(seconds);
        let expires_at = OffsetDateTime::now_utc()
            .checked_add(ttl)
            .ok_or_else(invalid)?;
        let expiry = expires_at.format(&Rfc3339).map_err(|_| invalid())?;
        let user = self
            .repository
            .find_user_by_id(actor.user_id)
            .await?
            .filter(|u| u.status != domain::UserStatus::Disabled)
            .ok_or_else(denied)?;
        let file_table_id = self.resolve_target(&actor, target).await?.file_table.id;
        let grant = TemporaryFileUploadGrant {
            file_table_id,
            user_id: user.id,
            tenant_id: actor.tenant_id,
            workspace_id: actor.current_workspace_id,
            active_role_code: actor.effective_display_role,
            session_version: user.session_version,
            expires_at,
        };
        let mut bytes = [0u8; 32];
        SysRng.try_fill_bytes(&mut bytes)?;
        let token = URL_SAFE_NO_PAD.encode(bytes);
        let key = FileUploadKey::from_token(&token)?;
        grants
            .set_json(&key.0, serde_json::to_value(grant)?, Some(ttl))
            .await?;
        Ok(FileUploadLink {
            file_table_id,
            upload_path: format!("/api/public/files/upload?token={token}"),
            expires_at: expiry,
        })
    }

    pub async fn claim_upload(
        &self,
        grants: &dyn EphemeralKvStore,
        key: FileUploadKey,
        table: Option<&str>,
    ) -> Result<(domain::ActorContext, Uuid)> {
        let Some(value) = grants.get_json(&key.0).await? else {
            grants.delete(&key.0).await?;
            return Err(denied().into());
        };
        let grant: TemporaryFileUploadGrant = serde_json::from_value(value)?;
        let now = OffsetDateTime::now_utc();
        if grant.expires_at <= now {
            grants.delete(&key.0).await?;
            return Err(denied().into());
        }
        if let Some(id) = table.filter(|id| !id.is_empty()) {
            if Uuid::parse_str(id).ok() != Some(grant.file_table_id) {
                return Err(ControlPlaneError::InvalidInput("file_table_id").into());
            }
        }
        // Keep the claim through expiry even when another reader already loaded the grant.
        let ttl = (grant.expires_at - now).max(Duration::seconds(1));
        if !grants
            .set_if_absent_json(
                &format!("{}:claimed", key.0),
                serde_json::json!(true),
                Some(ttl),
            )
            .await?
        {
            return Err(denied().into());
        }
        grants.delete(&key.0).await?;
        // A suspended contender can resume after the winning claim itself expired.
        if grant.expires_at <= OffsetDateTime::now_utc() {
            return Err(denied().into());
        }
        let user = self
            .repository
            .find_user_by_id(grant.user_id)
            .await?
            .filter(|u| {
                u.status != domain::UserStatus::Disabled
                    && u.session_version == grant.session_version
            })
            .ok_or_else(denied)?;
        let actor = self
            .repository
            .load_actor_context(
                user.id,
                grant.tenant_id,
                grant.workspace_id,
                Some(&grant.active_role_code),
            )
            .await
            .map_err(|_| denied())?;
        if actor.effective_display_role != grant.active_role_code {
            return Err(denied().into());
        }
        Ok((actor, grant.file_table_id))
    }
}
