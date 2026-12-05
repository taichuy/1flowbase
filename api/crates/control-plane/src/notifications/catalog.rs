use super::*;
use domain::{NotificationRecipientOption, PluginInstallationRecord};

// The catalog reads no instance credentials, policy state, or runtime context.
pub trait CatalogRead {
    fn recipients(
        &self,
        workspace: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<NotificationRecipientOption>>> + Send;
    fn assignments(
        &self,
        workspace: Uuid,
    ) -> impl std::future::Future<Output = Result<Vec<domain::PluginAssignmentRecord>>> + Send;
    fn installation(
        &self,
        id: Uuid,
    ) -> impl std::future::Future<Output = Result<Option<PluginInstallationRecord>>> + Send;
    fn installations(
        &self,
    ) -> impl std::future::Future<Output = Result<Vec<PluginInstallationRecord>>> + Send;
}
impl<R: NotificationRepository + PluginRepository> CatalogRead for R {
    async fn recipients(&self, workspace: Uuid) -> Result<Vec<NotificationRecipientOption>> {
        self.notification_recipient_options(workspace).await
    }
    async fn assignments(&self, workspace: Uuid) -> Result<Vec<domain::PluginAssignmentRecord>> {
        self.list_assignments(workspace).await
    }
    async fn installation(&self, id: Uuid) -> Result<Option<PluginInstallationRecord>> {
        self.get_installation(id).await
    }
    async fn installations(&self) -> Result<Vec<PluginInstallationRecord>> {
        self.list_installations().await
    }
}
impl<R: CatalogRead> NotificationService<R> {
    pub(super) async fn ensure_actor(&self, actor: &ActorContext) -> Result<()> {
        if !actor.is_root
            && !self
                .repository
                .recipients(actor.current_workspace_id)
                .await?
                .iter()
                .any(|member| member.id == actor.user_id)
        {
            return Err(Error::PermissionDenied("workspace_access_denied").into());
        }
        Ok(())
    }
    pub async fn type_entry(
        &self,
        actor: &ActorContext,
        type_code: &str,
        installation_id: Option<Uuid>,
    ) -> Result<NotificationTypeCatalogEntry> {
        self.ensure_actor(actor).await?;
        self.lookup(actor, type_code, installation_id)
            .await?
            .ok_or_else(|| Error::Conflict("type_unavailable").into())
    }

    async fn builtin(
        &self,
        actor: &ActorContext,
        mut builtin: NotificationTypeDescriptor,
    ) -> Result<NotificationTypeCatalogEntry> {
        builtin.input_form.fields[0].options = self
            .repository
            .recipients(actor.current_workspace_id)
            .await?
            .into_iter()
            .map(|member| extension_contracts::PluginFormOption {
                label: member.display_name,
                value: json!(member.id),
                description: None,
                disabled: None,
            })
            .collect();
        Ok(NotificationTypeCatalogEntry {
            descriptor: builtin,
            installation_id: None,
            available: true,
            unavailable_reason: None,
        })
    }
    pub async fn types(&self, actor: &ActorContext) -> Result<Vec<NotificationTypeCatalogEntry>> {
        self.ensure_actor(actor).await?;
        let mut types = vec![
            self.builtin(actor, system_notification_descriptor())
                .await?,
        ];
        let assigned: BTreeSet<_> = self
            .repository
            .assignments(actor.current_workspace_id)
            .await?
            .into_iter()
            .map(|a| a.installation_id)
            .collect();
        for installation in self.repository.installations().await? {
            if assigned.contains(&installation.id) {
                for descriptor in descriptors(&installation)? {
                    types.push(self.plugin_entry(actor, &installation, descriptor).await);
                }
            }
        }
        Ok(types)
    }
    pub(super) async fn lookup(
        &self,
        actor: &ActorContext,
        type_code: &str,
        id: Option<Uuid>,
    ) -> Result<Option<NotificationTypeCatalogEntry>> {
        let Some(id) = id else {
            let builtin = system_notification_descriptor();
            return if builtin.type_code == type_code {
                Ok(Some(self.builtin(actor, builtin).await?))
            } else {
                Ok(None)
            };
        };
        if !self
            .repository
            .assignments(actor.current_workspace_id)
            .await?
            .iter()
            .any(|a| a.installation_id == id)
        {
            return Ok(None);
        }
        let Some(row) = self.repository.installation(id).await? else {
            return Ok(None);
        };
        match descriptors(&row)?
            .into_iter()
            .find(|d| d.type_code == type_code)
        {
            Some(descriptor) => Ok(Some(self.plugin_entry(actor, &row, descriptor).await)),
            None => Ok(None),
        }
    }
    async fn plugin_entry(
        &self,
        actor: &ActorContext,
        installation: &PluginInstallationRecord,
        descriptor: NotificationTypeDescriptor,
    ) -> NotificationTypeCatalogEntry {
        let active = installation.desired_state == domain::PluginDesiredState::ActiveRequested;
        let available = if active {
            match &self.provider {
                Some(provider) => provider
                    .available(actor, installation.id, &descriptor.contribution_id)
                    .await
                    .unwrap_or(false),
                None => false,
            }
        } else {
            false
        };
        NotificationTypeCatalogEntry {
            descriptor,
            installation_id: Some(installation.id),
            available,
            unavailable_reason: (!available).then_some("plugin_unavailable"),
        }
    }
}
fn descriptors(row: &PluginInstallationRecord) -> Result<Vec<NotificationTypeDescriptor>> {
    let Some(raw) = row.metadata_json.get("notification_types") else {
        return Ok(vec![]);
    };
    let descriptors = Vec::<NotificationTypeDescriptor>::deserialize(raw)
        .map_err(|_| Error::Conflict("notification_type_metadata"))?;
    for descriptor in &descriptors {
        descriptor
            .validate()
            .map_err(|_| Error::Conflict("notification_type_metadata"))?;
    }
    Ok(descriptors)
}
#[cfg(test)]
#[path = "_tests/catalog.rs"]
mod tests;
