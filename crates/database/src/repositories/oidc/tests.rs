//! Client registrations against a real database: secret rotation, the origins
//! public clients may call from, and when pushed authorization requests can be
//! claimed.
use crate::repositories::{EventRepository, OidcRepository, UserRepository};
use crate::{Database, DatabaseTransaction, InsertAuthorizationRequest, InsertUser, RecordedEvent};
use chrono::{DateTime, Duration, Utc};
use sourceorigin_common::{
    AuthenticationMethod, ClientId, Personal, SessionId, TokenId, UserId,
    clients::{
        AllowedScopes, ClientKind, ClientOwner, ClientRegistration, CreatedVia, GrantTypes,
        PostLogoutUris, RedirectUris, RegistrationPolicy, RelatedOrigin,
    },
    events::{
        Actor, DomainEvent, EventContext, InlineSignIn, RecordedOrigin, RelatedOriginEvent,
        RequestOrigin, SessionEvent,
    },
    protocol::oauth::{GrantType, Interaction, Scope},
};
use sqlx::PgPool;
use std::net::IpAddr;

/// A registration of `kind` named after a fresh ID, redirecting to `origin`.
fn registration(kind: ClientKind, origin: &str) -> ClientRegistration {
    ClientRegistration {
        id: format!("clients_{}", UserId::new())
            .parse()
            .expect("client ID"),
        display_name: "Client test".parse().expect("name"),
        kind,
        redirect_uris: RedirectUris::new([format!("{origin}/callback")
            .parse()
            .expect("redirect URI")])
        .expect("one redirect"),
        post_logout_uris: PostLogoutUris::new([]).expect("no logout pages"),
        allowed_scopes: AllowedScopes::new([Scope::OpenId]).expect("scopes"),
        grant_types: GrantTypes::new([GrantType::AuthorizationCode]).expect("grant types"),
        trusted: false,
        require_pushed_authorization_requests: false,
        backchannel_logout_uri: None,
        registration_policy: RegistrationPolicy::Standard,
    }
}

/// A unique origin, so no other test's client allows it.
fn origin() -> String {
    format!("https://{}.example", UserId::new())
}

/// The digests of `id`'s secrets that still work, sorted.
async fn active(pool: &PgPool, id: &ClientId) -> Vec<Vec<u8>> {
    let mut digests = OidcRepository::from_pool(pool)
        .active_secret_digests(id.as_str())
        .await
        .expect("active secrets");
    digests.sort();
    digests
}

/// Rotating keeps earlier secrets working until their grace period ends, never
/// lengthens an earlier, shorter one and never revives an expired secret.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn rotation_caps_earlier_secrets_without_reviving_or_extending_them() {
    let pool = Database::test_pool().await;
    let mut oidc = OidcRepository::from_pool(&pool);
    let client = registration(ClientKind::Confidential, &origin());
    oidc.create_client(&client, ClientOwner::Operator)
        .await
        .expect("create");
    let [one, two, three, four, five] = [1, 2, 3, 4, 5].map(|byte| [byte; 32]);
    let rotate = async |digest: [u8; 32], grace: Duration| {
        let mut oidc = OidcRepository::from_pool(&pool);
        let (cap, _) = oidc
            .cap_client_secrets(&client.id, grace, None)
            .await
            .expect("cap");
        oidc.insert_client_secret(&client.id, &digest)
            .await
            .expect("insert");
        cap
    };
    oidc.insert_client_secret(&client.id, &one)
        .await
        .expect("first secret");
    let hour = rotate(two, Duration::hours(1)).await;
    assert_eq!(
        active(&pool, &client.id).await,
        [one.to_vec(), two.to_vec()]
    );
    rotate(three, Duration::hours(24)).await;
    let expiries = |secrets: Vec<crate::StoredClientSecret>| {
        secrets
            .into_iter()
            .map(|secret| secret.expires_at)
            .collect::<Vec<_>>()
    };
    let secrets = oidc.client_secrets(&client.id).await.expect("secrets");
    assert_eq!(expiries(secrets)[0], Some(hour), "the shorter grace stays");
    rotate(four, Duration::zero()).await;
    assert_eq!(active(&pool, &client.id).await, [four.to_vec()]);
    rotate(five, Duration::hours(24)).await;
    assert_eq!(
        active(&pool, &client.id).await,
        [four.to_vec(), five.to_vec()]
    );
    let secrets = oidc.client_secrets(&client.id).await.expect("secrets");
    assert!(
        expiries(secrets)[..3]
            .iter()
            .all(|expiry| expiry.is_some_and(|at| at <= Utc::now())),
        "revoked secrets stay revoked"
    );
}

/// A pushed request can be claimed only before it expires.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn pushed_requests_are_claimed_only_before_they_expire() {
    let pool = Database::test_pool().await;
    let origin = origin();
    let client = registration(ClientKind::Public, &origin);
    OidcRepository::from_pool(&pool)
        .create_client(&client, ClientOwner::Operator)
        .await
        .expect("create");
    let claim = async |expires_at: DateTime<Utc>| {
        let id = TokenId::new();
        let digest = id.as_uuid().as_bytes().to_vec();
        let mut oidc = OidcRepository::from_pool(&pool);
        oidc.insert_authorization_request(&InsertAuthorizationRequest {
            id,
            secret_digest: digest.clone(),
            pushed: true,
            digest_key: "test".into(),
            client_id: client.id.clone(),
            redirect_uri: format!("{origin}/callback"),
            client_state: Some("state".into()),
            nonce: None,
            pkce_challenge: Some("challenge".into()),
            scopes: vec![Scope::OpenId.as_str().into()],
            audience: client.id.to_string(),
            interaction: Interaction::AsNeeded,
            max_age: None,
            hinted_user_id: None,
            target_acr: None,
            expires_at,
        })
        .await
        .expect("push");
        oidc.claim_pushed_authorization_request(
            id,
            std::slice::from_ref(&digest),
            client.id.as_str(),
            TokenId::new().as_uuid().as_bytes(),
            "test",
            Utc::now() + Duration::minutes(10),
        )
        .await
        .expect("claim")
    };
    assert!(claim(Utc::now() - Duration::seconds(1)).await.is_none());
    assert!(claim(Utc::now() + Duration::minutes(1)).await.is_some());
}

/// Only enabled public clients' authorization redirect origins are allowed, and
/// changes apply to the next lookup.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn public_client_origins_follow_registrations() {
    let pool = Database::test_pool().await;
    let mut oidc = OidcRepository::from_pool(&pool);
    let (first, second, confidential) = (origin(), origin(), origin());
    let mut client = registration(ClientKind::Public, &first);
    oidc.create_client(&client, ClientOwner::Operator)
        .await
        .expect("public client");
    oidc.create_client(
        &registration(ClientKind::Confidential, &confidential),
        ClientOwner::Operator,
    )
    .await
    .expect("confidential client");
    assert!(oidc.public_client_origin(&first).await.expect("lookup"));
    assert!(
        !oidc
            .public_client_origin(&confidential)
            .await
            .expect("lookup")
    );
    assert!(
        oidc.create_client(&client, ClientOwner::Operator)
            .await
            .is_err(),
        "client IDs are unique"
    );

    client.redirect_uris =
        RedirectUris::new([format!("{second}/callback").parse().expect("redirect URI")])
            .expect("one redirect");
    oidc.update_client(&client).await.expect("update");
    assert!(!oidc.public_client_origin(&first).await.expect("lookup"));
    assert!(oidc.public_client_origin(&second).await.expect("lookup"));
    let stored = oidc
        .find_client(client.id.as_str())
        .await
        .expect("find")
        .expect("registered");
    assert_eq!(stored.redirect_uris, [format!("{second}/callback")]);
    assert_eq!(stored.resources, []);

    assert!(
        oidc.set_client_enabled(&client.id, false)
            .await
            .expect("disable")
    );
    assert!(
        !oidc
            .set_client_enabled(&client.id, false)
            .await
            .expect("disable again"),
        "nothing changed"
    );
    assert!(!oidc.public_client_origin(&second).await.expect("lookup"));
}

/// Purging an account keeps its deleted clients' tombstones, without their
/// owner, and is refused while it owns a live client, which would otherwise
/// become a client no account manages. A tombstone keeps nothing that may name a
/// person: no name, redirect URIs or back-channel logout URI.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn purging_an_owner_needs_its_live_clients_deleted() {
    let pool = Database::test_pool().await;
    let owner = UserRepository::from_pool(&pool).insert_named("owner").await;
    let site = origin();
    let mut client = registration(ClientKind::Public, &site);
    client.post_logout_uris =
        PostLogoutUris::new([format!("{site}/bye").parse().expect("post-logout URI")])
            .expect("one logout page");
    client.backchannel_logout_uri = Some(format!("{site}/logout").parse().expect("logout URI"));
    let mut oidc = OidcRepository::from_pool(&pool);
    oidc.create_client(&client, ClientOwner::Account(owner))
        .await
        .expect("create");
    let purge = async || {
        sqlx::query!("DELETE FROM users WHERE id = $1", owner.as_uuid())
            .execute(&pool)
            .await
    };
    assert!(purge().await.is_err(), "a live client keeps its owner");
    let delete = async |id: &ClientId| {
        let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
        let mut locked = tx.lock_client_deletion(id).await.expect("lock");
        locked.delete_next().await.expect("delete");
        tx.commit().await.expect("commit");
    };
    delete(&client.id).await;
    let dynamic = registration(ClientKind::Public, &origin());
    oidc.create_client(&dynamic, ClientOwner::Registration(Some(owner)))
        .await
        .expect("register");
    assert!(
        purge().await.is_err(),
        "a registered client keeps its owner"
    );
    delete(&dynamic.id).await;
    purge()
        .await
        .expect("tombstones never block purging their owner");
    let tombstone = oidc
        .find_client(client.id.as_str())
        .await
        .expect("find")
        .expect("the tombstone stays");
    assert_eq!(tombstone.owner_id, None);
    assert!(tombstone.deleted_at.is_some());
    let kept = serde_json::to_string(&tombstone).expect("serialize");
    for personal in [site.as_str(), "Client test"] {
        assert!(!kept.contains(personal), "{personal} in {kept}");
    }
}

/// A client records who registered it: an operator at the terminal, an
/// administrator on the dashboard, the account that manages it, or the client
/// itself at the registration endpoint.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn clients_record_who_registered_them() {
    let pool = Database::test_pool().await;
    let owner = UserRepository::from_pool(&pool).insert_named("owner").await;
    let mut oidc = OidcRepository::from_pool(&pool);
    for (owner, via) in [
        (ClientOwner::Operator, CreatedVia::Cli),
        (ClientOwner::Administrator, CreatedVia::Dashboard),
        (ClientOwner::Account(owner), CreatedVia::Account),
        (ClientOwner::Registration(None), CreatedVia::Registration),
        (
            ClientOwner::Registration(Some(owner)),
            CreatedVia::Registration,
        ),
    ] {
        let client = registration(ClientKind::Public, &origin());
        oidc.create_client(&client, owner).await.expect("create");
        let stored = (oidc.find_client(client.id.as_str()).await)
            .expect("find")
            .expect("client");
        assert_eq!(stored.created_via, via, "{owner:?}");
    }
}

/// Purging an app's owner erases the app's related origins from events that name
/// neither the owner nor its account: an operator's approval and another person's
/// inline sign-in. That person's own personal data stays.
#[tokio::test]
#[ignore = "requires a disposable TEST_DATABASE_URL"]
async fn purging_an_owner_erases_its_clients_origins() {
    let pool = Database::test_pool().await;
    let owner = InsertUser::named("origins");
    let person = InsertUser::named("signer");
    for account in [&owner, &person] {
        UserRepository::from_pool(&pool)
            .insert(account)
            .await
            .expect("user");
    }
    let site = origin();
    let client = registration(ClientKind::Public, &site);
    OidcRepository::from_pool(&pool)
        .create_client(&client, ClientOwner::Account(owner.id))
        .await
        .expect("create");
    let related: RelatedOrigin = site.parse().expect("origin");
    let operator = EventContext {
        actor: Actor::Cli {
            os_user: "operator".into(),
            host: "host".into(),
        },
        origin: RequestOrigin::default(),
        reason: None,
    };
    let signing_in = EventContext {
        actor: Actor::User {
            user_id: person.id,
            session_id: None,
        },
        origin: RequestOrigin {
            client_ip: Some(IpAddr::from([192, 0, 2, 9])),
            user_agent_family: None,
        },
        reason: None,
    };
    let approved = |origin| {
        DomainEvent::RelatedOrigin(RelatedOriginEvent::Approved {
            client_id: client.id.clone(),
            origin,
        })
    };
    let session_id = SessionId::new();
    let signed_in = |origin| {
        DomainEvent::Session(SessionEvent::SignedIn {
            session_id,
            method: AuthenticationMethod::Passkey,
            inline: Some(InlineSignIn {
                client_id: client.id.clone(),
                origin,
            }),
            new_device: false,
        })
    };
    let mut tx = DatabaseTransaction::new(pool.begin().await.expect("transaction"));
    tx.record(&operator, None, approved(related.clone().into()))
        .await
        .expect("approval");
    tx.record(&signing_in, Some(person.id), signed_in(related.into()))
        .await
        .expect("sign-in");
    let mut apps = tx.lock_owned_deletions(owner.id).await.expect("lock");
    apps.delete_next().await.expect("delete");
    assert!(tx.deletions().purge(owner.id).await.expect("purge"));
    tx.commit().await.expect("commit");

    let erased = || RecordedOrigin::Personal(Personal::Erased);
    let events = EventRepository::from_pool(&pool)
        .history_for_client(&client.id, 10)
        .await
        .expect("history");
    let [sign_in, approval] = <[_; 2]>::try_from(events).expect("both events stay");
    assert_eq!(approval.event, RecordedEvent::Known(approved(erased())));
    assert_eq!(sign_in.event, RecordedEvent::Known(signed_in(erased())));
    assert_eq!(sign_in.origin, Personal::Value(signing_in.origin));
}
