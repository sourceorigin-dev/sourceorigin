//! Deleting a client: the tombstone it leaves, and the token grants it revokes
//! without deadlocking.
use super::*;
use crate::clients::OwnedClient;
use crate::tests::{refresh_grant, refresh_grant_in};
use chrono::Utc;
use sourceorigin_common::{
    SessionId, TokenId,
    events::{Actor, ClientEvent},
};
use sourceorigin_database::{DatabaseTransaction, RefreshRedemption, RefreshRedemptionError};
use tokio::task::JoinHandle;

/// A public client and an account that consented to it, which the deletion
/// scenarios race a deletion against.
struct Granting {
    /// The scenario database.
    database: Database,
    /// The client, which an operator manages.
    client: ClientId,
    /// The account, signed in.
    user: Browser,
}

impl Granting {
    /// Registers the client over a migrated test database, signs the account in
    /// and saves its consent.
    async fn new() -> Self {
        let database = Replicas::database().await;
        let client = registration(ClientKind::Public, "https://notes.example");
        register(&database, &client).await.expect("client");
        let user = Browser::new_account(&database).await;
        let (id, scopes) = (&client.id, ["openid".to_owned()]);
        (database.oidc())
            .save_consent(user.user_id, id, id.as_str(), &scopes)
            .await
            .expect("consent");
        Self {
            client: client.id,
            user,
            database,
        }
    }

    /// Issues the refresh grant `family` to the client from the account's session,
    /// and returns its first refresh token's ID and digest.
    async fn grant(&self, family: TokenId) -> (TokenId, Vec<u8>) {
        let user = &self.user;
        refresh_grant(
            &self.database,
            user.user_id,
            user.session_id,
            &self.client,
            family,
        )
        .await
    }

    /// A transaction holding the account, as every change the account makes does.
    async fn hold(&self) -> DatabaseTransaction<'_> {
        let mut tx = self.database.begin().await.expect("transaction");
        (tx.users().find_by_id_for_update(self.user.user_id).await)
            .expect("lock")
            .expect("account");
        tx
    }

    /// Deletes the client as an operator, in a task of its own.
    fn delete(&self) -> JoinHandle<Result<(), ClientRegistryError>> {
        let (database, id) = (self.database.clone(), self.client.clone());
        tokio::spawn(
            async move { change(&database, async |registry| registry.delete(&id).await).await },
        )
    }
}

/// Deleting a client revokes its refresh tokens, removes its secrets and leaves a
/// disabled tombstone, recorded as the owner's. Its ID can never be registered,
/// applied, enabled, changed or deleted again, by the account or an operator.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deleted_clients_stay_deleted() {
    let account = Account::new().await;
    let (database, alice) = (&account.database, &account.browser);
    let owner = account.owner().await;
    let client_id = account.create(ClientKind::Confidential).await;
    let (token, digest) = refresh_grant(
        database,
        alice.user_id,
        alice.session_id,
        &client_id,
        TokenId::new(),
    )
    .await;

    let client = account.find(owner.clone(), &client_id).await;
    account
        .service
        .delete_client(&client)
        .await
        .expect("delete");
    let found = account
        .service
        .owned_client(owner.clone(), client_id.as_str());
    assert!(matches!(
        found.await,
        Err(AccountError::Client(OwnedClientError::NotFound))
    ));
    assert_eq!(account.service.clients(&owner).await.expect("list"), []);

    let mut tx = database.begin().await.expect("transaction");
    assert!(matches!(
        tx.tokens()
            .redeem_refresh(
                token,
                std::slice::from_ref(&digest),
                client_id.as_str(),
                RefreshRedemption::Rotate
            )
            .await,
        Err(RefreshRedemptionError::Invalid)
    ));
    drop(tx);
    let oidc = &mut database.oidc();
    let tombstone = oidc.find_client(client_id.as_str()).await;
    let tombstone = tombstone.expect("lookup").expect("row");
    assert!(tombstone.deleted_at.is_some() && !tombstone.enabled);
    assert_eq!(oidc.client_secrets(&client_id).await.expect("secrets"), []);
    let history = database
        .events()
        .history_for_client(&client_id, 1)
        .await
        .expect("history");
    assert_eq!(
        (history[0].event.known(), history[0].actor.known()),
        (
            Some(&DomainEvent::Client(ClientEvent::Deleted {
                client_id: client_id.clone()
            })),
            Some(&Actor::User {
                user_id: alice.user_id,
                session_id: Some(alice.session_id),
            })
        )
    );

    let reused = ClientRegistration {
        id: client_id.clone(),
        ..registration(ClientKind::Confidential, "https://notes.example")
    };
    assert!(matches!(
        register(database, &reused).await,
        Err(ClientRegistryError::Exists { .. })
    ));
    let secret = Some(ClientSecret::generate().expect("secret"));
    assert!(matches!(
        change(database, async |registry| {
            registry.apply(reused, secret, GracePeriod::default()).await
        })
        .await,
        Err(ClientRegistryError::Deleted(_))
    ));
    assert!(matches!(
        change(database, async |registry| {
            registry.set_enabled(&client_id, true).await
        })
        .await,
        Err(ClientRegistryError::Deleted(_))
    ));
    assert!(matches!(
        change(database, async |registry| {
            registry.delete(&client_id).await
        })
        .await,
        Err(ClientRegistryError::Deleted(_))
    ));
}

/// A deletion locks the accounts connected to the client before the client, so it
/// never deadlocks with what one of them does. Here a transaction holds the account
/// while the deletion waits for it, then refreshes, which locks the client: the
/// deletion must not be holding it yet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_and_refresh_rotation_never_deadlock() {
    let granting = Granting::new().await;
    let (token, digest) = granting.grant(TokenId::new()).await;
    let refresh = async |tx: &mut DatabaseTransaction<'_>| {
        let (client, digest) = (granting.client.as_str(), std::slice::from_ref(&digest));
        (tx.tokens())
            .redeem_refresh(token, digest, client, RefreshRedemption::Keep)
            .await
    };

    let mut holder = granting.hold().await;
    let deletion = granting.delete();
    holder.until_blocked(1).await;
    refresh(&mut holder)
        .await
        .expect("the refresh locks the client while the deletion waits");
    holder.commit().await.expect("commit");
    deletion
        .await
        .expect("task")
        .expect("the deletion follows the refresh");

    let mut tx = granting.database.begin().await.expect("transaction");
    assert!(matches!(
        refresh(&mut tx).await,
        Err(RefreshRedemptionError::Invalid)
    ));
}

/// A deletion skips a family another transaction holds, a sign-out or a refresh that
/// will find the client deleted, instead of waiting, which could deadlock with it.
/// Here the deletion queues behind the account while the grant commits, then a
/// second transaction holds the new family.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_skips_families_granted_while_it_waits() {
    let granting = Granting::new().await;
    granting.grant(TokenId::new()).await;
    let fresh = TokenId::new();
    let mut holder = granting.hold().await;
    let deletion = granting.delete();
    holder.until_blocked(1).await;
    let (token, digest) = granting.grant(fresh).await;
    let mut rotation = granting.database.begin().await.expect("transaction");
    rotation
        .tokens()
        .lock_family(fresh)
        .await
        .expect("hold the fresh family");
    holder.commit().await.expect("commit");
    tokio::time::timeout(Database::TEST_WAIT, deletion)
        .await
        .expect("the deletion does not wait for the fresh family")
        .expect("task")
        .expect("deletion");
    let id = granting.client.as_str();
    assert!(matches!(
        rotation
            .tokens()
            .redeem_refresh(
                token,
                std::slice::from_ref(&digest),
                id,
                RefreshRedemption::Rotate
            )
            .await,
        Err(RefreshRedemptionError::Invalid)
    ));
}

/// A deletion waits for a grant in progress, then ends it: here an account's first
/// sign-in to the app holds the client while its owner deletes it in the console, then
/// commits a consent and a refresh family.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_ends_a_grant_in_progress() {
    let owner = Account::new().await;
    let database = &owner.database;
    let id = owner.create(ClientKind::Public).await;
    let app = owner.find(owner.owner().await, &id).await;
    let user = Browser::new_account(database).await;

    let mut grant = database.begin().await.expect("transaction");
    let shared = grant.oidc().share_client(&id).await.expect("share");
    assert!(shared.is_some_and(|client| client.enabled));
    (grant.oidc())
        .save_consent(user.user_id, &id, id.as_str(), &["openid".to_owned()])
        .await
        .expect("consent");
    refresh_grant_in(
        &mut grant,
        user.user_id,
        user.session_id,
        &id,
        id.as_str(),
        TokenId::new(),
    )
    .await;
    let deletion = tokio::spawn({
        let service = AccountService::new(database.clone());
        async move { service.delete_client(&app).await }
    });
    grant.until_blocked(1).await;
    grant.commit().await.expect("commit");
    deletion.await.expect("task").expect("deletion");

    let consents = database.oidc().list_consents(user.user_id).await;
    assert_eq!(consents.expect("consents"), []);
    let families = database.tokens().list_for_user(user.user_id).await;
    let families = families.expect("families");
    assert!(families.len() == 1 && families[0].revoked_at.is_some());
}

/// Client deletions take their lock before the owner's account, so two owners,
/// each deleting an app the other signed a device in to, never deadlock. Here a
/// transaction holds the first owner's session, which their deletion locks right
/// after their account, while the second owner's deletion queues.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn crossed_owners_deleting_their_apps_never_deadlock() {
    let first = Account::new().await;
    let database = &first.database;
    let second = Browser::new_account(database).await;
    let first_app = first.create(ClientKind::Public).await;
    let origin = "https://notes.example";
    let second_app = (second.register_app(database, ClientKind::Public, origin)).await;
    let ends = Utc::now() + chrono::Duration::hours(1);
    for (browser, app) in [(&second, &first_app), (&first.browser, &second_app)] {
        (database.sessions())
            .insert_for_device(SessionId::new(), browser.session_id, app, ends)
            .await
            .expect("insert")
            .expect("device session");
    }
    let first_app = first.find(first.owner().await, &first_app).await;
    let second_app = first.find(second.owner(database).await, &second_app).await;

    let mut holder = database.begin().await.expect("transaction");
    holder
        .sessions()
        .find_active_by_id_for_update(first.browser.session_id)
        .await
        .expect("lock")
        .expect("the first owner's session");
    let delete = |app: OwnedClient| {
        let service = AccountService::new(database.clone());
        tokio::spawn(async move { service.delete_client(&app).await })
    };
    let first_deletion = delete(first_app);
    holder.until_blocked(1).await;
    let second_deletion = delete(second_app);
    holder.until_blocked(2).await;
    holder.commit().await.expect("commit");
    for deletion in [first_deletion, second_deletion] {
        let result = deletion.await.expect("task");
        assert!(result.is_ok(), "{result:?}");
    }
}

/// An owner's deletion in the console locks the accounts of the app's devices
/// before the owner's session, as a sign-in to one of them from the owner's
/// browser does, so the two never deadlock. Here a transaction holds the lower
/// device account while the deletion queues: the sign-in to the higher one
/// finishes without waiting for it, and ends the session the deletion needs.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn console_deletion_and_an_account_switch_never_deadlock() {
    let owner = Account::new().await;
    let database = &owner.database;
    let app = owner.create(ClientKind::Public).await;
    let mut others = [
        Browser::new_account(database).await,
        Browser::new_account(database).await,
    ];
    others.sort_by_key(|browser| browser.user_id.as_uuid());
    let ends = Utc::now() + chrono::Duration::hours(1);
    for browser in &others {
        (database.sessions())
            .insert_for_device(SessionId::new(), browser.session_id, &app, ends)
            .await
            .expect("insert")
            .expect("device session");
    }
    let [lower, higher] = others;
    let app = owner.find(owner.owner().await, &app).await;

    let mut holder = database.begin().await.expect("transaction");
    holder
        .users()
        .find_active_by_id_for_update(lower.user_id)
        .await
        .expect("lock")
        .expect("the lower account");
    let deletion = tokio::spawn({
        let service = AccountService::new(database.clone());
        async move { service.delete_client(&app).await }
    });
    holder.until_blocked(1).await;
    let switch = async {
        let mut tx = database.begin().await.expect("transaction");
        let (headers, passkey) = (owner.browser.headers(), AuthenticationMethod::Passkey);
        let context = crate::security::RequestContext::TEST;
        Session::sign_in(&mut tx, context, &headers, higher.user_id, passkey.into())
            .await
            .map(drop)?;
        tx.commit()
            .await
            .map_err(crate::security::SessionError::from)
    };
    let switched = tokio::time::timeout(Database::TEST_WAIT, switch).await;
    let switched = switched.expect("the sign-in must not wait for the deletion");
    holder.commit().await.expect("commit");
    let deleted = deletion.await.expect("task");
    assert!(switched.is_ok(), "{switched:?}");
    assert!(
        matches!(deleted, Err(AccountError::Owner(_))),
        "{deleted:?}"
    );
}

/// A token grant extends the lifetime of an open registration. Applying open
/// limits to an operator's client does not make it eligible for cleanup.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn cleanup_expires_only_idle_open_registrations() {
    use sourceorigin_common::{
        clients::{AllowedScopes, GrantTypes},
        protocol::oauth::{GrantType, Scope},
    };
    let database = crate::admin::tests::Harness::isolated().await.database;
    let mut oidc = database.oidc();
    let open = || ClientRegistration {
        allowed_scopes: AllowedScopes::new([Scope::OpenId]).expect("scope"),
        grant_types: GrantTypes::new([GrantType::AuthorizationCode]).expect("grant"),
        registration_policy: RegistrationPolicy::Open,
        ..registration(ClientKind::Public, "https://idle.example")
    };
    let mut active = open();
    let idle = open();
    let operator = open();
    for (client, owner) in [
        (&active, ClientOwner::Registration(None)),
        (&idle, ClientOwner::Registration(None)),
        (&operator, ClientOwner::Operator),
    ] {
        oidc.create_client(client, owner).await.expect("create");
    }
    oidc.touch_client(&active.id).await.expect("first grant");
    active.registration_policy = RegistrationPolicy::Standard;
    oidc.update_client(&active).await.expect("lift limits");
    let before = Utc::now();
    oidc.touch_client(&active.id).await.expect("second grant");
    active.registration_policy = RegistrationPolicy::Open;
    oidc.update_client(&active).await.expect("restore limits");
    let clean = async |cutoff| {
        change(&database, async |clients| clients.delete_idle(cutoff).await)
            .await
            .expect("cleanup")
    };
    assert!(clean(before).await);
    assert!(!clean(before).await);
    assert!(
        oidc.find_client(idle.id.as_str())
            .await
            .expect("find")
            .expect("client")
            .deleted_at
            .is_some()
    );
    assert!(clean(Utc::now()).await);
    assert!(!clean(Utc::now()).await);
}
