//! What database tests start from, and read back: a connection, accounts,
//! sessions, delivery channels and an account's event history. This crate's
//! tests use them, and so do other crates' tests, behind the `test-util` feature.

use crate::{
    Database, DatabaseConfig, DatabaseTransaction, EventRepository, InsertSession, InsertUser,
    Limit, UserRepository,
};
use chrono::{TimeDelta, Utc};
use sourceorigin_common::{
    Handle, SessionId, UserId,
    config::Variable,
    events::{Browser, DomainEvent, Platform, UserAgentFamily},
};
use std::{net::IpAddr, time::Duration};

impl Database {
    /// Longest a test waits for something it only needs to get going: a pooled
    /// connection, a lock other tests hold, its own statements, or what it awaits
    /// from another task. On a machine loaded many times over, each can take far
    /// longer than the service allows itself. Only a wait that never ends fails it,
    /// so a test never asserts on it. nextest's slow timeout still ends a test
    /// that hangs anywhere else.
    pub const TEST_WAIT: Duration = Duration::from_mins(1);

    /// The URL of the disposable cluster that database tests run against.
    ///
    /// # Panics
    ///
    /// Panics if `TEST_DATABASE_URL` is unset.
    #[expect(
        clippy::expect_used,
        reason = "test-only fixture; documented under `# Panics`"
    )]
    #[must_use]
    pub fn test_url() -> String {
        Variable::new("TEST_DATABASE_URL")
            .required()
            .expect("TEST_DATABASE_URL must name a disposable PostgreSQL database")
    }

    /// A pool of up to `connections` to `TEST_DATABASE_URL`, such as a fixture
    /// passes to [`Self::isolated`] for a database of its own. It waits
    /// [`Self::TEST_WAIT`] for a connection, and lets a statement run, wait for a
    /// lock or sit idle in a transaction as long, where the service stops sooner:
    /// the shared database's tests queue for each other's locks, and a loaded
    /// machine slows them all. A test of those limits connects with
    /// [`DatabaseConfig::new`].
    ///
    /// # Panics
    ///
    /// Panics if `TEST_DATABASE_URL` is unset or invalid.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "test-only fixture; documented under `# Panics`"
    )]
    pub fn test_config(connections: u32) -> DatabaseConfig {
        let mut config = DatabaseConfig::new(&Self::test_url(), connections, Self::TEST_WAIT)
            .expect("database configuration");
        config.options = config.options.options(
            [Limit::STATEMENT, Limit::LOCK, Limit::IDLE_IN_TRANSACTION]
                .map(|limit| limit.at(Self::TEST_WAIT).option()),
        );
        config
    }

    /// Opens a pool of up to five connections of [`Self::test_config`] and applies
    /// the schema.
    ///
    /// # Panics
    ///
    /// Panics if `TEST_DATABASE_URL` is unset or invalid, or connecting or
    /// migrating fails.
    #[expect(
        clippy::expect_used,
        reason = "test-only fixture; documented under `# Panics`"
    )]
    pub async fn test() -> Self {
        let database = Self::connect(Self::test_config(5)).await.expect("connect");
        database.run_migrations().await.expect("migrate");
        database
    }

    /// Closes the pool, so every later query fails at once, for a test of how a
    /// caller handles a failing database.
    pub async fn close(&self) {
        self.pool.close().await;
    }
}

impl InsertUser {
    /// An account whose handle is `prefix` and a random suffix, for tests.
    ///
    /// # Panics
    ///
    /// Panics if `prefix` cannot start a handle.
    #[must_use]
    #[expect(
        clippy::expect_used,
        reason = "test-only constructor; documented under `# Panics`"
    )]
    pub fn named(prefix: &str) -> Self {
        let id = UserId::new();
        Self {
            id,
            handle: Handle::parse(&format!("{prefix}-{}", &id.to_string()[24..]))
                .expect("a handle prefix"),
            display_name: format!("{prefix} test"),
        }
    }
}

impl UserRepository<'_> {
    /// Creates the account [`InsertUser::named`] names after `prefix`, and
    /// returns its ID.
    ///
    /// # Panics
    ///
    /// Panics if `prefix` cannot start a handle, or the insert fails.
    #[expect(
        clippy::expect_used,
        reason = "test-only fixture; documented under `# Panics`"
    )]
    pub async fn insert_named(&mut self, prefix: &str) -> UserId {
        self.insert(&InsertUser::named(prefix))
            .await
            .expect("user")
            .id
    }
}

impl InsertSession {
    /// A new session of `user_id`, signed in now by no method from 192.0.2.1 in
    /// Firefox on Linux, unconfirmed, and ending after `lifetime`. Tests change the
    /// fields they test.
    #[must_use]
    pub fn lasting(user_id: UserId, lifetime: TimeDelta) -> Self {
        let now = Utc::now();
        Self {
            id: SessionId::new(),
            user_id,
            authentication_methods: Vec::new(),
            authenticated_at: now,
            expires_at: now + lifetime,
            user_agent_family: UserAgentFamily {
                browser: Browser::Firefox,
                platform: Platform::Linux,
            },
            ip: IpAddr::from([192, 0, 2, 1]),
            passkey_confirmed_at: None,
            passkey_id: None,
        }
    }
}

impl EventRepository<'_> {
    /// The newest `limit` events concerning `user_id`, newest first.
    ///
    /// # Panics
    ///
    /// Panics if the query fails, or one of the events is unknown to this release.
    #[expect(
        clippy::expect_used,
        reason = "test-only fixture; documented under `# Panics`"
    )]
    pub async fn known_history(&mut self, user_id: UserId, limit: u32) -> Vec<DomainEvent> {
        self.history_for_user(user_id, limit)
            .await
            .expect("history")
            .into_iter()
            .map(|stored| stored.event.known().cloned().expect("a known event"))
            .collect()
    }
}

impl DatabaseTransaction<'_> {
    /// Waits until `waiters` other transactions wait for a lock this one holds,
    /// directly or queued behind another waiter, so a test orders concurrent work
    /// on what the database is doing.
    ///
    /// # Panics
    ///
    /// Panics if a query fails, or fewer transactions wait within
    /// [`Database::TEST_WAIT`].
    #[expect(
        clippy::expect_used,
        reason = "test-only fixture; documented under `# Panics`"
    )]
    pub async fn until_blocked(&mut self, waiters: i64) {
        tokio::time::timeout(Database::TEST_WAIT, async {
            while self.blocked_transactions().await.expect("lock waits") < waiters {
                // wall-clock: PostgreSQL shows lock waits only in its catalog views,
                // and signals nothing when one starts.
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .expect("the other transactions wait for the holder's lock");
    }
}

/// Declares channels whose deliveries tests insert themselves, so no event causes
/// one. Each entry reads `/// Doc comment` then
/// `Name = "stored_name": Recipient => Payload;`. Tests run at once on one
/// database, so each test that claims deliveries needs a stored name of its own.
/// The calling crate must depend on `sourceorigin-common`.
#[macro_export]
macro_rules! test_channels {
    ($($(#[doc = $doc:literal])* $name:ident = $value:literal: $recipient:ty => $payload:ty;)*) => {$(
        $(#[doc = $doc])*
        struct $name;

        impl $crate::Channel for $name {
            const NAME: &'static str = $value;
            type Recipient = $recipient;
            type Payload = $payload;

            /// Causes nothing: tests insert deliveries directly.
            fn deliveries(
                _: &::sourceorigin_common::events::DomainEvent,
                _: ::core::option::Option<::sourceorigin_common::UserId>,
                _: &[$crate::Notified],
                _: &mut $crate::DatabaseTransaction<'_>,
            ) -> impl ::core::future::Future<
                Output = ::core::result::Result<
                    ::std::vec::Vec<$crate::NewDelivery<Self>>,
                    $crate::DatabaseError,
                >,
            > + ::core::marker::Send {
                ::core::future::ready(::core::result::Result::Ok(::std::vec::Vec::new()))
            }
        }
    )*};
}
