//! Typed access to the SourceOrigin platform database.

use crate::{DatabaseConfig, DatabaseConnectionError, DatabaseError, RuntimeRole};
use sqlx::migrate::Migrator;

/// The platform's own migration history.
static MIGRATOR: Migrator = sqlx::migrate!("./platform-migrations");

/// A connection pool exposing only platform operations.
#[derive(Clone)]
pub struct Database(crate::Database);

impl Database {
    /// Connects to the platform database without migrating it.
    ///
    /// # Errors
    /// Returns the connection failure if the pool cannot open.
    pub async fn connect(config: DatabaseConfig) -> Result<Self, DatabaseConnectionError> {
        crate::Database::connect(config).await.map(Self)
    }

    /// Applies platform migrations as the owner under the migration lock,
    /// then provisions `role` under the provisioning lock.
    ///
    /// # Errors
    /// Returns a connection, migration or role provisioning failure.
    pub async fn migrate(owner: DatabaseConfig, role: &RuntimeRole) -> Result<(), DatabaseError> {
        let database = crate::Database::connect(owner)
            .await
            .map_err(DatabaseError::operation)?;
        database.migrate(&MIGRATOR).await?;
        database
            .provision_with(role, include_str!("connection/platform_grants.sql"))
            .await
    }

    /// The default number of repositories an account may own.
    ///
    /// # Errors
    /// Returns the query failure, including a missing defaults row.
    pub async fn repository_limit(&self) -> Result<u32, DatabaseError> {
        let limit = sqlx::query_scalar!("SELECT repository_limit FROM platform.defaults")
            .fetch_one(&self.0.pool)
            .await?;
        u32::try_from(limit).map_err(DatabaseError::operation)
    }

    /// Creates a fresh database and runtime role on the disposable test cluster.
    ///
    /// # Errors
    /// Returns the setup or connection failure.
    ///
    /// # Panics
    /// Panics if `TEST_DATABASE_URL` is missing or invalid.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn isolated() -> Result<Self, DatabaseError> {
        let owner = crate::Database::create_isolated(crate::Database::test_config(2)).await?;
        let name = format!("platform_{}", uuid::Uuid::now_v7().simple());
        let mut runtime = owner.clone();
        runtime.options = runtime.options.username(&name);
        let password = "test platform password";
        let role = RuntimeRole::new(&runtime, password).map_err(DatabaseError::operation)?;
        Self::migrate(owner, &role).await?;
        Self::connect(runtime.with_password(password))
            .await
            .map_err(DatabaseError::operation)
    }
}
