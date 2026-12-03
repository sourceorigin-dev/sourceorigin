//! One authentication authority: browser flows, settings API, OIDC, and the admin
//! dashboard on a listener of its own.
/// Settings any administrator may also change, as operations both the owner's
/// routes and the CLI run.
mod account;
/// The operations the admin dashboard and the CLI share, and signing
/// administrators in to the dashboard.
mod admin;
/// Conditions that need an administrator's attention, raised and cleared.
mod alerts;
/// The stylesheet and passkey script of auth's pages, embedded at compile time.
mod assets;
/// The tamper-evident audit chain: sealing, checkpoints, verification and pruning.
mod audit;
/// What the charts of analytics read back: periods and sign-in steps.
mod charted;
/// The command line: serving, migrations and break-glass administration.
mod cli;
/// Creating, changing, rotating the secrets of and deleting OIDC clients, and the
/// owner's operations on the clients an account manages.
mod clients;
/// Validated service and application configuration.
mod config;
/// Deleting, restoring and exporting an account, and purging it.
mod deletion;
/// Sending the outbound delivery queue.
mod deliveries;
/// The public directory: what anyone may read about an account from its ID.
mod directory;
/// The account's email addresses and their verification.
mod emails;
/// External identity provider applications and linking.
mod federation;
/// The apps that keep access to an account, and removing it.
mod grants;
/// Handle availability and renames.
mod handles;
/// The signed-in user's security history and its reports.
mod history;
/// Signup invitations' links.
mod invitations;
/// Periodic background work, coordinated across replicas.
mod jobs;
/// Signing keys: sealed storage, rotation and the key set every replica reloads.
mod keys;
/// The account's inbox: its notifications, read and unread.
mod notifications;
/// OAuth and `OpenID` Connect protocol application.
mod oidc;
/// Lists of operations every surface serving them must cover.
mod operations;
/// `WebAuthn` ceremonies and passkey management.
mod passkey;
/// Profile pictures: setting, removing and serving them.
mod pictures;
/// Account recovery for owners who lost every passkey.
mod recovery;
/// APIs registered as resources: their scopes, and the clients they admit.
mod resources;
/// Every HTTP path the service serves.
mod routes;
/// Shared browser-session extraction and HTTP trust policy.
mod security;
/// Built-in liveness and readiness.
mod service;
/// The account's sessions, and signing them out.
mod sessions;
/// Fixtures shared by the applications' tests.
#[cfg(test)]
mod tests;
/// What auth's pages report about themselves: page speed and script errors.
mod vitals;
/// auth.sourceorigin.dev's server-rendered pages.
mod web;

pub(crate) use admin::{
    AdminError, AdminService, AnnouncementDraft, AnnouncementRecipients, GracePeriod,
    HandleProblem, InviteExpiry, Letter, Operator, Reason, UserRef,
};
use audit::AuditApplication;
pub(crate) use audit::{AuditError, AuditKeys};
pub use cli::Cli;
pub(crate) use clients::{Applied, ClientRegistry, ClientRegistryError, MAX_OWNED_CLIENTS};
pub(crate) use config::{
    AuditConfig, AuthConfig, DashboardConfig, KeyEncryptionKeys, PUBLIC_BASE_URL, TokenDigestKeys,
};
use directory::DirectoryApplication;
use emails::EmailApplication;
use federation::FederationApplication;
use history::HistoryApplication;
pub(crate) use jobs::Jobs;
pub(crate) use keys::{KeyError, KeyStore, SigningKeys};
use notifications::NotificationApplication;
use oidc::OidcApplication;
use passkey::PasskeyApplication;
use pictures::PictureApplication;
use service::ServiceApplication;
use vitals::VitalsApplication;
use web::{AdminApplication, WebApplication};

use account::AccountApplication;
use assets::EmbeddedAssets;
use axum::{Router, extract::DefaultBodyLimit, http::Uri, middleware, routing::get};
use sourceorigin_repository::Database;
use sourceorigin_telemetry::HttpTelemetry;
use thiserror::Error;

/// The default `service.name` of exported telemetry.
pub(crate) const SERVICE_NAME: &str = "auth-service";
/// What is traced, and logged unless `RUST_LOG` says otherwise: auth's own
/// operations, and its database queries and committed events.
pub(crate) const TELEMETRY_FILTER: &str = "auth_service=info,sourceorigin_repository=info";

/// Bound on browser ceremony and API JSON bodies.
const MAX_REQUEST_BODY_BYTES: usize = 64 * 1024;
/// Bound on the admin dashboard's form bodies: an announcement's 20,000
/// characters and up to 1,000 accounts encode to several times that many bytes,
/// as a form percent-encodes every byte that is not plain ASCII.
const MAX_DASHBOARD_BODY_BYTES: usize = 512 * 1024;

/// Failures encountered before the service can accept requests.
#[derive(Debug, Error)]
pub(crate) enum StartupError {
    /// Passkey library initialization failed.
    #[error("could not initialize passkey application")]
    Passkey(#[from] passkey::PasskeyConfigError),
    /// Provider credentials or HTTP client initialization failed.
    #[error("could not initialize federation application")]
    Federation(#[from] federation::FederationConfigError),
    /// The OIDC metadata or signing keys could not be serialized.
    #[error("could not initialize OIDC application")]
    Oidc(#[from] oidc::OidcConfigError),
    /// The audit keys committed to the repository are malformed.
    #[error("could not read the committed audit keys")]
    AuditKeys(#[source] AuditError),
    /// The HTTP client that sends deliveries could not initialize.
    #[error("could not initialize the outbound HTTP client")]
    Outbound(#[source] reqwest::Error),
    /// A listener's host or Content-Security-Policy, from the configured origins,
    /// cannot be sent in a header.
    #[error("could not build a listener's security headers")]
    Headers(#[from] axum::http::header::InvalidHeaderValue),
}

impl AuthConfig {
    /// Builds uniformly constructed applications under shared browser-origin
    /// protection, signing and verifying with `keys`. It changes nothing in the
    /// database, so tests build several to act as replicas.
    ///
    /// # Errors
    /// Fails when an application cannot initialize.
    pub(crate) fn router(
        &self,
        database: Database,
        keys: &SigningKeys,
    ) -> Result<Router, StartupError> {
        let oidc = OidcApplication::new(database.clone(), &self.oidc, keys.clone())?;
        let federation = FederationApplication::new(database.clone(), &self.federation)?;
        let passkeys = self.passkeys(database.clone(), oidc.clone())?;
        let web = WebApplication::new(
            database.clone(),
            self,
            oidc.clone(),
            federation.clone(),
            passkeys.clone(),
        );
        let application = Router::new()
            .merge(ServiceApplication::new(database.clone(), keys.clone()).routes())
            .merge(passkeys.routes())
            .merge(federation.clone().routes())
            .merge(HistoryApplication::new(database.clone()).routes())
            .merge(NotificationApplication::new(database.clone()).routes())
            .merge(AuditApplication::new(database.clone(), self.audit.keys.clone()).routes())
            .merge(AccountApplication::new(database.clone()).routes())
            .merge(EmailApplication::new(database.clone(), &self.email).routes())
            .merge(PictureApplication::new(database.clone()).routes())
            .merge(DirectoryApplication::new(database.clone()).routes())
            .merge(VitalsApplication::routes())
            .merge(web.routes())
            .merge(oidc.routes());
        let policy = security::HttpSecurity::new(self, database)?;
        let protected = application
            .fallback(get(
                |uri: Uri| async move { EmbeddedAssets::serve(uri.path()) },
            ))
            .layer(DefaultBodyLimit::max(MAX_REQUEST_BODY_BYTES))
            .layer(middleware::from_fn_with_state(
                policy,
                security::HttpSecurity::protect,
            ));
        Ok(HttpTelemetry::default()
            .quiet(&[routes::service::LIVE, routes::service::READY])
            .wrap(protected))
    }

    /// The passkey ceremonies over `database`, completing related origins'
    /// sign-ins with `oidc`, for the dashboard too if auth serves one.
    fn passkeys(
        &self,
        database: Database,
        oidc: OidcApplication,
    ) -> Result<PasskeyApplication, StartupError> {
        let dashboard = self.dashboard.as_ref().map(|dashboard| &dashboard.origin);
        Ok(PasskeyApplication::new(
            database,
            &self.passkey,
            &self.email,
            dashboard,
            oidc,
        )?)
    }

    /// The admin dashboard's passkey ceremonies over `database`: auth's, with an
    /// OIDC application of their own, signing with `keys`.
    pub(crate) fn dashboard_passkeys(
        &self,
        database: Database,
        keys: &SigningKeys,
    ) -> Result<PasskeyApplication, StartupError> {
        let oidc = OidcApplication::new(database.clone(), &self.oidc, keys.clone())?;
        self.passkeys(database, oidc)
    }

    /// Builds the admin dashboard `dashboard` sets up, for the admin listener
    /// only, under that listener's own security layer: the dashboard's host and
    /// origin only, the same-origin rule for its forms, its own request budget,
    /// its own body limit, [`MAX_DASHBOARD_BODY_BYTES`], and the public
    /// listener's deadline. Its telemetry is labelled
    /// `sourceorigin.listener = "admin"`. Its passkey confirmations sign nothing,
    /// but auth's passkey ceremonies, which they run, are built with `keys`.
    ///
    /// # Errors
    /// Fails when the dashboard's host or policy cannot be sent in a header, or
    /// its passkey ceremonies cannot initialize.
    pub(crate) fn admin_router(
        &self,
        database: Database,
        keys: &SigningKeys,
        dashboard: &DashboardConfig,
    ) -> Result<Router, StartupError> {
        let policy = security::HttpSecurity::admin(self, database.clone(), &dashboard.origin)?;
        let passkeys = self.dashboard_passkeys(database.clone(), keys)?;
        let pages = AdminApplication::new(database, self, dashboard, passkeys)
            .routes()
            .layer(DefaultBodyLimit::max(MAX_DASHBOARD_BODY_BYTES))
            .layer(middleware::from_fn_with_state(
                policy,
                security::HttpSecurity::protect,
            ));
        Ok(HttpTelemetry::default().listener("admin").wrap(pages))
    }
}
