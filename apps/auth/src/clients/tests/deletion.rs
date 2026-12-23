//! Deleting a client: the tombstone it leaves, and the token grants it revokes
//! without deadlocking.
use super::*;
use crate::clients::OwnedClient;
use crate::tests::{refresh_grant, sign_out};
use chrono::Utc;
use sourceorigin_common::{
    SessionId, TokenId,
    events::{Actor, ClientEvent},
};
use sourceorigin_database::{RefreshRedemption, RefreshRedemptionError};
use tokio::task::JoinHandle;

/// A public client and an account holding refresh grants to it, which the
/// deletion scenarios race a deletion against.
struct Granting {
    /// The scenario database.
    database: Database,
    /// The client, which an operator manages.
    client: ClientId,
    /// The account, signed in.
    user: Browser,
}

impl Granting {
    /// Registers the client over a migrated test database, and signs the account
    /// in.
    async fn new() -> Self {
        let database = Replicas::database().await;
        let client = registration(ClientKind::Public, "https://notes.example");
        register(&database, &client).await.expect("client");
        Self {
            user: Browser::new_account(&database).await,
            client: client.id,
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

    /// Signs a device in to the client from the account's session, as approving a
    /// code does, and issues it the refresh grant `family`. Returns its first
    /// refresh token's ID and digest.
    async fn device(&self, family: TokenId) -> (TokenId, Vec<u8>) {
        let ends = Utc::now() + chrono::Duration::hours(1);
        let device = (self.database.sessions())
            .insert_for_device(SessionId::new(), self.user.session_id, &self.client, ends)
            .await
            .expect("insert")
            .expect("device session");
        let user = self.user.user_id;
        refresh_grant(&self.database, user, device.id, &self.client, family).await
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

/// A deletion and a refresh rotation lock a family and the client in the same
/// order, so they never deadlock. Here a transaction holds one family of the
/// client while the deletion waits for it, then rotates another family, which
/// locks the client: the deletion must not be holding it yet.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_and_refresh_rotation_never_deadlock() {
    let granting = Granting::new().await;
    let (held, held_digest) = granting.grant(TokenId::new()).await;
    let (rotated, rotated_digest) = granting.grant(TokenId::new()).await;

    let mut holder = granting.database.begin().await.expect("transaction");
    holder
        .tokens()
        .revoke_family_for_token(held, std::slice::from_ref(&held_digest))
        .await
        .expect("hold the first family");
    let deletion = granting.delete();
    holder.until_blocked(1).await;
    holder
        .tokens()
        .redeem_refresh(
            rotated,
            std::slice::from_ref(&rotated_digest),
            granting.client.as_str(),
            RefreshRedemption::Rotate,
        )
        .await
        .expect("the rotation locks the client while the deletion waits");
    holder.commit().await.expect("commit");
    deletion
        .await
        .expect("task")
        .expect("the deletion follows the rotation");

    let mut tx = granting.database.begin().await.expect("transaction");
    assert!(matches!(
        tx.tokens()
            .redeem_refresh(
                rotated,
                std::slice::from_ref(&rotated_digest),
                granting.client.as_str(),
                RefreshRedemption::Rotate
            )
            .await,
        Err(RefreshRedemptionError::Invalid | RefreshRedemptionError::Replay { .. })
    ));
}

/// A family granted after a deletion locked the client's families is locked by
/// no one else but a rotation that will find the client deleted, so the deletion
/// skips it instead of waiting, which could deadlock with that rotation. Here the
/// deletion queues behind a held family while the grant commits, then a second
/// transaction holds the new family.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_skips_families_granted_while_it_waits() {
    let granting = Granting::new().await;
    let (held, fresh) = (TokenId::new(), TokenId::new());
    granting.grant(held).await;
    let mut holder = granting.database.begin().await.expect("transaction");
    holder
        .tokens()
        .lock_family(held)
        .await
        .expect("hold the family");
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

/// A deletion locks the accounts of the client's devices before its families, as
/// a device's refresh does, so the two never deadlock. Here a transaction holds
/// the device's family while the deletion, then the refresh, queue for it: the
/// refresh finds its grant revoked.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_and_a_devices_refresh_never_deadlock() {
    let granting = Granting::new().await;
    let family = TokenId::new();
    let (token, digest) = granting.device(family).await;

    let mut holder = granting.database.begin().await.expect("transaction");
    holder
        .tokens()
        .lock_family(family)
        .await
        .expect("hold the device's family");
    let deletion = granting.delete();
    holder.until_blocked(1).await;
    let refresh = tokio::spawn({
        let (database, client) = (granting.database.clone(), granting.client.clone());
        async move {
            let mut tx = database.begin().await.expect("transaction");
            (tx.tokens())
                .redeem_refresh(token, &[digest], client.as_str(), RefreshRedemption::Rotate)
                .await
                .map(drop)
        }
    });
    holder.until_blocked(2).await;
    holder.commit().await.expect("commit");
    deletion.await.expect("task").expect("deletion");
    let result = refresh.await.expect("task");
    assert!(
        matches!(result, Err(RefreshRedemptionError::Invalid)),
        "{result:?}"
    );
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

/// A deletion and a logout that share families lock them in the same order, so
/// they never deadlock. The families are inserted highest ID first, so a scan
/// meets them out of ID order; a transaction holds the lowest while the deletion,
/// then the logout, queue for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_and_logout_never_deadlock() {
    let granting = Granting::new().await;
    let (low, high) = (TokenId::new(), TokenId::new());
    for family in [high, low] {
        granting.grant(family).await;
    }

    let mut holder = granting.database.begin().await.expect("transaction");
    holder
        .tokens()
        .lock_family(low)
        .await
        .expect("hold the lowest family");
    let deletion = granting.delete();
    holder.until_blocked(1).await;
    let logout = tokio::spawn({
        let database = granting.database.clone();
        let (user, session) = (granting.user.user_id, granting.user.session_id);
        async move {
            let mut tx = database.begin().await?;
            sign_out(&mut tx, user, session).await?;
            tx.commit().await
        }
    });
    holder.until_blocked(2).await;
    holder.commit().await.expect("commit");
    deletion.await.expect("task").expect("deletion");
    logout.await.expect("task").expect("logout");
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
