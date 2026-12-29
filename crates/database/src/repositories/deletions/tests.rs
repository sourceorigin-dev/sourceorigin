//! Scheduling, restore tokens and the purge.
use super::*;
use crate::{Database, DatabaseTransaction, EventRepository, RestoreToken, UserRepository};
use chrono::Duration;
use sourceorigin_common::{
    AccountStatus, ClientId, PasskeyId, Personal, Provider, SessionId, TokenId,
    events::{
        AccountEvent, Actor, AlertEvent, Browser, DomainEvent, EventContext, IdentityEvent,
        Platform, RequestOrigin, SessionEvent, UserAgentFamily,
    },
};
use sourceorigin_common::{AuthenticationMethod, events::SignInFailure};
use sqlx::Acquire;
use std::net::IpAddr;

/// A restore token is found while unexpired and its passkey active, and a newer
/// one replaces it. Cancelling the deletion ends both the schedule and the token.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn restore_tokens_expire_and_end_with_the_deletion() {
    let pool = Database::test_pool().await;
    let user = UserRepository::from_pool(&pool)
        .insert_named("restore")
        .await;
    let mut deletions = AccountDeletionRepository::from_pool(&pool);
    let purge_after = Utc::now() + Duration::days(30);
    let scheduled = deletions
        .schedule(user, purge_after)
        .await
        .expect("schedule");
    assert!(matches!(
        deletions.schedule(user, purge_after).await,
        Err(DatabaseError::Conflict(_))
    ));
    assert_eq!(
        deletions.find(user).await.expect("find"),
        Some(scheduled.clone())
    );

    let (old, new, expired) = ([1; 32], [2; 32], [3; 32]);
    let passkey = PasskeyId::new();
    sqlx::query!(
        "INSERT INTO passkey_credentials (id, credential_id, user_id, credential, friendly_name)
        VALUES ($1, uuid_send($1), $2, '{}', 'Restore test')",
        passkey.as_uuid(),
        user.as_uuid()
    )
    .execute(&pool)
    .await
    .expect("passkey");
    let later = Utc::now() + Duration::minutes(5);
    for digest in [old, new] {
        let issued = deletions
            .issue_restore_token(user, &digest, passkey, later)
            .await
            .expect("issue");
        assert_eq!(issued, Some(scheduled.clone()));
    }
    assert_eq!(
        deletions.find_by_restore_token(&old).await.expect("old"),
        None
    );
    assert_eq!(
        deletions.find_by_restore_token(&new).await.expect("new"),
        Some(RestoreToken {
            user_id: user,
            passkey_id: passkey
        })
    );
    sqlx::query!(
        "UPDATE passkey_credentials SET revoked_at = now() WHERE id = $1",
        passkey.as_uuid()
    )
    .execute(&pool)
    .await
    .expect("revoke");
    assert_eq!(
        deletions
            .find_by_restore_token(&new)
            .await
            .expect("revoked"),
        None,
        "a revoked passkey's token restores nothing"
    );
    deletions
        .issue_restore_token(user, &expired, passkey, Utc::now() - Duration::seconds(1))
        .await
        .expect("issue expired");
    assert_eq!(
        deletions
            .find_by_restore_token(&expired)
            .await
            .expect("expired"),
        None
    );

    assert!(deletions.cancel(user).await.expect("cancel"));
    assert!(!deletions.cancel(user).await.expect("cancel again"));
    assert_eq!(deletions.find(user).await.expect("find"), None);
    assert_eq!(
        deletions
            .issue_restore_token(user, &old, passkey, later)
            .await
            .expect("issue"),
        None,
        "an account that is not scheduled gets no token"
    );

    let mut users = UserRepository::from_pool(&pool);
    users
        .set_status(user, AccountStatus::Deleting)
        .await
        .expect("deleting");
    deletions
        .schedule(user, purge_after)
        .await
        .expect("schedule again");
    users
        .set_status(user, AccountStatus::Disabled)
        .await
        .expect("disable");
    assert_eq!(deletions.find(user).await.expect("find"), None);
}

/// After a purge no row of any table references the account through a foreign
/// key, and its events, and those it caused about others, keep no personal data.
/// The foreign keys are read from the catalog, and each must hold a row of the
/// account before the purge, so a table added later fails here until this test
/// gives the account a row in it and the purge removes that row.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn purge_leaves_nothing_that_references_or_identifies_the_account() {
    let pool = Database::test_pool().await;
    let user = UserRepository::from_pool(&pool)
        .insert_named("purged")
        .await;
    let bystander = UserRepository::from_pool(&pool)
        .insert_named("bystander")
        .await;
    let client = format!("purge-{user}");
    let (session, code, family) = (SessionId::new(), TokenId::new(), TokenId::new());
    let (alone, shared, everyone) = (TokenId::new(), TokenId::new(), TokenId::new());
    sqlx::raw_sql(&format!(
        "INSERT INTO oidc_clients (id, display_name, allowed_scopes, owner_id)
        VALUES ('{client}', 'Purge test', '[]', '{user}');
        INSERT INTO registration_tokens (id, owner_id, secret_digest, label, expires_at)
        VALUES (uuidv7(), '{user}', sha256(uuid_send('{user}')), 'Purge', now() + interval '1 day');
        INSERT INTO resources (id, identifier, display_name, owner_id)
        VALUES (uuidv7(), 'https://{client}.example/api', 'Purge test', '{user}');
        UPDATE handles SET project_owner_id = '{user}', project_id = uuidv7(), reservation_id = uuidv7()
        WHERE user_id = '{user}';
        INSERT INTO profile_pictures (user_id, id, image) VALUES ('{user}', uuidv7(), '\\x00');
        -- Expired, so it does not refuse the administrator rights below.
        INSERT INTO account_recoveries (id, user_id, secret_digest, started_at, expires_at)
        VALUES (uuidv7(), '{user}', uuid_send('{user}'), now() - interval '2 days',
            now() - interval '1 day');
        INSERT INTO user_emails (id, user_id, normalized_email, verified_at, is_primary)
        VALUES (uuidv7(), '{user}', '{client}@example.com', now(), TRUE);
        INSERT INTO passkey_credentials (id, credential_id, user_id, credential, friendly_name)
        VALUES (uuidv7(), uuid_send('{user}'), '{user}', '{{}}', 'Purge test');
        INSERT INTO external_login_identities (id, user_id, provider_name, issuer, subject)
        VALUES (uuidv7(), '{user}', 'github', 'https://github.com', '{client}');
        INSERT INTO oidc_consents (user_id, client_id, audience, scopes)
        VALUES ('{user}', '{client}', 'test', '[]');
        INSERT INTO client_resource_access (client_id, resource_id, scopes)
        SELECT '{client}', id, '[]' FROM resources WHERE owner_id = '{user}';
        INSERT INTO oidc_implicit_grants (user_id, client_id, resource_id, scopes)
        SELECT '{user}', '{client}', id, '[]' FROM resources WHERE owner_id = '{user}';
        INSERT INTO administrators (user_id) VALUES ('{user}');
        INSERT INTO notification_preferences (user_id, category, email)
        VALUES ('{user}', 'announcements', FALSE);
        INSERT INTO analytics_opt_outs (user_id) VALUES ('{user}');
        INSERT INTO notifications (id, user_id, payload)
        VALUES (uuidv7(), '{user}', '{{\"kind\": \"account_enabled\"}}');
        INSERT INTO authorization_requests (
            id, secret_digest, client_id, redirect_uri, client_state, pkce_challenge, scopes,
            audience, interaction, expires_at, hinted_user_id, digest_key
        ) VALUES (
            uuidv7(), uuid_send('{user}'), '{client}', 'https://client.example/callback', 'state',
            'challenge', '[]', 'test', 'as_needed', now() + interval '5 minutes', '{user}', 'test'
        );
        INSERT INTO sessions (id, user_id, authentication_methods, authenticated_at, expires_at, last_seen_at)
        VALUES ('{session}', '{user}', '[\"passkey\"]', now(), now() + interval '1 day', now());
        INSERT INTO browser_session_secrets (session_id, secret_digest)
        VALUES ('{session}', uuid_send('{session}'));
        INSERT INTO device_authorizations (
            id, secret_digest, user_code_digest, digest_key, client_id, scopes, audience, status,
            user_id, session_id, poll_interval, expires_at
        ) VALUES (
            uuidv7(), uuid_send('{user}'), uuid_send('{session}'), 'test', '{client}', '[]',
            'test', 'approved', '{user}', '{session}', 5, now() + interval '5 minutes'
        );
        INSERT INTO known_devices (user_id, device_digest, user_agent_family)
        VALUES ('{user}', sha256(uuid_send('{user}')), 'firefox/linux');
        INSERT INTO federation_transactions (
            id, provider_name, state_digest, browser_digest, nonce, pkce_verifier, return_to,
            link_user_id, link_session_id, expires_at
        ) VALUES (
            uuidv7(), 'github', sha256(uuid_send('{session}')), sha256(uuid_send('{user}')),
            'nonce', 'verifier', '/settings', '{user}', '{session}', now() + interval '5 minutes'
        );
        INSERT INTO pending_federation (
            id, browser_digest, provider_name, issuer, subject, display_name, return_to,
            link_user_id, expires_at
        ) VALUES (
            uuidv7(), sha256(uuid_send('{user}')), 'github', 'https://github.com', '{client}',
            'Purge test', '/settings', '{user}', now() + interval '5 minutes'
        );
        INSERT INTO webauthn_ceremonies (id, user_id, session_id, ceremony_kind, challenge_digest, state, expires_at)
        VALUES (uuidv7(), '{user}', '{session}', 'enrollment', '\\x00', '{{}}', now() + interval '5 minutes');
        INSERT INTO authorization_codes (
            id, secret_digest, client_id, user_id, session_id, redirect_uri, pkce_challenge,
            scopes, audience, expires_at, authentication, digest_key
        ) VALUES (
            '{code}', uuid_send('{code}'), '{client}', '{user}', '{session}',
            'https://client.example/callback', 'challenge', '[]', 'test',
            now() + interval '1 minute', '{{}}', 'test'
        );
        INSERT INTO refresh_token_families (
            id, user_id, client_id, session_id, audience, scopes, authentication, authorization_code_id
        ) VALUES ('{family}', '{user}', '{client}', '{session}', 'test', '[]', '{{}}', '{code}');
        INSERT INTO refresh_tokens (id, family_id, secret_digest, expires_at, digest_key)
        VALUES (uuidv7(), '{family}', uuid_send('{family}'), now() + interval '1 day', 'test');
        INSERT INTO announcements (id, subject, body, everyone, sent_at) VALUES
            ('{alone}', 'About you', 'Text', FALSE, now()),
            ('{shared}', 'About you both', 'Text', FALSE, now()),
            ('{everyone}', 'About everyone', 'Text', TRUE, now());
        INSERT INTO announcement_recipients (announcement_id, user_id) VALUES
            ('{alone}', '{user}'), ('{shared}', '{user}'), ('{shared}', '{bystander}'),
            ('{everyone}', '{user}'), ('{everyone}', '{bystander}');
        INSERT INTO deliveries (id, channel, destination, recipient, payload, status) VALUES
            (uuidv7(), 'email', 'account', to_jsonb('{user}'::text),
                '{{\"type\": \"notification\", \"address\": \"{client}@example.com\"}}', 'succeeded'),
            (uuidv7(), 'backchannel_logout', 'https://client.example/logout', to_jsonb('{user}'::text),
                '{{}}', 'pending');"
    ))
    .execute(&pool)
    .await
    .expect("rows referencing the account");
    let origin = RequestOrigin {
        client_ip: Some(IpAddr::from([192, 0, 2, 9])),
        user_agent_family: Some(UserAgentFamily {
            browser: Browser::Safari,
            platform: Platform::MacOs,
        }),
    };
    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    let mine = EventContext {
        actor: Actor::User {
            user_id: user,
            session_id: None,
        },
        origin,
        reason: None,
    };
    tx.record(
        &mine,
        Some(user),
        DomainEvent::Identity(IdentityEvent::Linked {
            provider: Provider::GitHub,
            subject: Personal::Value(client.clone()),
        }),
    )
    .await
    .expect("own event");
    let as_admin = EventContext {
        actor: Actor::Admin {
            user_id: user,
            session_id: SessionId::new(),
        },
        origin,
        reason: None,
    };
    tx.record(
        &as_admin,
        Some(bystander),
        DomainEvent::Account(AccountEvent::Viewed {}),
    )
    .await
    .expect("event caused about another account");
    let theirs = EventContext {
        actor: Actor::User {
            user_id: bystander,
            session_id: None,
        },
        origin,
        reason: None,
    };
    tx.record(
        &theirs,
        Some(bystander),
        DomainEvent::Account(AccountEvent::Enabled {}),
    )
    .await
    .expect("bystander's own event");
    tx.deletions()
        .schedule(user, Utc::now())
        .await
        .expect("schedule");
    tx.commit().await.expect("commit");

    let references = || async {
        sqlx::query!(
            r#"SELECT
            c.conrelid::regclass::text AS "table!", source.attname::text AS "column!",
            (xpath('/row/c/text()', query_to_xml(format(
                'SELECT count(*) AS c FROM %s WHERE %I = %L',
                c.conrelid::regclass, source.attname, $1::text
            ), FALSE, TRUE, '')))[1]::text::bigint AS "rows!"
        FROM pg_constraint c
        CROSS JOIN unnest(c.conkey, c.confkey) AS k(source_key, target_key)
        JOIN pg_attribute source ON source.attrelid = c.conrelid AND source.attnum = k.source_key
        JOIN pg_attribute target ON target.attrelid = c.confrelid AND target.attnum = k.target_key
        WHERE c.contype = 'f' AND c.confrelid = 'users'::regclass AND target.attname = 'id'"#,
            user.to_string(),
        )
        .fetch_all(&pool)
        .await
        .expect("references")
    };
    let unseeded: Vec<_> = references()
        .await
        .into_iter()
        .filter(|row| row.rows == 0)
        .collect();
    assert!(
        unseeded.is_empty(),
        "give the account a row in {unseeded:?}"
    );

    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    assert!(tx.deletions().purge(user).await.expect("purge"));
    tx.commit().await.expect("commit");
    let remaining: Vec<_> = references()
        .await
        .into_iter()
        .filter(|row| row.rows > 0)
        .collect();
    assert!(remaining.is_empty(), "{remaining:?}");

    let events = EventRepository::from_pool(&pool)
        .history_for_user(user, 10)
        .await
        .expect("history");
    let [own] = <[_; 1]>::try_from(events).expect("one own event");
    assert_eq!(own.origin, Personal::Erased);
    assert_eq!(
        own.event.known(),
        Some(&DomainEvent::Identity(IdentityEvent::Linked {
            provider: Provider::GitHub,
            subject: Personal::Erased,
        }))
    );
    let bystanders = EventRepository::from_pool(&pool)
        .history_for_user(bystander, 10)
        .await
        .expect("bystander history");
    let erased: Vec<_> = bystanders
        .iter()
        .map(|event| {
            (
                event.event.known().cloned(),
                event.origin == Personal::Erased,
            )
        })
        .collect();
    assert_eq!(
        erased,
        [
            (Some(DomainEvent::Account(AccountEvent::Enabled {})), false),
            (Some(DomainEvent::Account(AccountEvent::Viewed {})), true),
        ]
    );
    let mut late = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    late.record(
        &mine,
        Some(user),
        DomainEvent::Account(AccountEvent::Enabled {}),
    )
    .await
    .expect("late event");
    late.commit().await.expect("commit");
    let latest = EventRepository::from_pool(&pool)
        .history_for_user(user, 1)
        .await
        .expect("history");
    assert_eq!(latest[0].origin, Personal::Erased);

    let channels = sqlx::query_scalar!(
        "SELECT channel FROM deliveries WHERE recipient = to_jsonb($1::text) ORDER BY channel",
        user.to_string(),
    )
    .fetch_all(&pool)
    .await
    .expect("deliveries");
    assert_eq!(channels, ["backchannel_logout"]);

    let kept = sqlx::query_scalar!(
        "SELECT id FROM announcements WHERE id = ANY($1) ORDER BY id",
        &[alone, shared, everyone].map(TokenId::as_uuid)[..],
    )
    .fetch_all(&pool)
    .await
    .expect("announcements");
    assert_eq!(kept, [shared.as_uuid(), everyone.as_uuid()]);
}

/// A live app that the account registered with its own registration token doesn't
/// keep the account from being deleted: the purge deletes the app first, in the
/// same transaction, and only its tombstone stays, without owner or token.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn an_app_its_own_token_registered_does_not_stop_the_purge() {
    let pool = Database::test_pool().await;
    let user = UserRepository::from_pool(&pool)
        .insert_named("registrar")
        .await;
    let client: ClientId = format!("registered-{user}").parse().expect("client ID");
    sqlx::raw_sql(&format!(
        "INSERT INTO registration_tokens (id, owner_id, secret_digest, label, expires_at)
        VALUES (uuidv7(), '{user}', sha256(uuid_send('{user}')), 'Purge', now() + interval '1 day');
        INSERT INTO oidc_clients (id, display_name, allowed_scopes, owner_id, created_via, initial_token_id)
        SELECT '{client}', 'Purge test', '[]', owner_id, 'registration', id
        FROM registration_tokens WHERE owner_id = '{user}';"
    ))
    .execute(&pool)
    .await
    .expect("registered app");
    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    tx.oidc().delete_client(&client).await.expect("delete app");
    assert!(tx.deletions().purge(user).await.expect("purge"));
    tx.commit().await.expect("commit");
    let tombstone = sqlx::query!(
        r#"SELECT deleted_at IS NOT NULL AS "deleted!", owner_id, initial_token_id
        FROM oidc_clients WHERE id = $1"#,
        client.as_str(),
    )
    .fetch_one(&pool)
    .await
    .expect("tombstone");
    assert!(tombstone.deleted);
    assert_eq!(
        (tombstone.owner_id, tombstone.initial_token_id),
        (None, None)
    );
}

/// A request that stores personal data about the account while it is being
/// purged, such as a failed sign-in's IP address, leaves none behind. Here the
/// request holds the personal data trigger's key-share lock on the account until the purge
/// waits for it, then commits: the purge must erase what it stored.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn personal_data_stored_during_a_purge_is_erased() {
    let pool = Database::test_pool().await;
    let user = UserRepository::from_pool(&pool)
        .insert_named("racing")
        .await;
    let failed = EventContext {
        actor: Actor::Anonymous,
        origin: RequestOrigin {
            client_ip: Some(IpAddr::from([192, 0, 2, 66])),
            user_agent_family: None,
        },
        reason: None,
    };
    let mut request = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    request
        .record(
            &failed,
            Some(user),
            DomainEvent::Session(SessionEvent::SignInFailed {
                method: AuthenticationMethod::Passkey,
                reason: SignInFailure::InvalidCredential,
            }),
        )
        .await
        .expect("failed sign-in");

    let mut connection = pool.acquire().await.expect("connection");
    let backend = Database::backend(&mut connection).await;
    let purging = tokio::spawn(async move {
        let mut tx = DatabaseTransaction::new(connection.begin().await.expect("transaction"));
        let purged = tx.deletions().purge(user).await.expect("purge");
        tx.commit().await.expect("commit");
        purged
    });
    Database::wait_for_lock(&pool, backend).await;
    request.commit().await.expect("commit");
    assert!(purging.await.expect("purge task"));

    let events = EventRepository::from_pool(&pool)
        .history_for_user(user, 10)
        .await
        .expect("history");
    let [event] = <[_; 1]>::try_from(events).expect("the failed sign-in stays");
    assert_eq!(event.origin, Personal::Erased);
}

/// A pool on a database of its own whose queries read tables in storage order
/// only, whatever their statistics, so a statement that sets no lock order takes
/// rows as they were inserted.
async fn storage_order() -> sqlx::PgPool {
    let mut config = Database::test_config(5);
    config.options = config.options.options(
        [
            "indexscan",
            "indexonlyscan",
            "bitmapscan",
            "hashjoin",
            "mergejoin",
        ]
        .map(|plan| (format!("enable_{plan}"), "off")),
    );
    Database::isolated(config).await.expect("database").pool
}

/// Inserts an app and three APIs that `owner` manages, highest ID first, which it
/// may use. Returns the app's ID and the APIs' IDs, lowest first.
async fn insert_apis(pool: &sqlx::PgPool, owner: UserId) -> (ClientId, [TokenId; 3]) {
    let client: ClientId = format!("purge-{owner}").parse().expect("client ID");
    let apis = [TokenId::new(), TokenId::new(), TokenId::new()];
    let [low, middle, high] = apis;
    sqlx::raw_sql(&format!(
        "INSERT INTO oidc_clients (id, display_name, allowed_scopes, trusted)
        VALUES ('{client}', 'Purge test', '[]', TRUE);
        INSERT INTO resources (id, identifier, display_name, owner_id)
        VALUES ('{high}', 'https://{high}.example', 'Purge test', '{owner}'),
            ('{middle}', 'https://{middle}.example', 'Purge test', '{owner}'),
            ('{low}', 'https://{low}.example', 'Purge test', '{owner}');
        INSERT INTO client_resource_access (client_id, resource_id, scopes)
        SELECT '{client}', id, '[]' FROM resources WHERE owner_id = '{owner}';"
    ))
    .execute(pool)
    .await
    .expect("the owner's APIs");
    (client, apis)
}

/// A purge and the removal of an app both lock what the app holds for the purged
/// account's APIs in key order, so they never deadlock. The rows are stored
/// highest first; a transaction holds the middle one while the two queue.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn a_purge_and_an_app_removal_never_deadlock() {
    let pool = storage_order().await;
    for (table, api) in [
        ("oidc_consents", "audience"),
        ("oidc_implicit_grants", "resource_id"),
    ] {
        let mut users = UserRepository::from_pool(&pool);
        let (owner, user) = (
            users.insert_named("api-owner").await,
            users.insert_named("app-user").await,
        );
        let (client, apis) = insert_apis(&pool, owner).await;
        let [low, middle, high] = apis.map(|id| match table {
            "oidc_consents" => format!("https://{id}.example"),
            _ => id.to_string(),
        });
        sqlx::raw_sql(&format!(
            "INSERT INTO {table} (user_id, client_id, {api}, scopes)
            VALUES ('{user}', '{client}', '{high}', '[]'),
                ('{user}', '{client}', '{middle}', '[]'),
                ('{user}', '{client}', '{low}', '[]');"
        ))
        .execute(&pool)
        .await
        .expect("what the app holds");
        let mut holder = pool.begin().await.expect("transaction");
        sqlx::raw_sql(&format!(
            "SELECT FROM {table} WHERE {api} = '{middle}' FOR UPDATE"
        ))
        .execute(&mut *holder)
        .await
        .expect("hold the middle row");

        let mut connection = pool.acquire().await.expect("connection");
        let backend = Database::backend(&mut connection).await;
        let purging = tokio::spawn(async move {
            let mut tx = DatabaseTransaction::new(connection.begin().await?);
            tx.deletions().purge(owner).await?;
            tx.commit().await
        });
        Database::wait_for_lock(&pool, backend).await;
        let mut connection = pool.acquire().await.expect("connection");
        let backend = Database::backend(&mut connection).await;
        let removing = tokio::spawn(async move {
            let mut tx = DatabaseTransaction::new(connection.begin().await?);
            tx.oidc().revoke_consents(user, Some(&client)).await?;
            tx.commit().await
        });
        Database::wait_for_lock(&pool, backend).await;

        holder.commit().await.expect("commit");
        let purged = purging.await.expect("purge task");
        let removed = removing.await.expect("removal task");
        assert!(
            purged.is_ok() && removed.is_ok(),
            "{table}: {purged:?}, {removed:?}"
        );
    }
}

/// A purge that waits for a token exchange to one of the account's APIs neither
/// blocks it, though the exchange records an event about the account, nor lets an
/// app gain a grant for the API meanwhile: the grant waits, then fails.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn a_purge_waits_for_exchanges_and_refuses_new_grants() {
    let pool = Database::test_pool().await;
    let mut users = UserRepository::from_pool(&pool);
    let owner = users.insert_named("api-owner").await;
    let user = users.insert_named("app-user").await;
    let (client, [target, _, _]) = insert_apis(&pool, owner).await;
    let source = TokenId::new();
    sqlx::raw_sql(&format!(
        "INSERT INTO resources (id, identifier, display_name)
        VALUES ('{source}', 'https://{source}.example', 'Source');
        INSERT INTO resource_scopes (resource_id, name, description)
        VALUES ('{source}', 'read', 'Read'), ('{target}', 'read', 'Read');
        INSERT INTO resource_delegations (from_resource_id, from_scope, to_resource_id, to_scope, accepted_at)
        VALUES ('{source}', 'read', '{target}', 'read', now());"
    ))
    .execute(&pool)
    .await
    .expect("a delegation to the owner's API");
    let resource = |id: TokenId| id.to_string().parse().expect("resource ID");
    let mut exchange = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    exchange
        .resources()
        .delegation_policy(resource(source), resource(target))
        .await
        .expect("share-lock the delegation");

    let mut connection = pool.acquire().await.expect("connection");
    let backend = Database::backend(&mut connection).await;
    let purging = tokio::spawn(async move {
        let mut tx = DatabaseTransaction::new(connection.begin().await?);
        tx.deletions().purge(owner).await?;
        tx.commit().await
    });
    Database::wait_for_lock(&pool, backend).await;
    let mut connection = pool.acquire().await.expect("connection");
    let backend = Database::backend(&mut connection).await;
    let granting = tokio::spawn(async move {
        let mut tx = DatabaseTransaction::new(connection.begin().await?);
        let api = format!("https://{target}.example");
        tx.oidc().grant_generation(user, &client, &api, &[]).await?;
        tx.commit().await
    });
    Database::wait_for_lock(&pool, backend).await;

    let context = EventContext {
        actor: Actor::Anonymous,
        origin: RequestOrigin {
            client_ip: Some(IpAddr::from([192, 0, 2, 77])),
            user_agent_family: None,
        },
        reason: None,
    };
    exchange
        .record(
            &context,
            Some(owner),
            DomainEvent::Account(AccountEvent::Viewed {}),
        )
        .await
        .expect("the exchange never waits for the purge");
    exchange.commit().await.expect("commit");
    purging.await.expect("purge task").expect("purge");
    let granted = granting.await.expect("grant task");
    assert!(granted.is_err(), "the API is gone");
}

/// An alert raised while an administrator is being purged, whose transaction
/// key-share locked them and queued their email before the purge started, leaves
/// no email behind once both commit: the email copied their address.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn an_alert_raised_during_a_purge_leaves_no_email() {
    use sourceorigin_common::{
        AlertId,
        admin::{ChainBreak, ChainProblem},
        alerts::Alert,
        events::JobName,
    };
    let pool = Database::test_pool().await;
    let user = UserRepository::from_pool(&pool)
        .insert_named("alerted")
        .await;
    sqlx::raw_sql(&format!(
        "INSERT INTO user_emails (id, user_id, normalized_email, verified_at, is_primary)
        VALUES (uuidv7(), '{user}', 'alerted-{user}@example.com', now(), TRUE);
        INSERT INTO administrators (user_id) VALUES ('{user}');"
    ))
    .execute(&pool)
    .await
    .expect("administrator");
    let context = EventContext {
        actor: Actor::System {
            job: JobName::AuditVerification,
        },
        origin: RequestOrigin::default(),
        reason: None,
    };
    let mut raising = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    let raised = DomainEvent::Alert(AlertEvent::Raised {
        alert_id: AlertId::new(),
        alert: Alert::AuditChainBroken(ChainBreak {
            position: 1,
            problem: ChainProblem::EventChanged,
        }),
    });
    raising.record(&context, None, raised).await.expect("raise");

    let mut connection = pool.acquire().await.expect("connection");
    let backend = Database::backend(&mut connection).await;
    let purging = tokio::spawn(async move {
        let mut tx = DatabaseTransaction::new(connection.begin().await.expect("transaction"));
        let purged = tx.deletions().purge(user).await.expect("purge");
        tx.commit().await.expect("commit");
        purged
    });
    Database::wait_for_lock(&pool, backend).await;
    raising.commit().await.expect("commit");
    assert!(purging.await.expect("purge task"));

    let emails = sqlx::query_scalar!(
        r#"SELECT count(*) AS "count!" FROM deliveries WHERE channel = 'email' AND recipient = to_jsonb($1::text)"#,
        user.to_string(),
    )
    .fetch_one(&pool)
    .await
    .expect("deliveries");
    assert_eq!(emails, 0);
}

/// A failed purge waits its backoff behind the other due accounts, doubling with
/// each failure up to the cap, and is counted once it keeps failing. A failure
/// recorded after the account was scheduled again is dropped.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn failed_purges_back_off_behind_other_accounts() {
    let pool = Database::test_pool().await;
    let failing = UserRepository::from_pool(&pool)
        .insert_named("failing")
        .await;
    let other = UserRepository::from_pool(&pool).insert_named("other").await;
    let mut deletions = AccountDeletionRepository::from_pool(&pool);
    let order = async |deletions: &mut AccountDeletionRepository<'_>| {
        deletions
            .due(u32::MAX)
            .await
            .expect("due")
            .into_iter()
            .filter(|user| [failing, other].contains(user))
            .collect::<Vec<_>>()
    };
    deletions
        .schedule(failing, Utc::now() - Duration::days(2))
        .await
        .expect("schedule");
    deletions
        .schedule(other, Utc::now() - Duration::days(1))
        .await
        .expect("schedule");
    assert_eq!(order(&mut deletions).await, [failing, other]);
    assert_eq!(deletions.failure(failing).await.expect("failure"), None);

    let (backoff, cap) = (Duration::minutes(5), Duration::minutes(12));
    let mut delays = Vec::new();
    for _ in 0..3 {
        deletions
            .record_failure(failing, "boom", backoff, cap)
            .await
            .expect("record");
        let failure = deletions
            .failure(failing)
            .await
            .expect("failure")
            .expect("failed");
        assert_eq!(failure.last_error, "boom");
        delays.push((failure.next_attempt_at - Utc::now()).num_minutes());
    }
    assert_eq!(delays, [4, 9, 11], "5, 10, then capped at 12 minutes");
    assert_eq!(order(&mut deletions).await, [other], "waits its backoff");
    assert!(deletions.count_failing(3).await.expect("count") >= 1);

    assert!(deletions.cancel(failing).await.expect("cancel"));
    deletions
        .schedule(failing, Utc::now() + Duration::days(30))
        .await
        .expect("schedule again");
    deletions
        .record_failure(failing, "late", backoff, cap)
        .await
        .expect("record");
    assert_eq!(deletions.failure(failing).await.expect("failure"), None);
}
