//! Database-backed address scenarios: how a verification link works, and what an
//! address another account owns gets.

use super::*;
use crate::{
    security::ApiError,
    tests::{AUTH_ORIGIN, Browser, Replicas, answer},
};
use axum::{
    http::{StatusCode, header},
    response::IntoResponse,
};
use serde_json::{Value, json};
use sourceorigin_common::{AccountStatus, AuthenticationMethod, events::EmailEvent};
use sourceorigin_repository::{Database, DeliverySummary};
use std::net::{IpAddr, Ipv6Addr};

/// What an address operation gives, as JSON, or the status and JSON body of the
/// answer that refuses it.
type Answer = Result<Value, (StatusCode, Value)>;

/// The address operations over the test database, as requests from one client IP
/// of their own, so no other test shares its verification limit.
struct Harness {
    /// The operations under test.
    service: AccountService,
    /// The scenario database.
    database: Database,
    /// Settings, with the verification key.
    config: EmailConfig,
    /// Every request's context.
    context: RequestContext,
}

impl Harness {
    /// Builds the operations over a migrated test database, sending email or not.
    async fn new(enabled: bool) -> Self {
        let database = Replicas::database().await;
        let config = EmailConfig::test(&AUTH_ORIGIN.parse().expect("auth origin"), enabled);
        Self {
            service: AccountService::new(database.clone()),
            database,
            config,
            context: RequestContext::from_ip(IpAddr::V6(Ipv6Addr::from(
                UserId::new().as_uuid().as_u128(),
            ))),
        }
    }

    /// Creates an account and signs a browser in to it with a passkey, which
    /// confirms the session.
    async fn account(&self) -> Browser {
        let user_id = self.database.users().insert_named("email").await;
        let passkey = AuthenticationMethod::Passkey.into();
        Browser::sign_in_by(&self.database, self.context, user_id, passkey).await
    }

    /// The owner `browser` is signed in as, if any, acting from this harness's
    /// client IP.
    async fn owner(&self, browser: &Browser) -> Option<Owner> {
        let owner = self.service.owner(self.context, &browser.headers()).await;
        owner.expect("session lookup")
    }

    /// Adds `address` to `browser`'s account, as its owner.
    async fn add(&self, browser: &Browser, address: &str) -> Answer {
        let owner = self.owner(browser).await.expect("signed in");
        answer(self.service.add_email(&owner, &self.config, address).await).await
    }

    /// Adds `address` to `browser`'s account and returns its ID.
    async fn added(&self, browser: &Browser, address: &str) -> EmailId {
        let added = self.add(browser, address).await.expect("added");
        added["id"].as_str().expect("id").parse().expect("email ID")
    }

    /// Presents the token of `id`'s verification link, signed out.
    async fn verify(&self, id: EmailId) -> Answer {
        self.verify_as(&Browser::signed_out(), id).await
    }

    /// Presents the token of `id`'s verification link, as `browser`.
    async fn verify_as(&self, browser: &Browser, id: EmailId) -> Answer {
        let token = self.config.verification_keys.token(id);
        self.verify_token(browser, &token.encoded()).await
    }

    /// Presents `token`, as `browser`.
    async fn verify_token(&self, browser: &Browser, token: &str) -> Answer {
        let owner = self.owner(browser).await;
        let verified = self
            .service
            .verify_email(token, owner.as_ref(), self.context);
        answer(verified.await).await
    }

    /// Makes `id` the primary address of `browser`'s account, as its owner.
    async fn make_primary(&self, browser: &Browser, id: EmailId) -> Answer {
        let subject = Subject::from(self.owner(browser).await.expect("signed in"));
        answer(self.service.make_primary_email(&subject, id).await).await
    }

    /// Removes `id` from `browser`'s account, as its owner.
    async fn remove(&self, browser: &Browser, id: EmailId) -> Answer {
        let subject = Subject::from(self.owner(browser).await.expect("signed in"));
        answer(self.service.remove_email(&subject, id).await).await
    }

    /// The addresses of `browser`'s account, as its owner lists them.
    async fn list(&self, browser: &Browser) -> Vec<Value> {
        let viewer = Viewer::from(&self.owner(browser).await.expect("signed in"));
        let listed = answer(self.service.emails(&viewer).await).await;
        listed
            .expect("addresses")
            .as_array()
            .expect("a list")
            .clone()
    }

    /// The email deliveries queued for `browser`'s account.
    async fn deliveries(&self, browser: &Browser) -> Vec<DeliverySummary> {
        let destination = format!("account {}", browser.user_id);
        self.database
            .deliveries()
            .list(None, Some("email"), 1000)
            .await
            .expect("deliveries")
            .into_iter()
            .filter(|delivery| delivery.destination.starts_with(&destination))
            .collect()
    }
}

/// A link verifies its address once, without a session, and makes the first one
/// primary. A new primary address notifies the previous one, which can then be
/// removed; the primary one only once no other could replace it. That adding one
/// needs a passkey confirmation is checked with the other such changes, in
/// `account::tests`.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn links_verify_once_and_the_primary_address_moves() {
    let harness = Harness::new(true).await;
    let account = harness.account().await;
    let added = harness
        .add(&account, "Ada@Example.COM")
        .await
        .expect("added");
    assert_eq!(added["address"], "Ada@example.com");
    assert_eq!(added["verified"], false);
    let first: EmailId = added["id"].as_str().expect("id").parse().expect("ID");
    let queued = harness.deliveries(&account).await;
    assert_eq!(queued.len(), 1);
    assert_eq!(
        queued[0].destination,
        format!("account {}, address {first}", account.user_id)
    );

    let signed_out = Browser::signed_out();
    let refused = harness.verify_token(&signed_out, "not-a-token").await;
    assert_eq!(refused.expect_err("refused").0, StatusCode::BAD_REQUEST);
    assert_eq!(
        harness.verify(first).await,
        Ok(json!({ "address": "Ada@example.com", "primary": true }))
    );
    assert_eq!(
        harness.verify(first).await.expect_err("used").0,
        StatusCode::BAD_REQUEST,
        "a link works once"
    );

    let second = harness.added(&account, "ada@example.org").await;
    let verified = harness.verify(second).await.expect("verified");
    assert_eq!(verified["primary"], false);
    harness
        .make_primary(&account, second)
        .await
        .expect("primary");
    let listed = harness.list(&account).await;
    assert_eq!(listed[0]["id"], second.to_string());
    assert_eq!(listed[0]["primary"], true);
    assert!(
        harness
            .deliveries(&account)
            .await
            .iter()
            .any(
                |delivery| delivery.destination.ends_with(&format!("address {first}"))
                    && delivery.id != queued[0].id
            ),
        "the previous primary address is told"
    );

    assert_eq!(
        harness.remove(&account, second).await.expect_err("kept").0,
        StatusCode::CONFLICT,
        "another address could replace it"
    );
    harness.remove(&account, first).await.expect("removed");
    let to_first = harness
        .deliveries(&account)
        .await
        .into_iter()
        .filter(|delivery| delivery.destination.ends_with(&format!("address {first}")))
        .count();
    assert_eq!(
        to_first, 4,
        "its link, then alerts of the second address, its replacement and its removal"
    );
    harness.remove(&account, second).await.expect("removed");
    assert_eq!(harness.list(&account).await, Vec::<Value>::new());
    let kinds: Vec<_> = harness
        .database
        .events()
        .history_for_user(account.user_id, 20)
        .await
        .expect("history")
        .into_iter()
        .filter_map(|event| event.event.known()?.history_entry())
        .map(|entry| serde_json::to_value(entry).expect("entry")["kind"].clone())
        .collect();
    assert_eq!(
        kinds[..8],
        [
            "email.removed",
            "email.removed",
            "email.primary_changed",
            "email.verified",
            "email.added",
            "email.primary_changed",
            "email.verified",
            "email.added",
        ]
    );
}

/// An address another active account verified cannot be verified again. Adding it
/// succeeds, so adding reveals nothing; verifying answers `409` without naming
/// the owner, and the address stays unverified.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn verification_rejects_an_address_another_account_owns() {
    let harness = Harness::new(true).await;
    let owner = harness.account().await;
    let other = harness.account().await;
    let address = format!("{}@example.com", owner.user_id);
    let verified = harness.added(&owner, &address).await;
    harness.verify(verified).await.expect("verified");

    let claimed = harness.added(&other, &address).await;
    let (status, body) = harness.verify(claimed).await.expect_err("owned");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "This address is already used by another Origin Account."
    );
    assert_eq!(harness.list(&other).await[0]["verified"], false);
}

/// A disabled account keeps its verified address: another account verifying it
/// is refused as owned elsewhere, and enabling the account again finds it still
/// verified.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_disabled_account_keeps_its_verified_address() {
    let harness = Harness::new(true).await;
    let owner = harness.account().await;
    let other = harness.account().await;
    let address = format!("{}@example.com", owner.user_id);
    let verified = harness.added(&owner, &address).await;
    harness.verify(verified).await.expect("verified");
    let set_status = async |status| {
        let changed = harness
            .database
            .users()
            .set_status(owner.user_id, status)
            .await;
        assert!(changed.expect("status"));
    };

    set_status(AccountStatus::Disabled).await;
    let claimed = harness.added(&other, &address).await;
    let (status, body) = harness.verify(claimed).await.expect_err("owned");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "This address is already used by another Origin Account."
    );
    assert_eq!(harness.list(&other).await[0]["verified"], false);

    set_status(AccountStatus::Active).await;
    assert_eq!(harness.list(&owner).await[0]["verified"], true);
}

/// A verification link works signed out, and a browser signed in to the account
/// confirms it as the owner. A browser signed in to another account is refused,
/// and the link still works afterwards.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn verification_checks_the_signed_in_account() {
    let harness = Harness::new(true).await;
    let owner = harness.account().await;
    let other = harness.account().await;
    let first = format!("{}-first@example.com", owner.user_id);
    let first = harness.added(&owner, &first).await;
    let (status, body) = harness
        .verify_as(&other, first)
        .await
        .expect_err("another account");
    assert_eq!(status, StatusCode::CONFLICT);
    assert_eq!(
        body["error"],
        "This link adds the address to an Origin Account other than the one you are signed in \
         to. Sign out first if you meant to confirm it."
    );
    assert_eq!(harness.list(&owner).await[0]["verified"], false);
    harness.verify(first).await.expect("link kept");

    let second = format!("{}-second@example.com", owner.user_id);
    let second = harness.added(&owner, &second).await;
    harness.verify_as(&owner, second).await.expect("verified");
    let verified = harness
        .database
        .events()
        .history_for_user(owner.user_id, 1)
        .await
        .expect("history")
        .remove(0);
    assert_eq!(
        verified.event.known(),
        Some(&DomainEvent::Email(EmailEvent::Verified {
            email_id: second
        }))
    );
    assert!(
        matches!(verified.actor.known(), Some(&Actor::User { user_id, .. }) if user_id == owner.user_id),
        "{:?}",
        verified.actor
    );
}

/// An expired link verifies nothing. Adding a pending address again replaces it
/// with a new link. Each account may send five verification emails an hour, and
/// none while email is disabled.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn expired_links_replacements_and_limits() {
    let harness = Harness::new(true).await;
    let account = harness.account().await;
    let expired = EmailId::new();
    let token = harness.config.verification_keys.token(expired);
    harness
        .database
        .emails()
        .insert_unverified(&InsertUnverifiedEmail {
            id: expired,
            user_id: account.user_id,
            normalized_email: "late@example.com",
            secret_digest: token.digest().as_bytes(),
            expires_at: Utc::now() - Duration::seconds(1),
        })
        .await
        .expect("expired address");
    assert_eq!(
        harness.verify(expired).await.expect_err("expired").0,
        StatusCode::BAD_REQUEST
    );

    let first = harness.added(&account, "again@example.com").await;
    let second = harness.added(&account, "again@example.com").await;
    assert_ne!(first, second);
    assert_eq!(
        harness.verify(first).await.expect_err("replaced").0,
        StatusCode::BAD_REQUEST
    );
    let addresses = harness.list(&account).await;
    assert!(
        addresses
            .iter()
            .any(|email| email["id"] == second.to_string())
    );

    for index in 0..3 {
        harness
            .added(&account, &format!("{index}@example.com"))
            .await;
    }
    let owner = harness.owner(&account).await.expect("signed in");
    let refused = harness
        .service
        .add_email(&owner, &harness.config, "sixth@example.com")
        .await
        .err()
        .expect("over the limit");
    let response = ApiError::from(refused).into_response();
    assert_eq!(response.status(), StatusCode::TOO_MANY_REQUESTS);
    assert_eq!(response.headers()[header::RETRY_AFTER], "3600");

    let disabled = Harness::new(false).await;
    let account = disabled.account().await;
    assert_eq!(
        disabled
            .add(&account, "ada@example.com")
            .await
            .expect_err("off")
            .0,
        StatusCode::FORBIDDEN
    );
}
