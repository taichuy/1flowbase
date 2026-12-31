use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum InstallIntent {
    Upload,
    OfficialStart,
    OfficialSelectOnly,
}

impl InstallIntent {
    fn official(start: bool) -> Self {
        if start {
            Self::OfficialStart
        } else {
            Self::OfficialSelectOnly
        }
    }
}

impl<R, H> PluginManagementService<R, H>
where
    R: AuthRepository
        + PluginRepository
        + ModelProviderRepository
        + NodeContributionRepository
        + JsDependencyRepository
        + FrontendBlockCatalogRepository,
    H: ProviderRuntimePort,
{
    pub async fn install_uploaded_plugin(
        &self,
        command: InstallUploadedPluginCommand,
    ) -> Result<InstallPluginResult> {
        let actor = command.actor_user_id;
        let install = self.admit_uploaded_plugin(command).await?;
        self.finish_source_install(actor, install, InstallIntent::Upload)
            .await
    }

    /// Seed a persisted pre-activation archive for restart, repair and selection tests.
    /// Normal uploads always finish source selection before returning.
    #[cfg(feature = "test-support")]
    pub async fn stage_uploaded_plugin_for_test(
        &self,
        command: InstallUploadedPluginCommand,
    ) -> Result<InstallPluginResult> {
        self.admit_uploaded_plugin(command).await
    }

    async fn admit_uploaded_plugin(
        &self,
        command: InstallUploadedPluginCommand,
    ) -> Result<InstallPluginResult> {
        let file_name = command.file_name.clone();
        let intake = intake_package_bytes(
            &command.package_bytes,
            &PackageIntakePolicy {
                source_kind: "uploaded".to_string(),
                trust_mode: "allow_unsigned".to_string(),
                expected_artifact_sha256: None,
                trusted_public_keys: self.official_source.trusted_public_keys(),
                original_filename: Some(file_name.clone()),
            },
        )
        .await?;
        self.ensure_console_package_kind(route_plugin_package(&intake.manifest)?)?;
        self.install_intake_result(
            command.actor_user_id,
            intake,
            Some(command.package_bytes),
            json!({
                "install_kind": "upload",
                "file_name": file_name,
            }),
        )
        .await
    }

    pub async fn install_uploaded_model_provider(
        &self,
        command: InstallUploadedPluginCommand,
    ) -> Result<InstallPluginResult> {
        self.install_uploaded_plugin(command).await
    }

    pub async fn install_uploaded_network_egress_provider(
        &self,
        command: InstallUploadedPluginCommand,
    ) -> Result<InstallPluginResult> {
        self.install_uploaded_plugin(command).await
    }

    /// Fixtures for boot and rollback must start before activation, not use a public install.
    #[cfg(test)]
    pub(crate) async fn stage_extension_node_for_test(
        &self,
        command: InstallExtensionNodePluginCommand,
    ) -> Result<InstallPluginResult> {
        Ok(self.admit_extension_node_plugin(command, None).await?.0)
    }

    pub async fn install_extension_node_plugin(
        &self,
        command: InstallExtensionNodePluginCommand,
    ) -> Result<InstallPluginResult> {
        let actor = command.actor_user_id;
        let (install, intent, _) = self.admit_extension_node_plugin(command, None).await?;
        self.finish_source_install(actor, install, intent).await
    }

    /// Extension Center needs a schema receipt even for an install-only action. Apply the
    /// admitted archive's declaration before making any selection. The activation owner
    /// still verifies the package and grants; only this command's schema work is reused.
    pub async fn install_extension_node_plugin_with_schema(
        self,
        command: InstallExtensionNodePluginCommand,
    ) -> Result<(
        InstallPluginResult,
        Option<(
            crate::ports::ManagedSchemaPreview,
            crate::ports::ManagedSchemaApplyReceipt,
        )>,
    )>
    where
        R: crate::ports::ManagedSchemaRepository
            + crate::ports::ModelDefinitionRepository
            + crate::ports::PluginContributionAuthorityRepository
            + RoleConsolePolicyReader
            + crate::ports::McpManagementRepository
            + Clone
            + 'static,
    {
        self.install_extension_node_plugin_with_schema_and_risk(command, None)
            .await
    }

    pub async fn install_extension_node_plugin_with_schema_and_risk(
        mut self,
        command: InstallExtensionNodePluginCommand,
        risk_override: Option<ExtensionRiskOverride>,
    ) -> Result<(
        InstallPluginResult,
        Option<(
            crate::ports::ManagedSchemaPreview,
            crate::ports::ManagedSchemaApplyReceipt,
        )>,
    )>
    where
        R: crate::ports::ManagedSchemaRepository
            + crate::ports::ModelDefinitionRepository
            + crate::ports::PluginContributionAuthorityRepository
            + RoleConsolePolicyReader
            + crate::ports::McpManagementRepository
            + Clone
            + 'static,
    {
        let actor_id = command.actor_user_id;
        let (install, intent, manifest) = self
            .admit_extension_node_plugin(command, risk_override)
            .await?;
        let actor = load_actor_context_for_user(&self.repository, actor_id).await?;
        let schema = super::super::managed_activation::apply_manifest_schema(
            &self.repository,
            actor.current_workspace_id,
            &manifest,
        )
        .await?;
        if schema.is_some() {
            let mut preparation = ManagedPluginActivationService::new(
                self.repository.clone(),
                self.node_id.clone(),
                self.install_root.clone(),
            );
            preparation.admitted_schema =
                Some((actor.current_workspace_id, install.installation.id));
            self = self.with_managed_activation_preparation(Arc::new(preparation));
        }
        Ok((
            self.finish_source_install(actor_id, install, intent)
                .await?,
            schema,
        ))
    }

    async fn admit_extension_node_plugin(
        &self,
        command: InstallExtensionNodePluginCommand,
        risk_override: Option<ExtensionRiskOverride>,
    ) -> Result<(InstallPluginResult, InstallIntent, PluginManifestV1)> {
        let intake = intake_package_bytes(
            &command.package_bytes,
            &PackageIntakePolicy {
                source_kind: command.source_kind.clone(),
                trust_mode: "allow_unsigned".to_string(),
                expected_artifact_sha256: None,
                trusted_public_keys: self.official_source.trusted_public_keys(),
                original_filename: Some(command.file_name.clone()),
            },
        )
        .await?;
        let expected_category = match intake.manifest.consumption_kind {
            PluginConsumptionKind::HostExtension => ExtensionCatalogCategory::HostExtensions,
            PluginConsumptionKind::RuntimeExtension => ExtensionCatalogCategory::RuntimeExtensions,
            PluginConsumptionKind::CapabilityPlugin => ExtensionCatalogCategory::CapabilityPlugins,
        };
        if expected_category != command.category {
            return Err(ControlPlaneError::InvalidInput("extension_catalog_category").into());
        }
        route_plugin_package(&intake.manifest)?;
        let manifest = intake.manifest.clone();
        let mut detail = json!({
            "install_kind": "extension_inventory_node_registration",
            "file_name": command.file_name,
            "category": command.category.as_str(),
        });
        let warnings = manifest.permissions.bundled_subprocess_warnings();
        if !warnings.is_empty() {
            detail["risk_warnings"] = json!(warnings);
            if let Some(receipt) = risk_override {
                detail["risk_override"] = json!({
                    "reason": receipt.reason,
                    "acknowledged_warnings": receipt.acknowledged_warnings,
                });
            }
        }
        let install = self
            .install_intake_result(
                command.actor_user_id,
                intake,
                Some(command.package_bytes),
                detail,
            )
            .await?;
        let intent = if command.source_kind == "uploaded" {
            InstallIntent::Upload
        } else {
            InstallIntent::OfficialStart
        };
        Ok((install, intent, manifest))
    }

    pub async fn install_official_plugin(
        &self,
        command: InstallOfficialPluginCommand,
    ) -> Result<InstallPluginResult> {
        let actor = load_actor_context_for_user(&self.repository, command.actor_user_id).await?;
        self.ensure_use_case_permission(&actor, "plugin_config.configure.all")
            .await?;

        let snapshot = self
            .official_source
            .list_official_catalog_for_workspace(actor.current_workspace_id)
            .await?;
        let entry = snapshot
            .entries
            .into_iter()
            .find(|item| item.plugin_id == command.plugin_id)
            .ok_or(ControlPlaneError::NotFound("official_plugin"))?;
        if self.is_model_provider_console_operation() && entry.plugin_type != "model_provider" {
            return Err(
                ControlPlaneError::PermissionDenied("model_provider_plugin_required").into(),
            );
        }
        if self.is_network_egress_provider_console_operation()
            && entry.plugin_type != "network_egress_provider"
        {
            return Err(ControlPlaneError::PermissionDenied(
                "network_egress_provider_plugin_required",
            )
            .into());
        }
        let compatibility_override = validate_official_plugin_compatibility_override(
            &entry,
            &self.host_version,
            command.compatibility_override.as_ref(),
        )?;
        let downloaded = self
            .official_source
            .download_plugin_for_workspace(actor.current_workspace_id, &entry)
            .await?;
        let intake = intake_package_bytes(
            &downloaded.package_bytes,
            &PackageIntakePolicy {
                source_kind: snapshot.source.source_kind.clone(),
                trust_mode: "allow_unsigned".to_string(),
                expected_artifact_sha256: None,
                trusted_public_keys: self.official_source.trusted_public_keys(),
                original_filename: Some(downloaded.file_name.clone()),
            },
        )
        .await?;
        let risk_warnings = official_package_risk_warnings(
            &downloaded.package_bytes,
            &entry.selected_artifact.checksum,
            &intake,
        );
        let risk_override =
            validate_plugin_risk_override(&risk_warnings, command.risk_override.as_ref())?;
        let package_kind = route_plugin_package(&intake.manifest)?;
        if catalog_plugin_type(&intake.manifest)? != entry.plugin_type {
            return Err(ControlPlaneError::Conflict("extension_catalog_package_mismatch").into());
        }
        self.ensure_console_package_kind(package_kind)?;
        let mut detail_json = json!({
            "install_kind": "official_source",
            "plugin_id": command.plugin_id,
            "file_name": downloaded.file_name,
        });
        if let Some(compatibility_override) = compatibility_override.clone() {
            detail_json["compatibility_override"] = compatibility_override;
        }
        detail_json["risk_warnings"] = json!(risk_warnings);
        if let Some(risk_override) = risk_override.clone() {
            detail_json["risk_override"] = risk_override;
        }
        let install = self
            .install_intake_result(
                command.actor_user_id,
                intake,
                Some(downloaded.package_bytes.clone()),
                detail_json,
            )
            .await?;
        let start = !self.is_network_egress_provider_console_operation();
        self.finish_source_install(
            command.actor_user_id,
            install,
            InstallIntent::official(start),
        )
        .await
    }

    pub async fn install_resolved_official_plugin(
        &self,
        command: InstallResolvedOfficialPluginCommand,
    ) -> Result<InstallPluginResult> {
        let actor = load_actor_context_for_user(&self.repository, command.actor_user_id).await?;
        self.ensure_use_case_permission(&actor, "plugin_config.configure.all")
            .await?;
        if self.is_model_provider_console_operation() && command.plugin_type != "model_provider" {
            return Err(
                ControlPlaneError::PermissionDenied("model_provider_plugin_required").into(),
            );
        }
        if self.is_network_egress_provider_console_operation()
            && command.plugin_type != "network_egress_provider"
        {
            return Err(ControlPlaneError::PermissionDenied(
                "network_egress_provider_plugin_required",
            )
            .into());
        }
        let compatibility_override = validate_plugin_compatibility_requirement(
            &command.minimum_host_version,
            &self.host_version,
            command.compatibility_override.as_ref(),
        )?;
        let intake = intake_package_bytes(
            &command.package_bytes,
            &PackageIntakePolicy {
                source_kind: command.source_kind.clone(),
                trust_mode: "allow_unsigned".to_string(),
                expected_artifact_sha256: None,
                trusted_public_keys: self.official_source.trusted_public_keys(),
                original_filename: Some(command.file_name.clone()),
            },
        )
        .await?;
        let risk_warnings = official_package_risk_warnings(
            &command.package_bytes,
            &command.expected_checksum,
            &intake,
        );
        let risk_override =
            validate_plugin_risk_override(&risk_warnings, command.risk_override.as_ref())?;
        let package_kind = route_plugin_package(&intake.manifest)?;
        if catalog_plugin_type(&intake.manifest)? != command.plugin_type {
            return Err(ControlPlaneError::Conflict("extension_catalog_package_mismatch").into());
        }
        self.ensure_console_package_kind(package_kind)?;
        let mut detail_json = json!({
            "install_kind": "official_extension_catalog",
            "plugin_id": command.plugin_id,
            "file_name": command.file_name,
            "risk_warnings": risk_warnings,
        });
        if let Some(value) = compatibility_override {
            detail_json["compatibility_override"] = value;
        }
        if let Some(value) = risk_override {
            detail_json["risk_override"] = value;
        }
        let install = self
            .install_intake_result(
                command.actor_user_id,
                intake,
                Some(command.package_bytes),
                detail_json,
            )
            .await?;
        let start = !self.is_network_egress_provider_console_operation();
        self.finish_source_install(
            command.actor_user_id,
            install,
            InstallIntent::official(start),
        )
        .await
    }

    async fn apply_source_selection(
        &self,
        actor: &domain::ActorContext,
        install: &InstallPluginResult,
        intent: InstallIntent,
    ) -> Result<Option<domain::PluginTaskRecord>> {
        let target = &install.installation;
        if is_host_extension_installation(target) {
            return Ok(None);
        }
        let current = if is_system_managed_service(target) {
            let (current, has_sibling) = self.system_managed_family_state(target).await?;
            // No active version can mean an explicitly stopped family. Only an actual
            // first insert implies a new registry activation. Explicit uploads retain
            // their retry/repair semantics and an active owner always uses switching.
            if current.is_none()
                && intent != InstallIntent::Upload
                && (!install.created_installation || has_sibling)
            {
                return Ok(None);
            }
            current
        } else {
            self.selected_family_installation(actor.current_workspace_id, target)
                .await?
        };
        let enable = || {
            self.enable_plugin(EnablePluginCommand {
                actor_user_id: actor.user_id,
                installation_id: target.id,
            })
        };
        if let Some(current) = current {
            if current.id == target.id {
                return if intent == InstallIntent::Upload {
                    Ok(Some(
                        self.request_plugin_enable_with_lock_mode(
                            EnablePluginCommand {
                                actor_user_id: actor.user_id,
                                installation_id: target.id,
                            },
                            domain::PluginTaskKind::Enable,
                            crate::plugin_management::family::EnableMode::SelectedUpload,
                        )
                        .await?,
                    ))
                } else {
                    Ok(None)
                };
            }
            self.ensure_model_provider_target(&current)?;
            return Ok(Some(
                self.switch_family_installation(
                    actor,
                    &target.provider_code,
                    &current,
                    target,
                    actor.user_id,
                    None,
                )
                .await?,
            ));
        }
        if !is_system_managed_service(target)
            && !crate::plugin_management::family::supports_workspace_assignment(target)
        {
            // These node runtimes historically selected a version by active state alone.
            // Keep the old owners serving until activation of the replacement succeeds.
            let siblings = self
                .repository
                .list_installations()
                .await?
                .into_iter()
                .filter(|candidate| {
                    candidate.id != target.id
                        && candidate.category == target.category
                        && candidate.organization == target.organization
                        && candidate.provider_code == target.provider_code
                        && candidate.contract_version == target.contract_version
                        && candidate.desired_state == domain::PluginDesiredState::ActiveRequested
                })
                .collect::<Vec<_>>();
            if intent == InstallIntent::OfficialSelectOnly && siblings.is_empty() {
                return Ok(None);
            }
            let task = enable().await?;
            for (index, sibling) in siblings.iter().enumerate() {
                if let Err(error) = self
                    .disable_plugin(DisablePluginCommand {
                        actor_user_id: actor.user_id,
                        installation_id: sibling.id,
                    })
                    .await
                {
                    // Retirement can fail after persisting Disabled. Restore every owner
                    // touched by this attempt, including the one that raised the error.
                    for owner in &siblings[..=index] {
                        if let Err(restore_error) = self
                            .enable_plugin(EnablePluginCommand {
                                actor_user_id: actor.user_id,
                                installation_id: owner.id,
                            })
                            .await
                        {
                            tracing::error!(installation_id = %owner.id, %restore_error, "failed to restore runtime after sibling retirement failure");
                        }
                    }
                    if let Err(rollback_error) = self
                        .disable_plugin(DisablePluginCommand {
                            actor_user_id: actor.user_id,
                            installation_id: target.id,
                        })
                        .await
                    {
                        tracing::error!(installation_id = %target.id, %rollback_error, "failed to disable rejected replacement runtime");
                    }
                    return Err(error);
                }
            }
            return Ok(Some(task));
        }
        if intent == InstallIntent::OfficialSelectOnly {
            return Ok(None);
        }
        if is_system_managed_service(target) {
            Ok(Some(enable().await?))
        } else {
            // Concurrent first installs must never overwrite an assignment by ordinary assign.
            Ok(Some(
                self.switch_version(SwitchPluginVersionCommand {
                    actor_user_id: actor.user_id,
                    provider_code: target.provider_code.clone(),
                    target_installation_id: target.id,
                })
                .await?,
            ))
        }
    }

    async fn finish_source_install(
        &self,
        actor_user_id: Uuid,
        mut install: InstallPluginResult,
        intent: InstallIntent,
    ) -> Result<InstallPluginResult> {
        let actor = load_actor_context_for_user(&self.repository, actor_user_id).await?;
        let Some(task) = self
            .apply_source_selection(&actor, &install, intent)
            .await?
        else {
            return Ok(install);
        };
        install.task = task;
        let local = self
            .ready_current_node_installation(install.installation.id)
            .await?;
        install.installation = local.installation;
        install.local_artifact = local.artifact;
        Ok(install)
    }
}
