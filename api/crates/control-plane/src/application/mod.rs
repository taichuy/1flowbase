use std::{
    collections::{HashMap, HashSet},
    sync::{Arc, Mutex},
};

use anyhow::Result;
use async_trait::async_trait;
use uuid::Uuid;

use crate::{
    audit::audit_log,
    errors::ControlPlaneError,
    ports::{
        ApplicationArchiveRelease, ApplicationArchiveReleaseDigest,
        ApplicationEnvironmentVariableInput, ApplicationManagementPage, ApplicationManagementQuery,
        ApplicationManagementRepository, ApplicationRepository, CreateApplicationInput,
        CreateApplicationTagInput, CreateWorkflowTriggerConfig, DeleteApplicationInput,
        JsDependencyRepository, ReplaceApplicationEnvironmentVariablesInput,
        ReplaceApplicationJsDependencySelectionInput, ReplaceInstallationJsDependenciesInput,
        UpdateApplicationInput,
    },
};

#[cfg(test)]
mod _tests;
mod archive;
mod authorization;
pub mod console_policy_migration;
mod operations;
pub(crate) use authorization::{
    application_visibility_plan, authorize_application_operation, authorize_workspace_operation,
    paired_access_plan,
};
pub use operations::ApplicationOperation;

pub use archive::{
    validate_archive_application_count, ApplicationArchiveApplication, ApplicationArchiveEntry,
    ApplicationArchiveImportOutcome, ApplicationArchiveImportSelection, ApplicationArchivePackage,
    ApplicationArchivePartialImport, ApplicationArchivePreviewEntry, ApplicationArchiveService,
    ExportApplicationArchiveCommand, ImportApplicationArchiveCommand,
    PreviewApplicationArchiveCommand, WorkflowTriggerTemplateConfig,
    APPLICATION_ARCHIVE_SCHEMA_VERSION,
};

pub struct CreateApplicationCommand {
    pub actor_user_id: Uuid,
    pub application_type: domain::ApplicationType,
    pub workflow_trigger_type: Option<domain::WorkflowTriggerType>,
    pub workflow_trigger_config: Option<CreateWorkflowTriggerConfig>,
    pub name: String,
    pub description: String,
    pub icon: Option<String>,
    pub icon_type: Option<String>,
    pub icon_background: Option<String>,
}

pub struct UpdateApplicationCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub name: String,
    pub description: String,
    pub tag_ids: Vec<Uuid>,
    pub icon: Option<String>,
    pub icon_type: Option<String>,
    pub icon_background: Option<String>,
}

pub struct DeleteApplicationCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
}

pub struct CreateApplicationTagCommand {
    pub actor_user_id: Uuid,
    pub name: String,
}

pub struct ReplaceApplicationEnvironmentVariablesCommand {
    pub actor_user_id: Uuid,
    pub application_id: Uuid,
    pub variables: Vec<ApplicationEnvironmentVariableInput>,
}

mod application_service;
mod in_memory_repository;
mod validation_policy;

pub use application_service::ApplicationService;
pub use in_memory_repository::InMemoryApplicationRepository;
use validation_policy::*;
