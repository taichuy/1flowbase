use anyhow::Result;
pub use api_host_kernel::openapi_docs::*;
use std::{
    collections::BTreeMap,
    sync::{Mutex, OnceLock},
};
pub fn build_default_api_docs_registry() -> Result<ApiDocsRegistry> {
    build_default_api_docs_registry_with_cookie_name(DEFAULT_SESSION_COOKIE_NAME)
}
pub fn build_default_api_docs_registry_with_cookie_name(
    cookie_name: &str,
) -> Result<ApiDocsRegistry> {
    use std::collections::btree_map::Entry;
    static BASES: OnceLock<Mutex<BTreeMap<String, ApiDocsRegistry>>> = OnceLock::new();
    let mut bases = BASES
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| anyhow::anyhow!("base OpenAPI registry lock poisoned"))?;
    let entry = match bases.entry(cookie_name.to_owned()) {
        Entry::Occupied(entry) => entry.into_mut(),
        Entry::Vacant(entry) => entry.insert(build_api_docs_registry_with_cookie_name(
            crate::openapi::base_document().clone(),
            cookie_name,
        )?),
    };
    Ok(entry.clone())
}

pub(crate) fn managed_docs_registry(
    cookie_name: &str,
    paths: serde_json::Map<String, serde_json::Value>,
) -> Result<ApiDocsRegistry> {
    build_default_api_docs_registry_with_cookie_name(cookie_name)?
        .with_overlay_paths(paths)?
        .with_default_cache()
}
