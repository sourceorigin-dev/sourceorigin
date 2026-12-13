//! SourceOrigin's site, platform API and platform database migrations.

use axum::Router;
use clap::{Parser, Subcommand};
use sourceorigin_auth::{DiscoveryError, Issuer, ResourceError};
use sourceorigin_common::{
    ErrorChain,
    config::{ConfigurationError, Origin, SecretBytes, Variable},
};
use sourceorigin_database::{
    DatabaseConfig, DatabaseConnectionError, DatabaseError, RuntimeRole, platform::Database,
};
use sourceorigin_telemetry::{Export, Telemetry, TelemetryError};
use sourceorigin_web::Site;
use std::{net::SocketAddr, process::ExitCode, time::Duration};
use tokio::{net::TcpListener, signal::unix::SignalKind};

sourceorigin_common::variables! {
    /// Every variable sourceorigin-web reads, in the configuration reference's order.
    #[cfg(test)]
    const VARIABLES;

    /// Auth's origin, such as `https://auth.sourceorigin.dev`. sourceorigin.dev links its pages
    /// and redirects unmatched site paths there. Required to serve.
    const AUTH_ORIGIN = "WEB_AUTH_ORIGIN";
    /// The address sourceorigin-web listens on, behind piqueld's gateway.
    const LISTENER = "WEB_LISTENER", default DEFAULT_LISTENER;
    /// Public HTTPS origin for the platform API, such as `https://api.sourceorigin.dev`.
    /// Its `/api` URL is the OAuth resource. Omit for a site without the platform API.
    const PLATFORM_ORIGIN = "PLATFORM_ORIGIN";
    /// PostgreSQL URL of the platform database with its own runtime user.
    /// Use `sslmode=verify-full` for TCP, explicit `sslmode=disable` on a trusted
    /// private network or a local Unix socket. Required for the API and migrations.
    const DATABASE_URL = "PLATFORM_DATABASE_URL";
    /// Runtime password reference (`env://NAME` or `file:///path`). Required for
    /// the API and migrations. Leave the password out of `PLATFORM_DATABASE_URL`.
    const DATABASE_PASSWORD = "PLATFORM_DATABASE_PASSWORD";
    /// Secret reference to the platform database owner's PostgreSQL URL.
    /// Only `sourceorigin-web migrate` needs it, to apply migrations and provision the runtime role.
    const OWNER_URL = "PLATFORM_DATABASE_OWNER_URL";
}
/// [`LISTENER`] when none is configured.
const DEFAULT_LISTENER: &str = "127.0.0.1:8080";

/// The default `service.name` of exported telemetry.
const SERVICE_NAME: &str = "sourceorigin-web";
/// What is traced, and logged unless `RUST_LOG` says otherwise.
const TELEMETRY_FILTER: &str = "sourceorigin_web=info";
/// How long telemetry may take to flush on exit.
const TELEMETRY_FLUSH: Duration = Duration::from_secs(3);
/// Maximum wait for a platform database connection.
const DATABASE_CONNECT_TIMEOUT: Duration = Duration::from_secs(5);

/// Serve SourceOrigin or migrate its platform database.
#[derive(Parser)]
struct Cli {
    /// Omit to serve the site.
    #[command(subcommand)]
    command: Option<Command>,
}

/// Maintenance commands.
#[derive(Subcommand)]
enum Command {
    /// Apply platform migrations and grant the runtime role access.
    Migrate,
}

/// Why the server stopped.
#[derive(Debug, thiserror::Error)]
enum WebError {
    /// A variable is missing or invalid.
    #[error("invalid configuration")]
    Configuration(#[from] ConfigurationError),
    /// The issuer's metadata could not be loaded.
    #[error("could not discover Origin Auth")]
    Discovery(#[from] DiscoveryError),
    /// The API origin did not produce a valid audience.
    #[error("invalid platform resource")]
    Resource(#[from] ResourceError),
    /// The platform pool could not open.
    #[error("invalid platform database connection")]
    Connection(#[from] DatabaseConnectionError),
    /// A platform database operation failed.
    #[error("platform database failed")]
    Database(#[from] DatabaseError),
    /// Telemetry could not start or flush.
    #[error("telemetry failed")]
    Telemetry(#[from] TelemetryError),
    /// The listener could not bind or serve.
    #[error("could not serve HTTP")]
    Serve(#[from] std::io::Error),
}

/// The configured server.
struct Web {
    /// Where it listens.
    listener: SocketAddr,
    /// What it serves.
    router: Router,
}

impl Web {
    /// Returns the secret bytes referenced by `variable`. An invalid reference
    /// or unreadable secret is a configuration error.
    fn secret(variable: Variable) -> Result<SecretBytes, ConfigurationError> {
        variable
            .secret_reference()?
            .resolve()
            .map_err(|error| variable.error("must refer to a readable secret", error))
    }

    /// The runtime connection and password for serving or provisioning.
    fn runtime() -> Result<(DatabaseConfig, SecretBytes), WebError> {
        let url: url::Url = DATABASE_URL.parse()?;
        if url.password().is_some() || url.query_pairs().any(|(key, _)| key == "password") {
            return Err(DATABASE_URL
                .invalid("must omit the password. Use PLATFORM_DATABASE_PASSWORD instead")
                .into());
        }
        let config = DatabaseConfig::new(url.as_str(), 10, DATABASE_CONNECT_TIMEOUT)?;
        Ok((config, Self::secret(DATABASE_PASSWORD)?))
    }

    /// Applies migrations and provisions the runtime role as the database owner.
    /// Fails on configuration, migration or provisioning errors.
    async fn migrate() -> Result<(), WebError> {
        let (runtime, password) = Self::runtime()?;
        let role = RuntimeRole::new(&runtime, password.text()?)?;
        let owner = DatabaseConfig::new(
            Self::secret(OWNER_URL)?.text()?,
            1,
            DATABASE_CONNECT_TIMEOUT,
        )?;
        if owner.database_name() != runtime.database_name() {
            return Err(OWNER_URL
                .invalid("must name the same database as PLATFORM_DATABASE_URL")
                .into());
        }
        Ok(Database::migrate(owner, &role).await?)
    }

    /// Connects to the configured platform services only when the API is enabled.
    async fn from_environment() -> Result<Self, WebError> {
        let auth: Origin = AUTH_ORIGIN.parse()?;
        let site = Site::new(auth.clone());
        let router = if let Some(origin) = PLATFORM_ORIGIN.parse_optional()? {
            let (runtime, password) = Self::runtime()?;
            let database = Database::connect(runtime.with_password(password.text()?)).await?;
            database.repository_limit().await?;
            let issuer = Issuer::discover(&auth.serialized()).await?;
            site.with_platform(origin, &issuer, database)?
        } else {
            site.router()
        };
        Ok(Self {
            listener: LISTENER.parse_or(DEFAULT_LISTENER)?,
            router,
        })
    }

    /// Serves until Ctrl+C or SIGTERM, then lets in-flight requests finish.
    async fn serve(self) -> Result<(), WebError> {
        let listener = TcpListener::bind(self.listener).await?;
        tracing::info!(address = %listener.local_addr()?, "sourceorigin.dev listening");
        let mut terminate = tokio::signal::unix::signal(SignalKind::terminate())?;
        axum::serve(listener, self.router)
            .with_graceful_shutdown(async move {
                tokio::select! {
                    _ = tokio::signal::ctrl_c() => {}
                    _ = terminate.recv() => {}
                }
                tracing::info!("shutting down");
            })
            .await?;
        Ok(())
    }

    /// Installs telemetry, serves, then flushes telemetry for up to
    /// [`TELEMETRY_FLUSH`]. A failed flush is only reported.
    async fn run() -> Result<(), WebError> {
        let command = Cli::parse().command;
        let export = if command.is_some() {
            Export::Optional
        } else {
            Export::Required
        };
        let telemetry = Telemetry::init(SERVICE_NAME, TELEMETRY_FILTER, export)?;
        let result = match command {
            Some(Command::Migrate) => Self::migrate().await,
            None => async { Self::from_environment().await?.serve().await }.await,
        };
        if let Err(error) = telemetry.shutdown(TELEMETRY_FLUSH).await {
            eprintln!("warning: {}", ErrorChain(&error));
        }
        result
    }
}

/// Runs the server, printing a failure with its causes.
#[tokio::main]
async fn main() -> ExitCode {
    match Web::run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("error: {}", ErrorChain(&error));
            ExitCode::FAILURE
        }
    }
}

/// The configuration reference's sourceorigin-web section says what this file declares.
/// `just docs reference` rewrites it.
#[cfg(test)]
#[test]
fn configuration_reference_is_current() {
    use sourceorigin_common::config::{GeneratedFile, Section};
    GeneratedFile {
        path: concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../docs/dev/operations/variables/sourceorigin-web.md"
        )
        .into(),
        text: Section::render(
            &[
                Section {
                    title: "Service",
                    variables: VARIABLES,
                },
                Section {
                    title: "Analytics",
                    variables: sourceorigin_telemetry::analytics::VARIABLES,
                },
            ],
            3,
            "the variables in `apps/sourceorigin/src/main.rs`",
        )
        .expect("rendered"),
    }
    .write_or_compare()
    .expect("current reference");
}
