# sourceorigin-database

Typed PostgreSQL persistence for Origin Auth and the
[SourceOrigin platform](../../docs/dev/architecture/platform.md). SQLx pools and SQL
remain private; callers use repositories or a `DatabaseTransaction`.

The platform uses `platform::Database`, `platform-migrations/` and
`sourceorigin-web migrate` with its own database and runtime role.

Origin Auth’s schema lives in immutable, versioned files under `migrations/`. Each repository
module in `src/repositories/` owns its methods and record types; `mod.rs` holds
only shared plumbing. See [database architecture](../../docs/dev/architecture/database.md)
for the layout and invariants. Run migrations through the single service binary:
`just db migrate`.

Every query is a checked SQLx macro, verified at compile time against the
committed cache in `.sqlx/`: after changing a query or a migration, run
`just db prepare` and commit the cache with the change.

Tests that need PostgreSQL are ignored by `just test`; `just db test` runs them
in a scratch cluster, then checks the cache against the migrated schema.
[Testing](../../docs/dev/testing.md#database-tests) describes them.
