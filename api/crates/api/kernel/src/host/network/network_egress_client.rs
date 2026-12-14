use anyhow::{Context, Result};
use control_plane::{
    network_egress_pool::NetworkEgressPoolService,
    network_egress_route::NetworkEgressRouteService,
    network_egress_secret::ProviderRegistryNetworkEgressSecretResolver,
    ports::{NetworkEgressRepository, NetworkEgressSecretResolver, PluginRepository},
};
use reqwest::{Client, Proxy};

pub fn ensure_rustls_ring_provider() {
    let _ = rustls::crypto::ring::default_provider().install_default();
}

use storage_durable_postgres::MainDurableStore;
use url::Url;
use uuid::Uuid;

use crate::provider_runtime::ApiProviderRuntime;

struct NetworkEgressHttpRequestLeaseReleaser(NetworkEgressExecutionScope);

struct NetworkEgressScopeRelease {
    runtime: ApiProviderRuntime,
    provider_id: Uuid,
    /// Host-private identity for the exact lease this scope owns. It is never exposed through
    /// the consumer client or model-provider invocation context.
    lease_id: String,
}

impl NetworkEgressScopeRelease {
    async fn release(self) -> Result<()> {
        self.runtime
            .release_network_egress_http_forward_proxy(self.provider_id, &self.lease_id)
            .await
            .context("configured network egress provider did not release its proxy lease")
    }

    fn release_after_cancellation(self) {
        let provider_id = self.provider_id;
        match tokio::runtime::Handle::try_current() {
            Ok(handle) => {
                handle.spawn(async move {
                    if self.release().await.is_err() {
                        tracing::warn!(
                            %provider_id,
                            "network egress lease release after cancellation failed"
                        );
                    }
                });
            }
            Err(_) => tracing::warn!(
                %provider_id,
                "network egress lease was dropped outside a Tokio runtime"
            ),
        }
    }
}

#[async_trait::async_trait]
impl orchestration_runtime::execution_engine::HttpRequestClientLeaseReleaser
    for NetworkEgressHttpRequestLeaseReleaser
{
    async fn release(self: Box<Self>) -> Result<()> {
        self.0.release().await
    }
}

/// Resolves a configured Network Center route to one short-lived HTTP client. `None` is the
/// only direct-path result: it means no enabled route matched the closed consumer selector.
#[derive(Clone)]
pub struct NetworkEgressHttpClientResolver {
    backend: NetworkEgressResolverBackend,
}

#[derive(Clone)]
enum NetworkEgressResolverBackend {
    Configured(Box<ConfiguredNetworkEgressResolverBackend>),
    #[cfg(any(test, feature = "test-support"))]
    Direct,
}

#[derive(Clone)]
struct ConfiguredNetworkEgressResolverBackend {
    store: MainDurableStore,
    runtime: ApiProviderRuntime,
    provider_secret_master_key: String,
    node_id: String,
}

/// Owns one acquired lease until the host has completed its consumer operation.
/// Consumers receive only derived client/context values and never the lease capability.
pub struct NetworkEgressExecutionScope {
    client: Client,
    http_proxy_url: String,
    expires_at: u64,
    release: Option<NetworkEgressScopeRelease>,
}

/// Owns the client selected for one Host HTTP operation and any matched proxy lease.
/// A direct client is produced only when the configured consumer has no enabled route.
pub struct NetworkEgressHttpRequestScope {
    client: Client,
    route_scope: Option<NetworkEgressExecutionScope>,
}

/// Retain only the most recently used direct transport, not a growing tenant map.
/// The client owns per-origin sockets, never request headers, cookies or response data.
#[derive(Default)]
pub struct ManagedPluginTransport {
    direct: std::sync::Mutex<Option<(Uuid, Uuid, Client)>>,
}

impl ManagedPluginTransport {
    fn direct(&self, workspace: Uuid, installation: Uuid) -> Result<Client> {
        let mut last = self
            .direct
            .lock()
            .map_err(|_| anyhow::anyhow!("managed transport unavailable"))?;
        if let Some((w, i, client)) = last.as_ref() {
            if (*w, *i) == (workspace, installation) {
                return Ok(client.clone());
            }
        }
        let client = Client::builder()
            .redirect(reqwest::redirect::Policy::none())
            .build()?;
        *last = Some((workspace, installation, client.clone()));
        Ok(client)
    }
}

impl NetworkEgressHttpClientResolver {
    fn configured_backend(
        &self,
    ) -> Option<(&MainDurableStore, &ApiProviderRuntime, &String, &String)> {
        match &self.backend {
            NetworkEgressResolverBackend::Configured(backend) => Some((
                &backend.store,
                &backend.runtime,
                &backend.provider_secret_master_key,
                &backend.node_id,
            )),
            #[cfg(any(test, feature = "test-support"))]
            NetworkEgressResolverBackend::Direct => None,
        }
    }

    pub fn new(
        store: MainDurableStore,
        runtime: ApiProviderRuntime,
        provider_secret_master_key: impl Into<String>,
        node_id: impl Into<String>,
    ) -> Self {
        Self {
            backend: NetworkEgressResolverBackend::Configured(Box::new(
                ConfiguredNetworkEgressResolverBackend {
                    store,
                    runtime,
                    provider_secret_master_key: provider_secret_master_key.into(),
                    node_id: node_id.into(),
                },
            )),
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    #[doc(hidden)]
    pub fn direct_for_tests() -> Self {
        Self {
            backend: NetworkEgressResolverBackend::Direct,
        }
    }

    pub async fn acquire(
        &self,
        workspace_id: Uuid,
        selector: domain::NetworkEgressConsumerSelector,
    ) -> Result<Option<NetworkEgressExecutionScope>> {
        let Some((store, _, _, _)) = self.configured_backend() else {
            return Ok(None);
        };
        let route = NetworkEgressRouteService::new(store.clone())
            .resolve_enabled(workspace_id, &selector)
            .await?;
        let Some(route) = route else {
            return Ok(None);
        };

        let selected = NetworkEgressPoolService::new(store.clone())
            .select_healthy_first_from(route.pool_id, &route.pool_member_ids)
            .await
            .context("configured network egress pool has no usable member")?;
        self.acquire_provider_egress(selected.provider_id, &selected.provider_egress_key)
            .await
    }

    /// Explicit node selection uses the same availability rules as workspace routes, with no fallback.
    pub async fn acquire_pool_member(
        &self,
        member_id: Uuid,
    ) -> Result<NetworkEgressExecutionScope> {
        let (store, _, _, _) = self
            .configured_backend()
            .context("configured HTTP node proxy resolver is unavailable")?;
        let selected = NetworkEgressPoolService::new(store.clone())
            .select_healthy_first_from(
                control_plane::network_egress_pool::GLOBAL_NETWORK_EGRESS_POOL_ID,
                &[member_id],
            )
            .await
            .context("selected HTTP node proxy is unavailable")?;
        self.acquire_provider_egress(selected.provider_id, &selected.provider_egress_key)
            .await?
            .context("selected HTTP node proxy is unavailable")
    }

    /// Acquires one member selected by the Network Center operator. This is deliberately separate
    /// from route resolution so connection testing cannot accept a caller-provided target URL.
    pub async fn acquire_provider_egress(
        &self,
        provider_id: Uuid,
        provider_egress_key: &str,
    ) -> Result<Option<NetworkEgressExecutionScope>> {
        let Some((store, runtime, provider_secret_master_key, node_id)) = self.configured_backend()
        else {
            return Ok(None);
        };
        let provider = NetworkEgressRepository::get_network_egress_provider(store, provider_id)
            .await?
            .context("configured network egress provider is unavailable")?;
        let secret = ProviderRegistryNetworkEgressSecretResolver::new(
            store.clone(),
            provider_secret_master_key.clone(),
        )
        .resolve_for_runner(&provider)
        .await?
        .context("configured network egress provider secret is unavailable")?;
        if let Some(protocol) =
            domain::StaticProxyProtocol::from_provider_code(&provider.provider_code)
        {
            return static_proxy_execution_scope(protocol, secret.secret_json);
        }
        let extension_family = provider
            .extension_family
            .as_ref()
            .context("configured network egress provider is unavailable on this node")?;
        let installation =
            PluginRepository::get_current_local_installation(store, node_id, extension_family)
                .await?
                .context("configured network egress provider is unavailable on this node")?;
        let forward_proxy = runtime
            .acquire_network_egress_http_forward_proxy(
                provider_id,
                &installation,
                secret,
                provider_egress_key,
            )
            .await
            .context("configured network egress provider could not acquire a proxy lease")?;
        let release = NetworkEgressScopeRelease {
            runtime: runtime.clone(),
            provider_id,
            lease_id: forward_proxy.lease_id.clone(),
        };
        ensure_rustls_ring_provider();
        let client = match Client::builder()
            .proxy(
                Proxy::all(&forward_proxy.http_proxy_url)
                    .context("network egress provider returned an invalid HTTP proxy URL")?,
            )
            .build()
            .context("failed to construct routed HTTP client")
        {
            Ok(client) => client,
            Err(error) => {
                if let Err(release_error) = release.release().await {
                    return Err(error.context(format!(
                        "also failed to release the acquired network egress lease: {release_error}"
                    )));
                }
                return Err(error);
            }
        };

        Ok(Some(NetworkEgressExecutionScope {
            client,
            http_proxy_url: forward_proxy.http_proxy_url,
            expires_at: forward_proxy.expires_at,
            release: Some(release),
        }))
    }

    pub async fn resolve_http_request(
        &self,
        workspace_id: Uuid,
        selector: domain::NetworkEgressConsumerSelector,
    ) -> Result<NetworkEgressHttpRequestScope> {
        let route_scope = self.acquire(workspace_id, selector).await?;
        ensure_rustls_ring_provider();
        let client = route_scope
            .as_ref()
            .map(|scope| scope.http_client().clone())
            .unwrap_or_default();
        Ok(NetworkEgressHttpRequestScope {
            client,
            route_scope,
        })
    }

    /// Managed callbacks preserve raw redirects/status, and never auto-forward credentials.
    pub async fn resolve_managed_plugin_request(
        &self,
        workspace_id: Uuid,
        installation_id: Uuid,
        transport: &ManagedPluginTransport,
    ) -> Result<NetworkEgressHttpRequestScope> {
        let route_scope = self
            .acquire(
                workspace_id,
                domain::NetworkEgressConsumerSelector::ManagedPlugin { installation_id },
            )
            .await?;
        ensure_rustls_ring_provider();
        // A configured proxy is lease-bound and must never enter the direct pool.
        let client = if let Some(scope) = &route_scope {
            let client = Proxy::all(&scope.http_proxy_url).and_then(|proxy| {
                Client::builder()
                    .redirect(reqwest::redirect::Policy::none())
                    .proxy(proxy)
                    .build()
            });
            match client {
                Ok(client) => client,
                Err(error) => {
                    if let Some(scope) = route_scope {
                        scope.release().await?;
                    }
                    return Err(error.into());
                }
            }
        } else {
            transport.direct(workspace_id, installation_id)?
        };
        Ok(NetworkEgressHttpRequestScope {
            client,
            route_scope,
        })
    }

    pub async fn resolve_http_request_with_timeouts(
        &self,
        workspace_id: Uuid,
        selector: domain::NetworkEgressConsumerSelector,
        connect_timeout: std::time::Duration,
        request_timeout: std::time::Duration,
    ) -> Result<NetworkEgressHttpRequestScope> {
        let route_scope = self.acquire(workspace_id, selector).await?;
        let client = match route_scope.as_ref() {
            Some(scope) => scope.http_client_with_timeouts(connect_timeout, request_timeout)?,
            None => {
                ensure_rustls_ring_provider();
                Client::builder()
                    .connect_timeout(connect_timeout)
                    .timeout(request_timeout)
                    .build()
                    .context("failed to construct direct HTTP client")?
            }
        };
        Ok(NetworkEgressHttpRequestScope {
            client,
            route_scope,
        })
    }
}

impl NetworkEgressHttpRequestScope {
    pub fn http_client(&self) -> &Client {
        &self.client
    }

    pub async fn finish<T, E>(self, result: std::result::Result<T, E>) -> std::result::Result<T, E>
    where
        E: From<anyhow::Error>,
    {
        let release = match self.route_scope {
            Some(scope) => scope.release().await,
            None => Ok(()),
        };
        match (result, release) {
            (Ok(value), Ok(())) => Ok(value),
            (Err(error), _) => Err(error),
            (Ok(_), Err(error)) => Err(E::from(error)),
        }
    }
}

impl NetworkEgressExecutionScope {
    pub fn http_client(&self) -> &Client {
        &self.client
    }

    pub(crate) fn http_client_with_timeouts(
        &self,
        connect_timeout: std::time::Duration,
        request_timeout: std::time::Duration,
    ) -> Result<Client> {
        ensure_rustls_ring_provider();
        Client::builder()
            .connect_timeout(connect_timeout)
            .timeout(request_timeout)
            .proxy(
                Proxy::all(&self.http_proxy_url).context(
                    "configured network egress provider returned an invalid HTTP proxy URL",
                )?,
            )
            .build()
            .context("failed to construct routed HTTP client")
    }

    pub fn provider_invocation_context(
        &self,
    ) -> plugin_framework::provider_contract::ProviderNetworkEgressContext {
        plugin_framework::provider_contract::ProviderNetworkEgressContext {
            mode: plugin_framework::provider_contract::ProviderNetworkEgressMode::RequiredHttpProxy,
            http_proxy_url: self.http_proxy_url.clone(),
            expires_at: self.expires_at.to_string(),
            required: true,
        }
    }

    pub async fn into_http_request_client_lease(
        self,
        timeout: std::time::Duration,
        verify_ssl: bool,
    ) -> Result<orchestration_runtime::execution_engine::HttpRequestClientLease> {
        ensure_rustls_ring_provider();
        let client = match Client::builder()
            .timeout(timeout)
            .danger_accept_invalid_certs(!verify_ssl)
            .proxy(
                Proxy::all(&self.http_proxy_url)
                    .context("network egress provider returned an invalid HTTP proxy URL")?,
            )
            .build()
            .context("failed to construct routed HTTP client")
        {
            Ok(client) => client,
            Err(error) => {
                let release = self.release().await;
                return match release {
                    Ok(()) => Err(error),
                    Err(release_error) => Err(error.context(format!(
                        "also failed to release the acquired network egress lease: {release_error}"
                    ))),
                };
            }
        };
        Ok(
            orchestration_runtime::execution_engine::HttpRequestClientLease::new(
                client,
                Box::new(NetworkEgressHttpRequestLeaseReleaser(self)),
            ),
        )
    }

    pub async fn release(mut self) -> Result<()> {
        match self.release.take() {
            Some(release) => release.release().await,
            None => Ok(()),
        }
    }
}

fn static_proxy_execution_scope(
    protocol: domain::StaticProxyProtocol,
    secret: serde_json::Value,
) -> Result<Option<NetworkEgressExecutionScope>> {
    let host = secret["host"]
        .as_str()
        .filter(|value| !value.is_empty())
        .context("configured static proxy is missing its host")?;
    let port = secret["port"]
        .as_u64()
        .filter(|port| (1..=65535).contains(port))
        .context("configured static proxy has an invalid port")?;
    let mut proxy_url = Url::parse(&format!("{}://{host}:{port}", protocol.url_scheme()))
        .context("configured static proxy has an invalid host")?;
    if let Some(username) = secret["username"]
        .as_str()
        .filter(|value| !value.is_empty())
    {
        proxy_url
            .set_username(username)
            .map_err(|_| anyhow::anyhow!("configured static proxy has an invalid username"))?;
    }
    if let Some(password) = secret["password"]
        .as_str()
        .filter(|value| !value.is_empty())
    {
        proxy_url
            .set_password(Some(password))
            .map_err(|_| anyhow::anyhow!("configured static proxy has an invalid password"))?;
    }
    let http_proxy_url = proxy_url.to_string();
    ensure_rustls_ring_provider();
    let client = Client::builder()
        .proxy(Proxy::all(&http_proxy_url).context("configured static proxy URL is invalid")?)
        .build()
        .context("failed to construct routed HTTP client")?;
    Ok(Some(NetworkEgressExecutionScope {
        client,
        http_proxy_url,
        expires_at: u64::MAX,
        release: None,
    }))
}

impl Drop for NetworkEgressExecutionScope {
    fn drop(&mut self) {
        if let Some(release) = self.release.take() {
            release.release_after_cancellation();
        }
    }
}

#[cfg(test)]
#[path = "_tests/exchange_network_egress.rs"]
mod exchange_network_egress;

/// Host-owned maintenance client: available before the application/database runtime starts.
/// Its only consumer is native release metadata and archive download from GitHub.
pub fn native_release_client() -> Result<Client> {
    ensure_rustls_ring_provider();
    Client::builder()
        .user_agent("1flowbase-native-updater")
        .https_only(true)
        .connect_timeout(std::time::Duration::from_secs(20))
        .timeout(std::time::Duration::from_secs(600))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            let host = attempt.url().host_str().unwrap_or_default();
            if attempt.previous().len() >= 8
                || attempt.url().scheme() != "https"
                || !matches!(
                    host,
                    "github.com"
                        | "api.github.com"
                        | "release-assets.githubusercontent.com"
                        | "objects.githubusercontent.com"
                )
            {
                attempt.error("Unexpected native release redirect")
            } else {
                attempt.follow()
            }
        }))
        .build()
        .context("Cannot construct native release download client")
}

/// Transport for the native updater's explicit loopback fixture command.
/// The updater validates the feed and asset origin before making any request.
pub fn native_release_fixture_client() -> Result<Client> {
    ensure_rustls_ring_provider();
    Client::builder()
        .no_proxy()
        .timeout(std::time::Duration::from_secs(180))
        .redirect(reqwest::redirect::Policy::custom(|attempt| {
            attempt.error("Update archive fixtures must not redirect")
        }))
        .build()
        .context("Cannot construct native release fixture client")
}

#[doc(hidden)]
#[cfg(any(test, feature = "test-support"))]
pub fn static_proxy_execution_scope_for_test_support(
    protocol: domain::StaticProxyProtocol,
    secret: serde_json::Value,
) -> Result<Option<NetworkEgressExecutionScope>> {
    static_proxy_execution_scope(protocol, secret)
}
