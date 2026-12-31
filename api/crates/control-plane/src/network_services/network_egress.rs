#[path = "network_egress/proxy_edit.rs"]
mod proxy_edit;
pub use proxy_edit::{NetworkEgressProxyView, UpdateNetworkEgressProxyCommand};

use anyhow::Result;
use plugin_framework::{
    EgressAvailability, NetworkEgressProviderPackage, PluginFormFieldSchema, PluginFormSchema,
    PluginFrameworkError, NETWORK_EGRESS_PROVIDER_CONTRACT,
};
use serde_json::{Map, Value};
use std::collections::HashSet;
use time::OffsetDateTime;
use uuid::Uuid;

use crate::{
    audit::audit_log,
    errors::ControlPlaneError,
    network_egress_pool::{ensure_global_network_egress_pool, GLOBAL_NETWORK_EGRESS_POOL_ID},
    ports::{
        CreateNetworkEgressProviderInput, NetworkEgressPoolRepository, NetworkEgressRepository,
        NetworkEgressRuntimePort, NetworkEgressSecretResolver, PluginRepository,
        RecordNetworkEgressSyncFailureInput, ReplaceNetworkEgressProjectionInput,
        UpdateNetworkEgressProviderLifecycleInput,
    },
};

pub struct CreateNetworkEgressProviderCommand {
    pub actor_user_id: Uuid,
    pub installation_id: Uuid,
    pub display_name: String,
    pub description: String,
    /// Plugin-defined configuration. It is immediately encrypted by the registry and never
    /// projected back into a DTO.
    pub secret_json: Value,
}

pub struct UpdateNetworkEgressProviderLifecycleCommand {
    pub actor_user_id: Uuid,
    pub provider_id: Uuid,
    pub lifecycle: domain::NetworkEgressProviderLifecycle,
}

/// A user-facing proxy creation.  It deliberately accepts a proxy type rather than an
/// installation id: Core resolves the installed extension and attaches every parsed egress to
/// the single global pool as one server-side action.
pub struct CreateNetworkEgressProxyCommand {
    pub actor_user_id: Uuid,
    pub provider_code: String,
    pub display_name: String,
    pub description: String,
    pub config: Value,
}

#[derive(Debug, Clone)]
pub struct NetworkEgressProviderView {
    pub provider: domain::NetworkEgressProviderRecord,
    pub egresses: Vec<domain::NetworkEgressProjectionRecord>,
}

#[derive(Debug, Clone)]
pub struct NetworkEgressProviderTypeView {
    /// Built-in types are supplied by Core; extension types point to their installed artifact.
    pub installation_id: Option<Uuid>,
    pub provider_code: String,
    pub display_name: String,
    pub form_schema: PluginFormSchema,
}

pub struct NetworkEgressProviderService<R, H, S> {
    repository: R,
    runtime: H,
    secret_resolver: S,
    secret_master_key: String,
    node_id: String,
}

impl<R, H, S> NetworkEgressProviderService<R, H, S>
where
    R: NetworkEgressRepository + NetworkEgressPoolRepository + PluginRepository,
    H: NetworkEgressRuntimePort,
    S: NetworkEgressSecretResolver,
{
    pub fn new(
        repository: R,
        runtime: H,
        secret_resolver: S,
        secret_master_key: String,
        node_id: String,
    ) -> Self {
        Self {
            repository,
            runtime,
            secret_resolver,
            secret_master_key,
            node_id,
        }
    }

    pub async fn list(&self) -> Result<Vec<NetworkEgressProviderView>> {
        let providers = self.repository.list_network_egress_providers().await?;
        let mut views = Vec::with_capacity(providers.len());
        for provider in providers {
            let egresses = self
                .repository
                .list_network_egress_projections(provider.id)
                .await?;
            views.push(NetworkEgressProviderView { provider, egresses });
        }
        Ok(views)
    }

    /// The catalog is derived from installed artifacts, never from the frontend or registry
    /// listing. A package remains selectable even while its extension desired-state is disabled:
    /// an egress instance owns its own lifecycle.
    pub async fn list_types(&self) -> Result<Vec<NetworkEgressProviderTypeView>> {
        let mut types = vec![
            builtin_static_proxy_type(domain::StaticProxyProtocol::Http),
            builtin_static_proxy_type(domain::StaticProxyProtocol::Socks5),
        ];
        let mut installations = self.repository.list_installations().await?;
        installations.sort_by(|left, right| {
            plugin_version_order(&right.plugin_version, &left.plugin_version)
                .then_with(|| right.id.cmp(&left.id))
        });
        let mut selected_provider_codes = HashSet::new();
        for installation in installations {
            if installation.contract_version != NETWORK_EGRESS_PROVIDER_CONTRACT
                || installation.metadata_json["plugin_type"] != "network_egress_provider"
            {
                continue;
            }
            let Some(local) = self
                .repository
                .get_local_installation(&self.node_id, installation.id)
                .await?
            else {
                continue;
            };
            if !local.artifact.artifact_status.is_ready() || !local.artifact.is_current {
                continue;
            }
            let package = load_egress_package(&local)?;
            if !selected_provider_codes.insert(package.provider.provider_code.clone()) {
                continue;
            }
            types.push(NetworkEgressProviderTypeView {
                installation_id: Some(installation.id),
                provider_code: package.provider.provider_code,
                display_name: package.provider.display_name,
                form_schema: package.provider.form_schema,
            });
        }
        types.sort_by(|left, right| left.display_name.cmp(&right.display_name));
        Ok(types)
    }

    pub async fn create(
        &self,
        command: CreateNetworkEgressProviderCommand,
    ) -> Result<NetworkEgressProviderView> {
        let display_name = required_text(&command.display_name, "display_name")?;
        let description = command.description.trim().to_string();
        let installation = self
            .repository
            .get_installation(command.installation_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("plugin_installation"))?;
        if installation.contract_version != NETWORK_EGRESS_PROVIDER_CONTRACT
            || installation.metadata_json["plugin_type"] != "network_egress_provider"
        {
            return Err(ControlPlaneError::InvalidInput("installation_id").into());
        }
        let local = self
            .repository
            .get_local_installation(&self.node_id, command.installation_id)
            .await?
            .ok_or(ControlPlaneError::Conflict(
                "network_egress_provider_unavailable",
            ))?;
        if !local.artifact.artifact_status.is_ready() || !local.artifact.is_current {
            return Err(ControlPlaneError::Conflict("network_egress_provider_not_current").into());
        }
        let package = load_egress_package(&local)?;
        let secret_json =
            validate_instance_config(&package.provider.form_schema, command.secret_json)?;
        let extension_family = domain::ExtensionCatalogIdentity::new(
            installation.category,
            installation.organization.clone(),
            installation.provider_code.clone(),
        )
        .ok_or(ControlPlaneError::InvalidInput("installation_id"))?;
        let provider_id = Uuid::now_v7();
        let secret_ref = format!("secret://system/network-egress/{provider_id}");

        let provider = self
            .repository
            .create_network_egress_provider(&CreateNetworkEgressProviderInput {
                provider_id,
                extension_family: Some(extension_family),
                provider_code: package.provider.provider_code,
                display_name,
                description,
                secret_ref,
                lifecycle: domain::NetworkEgressProviderLifecycle::Active,
                actor_user_id: command.actor_user_id,
            })
            .await?;
        self.repository
            .upsert_network_egress_provider_secret(
                &crate::ports::UpsertNetworkEgressProviderSecretInput {
                    provider_id,
                    secret_ref: provider.secret_ref.clone(),
                    plaintext_secret_json: secret_json,
                    master_key: self.secret_master_key.clone(),
                    secret_version: 1,
                },
            )
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                None,
                Some(command.actor_user_id),
                "network_egress_provider",
                Some(provider.id),
                "network_egress_provider.created",
                serde_json::json!({
                    "extension_family": provider
                        .extension_family
                        .as_ref()
                        .map(domain::ExtensionCatalogIdentity::catalog_id),
                    "lifecycle": provider.lifecycle.as_str()
                }),
            ))
            .await?;
        match self.sync(command.actor_user_id, provider.id).await {
            Ok(view) => Ok(view),
            Err(error) => {
                let cleanup = self
                    .runtime
                    .unload_network_egress_provider(provider.id)
                    .await;
                self.repository
                    .delete_network_egress_provider(provider.id)
                    .await?;
                match cleanup {
                    Ok(()) => Err(error),
                    Err(cleanup_error) => Err(error.context(format!(
                        "network egress provider cleanup also failed: {cleanup_error}"
                    ))),
                }
            }
        }
    }

    pub async fn create_proxy(
        &self,
        command: CreateNetworkEgressProxyCommand,
    ) -> Result<NetworkEgressProviderView> {
        let provider_code = required_text(&command.provider_code, "provider_code")?;
        if let Some(protocol) = domain::StaticProxyProtocol::from_provider_code(&provider_code) {
            return self.create_static_proxy(command, protocol).await;
        }
        let proxy_type = self
            .list_types()
            .await?
            .into_iter()
            .find(|proxy_type| proxy_type.provider_code == provider_code)
            .ok_or(ControlPlaneError::InvalidInput("provider_code"))?;
        let installation_id = proxy_type
            .installation_id
            .ok_or(ControlPlaneError::InvalidInput("provider_code"))?;
        let provider = self
            .create(CreateNetworkEgressProviderCommand {
                actor_user_id: command.actor_user_id,
                installation_id,
                display_name: command.display_name,
                description: command.description,
                secret_json: command.config,
            })
            .await?;
        if provider.provider.health_status != domain::NetworkEgressHealthStatus::Healthy {
            return Err(ControlPlaneError::Conflict("network_egress_proxy_parse_failed").into());
        }
        let pool =
            ensure_global_network_egress_pool(&self.repository, command.actor_user_id).await?;
        for (sequence, egress) in provider.egresses.iter().enumerate() {
            self.repository
                .create_network_egress_pool_member(
                    &crate::ports::CreateNetworkEgressPoolMemberInput {
                        member_id: Uuid::now_v7(),
                        pool_id: pool.id,
                        provider_id: provider.provider.id,
                        provider_egress_key: egress.provider_egress_key.clone(),
                        enabled: egress.availability == "available",
                        sequence: sequence as i32,
                        actor_user_id: command.actor_user_id,
                    },
                )
                .await?;
        }
        self.repository
            .append_audit_log(&audit_log(
                None,
                Some(command.actor_user_id),
                "network_egress_pool",
                Some(GLOBAL_NETWORK_EGRESS_POOL_ID),
                "network_egress_pool.members_added",
                serde_json::json!({ "provider_id": provider.provider.id }),
            ))
            .await?;
        Ok(provider)
    }

    async fn create_static_proxy(
        &self,
        command: CreateNetworkEgressProxyCommand,
        protocol: domain::StaticProxyProtocol,
    ) -> Result<NetworkEgressProviderView> {
        let config = validate_instance_config(
            &builtin_static_proxy_type(protocol).form_schema,
            command.config,
        )?;
        let host = required_text(config["host"].as_str().unwrap_or_default(), "host")?;
        if host.contains(['/', '@', ':']) || host.chars().any(char::is_whitespace) {
            return Err(ControlPlaneError::InvalidInput("host").into());
        }
        let port = config["port"]
            .as_str()
            .ok_or(ControlPlaneError::InvalidInput("port"))?
            .parse::<u16>()
            .ok()
            .filter(|port| *port > 0)
            .ok_or(ControlPlaneError::InvalidInput("port"))?;
        let display_name = required_text(&command.display_name, "display_name")?;
        let provider_id = Uuid::now_v7();
        let pool =
            ensure_global_network_egress_pool(&self.repository, command.actor_user_id).await?;
        self.repository
            .create_static_proxy_pool_member(&crate::ports::CreateStaticProxyPoolMemberInput {
                protocol,
                provider_id,
                member_id: Uuid::now_v7(),
                pool_id: pool.id,
                display_name,
                description: command.description,
                secret_ref: format!("secret://system/network-egress/{provider_id}"),
                plaintext_secret_json: serde_json::json!({
                    "host": host,
                    "port": port,
                    "username": config["username"].as_str().unwrap_or_default(),
                    "password": config["password"].as_str().unwrap_or_default(),
                }),
                master_key: self.secret_master_key.clone(),
                enabled: true,
                sequence: 0,
                synchronized_at: OffsetDateTime::now_utc(),
                actor_user_id: command.actor_user_id,
            })
            .await?;
        let provider = self
            .repository
            .get_network_egress_provider(provider_id)
            .await?
            .expect("static HTTP proxy is persisted with its provider");
        let egresses = self
            .repository
            .list_network_egress_projections(provider_id)
            .await?;
        Ok(NetworkEgressProviderView { provider, egresses })
    }

    pub async fn update_lifecycle(
        &self,
        command: UpdateNetworkEgressProviderLifecycleCommand,
    ) -> Result<NetworkEgressProviderView> {
        let provider = self
            .repository
            .update_network_egress_provider_lifecycle(&UpdateNetworkEgressProviderLifecycleInput {
                provider_id: command.provider_id,
                lifecycle: command.lifecycle,
                actor_user_id: command.actor_user_id,
            })
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                None,
                Some(command.actor_user_id),
                "network_egress_provider",
                Some(provider.id),
                "network_egress_provider.lifecycle_updated",
                serde_json::json!({ "lifecycle": provider.lifecycle.as_str() }),
            ))
            .await?;
        let egresses = self
            .repository
            .list_network_egress_projections(provider.id)
            .await?;
        Ok(NetworkEgressProviderView { provider, egresses })
    }

    pub async fn activate_version(&self, installation_id: Uuid) -> Result<()> {
        let target = self
            .repository
            .get_local_installation(&self.node_id, installation_id)
            .await?
            .filter(|installation| {
                installation.artifact.artifact_status.is_ready()
                    && installation.contract_version == NETWORK_EGRESS_PROVIDER_CONTRACT
            })
            .ok_or(ControlPlaneError::Conflict(
                "network_egress_plugin_version_unavailable",
            ))?;
        let target_family = domain::ExtensionCatalogIdentity::new(
            target.category,
            target.organization.clone(),
            target.provider_code.clone(),
        )
        .ok_or(ControlPlaneError::InvalidInput("installation_id"))?;
        let mut preflighted_provider_count = 0usize;
        for provider in self
            .repository
            .list_network_egress_providers()
            .await?
            .into_iter()
            .filter(|provider| provider.extension_family.as_ref() == Some(&target_family))
        {
            let secret = self
                .secret_resolver
                .resolve_for_runner(&provider)
                .await?
                .ok_or(ControlPlaneError::Conflict(
                    "network_egress_provider_secret_unavailable",
                ))?;
            if let Err(error) = self
                .runtime
                .preflight_network_egresses(provider.id, &target, secret)
                .await
            {
                tracing::warn!(
                    provider_id = %provider.id,
                    installation_id = %installation_id,
                    plugin_version = %target.plugin_version,
                    error = %error,
                    "network egress plugin version preflight failed"
                );
                return Err(ControlPlaneError::Conflict(
                    "network_egress_plugin_version_preflight_failed",
                )
                .into());
            }
            preflighted_provider_count += 1;
        }
        self.repository
            .select_network_egress_current(&self.node_id, installation_id)
            .await?
            .ok_or(ControlPlaneError::Conflict(
                "network_egress_plugin_version_unavailable",
            ))?;
        tracing::info!(
            installation_id = %installation_id,
            plugin_version = %target.plugin_version,
            extension_family = %target_family.catalog_id(),
            preflighted_provider_count,
            "network egress plugin version activated"
        );
        Ok(())
    }

    pub async fn sync(
        &self,
        actor_user_id: Uuid,
        provider_id: Uuid,
    ) -> Result<NetworkEgressProviderView> {
        let provider = self
            .repository
            .get_network_egress_provider(provider_id)
            .await?
            .ok_or(ControlPlaneError::NotFound("network_egress_provider"))?;
        if provider.lifecycle != domain::NetworkEgressProviderLifecycle::Active {
            return Err(ControlPlaneError::Conflict("network_egress_provider_not_active").into());
        }
        let sync_at = OffsetDateTime::now_utc();
        let extension_family =
            provider
                .extension_family
                .as_ref()
                .ok_or(ControlPlaneError::InvalidInput(
                    "network_egress_provider_type",
                ))?;
        let local_installation = self
            .repository
            .get_current_local_installation(&self.node_id, extension_family)
            .await?
            .ok_or(ControlPlaneError::Conflict(
                "network_egress_provider_unavailable",
            ))?;
        if local_installation.contract_version != NETWORK_EGRESS_PROVIDER_CONTRACT {
            return Err(ControlPlaneError::InvalidInput("installation_id").into());
        }
        let secret = self
            .secret_resolver
            .resolve_for_runner(&provider)
            .await
            .map_err(|_| ControlPlaneError::Conflict("network_egress_provider_secret_unavailable"))?
            .ok_or(ControlPlaneError::Conflict(
                "network_egress_provider_secret_unavailable",
            ))?;
        let descriptors = match self
            .runtime
            .sync_network_egresses(provider_id, &local_installation, secret)
            .await
        {
            Ok(descriptors) => descriptors,
            Err(error) => {
                let failure = network_egress_sync_failure(&error);
                self.repository
                    .record_network_egress_sync_failure(&RecordNetworkEgressSyncFailureInput {
                        provider_id,
                        last_sync_error: failure.code.to_string(),
                        synchronized_at: sync_at,
                        actor_user_id,
                    })
                    .await?;
                self.repository
                    .append_audit_log(&audit_log(
                        None,
                        Some(actor_user_id),
                        "network_egress_provider",
                        Some(provider_id),
                        "network_egress_provider.sync_failed",
                        serde_json::json!({ "reason": failure.code }),
                    ))
                    .await?;
                return Err(anyhow::Error::new(ControlPlaneError::Conflict(
                    "network_egress_proxy_parse_failed",
                ))
                .context(failure.message));
            }
        };
        let egresses = descriptors
            .into_iter()
            .map(|descriptor| domain::NetworkEgressProjectionRecord {
                provider_id,
                provider_egress_key: descriptor.provider_egress_key,
                display_name: descriptor.display_name,
                region: descriptor.region,
                tags: descriptor.tags.unwrap_or_default(),
                availability: match descriptor.availability {
                    EgressAvailability::Available => "available".to_string(),
                    EgressAvailability::Unavailable => "unavailable".to_string(),
                },
                synced_at: sync_at,
            })
            .collect::<Vec<_>>();
        let provider = self
            .repository
            .replace_network_egress_projection(&ReplaceNetworkEgressProjectionInput {
                provider_id,
                health_status: domain::NetworkEgressHealthStatus::Healthy,
                last_sync_error: None,
                synchronized_at: sync_at,
                egresses: egresses.clone(),
                actor_user_id,
            })
            .await?;
        self.repository
            .append_audit_log(&audit_log(
                None,
                Some(actor_user_id),
                "network_egress_provider",
                Some(provider_id),
                "network_egress_provider.synced",
                serde_json::json!({ "egress_count": egresses.len() }),
            ))
            .await?;
        Ok(NetworkEgressProviderView { provider, egresses })
    }
}

struct NetworkEgressSyncFailure {
    code: &'static str,
    message: &'static str,
}

fn network_egress_sync_failure(error: &anyhow::Error) -> NetworkEgressSyncFailure {
    let provider_code =
        error
            .downcast_ref::<PluginFrameworkError>()
            .and_then(|error| match error {
                PluginFrameworkError::RuntimeContract { error } => error
                    .provider_details
                    .as_ref()
                    .and_then(|details| details.get("code"))
                    .and_then(Value::as_str),
                _ => None,
            });
    match provider_code {
        Some("network_egress_subscription_unavailable") => NetworkEgressSyncFailure {
            code: "network_egress_subscription_unavailable",
            message: "the proxy subscription could not be fetched or read",
        },
        Some("network_egress_subscription_invalid") => NetworkEgressSyncFailure {
            code: "network_egress_subscription_invalid",
            message: "the proxy subscription must be a supported YAML configuration",
        },
        Some("network_egress_proxy_invalid") => NetworkEgressSyncFailure {
            code: "network_egress_proxy_invalid",
            message: "the proxy subscription contains an unsupported or invalid proxy node",
        },
        _ => NetworkEgressSyncFailure {
            code: "network_egress_sync_failed",
            message: "the proxy subscription could not be synchronized",
        },
    }
}

fn plugin_version_order(left: &str, right: &str) -> std::cmp::Ordering {
    match (semver::Version::parse(left), semver::Version::parse(right)) {
        (Ok(left), Ok(right)) => left.cmp(&right),
        _ => left.cmp(right),
    }
}

fn builtin_static_proxy_type(
    protocol: domain::StaticProxyProtocol,
) -> NetworkEgressProviderTypeView {
    let required_text = |key: &str, label: &str| PluginFormFieldSchema {
        read_only: None,
        value_template: None,
        key: key.to_string(),
        label: label.to_string(),
        field_type: "string".to_string(),
        control: None,
        group: None,
        order: None,
        advanced: None,
        required: Some(true),
        send_mode: None,
        enabled_by_default: None,
        description: None,
        placeholder: None,
        default_value: None,
        min: None,
        max: None,
        step: None,
        precision: None,
        unit: None,
        options: Vec::new(),
        visible_when: Vec::new(),
        disabled_when: Vec::new(),
    };
    let mut username = required_text("username", "Username");
    username.required = Some(false);
    let mut password = required_text("password", "Password");
    password.required = Some(false);
    NetworkEgressProviderTypeView {
        installation_id: None,
        provider_code: protocol.provider_code().to_string(),
        display_name: protocol.label().to_string(),
        form_schema: PluginFormSchema {
            schema_version: "1flowbase.plugin.form/v1".to_string(),
            title: None,
            description: None,
            fields: vec![
                required_text("host", "Hostname or IP"),
                required_text("port", "Port"),
                username,
                password,
            ],
        },
    }
}

fn required_text(value: &str, field: &'static str) -> Result<String> {
    let value = value.trim();
    if value.is_empty() {
        return Err(ControlPlaneError::InvalidInput(field).into());
    }
    Ok(value.to_string())
}

fn load_egress_package(
    installation: &domain::LocalPluginInstallationRecord,
) -> Result<NetworkEgressProviderPackage> {
    let path = installation
        .local_path()
        .ok_or(ControlPlaneError::Conflict("plugin_artifact_path_missing"))?;
    NetworkEgressProviderPackage::load_from_dir(path)
        .map_err(|_| ControlPlaneError::InvalidInput("network_egress_provider_package").into())
}

fn validate_instance_config(schema: &PluginFormSchema, value: Value) -> Result<Value> {
    let object = value
        .as_object()
        .ok_or(ControlPlaneError::InvalidInput("config"))?;
    let declared = schema
        .fields
        .iter()
        .map(|field| field.key.as_str())
        .collect::<std::collections::HashSet<_>>();
    if object.keys().any(|key| !declared.contains(key.as_str())) {
        return Err(ControlPlaneError::InvalidInput("config").into());
    }
    let mut validated = Map::new();
    for field in &schema.fields {
        let value = object.get(&field.key);
        if field.required.unwrap_or(false) && value.is_none() {
            return Err(ControlPlaneError::InvalidInput("config").into());
        }
        let Some(value) = value else { continue };
        let text = value
            .as_str()
            .map(str::trim)
            .filter(|text| !text.is_empty());
        let Some(text) = text else {
            if field.required.unwrap_or(false) {
                return Err(ControlPlaneError::InvalidInput("config").into());
            }
            continue;
        };
        if text.len() > 4096 {
            return Err(ControlPlaneError::InvalidInput("config").into());
        }
        validated.insert(field.key.clone(), Value::String(text.to_string()));
    }
    Ok(Value::Object(validated))
}

#[cfg(test)]
mod tests {
    use super::{builtin_static_proxy_type, network_egress_sync_failure, validate_instance_config};
    use plugin_framework::{
        provider_contract::{ProviderRuntimeError, ProviderRuntimeErrorKind},
        PluginFrameworkError,
    };
    use serde_json::json;

    #[test]
    fn ac_nc_global_pool_catalog_includes_the_builtin_http_proxy_type() {
        let proxy_type = builtin_static_proxy_type(domain::StaticProxyProtocol::Http);
        assert_eq!(proxy_type.provider_code, "builtin_static_http");
        assert!(proxy_type.installation_id.is_none());
        assert_eq!(
            proxy_type
                .form_schema
                .fields
                .iter()
                .map(|field| field.key.as_str())
                .collect::<Vec<_>>(),
            vec!["host", "port", "username", "password"]
        );
    }

    #[test]
    fn ac_proxy_save_normalizes_optional_blank_config_fields() {
        let config = validate_instance_config(
            &builtin_static_proxy_type(domain::StaticProxyProtocol::Http).form_schema,
            json!({
                "host": " 198.65.36.212 ",
                "port": " 37867 ",
                "username": "  ",
                "password": ""
            }),
        )
        .expect("optional blank fields should be omitted before persistence");

        assert_eq!(config, json!({ "host": "198.65.36.212", "port": "37867" }));
    }

    #[test]
    fn ac_proxy_save_rejects_blank_required_config_fields() {
        let error = validate_instance_config(
            &builtin_static_proxy_type(domain::StaticProxyProtocol::Http).form_schema,
            json!({ "host": "", "port": "37867" }),
        )
        .expect_err("blank required fields must still reject saving");

        assert_eq!(error.to_string(), "invalid input: config");
    }

    #[test]
    fn subscription_format_error_is_provider_neutral() {
        let error = anyhow::Error::from(PluginFrameworkError::runtime(
            ProviderRuntimeError::new(ProviderRuntimeErrorKind::ProviderInvalidResponse, "private")
                .with_provider_details(json!({"code":"network_egress_subscription_invalid"})),
        ));
        let failure = network_egress_sync_failure(&error);
        assert_eq!(failure.code, "network_egress_subscription_invalid");
        assert_eq!(
            failure.message,
            "the proxy subscription must be a supported YAML configuration"
        );
    }

    #[test]
    fn ac_clash_sync_preserves_only_the_safe_provider_failure_code() {
        let error = anyhow::Error::from(PluginFrameworkError::runtime(
            ProviderRuntimeError::new(
                ProviderRuntimeErrorKind::ProviderInvalidResponse,
                "provider rejected the operation",
            )
            .with_provider_details(json!({
                "code": "network_egress_proxy_invalid",
                "message": "ignored-untrusted-detail"
            })),
        ));

        let failure = network_egress_sync_failure(&error);

        assert_eq!(failure.code, "network_egress_proxy_invalid");
        assert_eq!(
            failure.message,
            "the proxy subscription contains an unsupported or invalid proxy node"
        );
    }
}
