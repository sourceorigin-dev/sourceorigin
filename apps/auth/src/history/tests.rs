//! Database-backed history scenarios: whose entries a page holds, how pages
//! continue, and what a report changes.

use super::*;
use crate::tests::{Browser, Replicas, answer};
use axum::http::StatusCode;
use serde_json::{Value, json};
use sourceorigin_common::{
    PasskeyId, TokenId,
    clients::{ClientKind, ClientOwner},
    events::{AccountEvent, AdministratorEvent, EventContext, JobName, PasskeyEvent, SessionEvent},
};
use sourceorigin_database::{RefreshRedemption, RefreshRedemptionError};

/// The history operations over the test database.
struct Harness {
    /// The operations under test.
    service: AccountService,
    /// The scenario database.
    database: Database,
}

impl Harness {
    /// Builds the history operations over a migrated test database.
    async fn new() -> Self {
        let database = Replicas::database().await;
        Self {
            service: AccountService::new(database.clone()),
            database,
        }
    }

    /// Records `events` about `account`, caused by `actor`, in one transaction.
    async fn record(&self, account: &Browser, actor: Actor, events: Vec<DomainEvent>) {
        let context = EventContext {
            actor,
            origin: RequestOrigin::default(),
            reason: None,
        };
        let mut tx = self.database.begin().await.expect("transaction");
        for event in events {
            tx.record(&context, Some(account.user_id), event)
                .await
                .expect("record");
        }
        tx.commit().await.expect("commit");
    }

    /// The account's latest event, as the repository returns it.
    async fn latest(&self, account: &Browser) -> EventId {
        self.database
            .events()
            .history_for_user(account.user_id, 1)
            .await
            .expect("history")[0]
            .id
    }

    /// Reads `account`'s history page that continues `before`, as its settings
    /// page does, in JSON.
    async fn page(&self, account: &Browser, before: Option<&Value>) -> Value {
        let before = before
            .and_then(Value::as_str)
            .map(|id| id.parse().expect("cursor"));
        let viewer = Viewer::from(&account.owner(&self.database).await);
        let page = answer(self.service.history(&viewer, before).await).await;
        page.expect("page")
    }

    /// Reports `event_id` as `account`'s owner: what undoes it, in JSON, or the
    /// status of why it was refused.
    async fn report(&self, account: &Browser, event_id: EventId) -> Result<Value, StatusCode> {
        let owner = account.owner(&self.database).await;
        let report = answer(self.service.report(&owner, event_id).await).await;
        report.map_err(|(status, _)| status)
    }

    /// Issues a refresh grant to a new client from `account`'s session, and returns
    /// the client and its first refresh token's ID and digest.
    async fn grant(&self, account: &Browser) -> (ClientId, TokenId, Vec<u8>) {
        let registration = crate::tests::registration(ClientKind::Public, "https://client.example");
        self.database
            .oidc()
            .create_client(&registration, ClientOwner::Operator)
            .await
            .expect("client");
        let client = registration.id;
        let (token, digest) = crate::tests::refresh_grant(
            &self.database,
            account.user_id,
            account.session_id,
            &client,
            TokenId::new(),
        )
        .await;
        (client, token, digest)
    }
}

/// `account`'s user, acting from its browser.
const fn user(account: &Browser) -> Actor {
    Actor::User {
        user_id: account.user_id,
        session_id: Some(account.session_id),
    }
}

/// A page holds only the caller's visible entries, newest first. Pages continue
/// from their cursor without gaps or repeats, even as new events arrive, and a
/// cursor from another account's history matches nothing. Admin and CLI actions
/// show who acted.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn pages_hold_only_the_callers_entries() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let bob = Browser::new_account(&harness.database).await;
    let renamed = || {
        DomainEvent::Passkey(PasskeyEvent::Renamed {
            passkey_id: PasskeyId::new(),
        })
    };
    let events = (0..60)
        .flat_map(|_| {
            [
                renamed(),
                DomainEvent::Passkey(PasskeyEvent::Confirmed {
                    session_id: alice.session_id,
                }),
            ]
        })
        .collect();
    harness.record(&alice, user(&alice), events).await;
    harness
        .record(
            &alice,
            Actor::Admin {
                user_id: bob.user_id,
                session_id: bob.session_id,
            },
            vec![
                DomainEvent::Account(AccountEvent::Viewed {}),
                DomainEvent::Account(AccountEvent::Enabled {}),
            ],
        )
        .await;
    harness
        .record(
            &alice,
            Actor::Cli {
                os_user: "operator".into(),
                host: "host".into(),
            },
            vec![DomainEvent::Administrator(AdministratorEvent::Granted {})],
        )
        .await;
    harness
        .record(&bob, user(&bob), vec![renamed(), renamed()])
        .await;

    let first = harness.page(&alice, None).await;
    let entries = first["entries"].as_array().expect("entries");
    assert_eq!(entries.len(), 50);
    assert_eq!(
        (&entries[0]["kind"], &entries[0]["actor"]),
        (&json!("administrator.granted"), &json!("operator"))
    );
    assert_eq!(
        (&entries[1]["kind"], &entries[1]["actor"]),
        (&json!("account.enabled"), &json!("admin"))
    );
    assert_eq!(entries[2]["kind"], "passkey.renamed");
    assert_eq!(entries[2]["actor"], "account");
    assert_eq!(entries[2]["erased"], false);

    let second = harness.page(&alice, Some(&first["next"])).await;
    harness.record(&alice, user(&alice), vec![renamed()]).await;
    assert_eq!(
        harness.page(&alice, Some(&first["next"])).await,
        second,
        "new events never shift a later page"
    );
    assert_eq!(second["next"], Value::Null);
    let second = second["entries"].as_array().expect("entries");
    assert_eq!(second.len(), 63 - 50);
    assert_eq!(second.last().expect("sign-in")["kind"], "session.signed_in");

    let mut ids: Vec<_> = entries
        .iter()
        .chain(second)
        .map(|entry| &entry["id"])
        .collect();
    let total = ids.len();
    ids.sort_by_key(|id| id.as_str());
    ids.dedup();
    assert_eq!(ids.len(), total, "no entry repeats across pages");
    let bobs: Vec<Value> = harness
        .database
        .events()
        .history_for_user(bob.user_id, 100)
        .await
        .expect("history")
        .iter()
        .map(|stored| json!(stored.id))
        .collect();
    assert!(
        ids.iter().all(|id| !bobs.contains(id)),
        "only Alice's events"
    );
    assert_eq!(
        harness.page(&bob, Some(&first["next"])).await["entries"],
        json!([]),
        "another account's cursor matches nothing"
    );
}

/// An event a newer release wrote, of a kind this one does not know, is hidden
/// rather than failing the page, and cannot be reported.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn events_a_newer_release_wrote_are_hidden() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let unknown = harness
        .database
        .events()
        .insert_written_elsewhere(
            alice.user_id,
            "from_a_newer_release",
            1,
            &json!({}),
            &json!({"type": "anonymous"}),
            None,
        )
        .await
        .expect("event");
    let page = harness.page(&alice, None).await;
    assert_eq!(page["entries"].as_array().expect("entries").len(), 1);
    assert_eq!(page["entries"][0]["kind"], "session.signed_in");
    assert_eq!(
        harness.report(&alice, unknown).await,
        Err(StatusCode::NOT_FOUND)
    );
}

/// A page stops after [`MAX_BATCHES`] batches of hidden events, short but with a
/// cursor, and the next page continues where it stopped.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn pages_stop_reading_after_a_bound() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let renamed = DomainEvent::Passkey(PasskeyEvent::Renamed {
        passkey_id: PasskeyId::new(),
    });
    let confirmed = DomainEvent::Passkey(PasskeyEvent::Confirmed {
        session_id: alice.session_id,
    });
    let hidden = MAX_BATCHES * usize::from(PAGE_SIZE) + 1;
    harness
        .record(&alice, user(&alice), vec![renamed.clone()])
        .await;
    harness
        .record(&alice, user(&alice), vec![confirmed; hidden])
        .await;

    let first = harness.page(&alice, None).await;
    assert_eq!(first["entries"], json!([]));
    let second = harness.page(&alice, Some(&first["next"])).await;
    assert_eq!(second["entries"][0]["kind"], "passkey.renamed");
    assert_eq!(second["next"], Value::Null);
}

/// A report locks all the account's refresh families in ID order, as a change to
/// an API does, so the two never deadlock. Here a transaction holds the reporting
/// session's family, the oldest, then takes another session's while the report
/// waits.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_report_holds_no_family_while_it_waits_for_an_older_one() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let other = Browser::sign_in(&harness.database, alice.user_id).await;
    harness.grant(&alice).await;
    harness.grant(&other).await;
    let renamed = DomainEvent::Passkey(PasskeyEvent::Renamed {
        passkey_id: PasskeyId::new(),
    });
    harness.record(&alice, user(&other), vec![renamed]).await;
    let (event, owner) = (
        harness.latest(&alice).await,
        alice.owner(&harness.database).await,
    );
    let families = harness.database.tokens().list_for_user(alice.user_id).await;
    let families = families.expect("families");

    let mut holder = harness.database.begin().await.expect("transaction");
    let oldest = holder.tokens().lock_family(families[0].id).await;
    oldest.expect("the reporting session's family");
    let service = harness.service.clone();
    let reporting = tokio::spawn(async move { service.report(&owner, event).await.map(drop) });
    holder.until_blocked(1).await;
    let newer = holder.tokens().lock_family(families[1].id).await;
    newer.expect("the other session's family");
    holder.commit().await.expect("commit");
    reporting.await.expect("task").expect("report");
}

/// Reporting an entry records the report, ends the account's other sessions and
/// revokes every refresh family, this session's included, and says how to undo
/// the entry. Only the account's own entries, caused by its user, can be reported.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn reporting_ends_other_sessions_and_every_grant() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let intruder = Browser::sign_in(&harness.database, alice.user_id).await;
    let bob = Browser::new_account(&harness.database).await;
    let grants = [harness.grant(&alice).await, harness.grant(&intruder).await];
    let passkey_id = PasskeyId::new();
    harness
        .record(
            &alice,
            Actor::System {
                job: JobName::Cleanup,
            },
            vec![DomainEvent::Account(AccountEvent::Enabled {})],
        )
        .await;
    let system = harness.latest(&alice).await;
    harness
        .record(
            &alice,
            user(&intruder),
            vec![DomainEvent::Passkey(PasskeyEvent::Added { passkey_id })],
        )
        .await;
    let added = harness.latest(&alice).await;

    assert_eq!(
        harness.report(&bob, added).await,
        Err(StatusCode::NOT_FOUND),
        "another account's entry"
    );
    assert_eq!(
        harness.report(&alice, system).await,
        Err(StatusCode::BAD_REQUEST),
        "an entry the user did not cause"
    );
    assert_eq!(
        harness.report(&alice, added).await,
        Ok(json!({"action": "remove_passkey", "passkey_id": passkey_id}))
    );

    let mut sessions = harness.database.sessions();
    assert!(
        sessions
            .find_active_by_id(alice.session_id)
            .await
            .expect("lookup")
            .is_some(),
        "the reporting session stays signed in"
    );
    assert!(
        sessions
            .find_active_by_id(intruder.session_id)
            .await
            .expect("lookup")
            .is_none()
    );
    for (client, token, digest) in grants {
        let mut tx = harness.database.begin().await.expect("transaction");
        assert!(matches!(
            tx.tokens()
                .redeem_refresh(
                    token,
                    std::slice::from_ref(&digest),
                    client.as_str(),
                    RefreshRedemption::Rotate
                )
                .await,
            Err(RefreshRedemptionError::Invalid)
        ));
    }
    let recorded: Vec<_> = harness
        .database
        .events()
        .history_for_user(alice.user_id, 2)
        .await
        .expect("history")
        .into_iter()
        .map(|stored| {
            (
                stored.actor.known().cloned().expect("a known actor"),
                stored.event.known().cloned().expect("a known event"),
            )
        })
        .collect();
    assert_eq!(
        recorded,
        [
            (
                user(&alice),
                DomainEvent::Session(SessionEvent::Revoked {
                    session_id: intruder.session_id,
                    reason: RevocationReason::CompromiseReported,
                })
            ),
            (
                user(&alice),
                DomainEvent::Account(AccountEvent::CompromiseReported { event_id: added })
            ),
        ]
    );
}
