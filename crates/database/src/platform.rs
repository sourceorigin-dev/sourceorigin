//! Typed access to the SourceOrigin platform database.

use crate::{DatabaseConfig, DatabaseConnectionError, DatabaseError, RuntimeRole};
use sqlx::migrate::Migrator;

/// The platform's own migration history.
pub(crate) static MIGRATOR: Migrator = sqlx::migrate!("./platform-migrations");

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
    pub async fn migrate(&self, role: &RuntimeRole) -> Result<(), DatabaseError> {
        self.0.migrate(&MIGRATOR).await?;
        self.0
            .provision_with(role, include_str!("connection/platform_grants.sql"))
            .await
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
        Self::connect(owner)
            .await
            .map_err(DatabaseError::operation)?
            .migrate(&role)
            .await?;
        Self::connect(runtime.with_password(password))
            .await
            .map_err(DatabaseError::operation)
    }
}

#[cfg(test)]
mod tests;
