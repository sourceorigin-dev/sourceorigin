//! Database-backed inbox scenarios: what an event tells its owner, reading
//! without marking, marking as the owner only, and whose inbox a call reaches.

use super::*;
use crate::{
    routes,
    tests::{Browser, Replicas, answer},
};
use axum::http::StatusCode;
use serde_json::Value;
use sourceorigin_common::{
    UserId,
    events::{
        AccountEvent, Actor, DomainEvent, EventContext, NotificationPreferenceEvent, RequestOrigin,
        SessionEvent,
    },
    notifications::EmailCategory,
};
use sourceorigin_repository::Database;

/// The inbox operations over the test database.
struct Harness {
    /// The operations under test.
    service: AccountService,
    /// The scenario database.
    database: Database,
}

impl Harness {
    /// Builds the inbox operations over a migrated test database.
    async fn new() -> Self {
        let database = Replicas::database().await;
        Self {
            service: AccountService::new(database.clone()),
            database,
        }
    }

    /// An administrator enabling `account`, which tells its owner.
    async fn enable(&self, account: &Browser) {
        let context = EventContext {
            actor: Actor::Admin {
                user_id: UserId::new(),
                session_id: account.session_id,
            },
            origin: RequestOrigin::default(),
            reason: None,
        };
        let mut tx = self.database.begin().await.expect("transaction");
        tx.record(
            &context,
            Some(account.user_id),
            DomainEvent::Account(AccountEvent::Enabled {}),
        )
        .await
        .expect("record");
        tx.commit().await.expect("commit");
    }

    /// `account`'s owner, as their settings find them.
    async fn owner(&self, account: &Browser) -> Owner {
        account.owner(&self.database).await
    }

    /// `account`'s owner, as their settings read their inbox.
    async fn viewer(&self, account: &Browser) -> Viewer {
        Viewer::from(&self.owner(account).await)
    }

    /// `account`'s inbox, in JSON.
    async fn inbox(&self, account: &Browser) -> Value {
        let viewer = self.viewer(account).await;
        let page = answer(self.service.notifications(&viewer, None).await).await;
        page.expect("inbox")
    }

    /// How many of `account`'s notifications are unread.
    async fn unread(&self, account: &Browser) -> u64 {
        let viewer = self.viewer(account).await;
        let unread = self.service.unread_notifications(&viewer).await;
        unread.expect("unread count")
    }

    /// `account`'s notification `id`, in JSON, or the status of why it was not
    /// shown.
    async fn view(&self, account: &Browser, id: NotificationId) -> Result<Value, StatusCode> {
        let viewer = self.viewer(account).await;
        let shown = answer(self.service.notification(&viewer, id).await).await;
        shown.map_err(|(status, _)| status)
    }

    /// Marks `account`'s notification `id` read or unread as its owner, or says
    /// the status of why it was refused.
    async fn mark(
        &self,
        account: &Browser,
        id: NotificationId,
        read: bool,
    ) -> Result<(), StatusCode> {
        let owner = self.owner(account).await;
        let marked = answer(self.service.mark_notification(&owner, id, read).await).await;
        marked.map(drop).map_err(|(status, _)| status)
    }

    /// Marks every notification of `account`'s read, as its owner.
    async fn read_all(&self, account: &Browser) {
        let owner = self.owner(account).await;
        let read = self.service.read_all_notifications(&owner).await;
        read.expect("read all");
    }
}

/// The ID of the notification `item`, a notification in JSON.
fn id_of(item: &Value) -> NotificationId {
    item["id"]
        .as_str()
        .expect("id")
        .parse()
        .expect("notification ID")
}

/// An event that tells its owner lands in their inbox, unread, with what it
/// says and the event it came from. Reading it marks nothing;
/// the owner marks it read and unread, one at a time or all at once.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn owners_read_and_mark_their_notifications() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    harness.enable(&alice).await;
    harness.enable(&alice).await;

    let inbox = harness.inbox(&alice).await;
    let notifications = inbox["notifications"].as_array().expect("notifications");
    assert_eq!(notifications.len(), 2);
    assert_eq!(notifications[0]["kind"], "account_enabled");
    assert_eq!(
        notifications[0]["subject"],
        "Your account was enabled again"
    );
    assert!(notifications[0]["event_id"].is_string());
    assert!(notifications[0]["read_at"].is_null());
    let id = id_of(&notifications[0]);

    let shown = harness.view(&alice, id).await.expect("shown");
    assert_eq!(shown["history"]["kind"], "account.enabled");
    assert_eq!(harness.unread(&alice).await, 2, "reading marks nothing");

    harness.mark(&alice, id, true).await.expect("read");
    assert_eq!(harness.unread(&alice).await, 1);
    harness.mark(&alice, id, false).await.expect("unread");
    assert_eq!(harness.unread(&alice).await, 2);
    harness.read_all(&alice).await;
    assert_eq!(harness.unread(&alice).await, 0);
}

/// Nobody reads or marks another account's notification: it is not found, and
/// stays unread.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn notifications_stay_their_owners() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let mallory = Browser::new_account(&harness.database).await;
    harness.enable(&alice).await;
    let inbox = harness.inbox(&alice).await;
    let id = id_of(&inbox["notifications"][0]);

    assert_eq!(
        harness.inbox(&mallory).await["notifications"],
        serde_json::json!([])
    );
    assert_eq!(harness.view(&mallory, id).await, Err(StatusCode::NOT_FOUND));
    for read in [true, false] {
        assert_eq!(
            harness.mark(&mallory, id, read).await,
            Err(StatusCode::NOT_FOUND),
            "marking it read: {read}"
        );
    }
    harness.read_all(&mallory).await;
    assert_eq!(harness.unread(&alice).await, 1);
}

/// A notification renders from itself: once audit pruning deleted its event, its
/// page still says what happened, without a history entry.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn notifications_outlive_their_event() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let pruned = EventId::new();
    let id = harness
        .database
        .notifications()
        .insert(alice.user_id, Some(pruned), &Notification::AccountRestored)
        .await
        .expect("insert")
        .expect("the account exists");
    let shown = harness.view(&alice, id).await.expect("shown");
    assert_eq!(shown["body"], "It is no longer scheduled for deletion.");
    assert!(shown["history"].is_null());
}

/// The owner turns a category's email off and on, each change recorded once,
/// and anyone who may read the inbox reads the preferences. An unsubscribe link
/// works only for its own account, and turns the email off as the owner,
/// without a session.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn owners_choose_which_notifications_are_emailed() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let bob = Browser::new_account(&harness.database).await;
    let preferences = async |account: &Browser| {
        let viewer = harness.viewer(account).await;
        let preferences = harness.service.notification_preferences(&viewer).await;
        answer(preferences).await.expect("preferences")
    };
    let announcements = |email| serde_json::json!([{"category": "announcements", "email": email}]);
    assert_eq!(
        preferences(&alice).await,
        announcements(true),
        "on by default"
    );
    let owner = harness.owner(&alice).await;
    for email in [false, false, true] {
        let preference = NotificationPreference {
            category: EmailCategory::Announcements,
            email,
        };
        harness
            .service
            .set_notification_preference(&owner, preference)
            .await
            .expect("preference");
    }
    let changes = async |user: UserId| -> Vec<(bool, Actor)> {
        harness
            .database
            .events()
            .history_for_user(user, 20)
            .await
            .expect("history")
            .into_iter()
            .filter_map(|stored| match stored.event.known() {
                Some(DomainEvent::NotificationPreference(
                    NotificationPreferenceEvent::Changed(preference),
                )) => Some((
                    preference.email,
                    stored.actor.known().cloned().expect("known actor"),
                )),
                _ => None,
            })
            .collect()
    };
    let emails: Vec<_> = changes(alice.user_id)
        .await
        .into_iter()
        .map(|(email, _)| email)
        .collect();
    assert_eq!(emails, [true, false], "a repeat changes nothing");

    let links = UnsubscribeLinks::new(
        "https://auth.sourceorigin.dev".parse().expect("origin"),
        crate::config::LinkKeys::generate(),
    );
    let link = url::Url::parse(&links.link(alice.user_id)).expect("URL");
    assert_eq!(link.path(), routes::page::UNSUBSCRIBE);
    let query = |name: &str| {
        link.query_pairs()
            .find_map(|(key, value)| (key == name).then(|| value.into_owned()))
            .expect("query")
    };
    let token = query("token");
    assert_eq!(query("id"), alice.user_id.to_string());
    let checked = |id, token: &str| {
        links.check(&Link {
            id,
            token: token.to_owned(),
        })
    };
    assert_eq!(checked(alice.user_id, &token), Some(alice.user_id));
    assert_eq!(checked(bob.user_id, &token), None, "another account's");
    assert_eq!(checked(alice.user_id, "garbage"), None);

    let service = AccountService::new(harness.database.clone());
    service
        .unsubscribe(alice.user_id, RequestContext::TEST)
        .await
        .expect("unsubscribe");
    assert_eq!(preferences(&alice).await, announcements(false));
    let (_, actor) = changes(alice.user_id).await.remove(0);
    assert_eq!(
        actor,
        Actor::User {
            user_id: alice.user_id,
            session_id: None
        }
    );
    assert_eq!(preferences(&bob).await, announcements(true));
}

/// The sign-out link of a security notification's email signs its account out
/// everywhere without a session, revoking sessions and refresh grants, never a
/// credential. It works once, and not after 7 days.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn the_sign_out_link_works_once_within_seven_days() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let other = Browser::sign_in(&harness.database, alice.user_id).await;
    harness.enable(&alice).await;
    let id = harness
        .database
        .notifications()
        .list(alice.user_id, None, 1)
        .await
        .expect("inbox")[0]
        .id;
    let service = AccountService::new(harness.database.clone());
    let context = RequestContext::TEST;
    let passkeys = harness
        .database
        .passkeys()
        .list_active(alice.user_id)
        .await
        .expect("passkeys")
        .len();
    assert!(
        service
            .sign_out_everywhere(id, context)
            .await
            .expect("sign out")
    );
    for browser in [&alice, &other] {
        let owner = service.owner(context, &browser.headers()).await;
        assert!(owner.expect("lookup").is_none(), "every session ended");
    }
    assert_eq!(
        harness
            .database
            .passkeys()
            .list_active(alice.user_id)
            .await
            .expect("passkeys")
            .len(),
        passkeys,
        "credentials stay"
    );
    let reasons: Vec<_> = harness
        .database
        .events()
        .history_for_user(alice.user_id, 50)
        .await
        .expect("history")
        .into_iter()
        .filter_map(|stored| match stored.event.known() {
            Some(DomainEvent::Session(SessionEvent::Revoked { reason, .. })) => Some((
                reason.clone(),
                stored.actor.known().cloned().expect("known actor"),
            )),
            _ => None,
        })
        .collect();
    assert_eq!(reasons.len(), 2, "{reasons:?}");
    assert!(
        reasons
            .iter()
            .all(|(reason, actor)| *reason == RevocationReason::SignOutLink
                && *actor
                    == Actor::User {
                        user_id: alice.user_id,
                        session_id: None
                    })
    );
    assert!(
        !service
            .sign_out_everywhere(id, context)
            .await
            .expect("again"),
        "it works once"
    );
    harness.enable(&alice).await;
    let stale = harness
        .database
        .notifications()
        .list(alice.user_id, None, 1)
        .await
        .expect("inbox")[0]
        .id;
    sqlx_age(&harness.database, stale).await;
    assert!(
        !service
            .sign_out_everywhere(stale, context)
            .await
            .expect("stale"),
        "not after 7 days"
    );
    assert!(
        !service
            .sign_out_everywhere(NotificationId::new(), context)
            .await
            .expect("unknown"),
        "nor for a notification that does not exist"
    );
}

/// Ages the notification `id` past the sign-out link's lifetime.
async fn sqlx_age(database: &Database, id: NotificationId) {
    let mut tx = database.begin().await.expect("transaction");
    tx.notifications()
        .backdate(
            id,
            Utc::now() - SIGN_OUT_LINK_LIFETIME - chrono::Duration::minutes(1),
        )
        .await
        .expect("backdate");
    tx.commit().await.expect("commit");
}

/// Support ending every session of an account tells its owner once, and not at
/// all when it ends them as part of a change that tells them already.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn support_signing_an_account_out_tells_its_owner_once() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    Browser::sign_in(&harness.database, alice.user_id).await;
    let context = EventContext {
        actor: Actor::Cli {
            os_user: "root".to_owned(),
            host: "host".to_owned(),
        },
        origin: RequestOrigin::default(),
        reason: None,
    };
    let revoke = async |tell_first: bool| {
        let mut tx = harness.database.begin().await.expect("transaction");
        if tell_first {
            tx.record(
                &context,
                Some(alice.user_id),
                DomainEvent::Account(AccountEvent::Enabled {}),
            )
            .await
            .expect("record");
        }
        tx.revoke_sessions(
            &context,
            alice.user_id,
            sourceorigin_repository::SessionScope::All,
            &RevocationReason::Operator,
        )
        .await
        .expect("revoke");
        tx.commit().await.expect("commit");
    };
    revoke(false).await;
    Browser::sign_in(&harness.database, alice.user_id).await;
    revoke(true).await;
    let told: Vec<_> = harness
        .database
        .notifications()
        .list(alice.user_id, None, 50)
        .await
        .expect("inbox")
        .into_iter()
        .filter_map(|stored| stored.notification)
        .collect();
    assert_eq!(
        told,
        [
            Notification::AccountEnabled,
            Notification::SignedOutBySupport
        ]
    );
}

/// Each use of the sign-out link is in the owner's history, by the notification
/// whose email carried it, even with no session left to end.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn every_use_of_the_sign_out_link_is_in_the_history() {
    let harness = Harness::new().await;
    let alice = Browser::new_account(&harness.database).await;
    let service = AccountService::new(harness.database.clone());
    let latest = async || {
        harness.enable(&alice).await;
        let mut notifications = harness.database.notifications();
        notifications
            .list(alice.user_id, None, 1)
            .await
            .expect("inbox")[0]
            .id
    };
    let uses = async || -> Vec<NotificationId> {
        let mut events = harness.database.events();
        let history = events.history_for_user(alice.user_id, 50).await;
        history
            .expect("history")
            .into_iter()
            .filter_map(|stored| match stored.event.known() {
                Some(DomainEvent::Session(SessionEvent::SignedOutEverywhere {
                    notification_id,
                })) => Some(*notification_id),
                _ => None,
            })
            .collect()
    };
    let context = RequestContext::TEST;
    let first = latest().await;
    assert!(
        service
            .sign_out_everywhere(first, context)
            .await
            .expect("first")
    );
    let second = latest().await;
    assert!(
        service
            .sign_out_everywhere(second, context)
            .await
            .expect("second")
    );
    assert_eq!(uses().await, [second, first], "newest first");
}
