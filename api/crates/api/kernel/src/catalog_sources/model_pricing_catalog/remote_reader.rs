use super::{validate_catalog_rules, ApiError, PricingRuleBody};
use control_plane::errors::ControlPlaneError;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

#[cfg(test)]
#[path = "_tests/remote_reader.rs"]
mod tests;

// The official feed publishes first-party pages. Custom feeds own their scope.
const COMMUNITY_INDEX: &str = "https://raw.githubusercontent.com/taichuy/1flowbase-official-plugins/main/model-pricing/catalog/v1/index.json";
// Match the official plugin repository's scripts/model-pricing/sync.mjs PROVIDERS.
// None checks shard eligibility; a concrete ID must also belong to the vendor's family.
fn native_target(code: &str, model: Option<&str>) -> bool {
    let prefixes: &[&str] = match code.to_ascii_lowercase().as_str() {
        "openai" => return model.is_none_or(|id| !id.to_ascii_lowercase().starts_with("ft:")),
        "anthropic" | "google" | "xai" => return true,
        "mistral" => &[
            "mistral",
            "ministral",
            "codestral",
            "devstral",
            "pixtral",
            "magistral",
            "voxtral",
            "leanstral",
            "labs-leanstral",
            "open-mi",
        ],
        "cohere" => &["command", "c4ai", "aya", "north"],
        "deepseek" => &["deepseek"],
        "alibaba" => &["qwen", "qwq"],
        "zai" => &["glm"],
        "kimi" => &["kimi", "moonshot"],
        "minimax" => &["minimax", "abab"],
        "volcengine" => &["doubao"],
        "tencent" => &["hy", "hunyuan"],
        "stepfun" => &["step"],
        _ => return false,
    };
    model.is_none_or(|id| {
        let id = id.to_ascii_lowercase();
        prefixes.iter().any(|prefix| id.starts_with(prefix))
    })
}

pub struct PricingSyncPage {
    number: usize,
    entries: Option<Vec<SearchEntry>>,
}

#[derive(Debug, Deserialize)]
struct Index {
    schema_version: String,
    catalog_version: String,
    currency_code: String,
    total_rules: usize,
    pages: Vec<PageReference>,
    search_index: Option<SearchReference>,
    #[serde(default)]
    search_shards: Vec<SearchShardReference>,
}

#[derive(Debug, Deserialize)]
struct PageReference {
    page: usize,
    rule_count: usize,
    checksum: String,
    locator: String,
}

#[derive(Debug, Deserialize)]
struct SearchReference {
    schema_version: String,
    entry_count: usize,
    checksum: String,
    locator: String,
}

#[derive(Debug, Deserialize)]
struct SearchShardReference {
    #[serde(flatten)]
    document: SearchReference,
    provider_codes: Vec<String>,
    pages: Vec<usize>,
}

#[derive(Debug, Deserialize)]
struct Page {
    schema_version: String,
    catalog_version: String,
    currency_code: String,
    page: usize,
    rules: Vec<PricingRuleBody>,
}

#[derive(Debug, Deserialize)]
struct SearchIndex {
    schema_version: String,
    catalog_version: String,
    entries: Vec<SearchEntry>,
}

#[derive(Debug, Deserialize)]
struct SearchEntry {
    id: Uuid,
    provider_code: String,
    upstream_model_id: String,
    catalog_page: SearchPageReference,
}

#[derive(Debug, Deserialize)]
struct SearchPageReference {
    page: usize,
    checksum: String,
    locator: String,
}

// Own only the small index and a shared HTTP client, never the complete rule catalog.
pub struct RemotePricingCatalogReader {
    client: reqwest::Client,
    index_url: String,
    index: Index,
}

fn invalid(field: &'static str) -> ApiError {
    ControlPlaneError::InvalidInput(field).into()
}

fn verify_checksum(bytes: &[u8], expected: &str, error: &'static str) -> Result<(), ApiError> {
    let actual = format!("sha256:{:x}", base16ct::HexDisplay(&Sha256::digest(bytes)));
    if actual != expected {
        return Err(ControlPlaneError::Conflict(error).into());
    }
    Ok(())
}

impl RemotePricingCatalogReader {
    pub async fn open(client: &reqwest::Client, index_url: &str) -> Result<Self, ApiError> {
        let bytes = fetch_document(client, index_url, 512 * 1024).await?;
        let index: Index = serde_json::from_slice(&bytes)?;
        if index.schema_version != "1flowbase.model-pricing-index/v2"
            || index.currency_code != "USD"
            || index.pages.len() > 1_000
            || index.total_rules > 100_000
        {
            return Err(invalid("pricing_catalog_index"));
        }
        let prefix = index_url
            .strip_suffix("index.json")
            .ok_or_else(|| invalid("pricing_catalog_index_url"))?;
        let mut total = 0usize;
        for (position, reference) in index.pages.iter().enumerate() {
            let number = position + 1;
            if reference.page != number
                || reference.locator != format!("{prefix}pages/{number}.json")
            {
                return Err(invalid("pricing_catalog_page_locator"));
            }
            total = total
                .checked_add(reference.rule_count)
                .ok_or_else(|| invalid("pricing_catalog_rule_count"))?;
        }
        if total != index.total_rules {
            return Err(invalid("pricing_catalog_rule_count"));
        }
        if !index.search_shards.is_empty() {
            let mut expected_page = 1usize;
            let mut shard_total = 0usize;
            for (position, shard) in index.search_shards.iter().enumerate() {
                if shard.document.schema_version != "1flowbase.model-pricing-search/v2"
                    || shard.document.locator != format!("{prefix}search/{}.json", position + 1)
                    || shard.pages.is_empty()
                    || shard.provider_codes.is_empty()
                {
                    return Err(invalid("pricing_catalog_search_shard"));
                }
                let mut count = 0usize;
                for number in &shard.pages {
                    if *number != expected_page {
                        return Err(invalid("pricing_catalog_search_shard"));
                    }
                    let page = index
                        .pages
                        .get(number - 1)
                        .ok_or_else(|| invalid("pricing_catalog_search_shard"))?;
                    count += page.rule_count;
                    expected_page += 1;
                }
                if count != shard.document.entry_count {
                    return Err(invalid("pricing_catalog_search_shard"));
                }
                shard_total += count;
            }
            if expected_page != index.pages.len() + 1 || shard_total != index.total_rules {
                return Err(invalid("pricing_catalog_search_shard"));
            }
        }
        Ok(Self {
            client: client.clone(),
            index_url: index_url.to_owned(),
            index,
        })
    }

    pub fn native_only(&self) -> bool {
        self.index_url == COMMUNITY_INDEX
    }

    pub async fn sync_pages(
        &self,
        installed: &HashSet<(String, String)>,
    ) -> Result<(Vec<PricingSyncPage>, usize), ApiError> {
        if !self.native_only() {
            return Ok((
                (1..=self.page_count())
                    .map(|number| PricingSyncPage {
                        number,
                        entries: None,
                    })
                    .collect(),
                0,
            ));
        }
        let mut pages = std::collections::BTreeMap::<usize, Vec<SearchEntry>>::new();
        let mut unchanged = 0;
        for entry in self.search_index(None).await?.entries {
            if installed.contains(&(entry.provider_code.clone(), entry.upstream_model_id.clone())) {
                unchanged += 1;
            } else {
                pages
                    .entry(entry.catalog_page.page)
                    .or_default()
                    .push(entry);
            }
        }
        Ok((
            pages
                .into_iter()
                .map(|(number, entries)| PricingSyncPage {
                    number,
                    entries: Some(entries),
                })
                .collect(),
            unchanged,
        ))
    }

    pub async fn read_sync_page(
        &self,
        page: &PricingSyncPage,
    ) -> Result<Vec<PricingRuleBody>, ApiError> {
        match &page.entries {
            Some(entries) => self.selected(&entries.iter().collect::<Vec<_>>()).await,
            None => self.read_page(page.number).await,
        }
    }

    pub fn catalog_version(&self) -> &str {
        &self.index.catalog_version
    }
    pub fn page_count(&self) -> usize {
        self.index.pages.len()
    }

    pub async fn read_page(&self, number: usize) -> Result<Vec<PricingRuleBody>, ApiError> {
        let reference = number
            .checked_sub(1)
            .and_then(|i| self.index.pages.get(i))
            .ok_or_else(|| invalid("pricing_catalog_page"))?;
        let bytes = fetch_document(&self.client, &reference.locator, 2 * 1024 * 1024).await?;
        verify_checksum(
            &bytes,
            &reference.checksum,
            "pricing_catalog_page_checksum_mismatch",
        )?;
        let page: Page = serde_json::from_slice(&bytes)?;
        if page.schema_version != "1flowbase.model-pricing-page/v2"
            || page.catalog_version != self.index.catalog_version
            || page.currency_code != "USD"
            || page.page != number
            || page.rules.len() != reference.rule_count
        {
            return Err(invalid("pricing_catalog_page"));
        }
        validate_catalog_rules(&page.rules)?;
        Ok(page.rules)
    }

    async fn read_search_document(
        &self,
        reference: &SearchReference,
        limit: usize,
    ) -> Result<SearchIndex, ApiError> {
        let bytes = fetch_document(&self.client, &reference.locator, limit).await?;
        verify_checksum(
            &bytes,
            &reference.checksum,
            "pricing_catalog_search_checksum_mismatch",
        )?;
        let search: SearchIndex = serde_json::from_slice(&bytes)?;
        if search.schema_version != reference.schema_version
            || search.catalog_version != self.index.catalog_version
            || search.entries.len() != reference.entry_count
        {
            return Err(invalid("pricing_catalog_search_index"));
        }
        Ok(search)
    }

    async fn read_search_shard(
        &self,
        shard: &SearchShardReference,
    ) -> Result<Vec<SearchEntry>, ApiError> {
        let search = self
            .read_search_document(&shard.document, 2 * 1024 * 1024)
            .await?;
        let providers: std::collections::BTreeSet<_> = search
            .entries
            .iter()
            .map(|entry| entry.provider_code.to_lowercase())
            .collect();
        let declared: std::collections::BTreeSet<_> = shard
            .provider_codes
            .iter()
            .map(|code| code.to_lowercase())
            .collect();
        if providers != declared
            || search
                .entries
                .iter()
                .any(|entry| !shard.pages.contains(&entry.catalog_page.page))
        {
            return Err(invalid("pricing_catalog_search_shard"));
        }
        Ok(search.entries)
    }

    async fn search_index(&self, provider: Option<&str>) -> Result<SearchIndex, ApiError> {
        let (mut search, expected_pages) = if self.index.search_shards.is_empty() {
            // A v2 source may still publish only the original complete metadata snapshot.
            let reference = self
                .index
                .search_index
                .as_ref()
                .ok_or_else(|| invalid("pricing_catalog_search_index"))?;
            let prefix = self
                .index_url
                .strip_suffix("index.json")
                .ok_or_else(|| invalid("pricing_catalog_index_url"))?;
            if reference.schema_version != "1flowbase.model-pricing-search/v2"
                || reference.entry_count != self.index.total_rules
                || reference.locator != format!("{prefix}search-index.json")
            {
                return Err(invalid("pricing_catalog_search_index"));
            }
            (
                self.read_search_document(reference, 64 * 1024 * 1024)
                    .await?,
                (1..=self.page_count()).collect::<HashSet<_>>(),
            )
        } else {
            let shards: Vec<_> = self
                .index
                .search_shards
                .iter()
                .filter(|shard| {
                    shard.provider_codes.iter().any(|code| {
                        (!self.native_only() || native_target(code, None))
                            && provider.is_none_or(|filter| code.to_lowercase().contains(filter))
                    })
                })
                .collect();
            let expected_pages = shards
                .iter()
                .flat_map(|shard| shard.pages.iter().copied())
                .collect::<HashSet<_>>();
            let mut entries = Vec::new();
            for batch in shards.chunks(4) {
                let mut requests = Vec::with_capacity(batch.len());
                for shard in batch {
                    requests.push(self.read_search_shard(shard));
                }
                for result in futures_util::future::try_join_all(requests).await? {
                    entries.extend(result);
                }
            }
            (
                SearchIndex {
                    schema_version: "1flowbase.model-pricing-search/v2".to_owned(),
                    catalog_version: self.index.catalog_version.clone(),
                    entries,
                },
                expected_pages,
            )
        };
        let mut ids = HashSet::new();
        let mut page_counts = vec![0usize; self.page_count()];
        let mut previous_page = 0;
        for entry in &search.entries {
            let page = entry
                .catalog_page
                .page
                .checked_sub(1)
                .and_then(|i| self.index.pages.get(i))
                .ok_or_else(|| invalid("pricing_catalog_search_page"))?;
            if entry.catalog_page.page < previous_page
                || entry.catalog_page.checksum != page.checksum
                || entry.catalog_page.locator != page.locator
                || !ids.insert(entry.id)
            {
                return Err(invalid("pricing_catalog_search_page"));
            }
            previous_page = page.page;
            page_counts[page.page - 1] += 1;
        }
        if self.index.pages.iter().any(|page| {
            page_counts[page.page - 1]
                != if expected_pages.contains(&page.page) {
                    page.rule_count
                } else {
                    0
                }
        }) {
            return Err(invalid("pricing_catalog_search_count"));
        }
        // Validate entire shards before removing adjacent resellers on mixed pages.
        if self.native_only() {
            search.entries.retain(|entry| {
                native_target(&entry.provider_code, Some(&entry.upstream_model_id))
            });
        }
        Ok(search)
    }

    async fn selected(&self, selected: &[&SearchEntry]) -> Result<Vec<PricingRuleBody>, ApiError> {
        let mut rules = HashMap::new();
        let pages: std::collections::BTreeSet<_> = selected
            .iter()
            .map(|entry| entry.catalog_page.page)
            .collect();
        let selected_pages: HashMap<_, _> = selected
            .iter()
            .map(|entry| (entry.id, entry.catalog_page.page))
            .collect();
        for number in pages {
            for rule in self.read_page(number).await? {
                let id = rule.id.ok_or_else(|| invalid("pricing_catalog_id"))?;
                if let Some(expected_page) = selected_pages.get(&id) {
                    if *expected_page != number {
                        return Err(invalid("pricing_catalog_search_page"));
                    }
                    if rules.insert(id, rule).is_some() {
                        return Err(invalid("pricing_catalog_duplicate_standard"));
                    }
                }
            }
        }
        let mut result = Vec::with_capacity(selected.len());
        for entry in selected {
            let rule = rules
                .remove(&entry.id)
                .ok_or_else(|| invalid("pricing_catalog_search_result_missing"))?;
            if rule.provider_code.to_lowercase() != entry.provider_code.to_lowercase()
                || rule.upstream_model_id.to_lowercase() != entry.upstream_model_id.to_lowercase()
            {
                return Err(invalid("pricing_catalog_search_identity"));
            }
            result.push(rule);
        }
        validate_catalog_rules(&result)?;
        Ok(result)
    }

    // Old mixed catalogs need logical pagination. The current publisher groups only
    // first-party models, so the index alone gives the total and the physical page.
    fn can_browse_pages(&self) -> bool {
        !self.native_only()
            || (!self.index.search_shards.is_empty()
                && self
                    .index
                    .search_shards
                    .iter()
                    .flat_map(|shard| &shard.provider_codes)
                    .all(|code| native_target(code, None)))
    }

    pub async fn count(
        &self,
        provider: Option<&str>,
        model: Option<&str>,
    ) -> Result<usize, ApiError> {
        let provider = normalized_filter(provider);
        let model = normalized_filter(model);
        if provider.is_none() && model.is_none() && self.can_browse_pages() {
            return Ok(self.index.total_rules);
        }
        Ok(self
            .search_index(provider.as_deref())
            .await?
            .entries
            .iter()
            .filter(|entry| matches_filters(entry, provider.as_deref(), model.as_deref()))
            .count())
    }

    pub async fn query(
        &self,
        provider: Option<&str>,
        model: Option<&str>,
        page: usize,
        page_size: usize,
    ) -> Result<(Vec<PricingRuleBody>, usize), ApiError> {
        let provider = normalized_filter(provider);
        let model = normalized_filter(model);
        let page_size = page_size.clamp(1, 100);
        let offset = page.max(1).saturating_sub(1).saturating_mul(page_size);
        if provider.is_none() && model.is_none() && self.can_browse_pages() {
            let end = offset.saturating_add(page_size);
            let mut start = 0usize;
            let mut selected = Vec::with_capacity(page_size);
            for reference in &self.index.pages {
                let next = start + reference.rule_count;
                if start < end && next > offset {
                    selected.extend(
                        self.read_page(reference.page)
                            .await?
                            .into_iter()
                            .skip(offset.saturating_sub(start))
                            .take(end.min(next) - offset.max(start)),
                    );
                }
                start = next;
                if start >= end {
                    break;
                }
            }
            if self.native_only()
                && selected
                    .iter()
                    .any(|rule| !native_target(&rule.provider_code, Some(&rule.upstream_model_id)))
            {
                return Err(invalid("pricing_catalog_page"));
            }
            validate_catalog_rules(&selected)?;
            return Ok((selected, self.index.total_rules));
        }
        let search = self.search_index(provider.as_deref()).await?;
        let matches: Vec<_> = search
            .entries
            .iter()
            .filter(|entry| matches_filters(entry, provider.as_deref(), model.as_deref()))
            .collect();
        let total = matches.len();
        let selected: Vec<_> = matches.into_iter().skip(offset).take(page_size).collect();
        Ok((self.selected(&selected).await?, total))
    }

    pub async fn select_ids(&self, ids: &[Uuid]) -> Result<Vec<PricingRuleBody>, ApiError> {
        let wanted: HashSet<_> = ids.iter().copied().collect();
        if wanted.len() != ids.len() {
            return Err(invalid("pricing_catalog_id"));
        }
        if ids.is_empty() {
            return Ok(Vec::new());
        }
        let search = self.search_index(None).await?;
        let selected: Vec<_> = search
            .entries
            .iter()
            .filter(|entry| wanted.contains(&entry.id))
            .collect();
        if selected.len() != ids.len() {
            return Err(invalid("pricing_catalog_id"));
        }
        self.selected(&selected).await
    }
}

fn normalized_filter(value: Option<&str>) -> Option<String> {
    value
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .map(str::to_lowercase)
}

fn matches_filters(entry: &SearchEntry, provider: Option<&str>, model: Option<&str>) -> bool {
    provider.is_none_or(|p| entry.provider_code.to_lowercase().contains(p))
        && model.is_none_or(|m| entry.upstream_model_id.to_lowercase().contains(m))
}

// The observer is scoped to one sync future. Concurrent jobs and ordinary catalog
// reads never share callbacks, even when Tokio moves a task across worker threads.
tokio::task_local! {
    static OBSERVER: Box<dyn Fn(PricingDownloadEvent) + Send + Sync>;
}

pub async fn observe_pricing_downloads<T>(
    observer: impl Fn(PricingDownloadEvent) + Send + Sync + 'static,
    work: impl std::future::Future<Output = T>,
) -> T {
    OBSERVER.scope(Box::new(observer), work).await
}

#[derive(Clone, serde::Serialize, utoipa::ToSchema)]
pub struct PricingDownloadEvent {
    pub document: String,
    pub attempt: usize,
    pub max_retries: usize,
    pub retry_after_ms: Option<u64>,
    pub reason: String,
}

fn retry_after(value: &str) -> Option<u64> {
    if let Ok(seconds) = value.parse::<u64>() {
        return Some(seconds);
    }
    let format = time::macros::format_description!(
        "[weekday repr:short], [day] [month repr:short] [year] [hour]:[minute]:[second] GMT"
    );
    let at = time::PrimitiveDateTime::parse(value, format)
        .ok()?
        .assume_utc();
    Some((at.unix_timestamp() - time::OffsetDateTime::now_utc().unix_timestamp()).max(0) as u64)
}

async fn fetch_document(
    client: &reqwest::Client,
    url: &str,
    size_limit: usize,
) -> Result<Vec<u8>, ApiError> {
    // Browsing retains its short retry budget. Only a user-started job waits for backoff.
    let job = OBSERVER.try_with(|_| ()).is_ok();
    let delays: &[u64] = if job {
        &[1000, 2000, 4000]
    } else {
        &[200, 400]
    };
    let mut attempt = 0;
    loop {
        let mut requested = None;
        let error = match fetch_document_once(client, url, size_limit, &mut requested).await {
            Ok(bytes) => return Ok(bytes),
            Err(error) => error,
        };
        let http = error.0.downcast_ref::<reqwest::Error>();
        let retryable = http.is_some_and(|e| {
            e.is_timeout()
                || e.is_connect()
                || e.is_body()
                || e.is_decode()
                || e.status()
                    .is_some_and(|s| matches!(s.as_u16(), 408 | 429 | 500 | 502 | 503 | 504))
                || (e.is_request() && !e.is_redirect() && !e.is_builder())
        });
        // Don't violate a long server cooldown or suspend a job indefinitely.
        let delay = delays
            .get(attempt)
            .filter(|_| retryable && requested.unwrap_or(0) <= 60)
            .map(|base| (*base).max(requested.unwrap_or(0) * 1000));
        let _ = OBSERVER.try_with(|notify| {
            let document = url
                .split(['?', '#'])
                .next()
                .unwrap_or_default()
                .rsplit_once('/')
                .map(|(base, file)| {
                    let kind = base.rsplit('/').next().unwrap_or_default();
                    if matches!(kind, "pages" | "search") {
                        format!("{kind}/{file}")
                    } else {
                        file.to_owned()
                    }
                })
                .unwrap_or_default();
            notify(PricingDownloadEvent {
                document,
                attempt: attempt + usize::from(delay.is_some()),
                max_retries: delays.len(),
                retry_after_ms: delay,
                reason: match http {
                    Some(e) if e.is_timeout() => "timeout".into(),
                    Some(e) => e
                        .status()
                        .map(|s| format!("HTTP {}", s.as_u16()))
                        .unwrap_or_else(|| "network".into()),
                    None => "invalid".into(),
                },
            });
        });
        let Some(ms) = delay else { return Err(error) };
        tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
        attempt += 1;
    }
}

async fn fetch_document_once(
    client: &reqwest::Client,
    url: &str,
    size_limit: usize,
    requested: &mut Option<u64>,
) -> Result<Vec<u8>, ApiError> {
    let response = client.get(url).send().await?;
    *requested = response
        .headers()
        .get(reqwest::header::RETRY_AFTER)
        .and_then(|v| v.to_str().ok())
        .and_then(retry_after);
    let mut response = response.error_for_status()?;
    if response
        .content_length()
        .is_some_and(|size| size > size_limit as u64)
    {
        return Err(invalid("pricing_catalog_too_large"));
    }
    let mut bytes = Vec::new();
    while let Some(chunk) = response.chunk().await? {
        if chunk.len() > size_limit.saturating_sub(bytes.len()) {
            return Err(invalid("pricing_catalog_too_large"));
        }
        bytes.extend_from_slice(&chunk);
    }
    Ok(bytes)
}
