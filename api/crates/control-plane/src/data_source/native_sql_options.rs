use std::{fs, io::ErrorKind, path::Path};

use anyhow::Result;
use plugin_framework::{DataSourcePackage, PluginFrameworkError};
use uuid::Uuid;

use crate::errors::ControlPlaneError;

// Request-local only. A mismatched instance must neither trigger a package read
// nor rule out a later instance with the correct provider.
pub(super) enum SqlInstallation {
    Pending { provider: String, path: String },
    Supported(String),
    Skip,
}

impl SqlInstallation {
    pub(super) fn resolve(
        id: Uuid,
        result: Result<domain::LocalPluginInstallationRecord>,
    ) -> Result<Self> {
        let local = match result {
            Ok(local) => local,
            Err(error)
                if matches!(
                    error.downcast_ref::<ControlPlaneError>(),
                    Some(ControlPlaneError::PluginUnavailable)
                ) =>
            {
                tracing::warn!(installation_id = %id, "Skipping unavailable local SQL artifact");
                return Ok(Self::Skip);
            }
            Err(error) => return Err(error),
        };
        if local.desired_state == domain::PluginDesiredState::Disabled
            || local.availability_status() != domain::PluginAvailabilityStatus::Available
            || local.contract_version != "1flowbase.data_source/v1"
        {
            return Ok(Self::Skip);
        }
        let Some(path) = local.artifact.local_path else {
            tracing::warn!(installation_id = %id, "Missing local SQL artifact path");
            return Ok(Self::Skip);
        };
        Ok(Self::Pending {
            provider: local.installation.provider_code,
            path,
        })
    }

    pub(super) async fn supports(&mut self, id: Uuid, source: &str) -> Result<bool> {
        let (provider, path) = match self {
            Self::Skip => return Ok(false),
            Self::Supported(provider) => return Ok(provider.as_str() == source),
            Self::Pending { provider, path } if provider.as_str() == source => {
                (std::mem::take(provider), std::mem::take(path))
            }
            Self::Pending { .. } => return Ok(false),
        };
        let supported =
            tokio::task::spawn_blocking(move || probe_package(id, Path::new(&path))).await??;
        *self = if supported {
            Self::Supported(provider)
        } else {
            Self::Skip
        };
        Ok(supported)
    }
}

fn probe_package(id: Uuid, root: &Path) -> Result<bool> {
    let error = match DataSourcePackage::load_from_dir(root) {
        Ok(package) => return Ok(package.supports_native_sql()),
        Err(error) => error,
    };
    // The loader uses is_dir() and stringifies I/O errors. Confirm a missing
    // or malformed path with typed metadata rather than matching OS messages.
    match &error {
        PluginFrameworkError::InvalidProviderPackage { .. } => {
            // is_dir() also returns false on permission and device failures.
            let _ = checked_metadata(root)?;
        }
        PluginFrameworkError::Serialization { .. } => {}
        PluginFrameworkError::Io {
            path: Some(path), ..
        } if path.starts_with(root) => {
            if let Some(metadata) = checked_metadata(path)? {
                // A directory in place of a required YAML file is a bad package.
                if !metadata.is_dir() || path.extension().is_none_or(|ext| ext != "yaml") {
                    return Err(error.into());
                }
            }
        }
        _ => return Err(error.into()),
    }
    tracing::warn!(installation_id = %id, reason = ?error.kind(), "Skipping invalid local SQL package");
    Ok(false)
}

fn checked_metadata(path: &Path) -> std::io::Result<Option<fs::Metadata>> {
    match fs::metadata(path) {
        Ok(metadata) => Ok(Some(metadata)),
        Err(error) if matches!(error.kind(), ErrorKind::NotFound | ErrorKind::NotADirectory) => {
            Ok(None)
        }
        Err(error) => Err(error),
    }
}
