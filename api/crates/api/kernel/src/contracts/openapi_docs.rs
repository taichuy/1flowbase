#[path = "openapi_docs/cache.rs"]
mod cache;
#[path = "openapi_docs/managed_projection.rs"]
pub mod managed_projection;
#[path = "openapi_docs/scope_plan.rs"]
mod scope_plan;
pub use cache::SharedApiDocument;
use cache::{DocumentCache, EncodedApiDocument, ScopeKey};
pub(crate) use scope_plan::OperationSpecView;
use scope_plan::ScopePlan;

use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::Arc;

use anyhow::{anyhow, bail, Context, Result};
use serde::Serialize;
use serde_json::{json, Map, Value};
use utoipa::ToSchema;

const HTTP_METHODS: &[&str] = &[
    "get", "put", "post", "delete", "options", "head", "patch", "trace",
];
const DEFAULT_DOCS_SERVER_URL: &str = "/";
pub const DEFAULT_SESSION_COOKIE_NAME: &str = "flowbase_console_session";
const SESSION_COOKIE_SECURITY_SCHEME: &str = "sessionCookie";
const CSRF_HEADER_SECURITY_SCHEME: &str = "csrfHeader";
const CSRF_HEADER_NAME: &str = "x-csrf-token";
const PAT_BEARER_SECURITY_SCHEME: &str = "patBearer";
pub const DOCS_OPERATIONS_PAGE_SIZE: usize = 20;

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DocsCatalogOperation {
    pub id: String,
    pub method: String,
    pub path: String,
    pub summary: Option<String>,
    pub description: Option<String>,
    pub tags: Vec<String>,
    pub group: String,
    pub deprecated: bool,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DocsCatalogCategory {
    pub id: String,
    pub label: String,
    pub operation_count: usize,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DocsCatalogCategoryOperations {
    pub id: String,
    pub label: String,
    pub operations: Vec<DocsCatalogOperation>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DocsCatalogCategoryOperationsPage {
    pub id: String,
    pub label: String,
    pub operations: Vec<DocsCatalogOperation>,
    pub total: usize,
    pub offset: usize,
    pub limit: usize,
    pub has_more: bool,
    pub next_offset: Option<usize>,
}

#[derive(Debug, Clone, Serialize, ToSchema)]
pub struct DocsCatalog {
    pub title: String,
    pub version: String,
    pub categories: Vec<DocsCatalogCategory>,
}

#[cfg(test)]
#[path = "openapi_docs/_tests/overlay.rs"]
mod overlay_tests;

#[derive(Debug, Clone)]
struct Canonical {
    base: Arc<Value>,
    overlay: Arc<Value>,
}
impl Canonical {
    fn path_source(&self, path: &str) -> &Value {
        if self.overlay["paths"].get(path).is_some() {
            &self.overlay
        } else {
            &self.base
        }
    }
    fn path(&self, path: &str) -> &Value {
        &self.path_source(path)["paths"][path]
    }
}
#[derive(Debug, Clone)]
pub struct ApiDocsRegistry {
    catalog: Arc<DocsCatalog>,
    category_operations: Arc<HashMap<String, Arc<DocsCatalogCategoryOperations>>>,
    canonical: Canonical,
    category_plans: Arc<HashMap<String, Arc<ScopePlan>>>,
    operation_plans: Arc<HashMap<String, Arc<ScopePlan>>>,
    document_cache: Option<DocumentCache>,
}

impl ApiDocsRegistry {
    /// Enable the disposable response cache only at the asynchronous host assembly boundary.
    pub fn with_default_cache(self) -> Result<Self> {
        self.with_cache_policy(Some(cache::default_policy()?))
    }

    /// Independent, runtime-free placeholder; generation preparation replaces it before use.
    pub fn empty() -> Self {
        Self {
            catalog: Arc::new(DocsCatalog {
                title: String::new(),
                version: String::new(),
                categories: Vec::new(),
            }),
            category_operations: Default::default(),
            canonical: Canonical {
                base: Arc::new(Value::Null),
                overlay: Arc::new(Value::Null),
            },
            category_plans: Default::default(),
            operation_plans: Default::default(),
            document_cache: None,
        }
    }

    pub(crate) fn with_cache_policy(
        mut self,
        policy: Option<storage_ephemeral::ReadThroughCachePolicy>,
    ) -> Result<Self> {
        self.document_cache = policy.map(DocumentCache::new).transpose()?;
        Ok(self)
    }

    pub async fn cached_operation_spec(&self, operation_id: &str) -> Option<SharedApiDocument> {
        let plan = self.operation_plans.get(operation_id)?;
        Some(
            match &self.document_cache {
                Some(cache) => {
                    cache
                        .get_or_load(ScopeKey::Operation(operation_id.to_owned()), async {
                            EncodedApiDocument::from(plan.materialize(&self.canonical))
                        })
                        .await
                }
                None => Arc::new(EncodedApiDocument::from(plan.materialize(&self.canonical))),
            }
            .into(),
        )
    }

    pub async fn cached_category_spec(&self, category_id: &str) -> Option<SharedApiDocument> {
        let plan = self.category_plans.get(category_id)?;
        Some(
            match &self.document_cache {
                Some(cache) => {
                    cache
                        .get_or_load(ScopeKey::Category(category_id.to_owned()), async {
                            EncodedApiDocument::from(plan.materialize(&self.canonical))
                        })
                        .await
                }
                None => Arc::new(EncodedApiDocument::from(plan.materialize(&self.canonical))),
            }
            .into(),
        )
    }

    pub fn catalog(&self) -> &DocsCatalog {
        &self.catalog
    }

    pub fn operation_spec(&self, operation_id: &str) -> Option<Value> {
        self.operation_plans
            .get(operation_id)
            .map(|plan| plan.materialize(&self.canonical))
    }

    pub fn operation_spec_view(&self, operation_id: &str) -> Option<OperationSpecView<'_>> {
        self.operation_plans
            .get(operation_id)
            .map(|plan| OperationSpecView {
                canonical: &self.canonical,
                plan,
            })
    }

    pub fn operation(&self, operation_id: &str) -> Option<DocsCatalogOperation> {
        self.category_operations
            .values()
            .flat_map(|category| category.operations.iter())
            .find(|operation| operation.id == operation_id)
            .cloned()
    }

    pub fn category_operations(&self, category_id: &str) -> Option<&DocsCatalogCategoryOperations> {
        self.category_operations.get(category_id).map(Arc::as_ref)
    }

    pub fn category_spec(&self, category_id: &str) -> Option<Value> {
        self.category_plans
            .get(category_id)
            .map(|plan| plan.materialize(&self.canonical))
    }
}

pub fn build_api_docs_registry(canonical: Value) -> Result<ApiDocsRegistry> {
    build_api_docs_registry_with_cookie_name(canonical, DEFAULT_SESSION_COOKIE_NAME)
}

pub fn paginate_category_operations(
    category_operations: &DocsCatalogCategoryOperations,
    offset: usize,
    limit: usize,
) -> DocsCatalogCategoryOperationsPage {
    let total = category_operations.operations.len();
    let effective_limit = limit.max(1);
    let start = offset.min(total);
    let end = start.saturating_add(effective_limit).min(total);
    let next_offset = if end < total { Some(end) } else { None };

    DocsCatalogCategoryOperationsPage {
        id: category_operations.id.clone(),
        label: category_operations.label.clone(),
        operations: category_operations.operations[start..end].to_vec(),
        total,
        offset: start,
        limit: effective_limit,
        has_more: next_offset.is_some(),
        next_offset,
    }
}

fn normalize_docs_operation_search_text(input: &str) -> String {
    input
        .chars()
        .flat_map(char::to_lowercase)
        .filter(|character| !matches!(character, ' ' | '\t' | '\n' | '\r' | '-' | '/' | ':' | '_'))
        .collect()
}

fn operation_search_text(operation: &DocsCatalogOperation) -> String {
    normalize_docs_operation_search_text(&format!(
        "{} {} {} {} {} {}",
        operation.method,
        operation.path,
        operation.summary.as_deref().unwrap_or_default(),
        operation.description.as_deref().unwrap_or_default(),
        operation.group,
        operation.id
    ))
}

pub fn filter_category_operations(
    category_operations: &DocsCatalogCategoryOperations,
    query: Option<&str>,
) -> DocsCatalogCategoryOperations {
    let Some(normalized_query) = query.map(normalize_docs_operation_search_text) else {
        return category_operations.clone();
    };

    if normalized_query.is_empty() {
        return category_operations.clone();
    }

    DocsCatalogCategoryOperations {
        id: category_operations.id.clone(),
        label: category_operations.label.clone(),
        operations: category_operations
            .operations
            .iter()
            .filter(|operation| operation_search_text(operation).contains(&normalized_query))
            .cloned()
            .collect(),
    }
}

pub fn build_api_docs_registry_with_cookie_name(
    canonical: Value,
    cookie_name: &str,
) -> Result<ApiDocsRegistry> {
    let canonical = Canonical {
        base: Arc::new(enrich_canonical_openapi(canonical, cookie_name)?),
        overlay: Arc::new(Value::Null),
    };
    compile_registry(canonical, None)
}

impl ApiDocsRegistry {
    /// Overlay operations on native paths, retaining the native path order and metadata.
    pub fn with_overlay_paths(&self, paths: Map<String, Value>) -> Result<Self> {
        anyhow::ensure!(
            self.canonical.overlay.is_null(),
            "overlay requires a base registry"
        );
        if paths.is_empty() {
            return self.clone().with_cache_policy(None);
        }
        let mut overlay = json!({"paths": {}});
        for (path, methods) in &paths {
            let mut item = self.canonical.base["paths"]
                .get(path)
                .cloned()
                .unwrap_or_else(|| json!({}));
            item.as_object_mut()
                .context("path item must be an object")?
                .extend(
                    methods
                        .as_object()
                        .context("overlay path item must be an object")?
                        .clone(),
                );
            overlay["paths"][path] = item;
        }
        annotate_console_operation_security(overlay.as_object_mut().expect("object literal"))?;
        // Raw source views also follow response $refs. Mirror only referenced component
        // entries in the overlay; scoped projections always resolve against the shared base.
        let mut pending = BTreeSet::new();
        collect_refs(&overlay["paths"], &mut pending);
        while let Some(reference) = pending.pop_first() {
            let Some(target) = reference.strip_prefix("#/components/") else {
                continue;
            };
            let mut tokens = target.split('/').map(unescape_json_pointer_token);
            let (Some(kind), Some(name)) = (tokens.next(), tokens.next()) else {
                continue;
            };
            if overlay["components"][&kind].get(&name).is_none() {
                let Some(value) = self.canonical.base["components"][&kind].get(&name) else {
                    continue;
                };
                overlay["components"][&kind][&name] = value.clone();
                collect_refs(value, &mut pending);
            }
        }
        compile_registry(
            Canonical {
                base: self.canonical.base.clone(),
                overlay: Arc::new(overlay),
            },
            Some((self, &paths)),
        )
    }
}
fn compile_registry(
    canonical: Canonical,
    overlay_base: Option<(&ApiDocsRegistry, &Map<String, Value>)>,
) -> Result<ApiDocsRegistry> {
    let base = overlay_base.map(|(registry, _)| registry);
    let canonical_map = canonical
        .base
        .as_object()
        .context("canonical OpenAPI document must be a JSON object")?;
    let title = canonical_map
        .get("info")
        .and_then(Value::as_object)
        .and_then(|info| info.get("title"))
        .and_then(Value::as_str)
        .context("canonical OpenAPI document must contain info.title")?
        .to_string();
    let version = canonical_map
        .get("info")
        .and_then(Value::as_object)
        .and_then(|info| info.get("version"))
        .and_then(Value::as_str)
        .context("canonical OpenAPI document must contain info.version")?
        .to_string();
    canonical_map
        .get("openapi")
        .and_then(Value::as_str)
        .context("canonical OpenAPI document must contain openapi")?;

    let paths = canonical_map
        .get("paths")
        .and_then(Value::as_object)
        .context("canonical OpenAPI document must contain paths")?;

    let mut category_operations = HashMap::<String, DocsCatalogCategoryOperations>::new();
    let mut category_members = HashMap::<String, Vec<(String, String)>>::new();
    let mut category_singleton_flags = HashMap::<String, bool>::new();
    let mut category_plans = HashMap::new();
    let mut operation_plans = HashMap::new();
    let mut seen_ids = HashSet::new();

    let overlay = canonical.overlay["paths"].as_object();
    // Replacing an operationId on a singleton path can affect both its old and new category.
    let mut touched_categories = HashSet::new();
    for (path, item) in overlay.into_iter().flatten() {
        for item in paths.get(path).into_iter().chain(std::iter::once(item)) {
            for method in HTTP_METHODS {
                if let Some(id) = item[*method]["operationId"].as_str() {
                    touched_categories.insert(derive_category(path, id).0);
                }
            }
        }
    }
    let extra_paths = overlay
        .into_iter()
        .flat_map(|p| p.keys())
        .filter(|p| !paths.contains_key(*p));
    for path in paths.keys().chain(extra_paths) {
        let path_item_map = canonical
            .path(path)
            .as_object()
            .with_context(|| format!("path item `{path}` must be an object"))?;
        let edits = overlay_base
            .and_then(|(_, paths)| paths.get(path))
            .and_then(Value::as_object);
        // Path-level fields apply to every method. An explicitly replaced operation must
        // be recompiled even when JSON equality ignores a change to its field order.
        let edits_metadata =
            edits.is_some_and(|p| p.keys().any(|key| !HTTP_METHODS.contains(&key.as_str())));
        for method in HTTP_METHODS {
            let Some(operation) = path_item_map.get(*method) else {
                continue;
            };

            if should_hide_generic_runtime_model_crud(path) {
                continue;
            }

            let operation_map = operation
                .as_object()
                .with_context(|| format!("operation `{method} {path}` must be an object"))?;
            let operation_id = operation_map
                .get("operationId")
                .and_then(Value::as_str)
                .with_context(|| format!("operation `{method} {path}` must define operationId"))?;

            if !seen_ids.insert(operation_id.to_string()) {
                bail!("duplicate operationId `{operation_id}`");
            }

            let (category_id, category_label, is_singleton) = derive_category(path, operation_id);
            category_singleton_flags.insert(category_id.clone(), is_singleton);
            if let Some(b) = base.filter(|_| !touched_categories.contains(&category_id)) {
                operation_plans.insert(
                    operation_id.to_owned(),
                    b.operation_plans[operation_id].clone(),
                );
                continue;
            }
            let catalog_operation = DocsCatalogOperation {
                id: operation_id.to_string(),
                method: method.to_ascii_uppercase(),
                path: path.to_string(),
                summary: operation_map
                    .get("summary")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                description: operation_map
                    .get("description")
                    .and_then(Value::as_str)
                    .map(ToString::to_string),
                tags: extract_tags(operation),
                group: category_label.clone(),
                deprecated: operation_map
                    .get("deprecated")
                    .and_then(Value::as_bool)
                    .unwrap_or(false),
            };

            category_members
                .entry(category_id.clone())
                .or_default()
                .push((path.to_string(), (*method).to_string()));
            category_operations
                .entry(category_id.clone())
                .or_insert_with(|| DocsCatalogCategoryOperations {
                    id: category_id.clone(),
                    label: category_label.clone(),
                    operations: Vec::new(),
                })
                .operations
                .push(catalog_operation);

            let shared_plan = base
                .filter(|_| !edits_metadata && !edits.is_some_and(|p| p.contains_key(*method)))
                .map(|b| &b.operation_plans[operation_id]);
            operation_plans.insert(
                operation_id.to_string(),
                match shared_plan {
                    Some(p) => p.clone(),
                    None => Arc::new(ScopePlan::compile(
                        &canonical,
                        &[(path.to_string(), (*method).to_string())],
                    )?),
                },
            );
        }
    }

    let mut compiled_categories = HashMap::new();
    for (id, mut operations) in category_operations {
        let members = &category_members[&id];
        operations.operations.sort_by(compare_operations);
        category_plans.insert(
            id.clone(),
            Arc::new(ScopePlan::compile(&canonical, members)?),
        );
        compiled_categories.insert(id, Arc::new(operations));
    }
    if let Some(base) = base {
        for (id, ops) in base
            .category_operations
            .iter()
            .filter(|(id, _)| !touched_categories.contains(*id))
        {
            compiled_categories.insert(id.clone(), ops.clone());
            category_plans.insert(id.clone(), base.category_plans[id].clone());
        }
    }
    let mut categories = compiled_categories
        .values()
        .map(|operations| DocsCatalogCategory {
            id: operations.id.clone(),
            label: operations.label.clone(),
            operation_count: operations.operations.len(),
        })
        .collect::<Vec<_>>();
    categories.sort_by(|left, right| compare_categories(left, right, &category_singleton_flags));

    Ok(ApiDocsRegistry {
        document_cache: None,
        catalog: Arc::new(DocsCatalog {
            title,
            version,
            categories,
        }),
        category_operations: Arc::new(compiled_categories),
        canonical,
        category_plans: Arc::new(category_plans),
        operation_plans: Arc::new(operation_plans),
    })
}

fn enrich_canonical_openapi(mut canonical: Value, cookie_name: &str) -> Result<Value> {
    let canonical_map = canonical
        .as_object_mut()
        .context("canonical OpenAPI document must be a JSON object")?;

    ensure_docs_server(canonical_map);
    ensure_security_schemes(canonical_map, cookie_name)?;
    ensure_shared_crud_protocol_components(canonical_map)?;
    annotate_console_operation_security(canonical_map)?;

    Ok(canonical)
}

fn extract_tags(operation: &Value) -> Vec<String> {
    operation
        .get("tags")
        .and_then(Value::as_array)
        .map(|tags| {
            tags.iter()
                .filter_map(Value::as_str)
                .map(ToString::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn derive_category(path: &str, operation_id: &str) -> (String, String, bool) {
    let segments = path
        .split('/')
        .filter(|segment| !segment.is_empty())
        .collect::<Vec<_>>();

    match segments.as_slice() {
        ["api", "ex", ..] => (
            "workflow_extensions".to_string(),
            "Workflow Extensions".to_string(),
            false,
        ),
        ["api", category, ..] if !category.starts_with('{') => {
            let category = (*category).to_string();
            (category.clone(), category, false)
        }
        _ => (format!("single:{operation_id}"), path.to_string(), true),
    }
}

fn should_hide_generic_runtime_model_crud(path: &str) -> bool {
    matches!(
        path,
        "/api/runtime/models/{model_code}/list"
            | "/api/runtime/models/{model_code}/get/{id}"
            | "/api/runtime/models/{model_code}/create"
            | "/api/runtime/models/{model_code}/update/{id}"
            | "/api/runtime/models/{model_code}/delete/{id}"
    )
}

fn compare_operations(
    left: &DocsCatalogOperation,
    right: &DocsCatalogOperation,
) -> std::cmp::Ordering {
    left.path
        .cmp(&right.path)
        .then_with(|| left.method.cmp(&right.method))
        .then_with(|| left.id.cmp(&right.id))
}

fn compare_categories(
    left: &DocsCatalogCategory,
    right: &DocsCatalogCategory,
    singleton_flags: &HashMap<String, bool>,
) -> std::cmp::Ordering {
    let left_is_singleton = singleton_flags.get(&left.id).copied().unwrap_or(false);
    let right_is_singleton = singleton_flags.get(&right.id).copied().unwrap_or(false);

    left_is_singleton
        .cmp(&right_is_singleton)
        .then_with(|| left.label.cmp(&right.label))
        .then_with(|| left.id.cmp(&right.id))
}

fn ensure_docs_server(canonical_map: &mut Map<String, Value>) {
    let has_servers = canonical_map
        .get("servers")
        .and_then(Value::as_array)
        .map(|servers| !servers.is_empty())
        .unwrap_or(false);

    if !has_servers {
        canonical_map.insert(
            "servers".to_string(),
            json!([
                {
                    "url": DEFAULT_DOCS_SERVER_URL,
                    "description": "Current API server"
                }
            ]),
        );
    }
}

fn ensure_security_schemes(
    canonical_map: &mut Map<String, Value>,
    cookie_name: &str,
) -> Result<()> {
    ensure_session_security_schemes(canonical_map, cookie_name)?;
    let components = canonical_map
        .entry("components".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("components must be an object")?;
    let security_schemes = components
        .entry("securitySchemes".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("components.securitySchemes must be an object")?;

    security_schemes
        .entry(PAT_BEARER_SECURITY_SCHEME.to_string())
        .or_insert_with(|| {
            json!({
                "type": "http",
                "scheme": "bearer",
                "bearerFormat": "pat_ user API key",
                "description": "Use Authorization: Bearer pat_... for user API key requests. PAT requests use the bound user's role permissions and do not require CSRF."
            })
        });

    Ok(())
}

pub fn ensure_session_security_schemes(
    canonical_map: &mut Map<String, Value>,
    cookie_name: &str,
) -> Result<()> {
    let components = canonical_map
        .entry("components".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("components must be an object")?;
    let security_schemes = components
        .entry("securitySchemes".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("components.securitySchemes must be an object")?;

    security_schemes
        .entry(SESSION_COOKIE_SECURITY_SCHEME.to_string())
        .or_insert_with(|| {
            json!({
                "type": "apiKey",
                "in": "cookie",
                "name": cookie_name,
                "description": "Current login session sent automatically by the browser."
            })
        });
    security_schemes
        .entry(CSRF_HEADER_SECURITY_SCHEME.to_string())
        .or_insert_with(|| {
            json!({
                "type": "apiKey",
                "in": "header",
                "name": CSRF_HEADER_NAME,
                "description": "CSRF token required when using the current login session."
            })
        });

    Ok(())
}

fn ensure_shared_crud_protocol_components(canonical_map: &mut Map<String, Value>) -> Result<()> {
    let components = canonical_map
        .entry("components".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("components must be an object")?;
    let parameters = components
        .entry("parameters".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("components.parameters must be an object")?;
    parameters
        .entry("CrudFilter".to_string())
        .or_insert_with(|| {
            json!({
                "name": "filter",
                "in": "query",
                "required": false,
                "schema": { "type": "string" },
                "description": "JSON filter expression. Supports field operators such as $eq, $ne, $gt, $gte, $lt, $lte, $includes, $notIncludes and $in. URL-encode the JSON string in query parameters."
            })
        });
    parameters.entry("CrudSort".to_string()).or_insert_with(|| {
        json!({
            "name": "sort",
            "in": "query",
            "required": false,
            "schema": { "type": "string" },
            "description": "Sort expression using field:asc or field:desc."
        })
    });
    parameters.entry("CrudPage".to_string()).or_insert_with(|| {
        json!({
            "name": "page",
            "in": "query",
            "required": false,
            "schema": { "type": "integer", "minimum": 1, "default": 1 },
            "description": "Page number."
        })
    });
    parameters
        .entry("CrudPageSize".to_string())
        .or_insert_with(|| {
            json!({
                "name": "page_size",
                "in": "query",
                "required": false,
                "schema": { "type": "integer", "minimum": 1, "default": 20 },
                "description": "Page size."
            })
        });

    let schemas = components
        .entry("schemas".to_string())
        .or_insert_with(|| Value::Object(Map::new()))
        .as_object_mut()
        .context("components.schemas must be an object")?;
    schemas
        .entry("CrudBatchSelection".to_string())
        .or_insert_with(|| {
            json!({
                "type": "object",
                "properties": {
                    "filterByTk": {
                        "oneOf": [
                            { "type": "string" },
                            { "type": "array", "items": { "type": "string" } }
                        ],
                        "description": "Selected primary key value or values."
                    },
                    "filter": {
                        "type": "object",
                        "additionalProperties": true,
                        "description": "JSON filter expression for conditional batch operations."
                    }
                }
            })
        });

    Ok(())
}

fn annotate_console_operation_security(canonical_map: &mut Map<String, Value>) -> Result<()> {
    let paths = canonical_map
        .get_mut("paths")
        .and_then(Value::as_object_mut)
        .context("canonical OpenAPI document must contain paths")?;

    for (path, path_item) in paths {
        if !path.starts_with("/api/console/") {
            continue;
        }

        let path_item_map = path_item
            .as_object_mut()
            .with_context(|| format!("path item `{path}` must be an object"))?;

        for method in HTTP_METHODS {
            let Some(operation) = path_item_map.get_mut(*method) else {
                continue;
            };
            let operation_map = operation
                .as_object_mut()
                .with_context(|| format!("operation `{method} {path}` must be an object"))?;

            operation_map
                .entry("security".to_string())
                .or_insert_with(|| derive_console_security_requirement(method));
        }
    }

    Ok(())
}

fn derive_console_security_requirement(method: &str) -> Value {
    if requires_csrf(method) {
        json!([
            {
                SESSION_COOKIE_SECURITY_SCHEME: [],
                CSRF_HEADER_SECURITY_SCHEME: []
            },
            {
                PAT_BEARER_SECURITY_SCHEME: []
            }
        ])
    } else {
        json!([
            {
                SESSION_COOKIE_SECURITY_SCHEME: []
            },
            {
                PAT_BEARER_SECURITY_SCHEME: []
            }
        ])
    }
}

fn requires_csrf(method: &str) -> bool {
    !matches!(method, "get" | "head" | "options")
}

pub fn collect_refs(value: &Value, refs: &mut BTreeSet<String>) {
    match value {
        Value::Object(map) => {
            if let Some(target) = map.get("$ref").and_then(Value::as_str) {
                refs.insert(target.to_string());
            }
            for nested in map.values() {
                collect_refs(nested, refs);
            }
        }
        Value::Array(items) => {
            for item in items {
                collect_refs(item, refs);
            }
        }
        _ => {}
    }
}

fn collect_scoped_security_requirements(
    canonical: &Canonical,
    scoped_operations: &[(String, String)],
) -> Result<Vec<Value>> {
    let default_security = canonical.base.get("security").and_then(Value::as_array);
    let mut collected = Vec::new();
    let mut seen = BTreeSet::new();

    for (path, method) in scoped_operations {
        let path_item_map = canonical
            .path(path)
            .as_object()
            .with_context(|| format!("path `{path}` not found in canonical document"))?;
        let operation = path_item_map.get(method).with_context(|| {
            format!("operation `{method} {path}` not found in canonical document")
        })?;
        let requirements = operation
            .get("security")
            .and_then(Value::as_array)
            .or(default_security);

        let Some(requirements) = requirements else {
            continue;
        };

        for requirement in requirements {
            let signature = serde_json::to_string(requirement)?;
            if seen.insert(signature) {
                collected.push(requirement.clone());
            }
        }
    }

    Ok(collected)
}

fn collect_security_scheme_names(requirements: &[Value]) -> BTreeSet<String> {
    let mut scheme_names = BTreeSet::new();

    for requirement in requirements {
        let Some(requirement_map) = requirement.as_object() else {
            continue;
        };

        scheme_names.extend(requirement_map.keys().cloned());
    }

    scheme_names
}

fn unescape_json_pointer_token(token: &str) -> String {
    token.replace("~1", "/").replace("~0", "~")
}
