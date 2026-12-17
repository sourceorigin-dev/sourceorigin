//! Platform database permissions.

use super::Database;

/// The login can use the schema but cannot create objects in it or read migration history.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn platform_runtime_has_only_schema_usage() {
    let database = Database::isolated().await.expect("platform database");
    let grants = sqlx::query!(
        r#"SELECT
            has_schema_privilege('platform', 'USAGE') AS "usage!",
            has_schema_privilege('platform', 'CREATE') AS "create!",
            has_table_privilege('_sqlx_migrations', 'SELECT') AS "history!""#
    )
    .fetch_one(&database.0.pool)
    .await
    .expect("runtime privileges");
    assert!(grants.usage);
    assert!(!grants.create);
    assert!(!grants.history);
}
