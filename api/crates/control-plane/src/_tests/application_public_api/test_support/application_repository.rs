use super::*;

#[async_trait]
impl ApplicationRepository for ApplicationPublicApiTestRepository {
    async fn load_personal_key_access(
        &self,
        _user_id: Uuid,
        _workspace_id: Uuid,
        role_codes: &[&str],
        target: Uuid,
    ) -> Result<(
        Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
        BTreeSet<Uuid>,
    )> {
        let inner = self.inner.lock().unwrap();
        let policies = if inner.key_holder.is_some() {
            role_codes
                .iter()
                .filter_map(|code| inner.key_role_policies.get(*code).cloned())
                .collect()
        } else {
            inner.application_policies.clone()
        };
        Ok((
            policies,
            inner.shared.get(&target).copied().into_iter().collect(),
        ))
    }

    async fn load_application_use_access(
        &self,
        actor: &domain::ActorContext,
        target: Option<Uuid>,
    ) -> Result<(
        Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
        BTreeSet<Uuid>,
    )> {
        let policies = self
            .load_role_application_access_policies_for_user(actor)
            .await?;
        let shared = self
            .inner
            .lock()
            .unwrap()
            .shared
            .iter()
            .copied()
            .filter(|id| target.is_none_or(|value| value == *id))
            .collect();
        Ok((policies, shared))
    }

    async fn record_application_extension_source(
        &self,
        _workspace_id: Uuid,
        _application_id: Uuid,
        _extension_installation_id: Uuid,
        _actor_user_id: Uuid,
    ) -> anyhow::Result<()> {
        Ok(())
    }

    async fn has_application_extension_source(
        &self,
        _workspace_id: Uuid,
        _extension_installation_id: Uuid,
    ) -> anyhow::Result<bool> {
        Ok(false)
    }

    async fn load_actor_context_for_user(
        &self,
        actor_user_id: Uuid,
    ) -> Result<domain::ActorContext> {
        AuthRepository::load_actor_context_for_user(self, actor_user_id).await
    }

    async fn load_role_application_access_policies_for_user(
        &self,
        actor: &domain::ActorContext,
    ) -> anyhow::Result<Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>> {
        let inner = self.inner.lock().unwrap();
        if inner.key_holder.is_some() {
            return Ok(inner
                .key_role_policies
                .get(&actor.effective_display_role)
                .cloned()
                .into_iter()
                .collect());
        }
        Ok(inner.application_policies.clone())
    }

    async fn list_applications(
        &self,
        _workspace_id: Uuid,
        _actor_user_id: Uuid,
        _visibility: domain::ApplicationVisibilityPlan,
    ) -> Result<Vec<domain::ApplicationRecord>> {
        anyhow::bail!("list_applications not implemented")
    }

    async fn create_application(
        &self,
        _input: &CreateApplicationInput,
    ) -> Result<domain::ApplicationRecord> {
        anyhow::bail!("create_application not implemented")
    }

    async fn update_application(
        &self,
        _input: &UpdateApplicationInput,
    ) -> Result<domain::ApplicationRecord> {
        anyhow::bail!("update_application not implemented")
    }

    async fn set_scoped_application_deletion_paused(
        &self,
        _workspace_id: Uuid,
        _application_id: Uuid,
        _paused: bool,
        _actor_user_id: Uuid,
        _visibility: domain::ApplicationVisibilityPlan,
    ) -> Result<(String, i64, i64)> {
        Err(ControlPlaneError::NotFound("application").into())
    }

    async fn delete_application(&self, _input: &DeleteApplicationInput) -> Result<()> {
        anyhow::bail!("delete_application not implemented")
    }

    async fn get_application(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Option<domain::ApplicationRecord>> {
        self.check_native_repository_failure("get_application")?;
        if let Some(unavailable) = self.inner.lock().unwrap().application_lookup_failure {
            return Err(authentication_lookup_error(unavailable));
        }
        Ok(self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned")
            .applications
            .get(&application_id)
            .cloned()
            .filter(|application| application.workspace_id == workspace_id))
    }

    async fn list_application_tags(
        &self,
        _workspace_id: Uuid,
        _actor_user_id: Uuid,
        _visibility: domain::ApplicationVisibilityPlan,
    ) -> Result<Vec<domain::ApplicationTagCatalogEntry>> {
        Ok(Vec::new())
    }

    async fn create_application_tag(
        &self,
        _input: &CreateApplicationTagInput,
    ) -> Result<domain::ApplicationTagCatalogEntry> {
        anyhow::bail!("create_application_tag not implemented")
    }

    async fn list_application_environment_variables(
        &self,
        workspace_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<domain::ApplicationEnvironmentVariable>> {
        self.check_native_repository_failure("list_application_environment_variables")?;
        let inner = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned");
        let application = inner
            .applications
            .get(&application_id)
            .filter(|application| application.workspace_id == workspace_id);
        if application.is_none() {
            return Err(ControlPlaneError::NotFound("application").into());
        }

        Ok(inner
            .application_environment_variables
            .get(&application_id)
            .cloned()
            .unwrap_or_default())
    }

    async fn replace_application_environment_variables(
        &self,
        input: &ReplaceApplicationEnvironmentVariablesInput,
    ) -> Result<Vec<domain::ApplicationEnvironmentVariable>> {
        let mut inner = self
            .inner
            .lock()
            .expect("application public api test repo mutex poisoned");
        let application = inner
            .applications
            .get(&input.application_id)
            .filter(|application| application.workspace_id == input.workspace_id);
        if application.is_none() {
            return Err(ControlPlaneError::NotFound("application").into());
        }

        let updated_at = OffsetDateTime::now_utc();
        let variables = input
            .variables
            .iter()
            .map(|variable| domain::ApplicationEnvironmentVariable {
                application_id: input.application_id,
                name: variable.name.clone(),
                value_type: variable.value_type.clone(),
                value: variable.value.clone(),
                description: variable.description.clone(),
                updated_at,
            })
            .collect::<Vec<_>>();
        inner
            .application_environment_variables
            .insert(input.application_id, variables.clone());

        Ok(variables)
    }

    async fn append_audit_log(&self, _event: &domain::AuditLogRecord) -> Result<()> {
        Ok(())
    }
}
