//! Retention of the records an account no longer uses, and the digests each
//! token digest key made.
use crate::{Database, DigestUsage, DigestedSecret, UserRepository};

/// A pending device sign-in still needs the key its codes were digested with,
/// so `digest-usage` counts it: an operator who removed that key would end the
/// sign-in.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn digest_usage_counts_device_authorizations() {
    let pool = Database::test_pool().await;
    let user = UserRepository::from_pool(&pool)
        .insert_named("digests")
        .await;
    let key = format!("device-{user}");
    sqlx::raw_sql(&format!(
        "INSERT INTO oidc_clients (id, display_name, allowed_scopes, owner_id)
        VALUES ('{key}', 'Digest usage test', '[]', '{user}');
        INSERT INTO device_authorizations (
            id, secret_digest, user_code_digest, digest_key, client_id, scopes, audience,
            poll_interval, expires_at
        ) VALUES (
            uuidv7(), uuid_send(uuidv7()), uuid_send(uuidv7()), '{key}', '{key}', '[]', 'test',
            5, now() + interval '5 minutes'
        );"
    ))
    .execute(&pool)
    .await
    .expect("device authorization");
    let usage = Database { pool }
        .maintenance()
        .digest_usage()
        .await
        .expect("digest usage");
    assert_eq!(
        usage
            .into_iter()
            .filter(|usage| usage.digest_key == key)
            .collect::<Vec<_>>(),
        [DigestUsage {
            secret: DigestedSecret::DeviceAuthorization,
            digest_key: key.clone(),
            stored: 1,
        }]
    );
}

/// Revoked passkeys, unlinked identities and ended recoveries go 90 days after
/// they end, even a link cancelled after it expired, known browsers 400 days
/// after they were last seen, notifications and an announcement's recipients a
/// year after it arrives, with an announcement to chosen accounts left without
/// one, and a purged account's handles a year after its purge, which released
/// them. Registration tokens go 90 days after they are revoked or expire,
/// whichever came first, and the clients they registered stay. While a change to an
/// API or a client deletion, which lock clients in an order of their own, runs,
/// cleanup leaves the tokens rather than wait. Newer ones stay.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn ended_records_go_after_their_retention() {
    let database = Database::isolated(Database::test_config(3))
        .await
        .expect("isolated database");
    let pool = database.pool.clone();
    let user = UserRepository::from_pool(&pool)
        .insert_named("retained")
        .await;
    let purged = UserRepository::from_pool(&pool)
        .insert_named("purged")
        .await;
    sqlx::raw_sql(&format!(
        "INSERT INTO passkey_credentials (id, credential_id, user_id, credential, friendly_name, revoked_at)
        SELECT uuidv7(), uuid_send(uuidv7()), '{user}', '{{}}', label, now() - age
        FROM (VALUES ('old', interval '91 days'), ('new', interval '89 days')) v (label, age);
        INSERT INTO external_login_identities (id, user_id, provider_name, issuer, subject, revoked_at)
        SELECT uuidv7(), '{user}', 'github', 'https://github.com', label || '-{user}', now() - age
        FROM (VALUES ('old', interval '91 days'), ('new', interval '89 days')) v (label, age);
        INSERT INTO account_recoveries (id, user_id, secret_digest, started_at, expires_at, cancelled_at)
        VALUES (uuidv7(), '{user}', uuid_send(uuidv7()), now() - interval '92 days',
            now() - interval '91 days', now() - interval '1 day');
        INSERT INTO account_recoveries (id, user_id, secret_digest, started_at, expires_at)
        VALUES (uuidv7(), '{user}', uuid_send(uuidv7()), now() - interval '90 days',
            now() - interval '89 days');
        INSERT INTO known_devices (user_id, device_digest, user_agent_family, last_seen_at)
        SELECT '{user}', sha256(convert_to(label || '{user}', 'UTF8')), label, now() - age
        FROM (VALUES ('old', interval '401 days'), ('new', interval '399 days')) v (label, age);
        INSERT INTO notifications (id, user_id, payload, created_at)
        SELECT uuidv7(), '{user}', jsonb_build_object('kind', label), now() - age
        FROM (VALUES ('old', interval '366 days'), ('new', interval '364 days')) v (label, age);
        INSERT INTO announcements (id, subject, body, everyone, sent_at)
        SELECT uuidv7(), label, '{user}', everyone, now() - age
        FROM (VALUES ('old', FALSE, interval '366 days'), ('old to everyone', TRUE, interval '366 days'),
            ('new', FALSE, interval '364 days')) v (label, everyone, age);
        INSERT INTO announcement_recipients (announcement_id, user_id)
        SELECT id, '{user}' FROM announcements WHERE body = '{user}';
        INSERT INTO registration_tokens
            (id, owner_id, secret_digest, label, created_at, expires_at, revoked_at, remaining_uses)
        SELECT uuidv7(), '{user}', sha256(convert_to(label || '{user}', 'UTF8')), label,
            now() - created, now() - created + interval '2160 hours' - early, now() - revoked, uses
        FROM (VALUES
            ('old revoked', interval '100 days', interval '0', interval '91 days', NULL::integer),
            ('old expired', interval '100 days', interval '81 days', interval '1 day', 0),
            ('new revoked', interval '100 days', interval '0', interval '89 days', NULL),
            ('new expired', interval '100 days', interval '79 days', NULL, 0),
            ('usable', interval '89 days', interval '0', NULL, 1)
        ) v (label, created, early, revoked, uses);
        INSERT INTO oidc_clients
            (id, display_name, allowed_scopes, owner_id, initial_token_id)
        SELECT 'token-' || id, label, '[]', '{user}', id
        FROM registration_tokens WHERE owner_id = '{user}' AND label IN ('old expired', 'usable');
        DELETE FROM users WHERE id = '{purged}';"
    ))
    .execute(&pool)
    .await
    .expect("ended records");
    let handle = sqlx::query!(
        r#"SELECT handle, (released_at > now() - interval '1 minute') AS "recent!" FROM handles
        WHERE handle LIKE 'purged-' || right($1::text, 12)"#,
        purged.to_string(),
    )
    .fetch_one(&pool)
    .await
    .expect("purged handle");
    assert!(handle.recent, "the purge released {}", handle.handle);

    let remaining = || async {
        sqlx::query_scalar!(
            r#"SELECT 'passkey ' || friendly_name AS "remaining!" FROM passkey_credentials WHERE user_id = $1
            UNION ALL SELECT 'identity ' || split_part(subject, '-', 1)
            FROM external_login_identities WHERE user_id = $1
            UNION ALL SELECT 'recovery ' || CASE WHEN cancelled_at IS NULL THEN 'new' ELSE 'old' END
            FROM account_recoveries WHERE user_id = $1
            UNION ALL SELECT 'device ' || user_agent_family FROM known_devices WHERE user_id = $1
            UNION ALL SELECT 'notification ' || (payload ->> 'kind') FROM notifications
            WHERE user_id = $1 AND payload ->> 'kind' IN ('old', 'new')
            UNION ALL SELECT 'announcement ' || subject FROM announcements WHERE body = $1::text
            UNION ALL SELECT 'recipient of ' || a.subject FROM announcement_recipients r
            JOIN announcements a ON a.id = r.announcement_id
            WHERE r.user_id = $1 AND a.body = $1::text
            UNION ALL SELECT 'token ' || label FROM registration_tokens WHERE owner_id = $1
            UNION ALL SELECT 'client of ' || display_name || CASE
                WHEN initial_token_id IS NULL THEN ', unlinked' ELSE '' END
            FROM oidc_clients WHERE owner_id = $1 AND enabled
            UNION ALL SELECT 'handle ' || handle FROM handles WHERE handle = $2
            ORDER BY 1"#,
            user.as_uuid(),
            &handle.handle,
        )
        .fetch_all(&pool)
        .await
        .expect("remaining")
    };
    let maintenance = || async {
        Database { pool: pool.clone() }
            .maintenance()
            .purge_expired_auth_state(1000)
            .await
            .expect("cleanup")
    };
    let client = database.oidc().list_owned_clients(user).await;
    let client = (client.expect("clients").into_iter())
        .find(|client| client.display_name == "old expired")
        .expect("the ended token's client");
    let mut change = database.begin().await.expect("transaction");
    let shared = change.oidc().share_client_deletions().await;
    shared.expect("client deletions");
    let locked = change.oidc().lock_client(&client.id).await;
    locked.expect("client");
    maintenance().await;
    assert!(remaining().await.contains(&"token old expired".to_owned()));
    change.rollback().await.expect("rollback");
    maintenance().await;
    let kept = sqlx::query_scalar!(
        "SELECT id FROM announcements WHERE body = $1 AND subject = 'old to everyone'",
        user.to_string(),
    )
    .fetch_one(&pool)
    .await
    .expect("announcement to everyone");
    let kept = crate::AnnouncementRepository::from_pool(&pool)
        .find(sourceorigin_common::AnnouncementId::from_uuid(kept).expect("ID"))
        .await
        .expect("find")
        .expect("kept");
    assert!(!kept.recipients_kept);
    let purged_handle = format!("handle {}", handle.handle);
    assert_eq!(
        remaining().await,
        [
            "announcement new",
            "announcement old to everyone",
            "client of old expired, unlinked",
            "client of usable",
            "device new",
            purged_handle.as_str(),
            "identity new",
            "notification new",
            "passkey new",
            "recipient of new",
            "recovery new",
            "token new expired",
            "token new revoked",
            "token usable"
        ]
    );
    sqlx::query!(
        "UPDATE handles SET released_at = now() - interval '366 days' WHERE handle = $1",
        &handle.handle
    )
    .execute(&pool)
    .await
    .expect("a year on");
    maintenance().await;
    assert_eq!(
        remaining().await,
        [
            "announcement new",
            "announcement old to everyone",
            "client of old expired, unlinked",
            "client of usable",
            "device new",
            "identity new",
            "notification new",
            "passkey new",
            "recipient of new",
            "recovery new",
            "token new expired",
            "token new revoked",
            "token usable"
        ]
    );
}
