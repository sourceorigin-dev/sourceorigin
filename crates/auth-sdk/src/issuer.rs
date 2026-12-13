//! Discovery and the issuer handle every validator and client shares.

use crate::{
    Client, ClientConfig, ClientId, Clock, Credentials, KeyCache, Resource, ResourceValidator,
    SystemClock,
    http::{Authorization, Http, NetworkError},
};
use chrono::{DateTime, Utc};
use sourceorigin_common::protocol::{
    constants::REQUEST_DEADLINE,
    metadata::{OPENID_CONFIGURATION_PATH, ServerMetadata},
    oauth::CodeChallengeMethod,
    sdk::{ErrorCategory, ErrorReason, SdkError},
};
use std::{fmt, sync::Arc, time::Duration};
use thiserror::Error;
use url::Url;

/// The issuer's metadata could not be fetched or used.
///
/// ```
/// use sourceorigin_auth::{
///     DiscoveryError,
///     protocol::sdk::{ErrorCategory, ErrorReason, SdkError},
/// };
///
/// let error = DiscoveryError::PkceUnsupported;
/// assert_eq!(
///     error.code(),
///     SdkError::new(ErrorCategory::Discovery, ErrorReason::PkceUnsupported)
/// );
/// ```
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum DiscoveryError {
    /// The configured issuer is not an `https` URL without query or fragment.
    #[error("issuer {0:?} must be an https URL without query or fragment")]
    InvalidIssuer(String, #[source] Option<url::ParseError>),
    /// The metadata endpoint could not be reached.
    #[error(transparent)]
    Network(#[from] NetworkError),
    /// The response is not a metadata document.
    #[error("issuer metadata is invalid")]
    InvalidDocument(#[source] serde_json::Error),
    /// The metadata names another issuer; nothing it says can be trusted.
    #[error("metadata names issuer {found:?}, expected {expected:?}")]
    IssuerMismatch {
        /// The configured issuer.
        expected: String,
        /// The `issuer` in the metadata.
        found: String,
    },
    /// An endpoint does not use `https`, so credentials or keys would cross the
    /// network in the clear (OIDC Discovery 1.0 §3).
    #[error("issuer metadata's {0} does not use https")]
    InsecureEndpoint(&'static str),
    /// The issuer does not advertise PKCE with `S256`, which login requires.
    #[error("issuer does not support PKCE with S256")]
    PkceUnsupported,
}

impl DiscoveryError {
    /// The shared SDK error code.
    #[must_use]
    pub const fn code(&self) -> SdkError {
        match self {
            Self::InvalidIssuer(..) => SdkError::category(ErrorCategory::Discovery),
            Self::Network(_) => SdkError::category(ErrorCategory::Network),
            Self::InvalidDocument(_) | Self::InsecureEndpoint(_) => {
                SdkError::new(ErrorCategory::Discovery, ErrorReason::InvalidDocument)
            }
            Self::IssuerMismatch { .. } => {
                SdkError::new(ErrorCategory::Discovery, ErrorReason::IssuerMismatch)
            }
            Self::PkceUnsupported => {
                SdkError::new(ErrorCategory::Discovery, ErrorReason::PkceUnsupported)
            }
        }
    }
}

/// What a discovered issuer shares with its validators and clients.
struct IssuerInner {
    /// The checked metadata.
    metadata: ServerMetadata,
    /// The issuer's signing keys.
    keys: KeyCache,
    /// Client for auth's endpoints.
    http: Http,
    /// Time source for every check.
    clock: Arc<dyn Clock>,
}

/// A discovered issuer: its metadata, signing keys, HTTP client and clock. Cheap to
/// clone; share one per process.
///
/// ```no_run
/// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
/// use sourceorigin_auth::{Issuer, Resource};
///
/// let issuer = Issuer::discover("https://auth.sourceorigin.dev").await?;
/// assert_eq!(issuer.issuer(), "https://auth.sourceorigin.dev");
/// println!("signs in at {}", issuer.metadata().authorization_endpoint);
/// // Validators and clients share the handle and its key cache.
/// let notes = issuer.resource(Resource::new("notes-api")?);
/// # Ok(()) }
/// ```
#[derive(Clone)]
pub struct Issuer(Arc<IssuerInner>);

impl fmt::Debug for Issuer {
    /// Names the issuer.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter
            .debug_tuple("Issuer")
            .field(&self.issuer())
            .finish()
    }
}

/// Configures discovery: an HTTP client, its request deadline and a clock.
///
/// ```no_run
/// # async fn run(proxy: reqwest::Proxy) -> Result<(), Box<dyn std::error::Error>> {
/// let issuer = sourceorigin_auth::Issuer::builder()
///     .http_client(reqwest::Client::builder().proxy(proxy))
///     .discover("https://auth.sourceorigin.dev")
///     .await?;
/// # Ok(()) }
/// ```
pub struct IssuerBuilder {
    /// Builds the client for every request, or `None` for the default.
    http: Option<reqwest::ClientBuilder>,
    /// Longest one request may take.
    deadline: Duration,
    /// Time source for every check.
    clock: Arc<dyn Clock>,
}

impl Default for IssuerBuilder {
    /// The default HTTP client, a 10-second request deadline and the system clock.
    fn default() -> Self {
        Self {
            http: None,
            deadline: REQUEST_DEADLINE,
            clock: Arc::new(SystemClock),
        }
    }
}

impl IssuerBuilder {
    /// Sends every request through a client built from `http`, for proxies or extra
    /// trusted roots. The SDK's transport policy applies whatever `http` sets: `https`
    /// only, no redirects, since no auth endpoint redirects and a 307 would resend a
    /// code or token elsewhere, and a deadline on every request, as
    /// [`Self::request_deadline`] sets.
    #[must_use]
    pub fn http_client(mut self, http: reqwest::ClientBuilder) -> Self {
        self.http = Some(http);
        self
    }

    /// Ends each request to auth after `deadline`, from connecting or sending it to
    /// its last body byte, whatever the HTTP client's own timeout. The default is
    /// 10 seconds. A request past it fails with [`NetworkError::TimedOut`].
    ///
    /// ```no_run
    /// # async fn run() -> Result<(), Box<dyn std::error::Error>> {
    /// let issuer = sourceorigin_auth::Issuer::builder()
    ///     .request_deadline(std::time::Duration::from_secs(30))
    ///     .discover("https://auth.sourceorigin.dev")
    ///     .await?;
    /// # Ok(()) }
    /// ```
    ///
    /// [`NetworkError::TimedOut`]: crate::NetworkError::TimedOut
    #[must_use]
    pub const fn request_deadline(mut self, deadline: Duration) -> Self {
        self.deadline = deadline;
        self
    }

    /// Reads time from `clock`, to pin it in tests.
    #[must_use]
    pub fn clock(mut self, clock: impl Clock) -> Self {
        self.clock = Arc::new(clock);
        self
    }

    /// Fetches and checks `issuer`'s metadata. The returned `issuer` must equal the
    /// configured one exactly, and PKCE with `S256` must be supported.
    ///
    /// # Errors
    /// See [`DiscoveryError`].
    pub async fn discover(self, issuer: &str) -> Result<Issuer, DiscoveryError> {
        let url = Issuer::metadata_url(issuer)?;
        let http = Http::build(
            self.http.unwrap_or_else(reqwest::Client::builder),
            self.deadline,
        )?;
        let reply = http.get(&url, Authorization::None).await?.ok(&url)?;
        let metadata = Issuer::check_metadata(issuer, &reply.body)?;
        Ok(Issuer::new(metadata, http, self.clock))
    }
}

impl Issuer {
    /// Discovers `issuer` with the default HTTP client and the system clock.
    ///
    /// # Errors
    /// See [`DiscoveryError`].
    pub async fn discover(issuer: &str) -> Result<Self, DiscoveryError> {
        IssuerBuilder::default().discover(issuer).await
    }

    /// Configures discovery.
    #[must_use]
    pub fn builder() -> IssuerBuilder {
        IssuerBuilder::default()
    }

    /// Builds the handle from checked metadata.
    pub(crate) fn new(metadata: ServerMetadata, http: Http, clock: Arc<dyn Clock>) -> Self {
        let keys = KeyCache::fetched(metadata.jwks_uri.clone(), http.clone(), clock.clone());
        Self::with_keys(metadata, keys, http, clock)
    }

    /// Builds the handle with an explicit key cache.
    pub(crate) fn with_keys(
        metadata: ServerMetadata,
        keys: KeyCache,
        http: Http,
        clock: Arc<dyn Clock>,
    ) -> Self {
        Self(Arc::new(IssuerInner {
            metadata,
            keys,
            http,
            clock,
        }))
    }

    /// Where `issuer` publishes its metadata (OIDC Discovery 1.0 §4.1).
    fn metadata_url(issuer: &str) -> Result<Url, DiscoveryError> {
        let invalid = |source| DiscoveryError::InvalidIssuer(issuer.to_owned(), source);
        let url = Url::parse(issuer).map_err(|source| invalid(Some(source)))?;
        if url.scheme() != "https" || url.query().is_some() || url.fragment().is_some() {
            return Err(invalid(None));
        }
        Self::under(issuer, OPENID_CONFIGURATION_PATH).map_err(|source| invalid(Some(source)))
    }

    /// `path` under the identifier `issuer`, whatever slash it ends with: where
    /// auth serves its own routes.
    pub(crate) fn under(issuer: &str, path: &str) -> Result<Url, url::ParseError> {
        Url::parse(&format!("{}{path}", issuer.trim_end_matches('/')))
    }

    /// Parses a metadata document and checks it belongs to `issuer`.
    pub(crate) fn check_metadata(
        issuer: &str,
        document: &[u8],
    ) -> Result<ServerMetadata, DiscoveryError> {
        let metadata: ServerMetadata =
            serde_json::from_slice(document).map_err(DiscoveryError::InvalidDocument)?;
        if metadata.issuer != issuer {
            return Err(DiscoveryError::IssuerMismatch {
                expected: issuer.to_owned(),
                found: metadata.issuer,
            });
        }
        if !metadata
            .code_challenge_methods_supported
            .contains(&CodeChallengeMethod::S256)
        {
            return Err(DiscoveryError::PkceUnsupported);
        }
        let endpoints = [
            ("authorization_endpoint", &metadata.authorization_endpoint),
            ("token_endpoint", &metadata.token_endpoint),
            ("revocation_endpoint", &metadata.revocation_endpoint),
            ("userinfo_endpoint", &metadata.userinfo_endpoint),
            ("end_session_endpoint", &metadata.end_session_endpoint),
            ("jwks_uri", &metadata.jwks_uri),
        ];
        let optional = [
            (
                "pushed_authorization_request_endpoint",
                &metadata.pushed_authorization_request_endpoint,
            ),
            ("introspection_endpoint", &metadata.introspection_endpoint),
            (
                "device_authorization_endpoint",
                &metadata.device_authorization_endpoint,
            ),
            ("registration_endpoint", &metadata.registration_endpoint),
        ]
        .into_iter()
        .filter_map(|(name, url)| Some((name, url.as_ref()?)));
        if let Some((name, _)) = endpoints
            .into_iter()
            .chain(optional)
            .find(|(_, url)| url.scheme() != "https")
        {
            return Err(DiscoveryError::InsecureEndpoint(name));
        }
        Ok(metadata)
    }

    /// The issuer identifier, exactly as tokens carry it in `iss`.
    #[must_use]
    pub fn issuer(&self) -> &str {
        &self.0.metadata.issuer
    }

    /// The checked metadata.
    #[must_use]
    pub fn metadata(&self) -> &ServerMetadata {
        &self.0.metadata
    }

    /// The issuer's signing keys.
    #[must_use]
    pub fn keys(&self) -> &KeyCache {
        &self.0.keys
    }

    /// Validates access tokens for `resource`.
    #[must_use]
    pub fn resource(&self, resource: Resource) -> ResourceValidator {
        ResourceValidator::new(self.clone(), resource)
    }

    /// Signs users in as the client `config` describes.
    #[must_use]
    pub fn client(&self, config: ClientConfig) -> Client {
        Client::new(self.clone(), config)
    }

    /// A confidential client for an API that exchanges or introspects tokens
    /// without signing users in.
    #[must_use]
    pub fn api_client(&self, client_id: ClientId, secret: secrecy::SecretString) -> Client<()> {
        Client::new(
            self.clone(),
            ClientConfig {
                client_id,
                credentials: Credentials::Secret(secret),
                redirect_uri: (),
            },
        )
    }

    /// Client for auth's endpoints.
    pub(crate) fn http(&self) -> &Http {
        &self.0.http
    }

    /// The current time from the injected clock.
    pub(crate) fn now(&self) -> DateTime<Utc> {
        self.0.clock.now()
    }
}
