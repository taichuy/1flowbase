extern crate self as plugin_framework;

pub mod artifact_reconcile;
pub mod assignment;
pub mod capability_kind;
pub mod communication_commands;
pub mod data_model_template_contract;
pub mod data_source_contract;
pub mod data_source_package;
pub mod error;
pub mod extension_bus;
pub mod frontend_module_asset;
#[path = "host_extensions/host_contract.rs"]
pub mod host_contract;
#[path = "host_extensions/host_extension_contribution.rs"]
pub mod host_extension_contribution;
#[path = "host_extensions/host_extension_dropin.rs"]
pub mod host_extension_dropin;
#[path = "host_extensions/host_extension_registry.rs"]
pub mod host_extension_registry;
pub mod installation;
pub mod managed_schema;
pub mod manifest_v1;
pub mod network_egress_provider_contract;
pub mod network_egress_provider_package;
pub mod package_intake;
pub mod provider_contract;
pub mod provider_count_tokens_estimator;
pub mod provider_distribution_registry;
pub mod provider_package;
pub mod runtime_target;
pub mod scope_provider_contract;

pub use artifact_reconcile::*;
pub use assignment::*;
pub use capability_kind::*;
pub use data_model_template_contract::*;
pub use data_source_contract::*;
pub use data_source_package::*;
pub use error::*;
pub use extension_contracts::authentication_contract::*;
pub use extension_contracts::notification_contract::*;
pub use extension_contracts::plugin_resource_contract::*;
pub use extension_contracts::{
    SHELL_SURFACE_CONTRACT_V1, SHELL_SURFACE_MOUNT_PERMISSION, SHELL_SURFACE_POINT,
};
pub use extension_package_runtime::managed_manifest::{
    ManagedContributionExecutionBinding, ManagedContributionPayload, ManagedManifest,
};
pub use extension_package_runtime::managed_service::*;
pub use frontend_module_asset::*;
pub use host_contract::{HostContractCode, RuntimeSlotCode, StorageImplementationKind};
pub use host_extension_contribution::{
    parse_host_extension_contribution_manifest, AuthProviderContributionManifest,
    HostExtensionBootstrapPhase, HostExtensionContributionManifest,
    HostExtensionInterfaceAuthenticationManifest,
    HostExtensionInterfaceAuthenticationPrincipalProfile,
    HostExtensionInterfaceOperationAuditPolicy, HostExtensionInterfaceOperationAuthPolicy,
    HostExtensionInterfaceOperationContractManifest, HostExtensionInterfaceOperationErrorPolicy,
    HostExtensionInterfaceOperationManifest, HostExtensionInterfaceOperationMethod,
    HostExtensionMigrationManifest, HostExtensionNativeEntrypointManifest,
    HostExtensionRouteActionManifest, HostExtensionRouteManifest, HostExtensionWorkerManifest,
    HostInfrastructureProviderManifest,
};
pub use host_extension_dropin::*;
pub use host_extension_registry::{HostExtensionRegistry, RegisteredHostExtension};
pub use installation::*;
pub use managed_schema::*;
pub use manifest_v1::{
    parse_legacy_installed_plugin_manifest, parse_plugin_manifest,
    read_plugin_shell_surface_source, resolve_frontend_code_modules,
    resolve_plugin_frontend_sources, BundledSubprocess, FrontendBlockCodeModuleManifest,
    FrontendBlockContextContractManifest, FrontendBlockContributionManifest,
    FrontendBlockPermissionsManifest, FrontendModuleAssetManifest, FrontendModuleAssetRoleManifest,
    FrontendModuleBindingManifest, LegacyInstalledManifestEligibility,
    NodeContributionDependencyManifest, NodeContributionManifest, PluginExecutionMode,
    PluginManifestV1, PluginPermissionManifest, PluginRuntimeLimits, PluginRuntimeManifest,
    PluginShellSurfaceManifest, PluginShellSurfaceMenuEntryManifest,
};
pub use network_egress_provider_contract::*;
pub use network_egress_provider_package::{
    NetworkEgressProviderDefinition, NetworkEgressProviderPackage, NETWORK_EGRESS_PROVIDER_CONTRACT,
};
pub use package_intake::*;
pub use provider_contract::*;
pub use provider_package::*;
pub use runtime_target::*;
pub use scope_provider_contract::*;

pub fn crate_name() -> &'static str {
    "plugin-framework"
}

#[cfg(test)]
pub mod _tests;

pub use extension_package_runtime::plugin_settings_page::{
    read_plugin_settings_page_source, validate_plugin_settings_pages, PluginSettingsPageManifest,
};
