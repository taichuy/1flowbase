use std::{
    fs,
    io::{BufRead, BufReader},
    path::Path,
};

use sha2::{Digest, Sha256};

use super::{
    Deserialize, FrameworkResult, HashSet, PluginExecutionMode, PluginFrameworkError,
    PluginManifestV1, PluginPermissionManifest,
};

pub(super) fn deny() -> String {
    "deny".to_owned()
}

#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BundledSubprocess {
    pub path: String,
    pub sha256: String,
}

impl PluginPermissionManifest {
    pub fn bundled_subprocess_warnings(&self) -> Vec<String> {
        self.bundled_allowlist
            .iter()
            .map(|entry| format!("bundled_allowlist:{}:{}", entry.path, entry.sha256))
            .collect()
    }

    pub(super) fn validate_subprocess(&self, manifest: &PluginManifestV1) -> FrameworkResult<()> {
        match self.subprocess.as_str() {
            "deny" if self.bundled_allowlist.is_empty() => return Ok(()),
            "bundled_allowlist" if !self.bundled_allowlist.is_empty()
                && manifest.trust_level == "verified_official"
                && manifest.execution_mode != PluginExecutionMode::DeclarativeOnly => {}
            _ => return Err(PluginFrameworkError::invalid_provider_package(
                "permissions.subprocess requires deny or verified_official with a nonempty bundled_allowlist",
            )),
        }
        let mut paths = HashSet::new();
        for entry in &self.bundled_allowlist {
            let valid_path = entry.path.split('/').all(|part| {
                !part.is_empty()
                    && !part.ends_with('.')
                    && part
                        .bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            });
            if !valid_path
                || entry.path.eq_ignore_ascii_case(&manifest.runtime.entry)
                || !paths.insert(entry.path.to_ascii_lowercase())
                || !entry.sha256.strip_prefix("sha256:").is_some_and(|hex| {
                    hex.len() == 64
                        && hex
                            .bytes()
                            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
                })
            {
                return Err(PluginFrameworkError::invalid_provider_package(
                    "bundled_allowlist requires distinct package-relative paths and lowercase sha256 digests",
                ));
            }
        }
        Ok(())
    }

    /// Check each component before opening; a link inside the package is not a bundled file.
    pub fn verify_bundled_subprocesses(&self, root: &Path) -> FrameworkResult<()> {
        for entry in &self.bundled_allowlist {
            let mut path = root.to_path_buf();
            let mut components = entry.path.split('/').peekable();
            while let Some(part) = components.next() {
                path.push(part);
                let metadata = fs::symlink_metadata(&path)
                    .map_err(|e| PluginFrameworkError::io(Some(&path), e.to_string()))?;
                let expected_type = if components.peek().is_some() {
                    metadata.is_dir()
                } else {
                    metadata.is_file()
                };
                if !expected_type {
                    return Err(PluginFrameworkError::invalid_provider_package(
                        "bundled subprocess must be a regular file without links",
                    ));
                }
            }
            let mut hash = Sha256::new();
            let io_error = |e: std::io::Error| PluginFrameworkError::io(Some(&path), e.to_string());
            let mut reader = BufReader::new(fs::File::open(&path).map_err(io_error)?);
            loop {
                let bytes = reader.fill_buf().map_err(io_error)?;
                if bytes.is_empty() {
                    break;
                }
                hash.update(bytes);
                let len = bytes.len();
                reader.consume(len);
            }
            if format!("sha256:{:x}", base16ct::HexDisplay(&hash.finalize())) != entry.sha256 {
                return Err(PluginFrameworkError::invalid_provider_package(
                    "bundled subprocess sha256 mismatch",
                ));
            }
        }
        Ok(())
    }
}
