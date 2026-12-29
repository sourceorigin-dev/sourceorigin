//! Resources against a real database: what a client may be granted, and the
//! grants that end with a resource or with a client's access to it.
use crate::{
    Database, DatabaseError, DatabaseTransaction, InsertUser,
    repositories::{ResourceRepository, UserRepository},
};
use sourceorigin_common::{
    ClientId, ResourceId, UserId,
    clients::ClientOwner,
    protocol::resource::{ResourceIdentifier, ResourceScope},
};
use sqlx::PgPool;

/// A client with a fresh ID, and a refresh family and a consent of a new
/// account for `audience`, whose family ID is returned with the client.
async fn granted(pool: &PgPool, audience: &str) -> (ClientId, uuid::Uuid) {
    let client: ClientId = format!("api_{}", UserId::new()).parse().expect("client ID");
    let user = account(pool).await;
    let (session, family) = (uuid::Uuid::now_v7(), uuid::Uuid::now_v7());
    sqlx::query!(
        "WITH client AS (
            INSERT INTO oidc_clients (id, display_name, allowed_scopes) VALUES ($1, 'API test', '[]')
        ), session AS (
            INSERT INTO sessions (
                id, user_id, authentication_methods, authenticated_at, expires_at, last_seen_at
            ) VALUES ($3, $2, '[]', now(), now() + interval '1 day', now())
        ), consent AS (
            INSERT INTO oidc_consents (user_id, client_id, audience, scopes)
            VALUES ($2, $1, $5, '[]')
        )
        INSERT INTO refresh_token_families (
            id, user_id, client_id, session_id, audience, scopes, authentication
        ) VALUES ($4, $2, $1, $3, $5, '[]', '{}')",
        client.as_str(),
        user.as_uuid(),
        session,
        family,
        audience,
    )
    .execute(pool)
    .await
    .expect("a grant");
    (client, family)
}

/// A new account.
async fn account(pool: &PgPool) -> UserId {
    let user = InsertUser::named("resource");
    let user = UserRepository::from_pool(pool).insert(&user).await;
    user.expect("user").id
}

/// How many consents name `audience`.
async fn consents(pool: &PgPool, audience: &str) -> i64 {
    sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM oidc_consents WHERE audience = $1"#,
        audience
    )
    .fetch_one(pool)
    .await
    .expect("consents")
}

/// Whether refresh family `id` is revoked.
async fn revoked(pool: &PgPool, id: uuid::Uuid) -> bool {
    sqlx::query_scalar!(
        r#"SELECT revoked_at IS NOT NULL AS "revoked!" FROM refresh_token_families WHERE id = $1"#,
        id
    )
    .fetch_one(pool)
    .await
    .expect("family")
}

/// A new resource `owner` manages, with a unique identifier, defining
/// `notes:read`.
async fn resource(pool: &PgPool, owner: ClientOwner) -> (ResourceId, ResourceIdentifier) {
    let id = ResourceId::new();
    let identifier: ResourceIdentifier = format!("https://{id}.example/api")
        .parse()
        .expect("identifier");
    let mut resources = ResourceRepository::from_pool(pool);
    resources
        .create(id, &identifier, &"Notes API".parse().expect("name"), owner)
        .await
        .expect("resource");
    let read: ResourceScope = "notes:read".parse().expect("scope");
    assert!(
        resources
            .put_scope(id, &read, &"Read your notes".parse().expect("description"))
            .await
            .expect("scope")
    );
    (id, identifier)
}

/// Ending a client's access to a resource revokes the refresh families that
/// client holds for it, and nobody else's; removing a scope takes it from what
/// every client may request; and deleting the resource revokes every family and
/// removes every consent for it, so its identifier starts from nothing again.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn grants_end_with_the_access_and_the_resource_they_rely_on() {
    let pool = Database::test_pool().await;
    let (id, identifier) = resource(&pool, ClientOwner::Operator).await;
    let (first, first_family) = granted(&pool, identifier.as_str()).await;
    let (second, second_family) = granted(&pool, identifier.as_str()).await;
    let mut resources = ResourceRepository::from_pool(&pool);
    let read: ResourceScope = "notes:read".parse().expect("scope");
    for client in [&first, &second] {
        resources
            .grant_access(client, id, std::slice::from_ref(&read))
            .await
            .expect("access");
    }

    assert!(resources.revoke_access(&first, id).await.expect("revoke"));
    assert!(!resources.revoke_access(&first, id).await.expect("again"));
    assert!(revoked(&pool, first_family).await);
    assert_eq!(consents(&pool, identifier.as_str()).await, 1);
    assert!(!revoked(&pool, second_family).await);

    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    let removed = tx.resources().remove_scope(id, "notes:read").await;
    assert!(removed.expect("scope"));
    tx.commit().await.expect("commit");
    let detail = resources
        .detail(id)
        .await
        .expect("detail")
        .expect("resource");
    assert_eq!(detail.scopes, []);
    assert_eq!(detail.access.len(), 1);
    assert_eq!(detail.access[0].scopes, Vec::<String>::new());

    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    tx.resources().delete(&[id]).await.expect("delete");
    tx.commit().await.expect("commit");
    assert!(revoked(&pool, second_family).await);
    assert_eq!(consents(&pool, identifier.as_str()).await, 0);
    assert!(
        resources
            .find_by_identifier(identifier.as_str())
            .await
            .expect("lookup")
            .is_none()
    );
}

/// Deleting a resource never passes over a refresh family another transaction holds,
/// nor waits for it: it fails and deletes nothing. Once the family is free, the
/// deletion ends every grant.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn a_held_family_fails_the_deletion_of_its_resource() {
    let pool = Database::test_pool().await;
    let (id, identifier) = resource(&pool, ClientOwner::Operator).await;
    let (_, family) = granted(&pool, identifier.as_str()).await;
    let mut resources = ResourceRepository::from_pool(&pool);

    let mut holder = pool.begin().await.expect("transaction");
    sqlx::query!(
        "SELECT id FROM refresh_token_families WHERE id = $1 FOR UPDATE",
        family
    )
    .fetch_one(&mut *holder)
    .await
    .expect("hold the family");
    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    let deleted = tx.resources().delete(&[id]).await;
    assert!(matches!(deleted, Err(DatabaseError::LockUnavailable(_))));
    drop(tx);
    assert!(resources.detail(id).await.expect("detail").is_some());
    assert_eq!(consents(&pool, identifier.as_str()).await, 1);
    holder.rollback().await.expect("release");

    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    tx.resources().delete(&[id]).await.expect("delete");
    tx.commit().await.expect("commit");
    assert!(revoked(&pool, family).await);
    assert_eq!(consents(&pool, identifier.as_str()).await, 0);
}

/// Removing a scope and deleting a resource wait for a token exchange that holds one
/// of the resource's delegations before they lock any scope, so the exchange can
/// still lock the scope.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn a_scope_ends_only_after_the_exchanges_that_rely_on_it() {
    let pool = Database::test_pool().await;
    let read: ResourceScope = "notes:read".parse().expect("scope");
    for delete in [false, true] {
        let (source, _) = resource(&pool, ClientOwner::Operator).await;
        let (target, _) = resource(&pool, ClientOwner::Operator).await;
        let mut resources = ResourceRepository::from_pool(&pool);
        let offered = resources.offer(source, target, (&read, &read), true).await;
        assert!(offered.expect("delegate"));

        let mut exchange = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
        sqlx::query!(
            "SELECT FROM resource_delegations WHERE to_resource_id = $1 FOR SHARE",
            target.as_uuid()
        )
        .execute(&mut *exchange.inner)
        .await
        .expect("hold the delegation");
        let changing = tokio::spawn({
            let pool = pool.clone();
            async move {
                let mut tx = DatabaseTransaction::new(pool.begin().await?);
                if delete {
                    tx.resources().delete(&[target]).await?;
                } else {
                    tx.resources().remove_scope(target, "notes:read").await?;
                }
                tx.commit().await
            }
        });
        exchange.until_blocked(1).await;
        let policy = exchange.resources().delegation_policy(source, target).await;
        policy.expect("the exchange never waits for the change");
        exchange.commit().await.expect("commit");
        changing.await.expect("task").expect("change");
    }
}
