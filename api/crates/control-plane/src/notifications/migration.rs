pub use control_plane_contracts::notification_migration::compatible_notification_migration_types;

#[cfg(test)]
use super::*;
#[cfg(test)]
#[path = "_tests/migration.rs"]
mod tests;
