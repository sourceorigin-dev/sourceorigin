use super::{AdminError, Operator};
use crate::handles::Handles;
use sourceorigin_database::{Database, DatabaseError, DatabaseTransaction};
use sourceorigin_telemetry::analytics::Store;

/// The database as [`AdminService`](super::AdminService)'s operations reach it:
/// a read gets it from [`Self::read`], which checks its operator first, and a
/// change begins its transaction with [`Self::begin`].
#[derive(Clone)]
pub(super) struct AdminDatabase(Database);

impl AdminDatabase {
    /// Guards `database`.
    pub(super) const fn new(database: Database) -> Self {
        Self(database)
    }

    /// The database, for a read `operator` runs, in a transaction or not.
    ///
    /// # Errors
    /// Fails when the operator may not read ([`Operator::authorize_read`]), or a
    /// query fails.
    pub(super) async fn read(&self, operator: &Operator) -> Result<&Database, AdminError> {
        operator.authorize_read(&self.0).await?;
        Ok(&self.0)
    }

    /// Begins a change's transaction. It checks no operator:
    /// `AdminService::finish` does, before it commits. An operation that shows
    /// what it reads begins its own from [`Self::read`]'s database instead.
    ///
    /// # Errors
    /// Fails when the transaction cannot begin.
    pub(super) async fn begin(&self) -> Result<DatabaseTransaction<'_>, DatabaseError> {
        self.0.begin().await
    }

    /// The handle rules and rename operation. The caller supplies the
    /// transaction and checks its operator.
    pub(super) const fn handles(&self) -> Handles<'_> {
        Handles::new(&self.0)
    }
}

/// The analytics database as [`AdminService`](super::AdminService)'s operations
/// reach it, through ClickHouse's read-only user: [`Self::read`] checks the
/// operator first.
#[derive(Clone)]
pub(crate) struct AdminAnalytics(Store);

impl AdminAnalytics {
    /// Guards `reader`, ClickHouse's read-only user.
    #[must_use]
    pub(crate) const fn new(reader: Store) -> Self {
        Self(reader)
    }

    /// The analytics database, for a read `operator` runs, once `database` says
    /// they may.
    ///
    /// # Errors
    /// Fails when [`AdminDatabase::read`] does.
    pub(super) async fn read(
        &self,
        database: &AdminDatabase,
        operator: &Operator,
    ) -> Result<&Store, AdminError> {
        database.read(operator).await?;
        Ok(&self.0)
    }
}
