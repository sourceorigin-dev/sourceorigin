//! Validated startup configuration, grouped by application.

/// The database connections, at runtime and as the schema owner.
mod database;
/// Email to account holders and its SMTP relay.
mod email;
/// The error of reading a setting.
mod error;
/// External identity providers' credentials.
mod federation;
/// Key-encryption keys, token digest keys, the link keys derived from them, and
/// the audit key.
mod keys;

pub(crate) use email::EmailConfig;
pub(crate) use error::{ConfigError, VariableExt};
pub(crate) use federation::{FederationConfig, ProviderConfig};
#[cfg(test)]
pub(crate) use keys::TokenDigestKey;
pub(crate) use keys::{AuditConfig, KeyEncryptionKeys, TokenDigestKeys};
pub(crate) use keys::{LinkKeys, TokenLink};

use crate::{invitations::InvitationLinks, recovery::RecoveryLinks};
use email::SMTP_URL;
use ipnet::IpNet;
use sourceorigin_common::config::{Origin, SecretBytes, Variable};
use sourceorigin_telemetry::analytics::Store;
use std::{
    net::{IpAddr, SocketAddr},
    sync::Arc,
};
use url::Url;

/// [`PUBLIC_LISTENER`] when none is configured; the HTTPS ingress proxies to it.
const DEFAULT_PUBLIC_LISTENER: &str = "127.0.0.1:8080";
/// [`WEB_ORIGIN`] when none is configured: production's.
const DEFAULT_WEB_ORIGIN: &str = "https://sourceorigin.dev";
/// [`REQUESTS_PER_MINUTE`] when none is configured: enough for a person, not
/// for a browser suite or a scraper.
const DEFAULT_REQUESTS_PER_MINUTE: &str = "120";

sourceorigin_common::variables! {
    /// The service's own variables, in the configuration reference's order.
    #[cfg(test)]
    pub(crate) const VARIABLES;

    /// The exact origin auth serves, such as `https://auth.sourceorigin.dev`. It is the
    /// OpenID Connect issuer and the passkeys' relying party, so it must use a
    /// domain name. Required.
    pub const PUBLIC_BASE_URL = "AUTH_PUBLIC_BASE_URL";
    /// The address auth listens on, behind the HTTPS ingress.
    const PUBLIC_LISTENER = "AUTH_PUBLIC_LISTENER", default DEFAULT_PUBLIC_LISTENER;
    /// The private address for the SourceOrigin project catalog, such as
    /// `0.0.0.0:8082`. Set it with `AUTH_CATALOG_SECRET`. Omit both to disable it.
    const CATALOG_LISTENER = "AUTH_CATALOG_LISTENER";
    /// A secret reference shared only with the SourceOrigin catalog. Use
    /// 32 random bytes encoded as unpadded base64url. Required with `AUTH_CATALOG_LISTENER`.
    const CATALOG_SECRET = "AUTH_CATALOG_SECRET";
    /// sourceorigin.dev's origin. Every page links its privacy policy and terms, and
    /// discovery advertises them.
    const WEB_ORIGIN = "AUTH_WEB_ORIGIN", default DEFAULT_WEB_ORIGIN;
    /// The address the admin dashboard listens on, such as `0.0.0.0:8081`. Set it
    /// together with `AUTH_ADMIN_ORIGIN`; without them, auth serves no dashboard.
    /// Only a private route may reach this listener.
    const ADMIN_LISTENER = "AUTH_ADMIN_LISTENER";
    /// The admin dashboard's origin, such as `https://admin.sourceorigin.dev`. Set it
    /// together with `AUTH_ADMIN_LISTENER`.
    const ADMIN_ORIGIN = "AUTH_ADMIN_ORIGIN";
    /// `false` lets anyone sign up; `true`, the default, requires an invitation.
    /// It changes signing up only: existing accounts keep their access.
    const INVITE_REQUIRED = "AUTH_INVITE_REQUIRED";
    /// `true` lets any client register itself at `/oauth/register` without an
    /// initial access token, as a public, untrusted client limited to the
    /// authorization code grant and the `openid`, `profile` and `email` scopes,
    /// until an operator or administrator lifts those limits. `false`, the
    /// default, requires a valid initial access token.
    const OPEN_REGISTRATION = "AUTH_OPEN_REGISTRATION";
    /// How many requests one client may make a minute in each rate category, such
    /// as pages, sign-in and tokens.
    const REQUESTS_PER_MINUTE = "AUTH_REQUESTS_PER_MINUTE", default DEFAULT_REQUESTS_PER_MINUTE;
    /// The proxies in front of auth, as comma-separated IP addresses or CIDR
    /// ranges. Each must overwrite `X-Forwarded-For` with the one client address,
    /// which auth then throttles on. A missing or ambiguous header from one of them
    /// is refused, and the header is ignored from any other peer. Unset, auth
    /// trusts `PIQUELD_INGRESS_PROXIES`, and without either it throttles on the
    /// direct peer's address.
    const TRUSTED_PROXIES = "AUTH_TRUSTED_PROXIES";
    /// The gateway ranges piqueld gives every service, trusted when
    /// `AUTH_TRUSTED_PROXIES` is unset.
    const INGRESS_PROXIES = "PIQUELD_INGRESS_PROXIES";
}

/// The removed PEM signing key and its ID. Startup refuses them, so a deployment
/// that still sets them learns that signing keys now live in the database.
const REMOVED_KEY_VARIABLES: [Variable; 2] = [
    Variable::new("AUTH_KEY_PROVIDER"),
    Variable::new("AUTH_SIGNING_KEY_ID"),
];
/// The removed OIDC clients file. Startup refuses it, so a deployment that still
/// sets it fails loudly instead of silently serving without its clients.
const CLIENTS_FILE: Variable = Variable::new("AUTH_CLIENTS_FILE");

/// Passkey relying-party configuration.
#[derive(Clone)]
pub(crate) struct PasskeyConfig {
    /// Exact validated relying-party origin.
    pub origin: Origin,
    /// Registration admission policy.
    pub invite_required: bool,
}
impl PasskeyConfig {
    /// Reads the passkey policy and validates that the origin has a domain RP ID.
    pub(crate) fn from_environment(origin: &Origin) -> Result<Self, ConfigError> {
        if !matches!(origin.as_url().host(), Some(url::Host::Domain(_))) {
            return Err(PUBLIC_BASE_URL.refuse(
                "must use a domain name for WebAuthn, e.g. https://auth.sourceorigin.dev",
            ));
        }
        Ok(Self {
            origin: origin.clone(),
            invite_required: INVITE_REQUIRED.flag(true)?,
        })
    }
}

/// The exact OIDC issuer and the keys of its opaque tokens. Signing keys live in
/// the database (see `crate::keys`).
#[derive(Clone)]
pub(crate) struct OidcConfig {
    /// Exact HTTPS issuer origin.
    pub origin: Origin,
    /// Keys under which opaque token secrets are stored.
    pub digest_keys: Arc<TokenDigestKeys>,
    /// SourceOrigin's policies, which discovery advertises.
    pub policies: PolicyLinks,
    /// Whether clients may register themselves without an initial access token,
    /// under [`RegistrationPolicy::Open`](sourceorigin_common::clients::RegistrationPolicy::Open).
    pub open_registration: bool,
}

/// SourceOrigin's policies, at their paths on sourceorigin.dev: every page's footer links them,
/// and discovery advertises them as `op_policy_uri` and `op_tos_uri`.
#[derive(Clone)]
pub(crate) struct PolicyLinks {
    /// The privacy policy.
    pub privacy: Url,
    /// The terms of service.
    pub terms: Url,
}

impl PolicyLinks {
    /// The policies sourceorigin.dev serves at `web`.
    pub(crate) fn on(web: &Origin) -> Self {
        let paths = sourceorigin_ui::Policies::PATHS;
        Self {
            privacy: web.url(paths.privacy),
            terms: web.url(paths.terms),
        }
    }

    /// The policies, as a page's footer links them.
    pub(crate) fn links(&self) -> sourceorigin_ui::Policies<'_> {
        sourceorigin_ui::Policies {
            privacy: self.privacy.as_str(),
            terms: self.terms.as_str(),
        }
    }
}

/// The admin dashboard, which auth serves on a listener of its own, for its own
/// origin.
#[derive(Clone)]
pub(crate) struct DashboardConfig {
    /// Address bound by the admin listener, which only a private route may reach.
    pub listener: SocketAddr,
    /// The dashboard's origin, which auth's handoff page sends administrators to.
    pub origin: Origin,
}

impl DashboardConfig {
    /// Reads the admin listener and the dashboard's origin, which are set together,
    /// or neither, when auth serves no dashboard.
    fn from_environment() -> Result<Option<Self>, ConfigError> {
        match (ADMIN_LISTENER.optional()?, ADMIN_ORIGIN.optional()?) {
            (None, None) => Ok(None),
            (Some(_), Some(_)) => Ok(Some(Self {
                listener: ADMIN_LISTENER.parse()?,
                origin: ADMIN_ORIGIN.parse()?,
            })),
            (Some(_), None) => Err(ADMIN_ORIGIN.refuse(
                "must be set with AUTH_ADMIN_LISTENER: the dashboard's origin, e.g. https://admin.sourceorigin.dev",
            )),
            (None, Some(_)) => Err(ADMIN_LISTENER.refuse(
                "must be set with AUTH_ADMIN_ORIGIN: the address the dashboard listens on",
            )),
        }
    }
}

/// The private listener dedicated to the SourceOrigin catalog.
pub(crate) struct CatalogConfig {
    /// The catalog listener's bind address.
    pub listener: SocketAddr,
    /// Digest of the service's bearer credential.
    pub digest: sourceorigin_crypto::Digest,
}

impl CatalogConfig {
    /// Reads the listener and credential together, or disables both.
    fn from_environment() -> Result<Option<Self>, ConfigError> {
        if CATALOG_LISTENER.optional()?.is_none() && CATALOG_SECRET.optional()?.is_none() {
            return Ok(None);
        }
        let listener = CATALOG_LISTENER.parse()?;
        let secret = CATALOG_SECRET.secret()?;
        let digest = crate::security::PresentedSecret(CATALOG_SECRET.secret_text(&secret)?)
            .secret(|| {
                CATALOG_SECRET.refuse("must contain 32 bytes encoded as unpadded base64url")
            })?
            .digest();
        Ok(Some(Self { listener, digest }))
    }
}

/// Validated service configuration combining one section per application.
pub(crate) struct AuthConfig {
    /// Address bound by the HTTP listener behind piqueld.
    pub public_listener: SocketAddr,
    /// The optional private project catalog API.
    pub catalog: Option<CatalogConfig>,
    /// The admin dashboard, if auth serves it.
    pub dashboard: Option<DashboardConfig>,
    /// Reads the analytics database back, for the dashboard's Analytics page
    /// and each app's Insights in the developer console, if configured.
    pub analytics: Option<Store>,
    /// Passkey policy and origin.
    pub(crate) passkey: PasskeyConfig,
    /// External identity provider policy.
    pub(crate) federation: FederationConfig,
    /// OIDC issuer and token digest keys.
    pub(crate) oidc: OidcConfig,
    /// Email to account holders.
    pub(crate) email: EmailConfig,
    /// Seal and open the signing keys in the database.
    pub key_encryption_keys: Arc<KeyEncryptionKeys>,
    /// The audit checkpoint key.
    pub(crate) audit: AuditConfig,
    /// Trusted reverse-proxy peers.
    pub(crate) trusted_proxies: Vec<IpNet>,
    /// How many requests a client may make a minute, in each rate category.
    pub(crate) requests_per_minute: i32,
}

impl AuthConfig {
    /// Validates all service and application settings before startup. The removed
    /// clients file is refused first: clients now live in the database.
    ///
    /// # Errors
    /// Names invalid or missing variables and retains safe underlying sources.
    pub(crate) fn from_environment() -> Result<Self, ConfigError> {
        if CLIENTS_FILE.optional()?.is_some() {
            return Err(CLIENTS_FILE.refuse(
                "was removed; clients live in the database. See `auth-service client --help`.",
            ));
        }
        for variable in REMOVED_KEY_VARIABLES {
            if variable.optional()?.is_some() {
                return Err(variable.refuse(
                    "was removed; signing keys live in the database. See `auth-service keys --help`.",
                ));
            }
        }
        let origin: Origin = PUBLIC_BASE_URL.parse()?;
        let digest_keys = Arc::new(TokenDigestKeys::from_environment()?);
        Ok(Self {
            public_listener: PUBLIC_LISTENER.parse_or(DEFAULT_PUBLIC_LISTENER)?,
            dashboard: DashboardConfig::from_environment()?,
            catalog: CatalogConfig::from_environment()?,
            analytics: Store::reader_from_environment()?,
            passkey: PasskeyConfig::from_environment(&origin)?,
            federation: FederationConfig::from_environment(&origin)?,
            email: EmailConfig::from_environment(&origin, &digest_keys)?,
            audit: AuditConfig::from_environment(&origin)?,
            oidc: OidcConfig {
                origin,
                digest_keys,
                policies: PolicyLinks::on(&WEB_ORIGIN.parse_or(DEFAULT_WEB_ORIGIN)?),
                open_registration: OPEN_REGISTRATION.flag(false)?,
            },
            key_encryption_keys: Arc::new(KeyEncryptionKeys::from_environment()?),
            trusted_proxies: Self::trusted_proxies()?,
            requests_per_minute: Self::requests_per_minute()?,
        })
    }

    /// `AUTH_REQUESTS_PER_MINUTE`, a positive count the counters can hold.
    fn requests_per_minute() -> Result<i32, ConfigError> {
        let budget: std::num::NonZeroU32 =
            REQUESTS_PER_MINUTE.parse_or(DEFAULT_REQUESTS_PER_MINUTE)?;
        i32::try_from(budget.get())
            .map_err(|source| REQUESTS_PER_MINUTE.because("is too large", source))
    }

    /// Loads what the `user recover` command needs to print a recovery link: the
    /// public origin and the current token digest key, which every other setting
    /// can do without.
    ///
    /// # Errors
    /// Names an invalid or missing origin or key.
    pub(crate) fn recovery_links_from_environment() -> Result<RecoveryLinks, ConfigError> {
        let origin: Origin = PUBLIC_BASE_URL.parse()?;
        Ok(TokenDigestKeys::from_environment()?.recovery_links(&origin))
    }

    /// Loads what the `invite` commands need to derive invitation links, as
    /// [`Self::recovery_links_from_environment`] does recovery links.
    ///
    /// # Errors
    /// Names an invalid or missing origin or key.
    pub(crate) fn invitation_links_from_environment() -> Result<InvitationLinks, ConfigError> {
        let origin: Origin = PUBLIC_BASE_URL.parse()?;
        Ok(TokenDigestKeys::from_environment()?.invitation_links(&origin))
    }

    /// Reads whether email is enabled (`AUTH_SMTP_URL` is set), for commands that
    /// send no email themselves.
    ///
    /// # Errors
    /// Names an unreadable variable.
    pub(crate) fn mails_from_environment() -> Result<bool, ConfigError> {
        Ok(SMTP_URL.optional()?.is_some())
    }

    /// Uses the operator override, then piqueld's ingress ranges, then no trusted peers.
    fn trusted_proxies() -> Result<Vec<IpNet>, ConfigError> {
        let (variable, value) = if let Some(value) = TRUSTED_PROXIES.optional()? {
            (TRUSTED_PROXIES, value)
        } else if let Some(value) = INGRESS_PROXIES.optional()? {
            (INGRESS_PROXIES, value)
        } else {
            return Ok(Vec::new());
        };
        let reason = "must contain comma-separated IP addresses or CIDR ranges";
        value
            .split(',')
            .map(str::trim)
            .filter(|proxy| !proxy.is_empty())
            .map(|proxy| {
                if proxy.contains('/') {
                    proxy
                        .parse::<IpNet>()
                        .map_err(|source| variable.because(reason, source))
                } else {
                    proxy
                        .parse::<IpAddr>()
                        .map(IpNet::from)
                        .map_err(|source| variable.because(reason, source))
                }
            })
            .collect()
    }
}

/// Why a variable's secret reference does not resolve.
const UNRESOLVED: &str = "must resolve through env://NAME or file://PATH";

/// Reads the secrets that variables reference through `env://NAME` or
/// `file://PATH`, naming the variable in every error.
trait SecretVariable: Copy {
    /// Resolves the reference this required variable holds.
    fn secret(self) -> Result<SecretBytes, ConfigError>;

    /// Resolves `reference`, the value of this variable, already read.
    fn secret_from(self, reference: &str) -> Result<SecretBytes, ConfigError>;

    /// The UTF-8 text of `secret`, which this variable references.
    fn secret_text(self, secret: &SecretBytes) -> Result<&str, ConfigError>;
}

impl SecretVariable for Variable {
    fn secret(self) -> Result<SecretBytes, ConfigError> {
        self.secret_from(&self.required()?)
    }

    fn secret_from(self, reference: &str) -> Result<SecretBytes, ConfigError> {
        self.secret_reference_from(reference)?
            .resolve()
            .map_err(|source| self.error(UNRESOLVED, source).into())
    }

    fn secret_text(self, secret: &SecretBytes) -> Result<&str, ConfigError> {
        secret
            .text()
            .map_err(|source| self.because("must contain UTF-8 text", source))
    }
}

/// Audit key validation.
#[cfg(test)]
mod tests;
