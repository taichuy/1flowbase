use std::collections::{BTreeMap, BTreeSet};

use anyhow::{anyhow, Result};
use async_trait::async_trait;
use control_plane_contracts::{
    console_policy_migration::{
        validate_console_policy_migration_actor_previews, ConsolePolicyMigrationActorPreview,
        ConsolePolicyMigrationActorRoleBinding,
    },
    ports::{
        AuthRepository, CreateWorkspaceRoleInput, ReplaceRoleConsolePolicyInput,
        ReplaceRoleDataPolicyInput, ReplaceWorkspaceConsoleSettingsOrderInput,
        RoleConsolePolicyMigrationCutoverMarker, RoleConsolePolicyMigrationCutoverState,
        RoleConsolePolicyMigrationGrantInventory, RoleConsolePolicyMigrationRehearsalInput,
        RoleConsolePolicyMigrationRepository, RoleConsolePolicyMigrationSource,
        RoleConsolePolicyReader, RoleDataPolicyDefaultsInput, RoleRepository,
        UpdateWorkspaceRoleInput, WorkspaceConsoleSettingsOrder,
    },
    ControlPlaneContractError as ControlPlaneError,
};
use domain::{ActorContext, AuditLogRecord, RoleScopeKind};
use serde_json::Value;
use sqlx::{Postgres, Row, Transaction};
use uuid::Uuid;

use crate::{
    mappers::role_mapper::PgRoleMapper,
    repositories::{
        find_role_by_code, permission_codes_for_role, stored_role_from_row,
        tenant_id_for_workspace, workspace_id_for_user, PgControlPlaneStore,
    },
};

#[path = "role_repository/application_scope.rs"]
mod application_scope;
#[path = "role_repository/console_policy.rs"]
mod console_policy;
#[path = "role_repository/data_policy.rs"]
mod data_policy;
#[path = "role_repository/permission_sync.rs"]
mod permission_sync;
#[path = "role_repository/policy_migration.rs"]
mod policy_migration;
#[path = "role_repository/role_store.rs"]
mod role_store;

use console_policy::replace_role_console_policy_rows;
use data_policy::{
    data_policy_scope_from_db, insert_default_role_data_policy, optional_data_policy_scope_from_db,
};

#[cfg(test)]
pub(crate) use application_scope::role_application_scope_by_id;
pub(crate) use application_scope::role_application_scopes_by_ids;
pub(crate) use console_policy::{role_console_policies_by_ids, role_console_policy_by_id};

pub(crate) use permission_sync::{
    seed_admin_console_policy, sync_console_permission_catalog_in_transaction,
};
