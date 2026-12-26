use super::*;

pub struct ApplicationService<R> {
    repository: R,
}

impl<R> ApplicationService<R>
where
    R: ApplicationRepository,
{
    pub fn new(repository: R) -> Self {
        Self { repository }
    }

    pub async fn visibility_plan_for_actor(
        &self,
        actor: &domain::ActorContext,
        operation: ApplicationOperation,
    ) -> Result<domain::ApplicationVisibilityPlan> {
        application_visibility_plan(&self.repository, actor, operation).await
    }

    pub async fn set_application_sharing(
        &self,
        actor_user_id: Uuid,
        application_id: Uuid,
        shared: bool,
    ) -> Result<()> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        if !actor.is_root && actor.effective_display_role != "admin" {
            return Err(ControlPlaneError::PermissionDenied("permission_denied").into());
        }
        self.load_application_for_operation_for_actor(
            &actor,
            application_id,
            ApplicationOperation::SetApplicationSharing,
        )
        .await?;
        self.repository
            .set_application_sharing(actor.current_workspace_id, application_id, shared)
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                Some(actor.current_workspace_id),
                Some(actor_user_id),
                "application",
                Some(application_id),
                "application.sharing_changed",
                serde_json::json!({"shared":shared}),
            ))
            .await
    }

    pub async fn list_applications_with_sharing(
        &self,
        actor_user_id: Uuid,
    ) -> Result<Vec<(domain::ApplicationRecord, bool)>> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        let (visibility, shared) = authorization::access_snapshot(
            &self.repository,
            &actor,
            ApplicationOperation::ListApplications,
            None,
        )
        .await?;
        Ok(self
            .repository
            .list_applications(actor.current_workspace_id, actor_user_id, visibility)
            .await?
            .into_iter()
            .map(|app| {
                let is_shared = shared.contains(&app.id);
                (with_product_capability_sections(app), is_shared)
            })
            .collect())
    }

    pub async fn list_applications(
        &self,
        actor_user_id: Uuid,
    ) -> Result<Vec<domain::ApplicationRecord>> {
        self.list_readable_applications(actor_user_id, ApplicationOperation::ListApplications)
            .await
    }

    /// Enumerates applications under the caller's concrete read operation.
    /// A read operation must not require the independent application-list grant.
    pub async fn list_readable_applications(
        &self,
        actor_user_id: Uuid,
        operation: ApplicationOperation,
    ) -> Result<Vec<domain::ApplicationRecord>> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        let visibility = application_visibility_plan(&self.repository, &actor, operation).await?;
        Ok(self
            .repository
            .list_applications(actor.current_workspace_id, actor_user_id, visibility)
            .await?
            .into_iter()
            .map(with_product_capability_sections)
            .collect())
    }

    pub async fn list_application_management(
        &self,
        actor_user_id: Uuid,
        query: ApplicationManagementQuery,
    ) -> Result<ApplicationManagementPage>
    where
        R: ApplicationManagementRepository,
    {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        let visibility = application_visibility_plan(
            &self.repository,
            &actor,
            ApplicationOperation::SettingsFeatureAccessSystemApplications,
        )
        .await?;
        validate_application_management_filter(&query.filter)?;

        self.repository
            .list_application_management(
                actor.current_workspace_id,
                actor.user_id,
                visibility,
                &query,
            )
            .await
    }

    pub async fn create_application(
        &self,
        command: CreateApplicationCommand,
    ) -> Result<domain::ApplicationRecord> {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        authorize_workspace_operation(
            &self.repository,
            &actor,
            ApplicationOperation::CreateApplication,
        )
        .await?;

        self.create_application_record(&actor, command).await
    }

    pub(crate) async fn create_application_from_authorized_template_import(
        &self,
        actor: &domain::ActorContext,
        command: CreateApplicationCommand,
    ) -> Result<domain::ApplicationRecord> {
        if actor.user_id != command.actor_user_id {
            return Err(ControlPlaneError::InvalidInput("actor_user_id").into());
        }

        self.create_application_record(actor, command).await
    }

    async fn create_application_record(
        &self,
        actor: &domain::ActorContext,
        command: CreateApplicationCommand,
    ) -> Result<domain::ApplicationRecord> {
        validate_create_workflow_trigger_config(
            command.application_type,
            command.workflow_trigger_type,
            command.workflow_trigger_config.as_ref(),
        )?;
        let created = self
            .repository
            .create_application(&CreateApplicationInput {
                actor_user_id: command.actor_user_id,
                workspace_id: actor.current_workspace_id,
                application_type: command.application_type,
                workflow_trigger_type: create_application_workflow_trigger_type(
                    command.application_type,
                    command.workflow_trigger_type,
                ),
                workflow_trigger_config: command.workflow_trigger_config,
                name: command.name,
                description: command.description,
                icon: command.icon,
                icon_type: command.icon_type,
                icon_background: command.icon_background,
            })
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                Some(actor.current_workspace_id),
                Some(command.actor_user_id),
                "application",
                Some(created.id),
                "application.created",
                serde_json::json!({
                    "application_type": created.application_type.as_str(),
                    "workflow_trigger_type": created.workflow_trigger_type.map(|value| value.as_str()),
                    "name": created.name,
                }),
            ))
            .await?;

        Ok(with_product_capability_sections(created))
    }

    pub async fn update_application(
        &self,
        command: UpdateApplicationCommand,
    ) -> Result<domain::ApplicationRecord> {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        self.load_application_for_operation_for_actor(
            &actor,
            command.application_id,
            ApplicationOperation::PatchApplication,
        )
        .await?;

        let updated = self
            .repository
            .update_application(&UpdateApplicationInput {
                actor_user_id: command.actor_user_id,
                workspace_id: actor.current_workspace_id,
                application_id: command.application_id,
                name: normalize_required_text(&command.name, "name")?,
                description: command.description.trim().to_string(),
                tag_ids: dedupe_tag_ids(command.tag_ids),
                icon: command.icon.map(normalize_optional_text),
                icon_type: command.icon_type.map(normalize_optional_text),
                icon_background: command.icon_background.map(normalize_optional_text),
            })
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                Some(actor.current_workspace_id),
                Some(command.actor_user_id),
                "application",
                Some(updated.id),
                "application.updated",
                serde_json::json!({
                    "name": updated.name,
                    "tag_count": updated.tags.len(),
                }),
            ))
            .await?;

        Ok(with_product_capability_sections(updated))
    }

    pub async fn set_application_deletion_paused(
        &self,
        actor_user_id: Uuid,
        application_id: Uuid,
        paused: bool,
    ) -> Result<(String, i64, i64)> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        let operation = if paused {
            ApplicationOperation::StopApplicationDeletion
        } else {
            ApplicationOperation::ResumeApplicationDeletion
        };
        let visibility = application_visibility_plan(&self.repository, &actor, operation).await?;
        self.repository
            .set_scoped_application_deletion_paused(
                actor.current_workspace_id,
                application_id,
                paused,
                actor.user_id,
                visibility,
            )
            .await
    }

    pub async fn delete_application(&self, command: DeleteApplicationCommand) -> Result<()> {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        let application = self
            .load_application_for_operation_for_actor(
                &actor,
                command.application_id,
                ApplicationOperation::ApplicationsDelete,
            )
            .await?;

        self.repository
            .delete_application(&DeleteApplicationInput {
                actor_user_id: command.actor_user_id,
                workspace_id: actor.current_workspace_id,
                application_id: command.application_id,
            })
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                Some(actor.current_workspace_id),
                Some(command.actor_user_id),
                "application",
                Some(application.id),
                "application.deleted",
                serde_json::json!({
                    "application_type": application.application_type.as_str(),
                    "name": application.name,
                }),
            ))
            .await?;

        Ok(())
    }

    pub async fn list_application_tags(
        &self,
        actor_user_id: Uuid,
    ) -> Result<Vec<domain::ApplicationTagCatalogEntry>> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        let visibility = application_visibility_plan(
            &self.repository,
            &actor,
            ApplicationOperation::GetApplicationCatalog,
        )
        .await?;

        self.repository
            .list_application_tags(actor.current_workspace_id, actor_user_id, visibility)
            .await
    }

    pub async fn create_application_tag(
        &self,
        command: CreateApplicationTagCommand,
    ) -> Result<domain::ApplicationTagCatalogEntry> {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;

        authorize_workspace_operation(
            &self.repository,
            &actor,
            ApplicationOperation::CreateApplicationTag,
        )
        .await?;

        let tag = self
            .repository
            .create_application_tag(&CreateApplicationTagInput {
                actor_user_id: command.actor_user_id,
                workspace_id: actor.current_workspace_id,
                name: normalize_required_text(&command.name, "name")?,
            })
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                Some(actor.current_workspace_id),
                Some(command.actor_user_id),
                "application_tag",
                Some(tag.id),
                "application.tag_created",
                serde_json::json!({
                    "name": tag.name,
                }),
            ))
            .await?;

        Ok(tag)
    }

    pub async fn get_application(
        &self,
        actor_user_id: Uuid,
        application_id: Uuid,
    ) -> Result<domain::ApplicationRecord> {
        self.get_application_for_operation(
            actor_user_id,
            application_id,
            ApplicationOperation::GetApplication,
        )
        .await
    }

    pub async fn get_application_for_operation(
        &self,
        actor_user_id: Uuid,
        application_id: Uuid,
        operation: ApplicationOperation,
    ) -> Result<domain::ApplicationRecord> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        self.load_application_for_operation_for_actor(&actor, application_id, operation)
            .await
    }

    pub async fn load_application_for_operation_for_actor(
        &self,
        actor: &domain::ActorContext,
        application_id: Uuid,
        operation: ApplicationOperation,
    ) -> Result<domain::ApplicationRecord> {
        let application = self
            .repository
            .get_application(actor.current_workspace_id, application_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("application"))?;
        authorize_application_operation(&self.repository, actor, &application, operation).await?;
        Ok(with_product_capability_sections(application))
    }

    pub async fn list_application_environment_variables(
        &self,
        actor_user_id: Uuid,
        application_id: Uuid,
    ) -> Result<Vec<domain::ApplicationEnvironmentVariable>> {
        let actor = self
            .repository
            .load_actor_context_for_user(actor_user_id)
            .await?;
        let application = self
            .load_application_for_operation_for_actor(
                &actor,
                application_id,
                ApplicationOperation::ListApplicationEnvironmentVariables,
            )
            .await?;

        self.repository
            .list_application_environment_variables(actor.current_workspace_id, application.id)
            .await
    }

    pub async fn replace_application_environment_variables(
        &self,
        command: ReplaceApplicationEnvironmentVariablesCommand,
    ) -> Result<Vec<domain::ApplicationEnvironmentVariable>> {
        let actor = self
            .repository
            .load_actor_context_for_user(command.actor_user_id)
            .await?;
        self.load_application_for_operation_for_actor(
            &actor,
            command.application_id,
            ApplicationOperation::ReplaceApplicationEnvironmentVariables,
        )
        .await?;

        let variables = normalize_environment_variables(command.variables)?;
        let replaced = self
            .repository
            .replace_application_environment_variables(
                &ReplaceApplicationEnvironmentVariablesInput {
                    actor_user_id: command.actor_user_id,
                    workspace_id: actor.current_workspace_id,
                    application_id: command.application_id,
                    variables,
                },
            )
            .await?;

        self.repository
            .append_audit_log(&audit_log(
                Some(actor.current_workspace_id),
                Some(command.actor_user_id),
                "application",
                Some(command.application_id),
                "application.environment_variables_replaced",
                serde_json::json!({
                    "variable_count": replaced.len(),
                }),
            ))
            .await?;

        Ok(replaced)
    }
}

impl ApplicationService<InMemoryApplicationRepository> {
    pub fn for_tests() -> Self {
        Self::for_tests_with_console_policies(
            vec![
                "application.view.all",
                "application.create.all",
                "application.edit.all",
            ],
            vec![domain::RoleConsolePolicy::new(
                Uuid::now_v7(),
                vec![domain::RoleConsoleGroupPolicy::full(
                    applications_console_group(),
                )],
            )],
        )
    }

    pub fn for_tests_with_permissions(permissions: Vec<&str>) -> Self {
        Self::new(InMemoryApplicationRepository::with_permissions(permissions))
    }

    pub fn for_tests_with_console_policies(
        permissions: Vec<&str>,
        policies: Vec<domain::RoleConsolePolicy>,
    ) -> Self {
        Self::for_tests_with_application_policies(
            permissions,
            policies
                .into_iter()
                .map(|p| (p, domain::RoleApplicationScope::default()))
                .collect(),
        )
    }

    pub fn for_tests_with_application_policies(
        permissions: Vec<&str>,
        policies: Vec<(domain::RoleConsolePolicy, domain::RoleApplicationScope)>,
    ) -> Self {
        let repository = InMemoryApplicationRepository::with_permissions(permissions);
        repository
            .inner
            .lock()
            .expect("in-memory app repo mutex poisoned")
            .application_policies = policies;
        Self::new(repository)
    }

    pub fn for_tests_as_root() -> Self {
        let repository = InMemoryApplicationRepository::with_permissions(Vec::new());
        repository
            .inner
            .lock()
            .expect("in-memory app repo mutex poisoned")
            .actor_is_root = true;
        Self::new(repository)
    }

    pub fn seed_foreign_application(&self, name: &str) -> domain::ApplicationRecord {
        self.repository.insert_application(Uuid::now_v7(), name)
    }

    pub fn seed_application_for_actor(
        &self,
        actor_user_id: Uuid,
        name: &str,
    ) -> domain::ApplicationRecord {
        self.repository.insert_application(actor_user_id, name)
    }

    pub fn seed_application_in_workspace(
        &self,
        workspace_id: Uuid,
        actor_user_id: Uuid,
        name: &str,
    ) -> domain::ApplicationRecord {
        self.repository
            .insert_application_in_workspace(workspace_id, actor_user_id, name)
    }

    pub fn seed_js_dependency_catalog_entry(&self, entry: domain::JsDependencyRegistryEntry) {
        self.repository
            .inner
            .lock()
            .expect("in-memory app repo mutex poisoned")
            .js_dependencies
            .push(entry);
    }

    pub fn repository_for_tests(&self) -> InMemoryApplicationRepository {
        self.repository.clone()
    }

    pub fn audit_events(&self) -> Vec<String> {
        self.repository
            .inner
            .lock()
            .expect("in-memory app repo mutex poisoned")
            .audit_events
            .clone()
    }
}
