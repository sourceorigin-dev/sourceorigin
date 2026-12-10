//! The account's inbox: the notifications its events gave it, newest first, read
//! or unread. Any administrator may also read them, which [`AccountService`]
//! serves, and reading never marks one read: only the owner does, by opening it
//! in their settings.

use crate::{
    account::{AccountError, AccountService, Owner, Viewer},
    history::HistoryItem,
    security::{RequestContext, Session},
};
use chrono::{DateTime, Utc};
use serde::Serialize;
use sourceorigin_common::{
    EventId, NotificationId,
    events::{DomainEvent, RevocationReason, SessionEvent},
    notifications::{Notification, NotificationAction, NotificationPreference},
};
use sourceorigin_repository::StoredNotification;

/// Notification failures and their response mapping.
mod error;
/// The links of notifications' emails that work without signing in.
mod links;
/// Email preferences.
mod preferences;
pub(crate) use error::NotificationError;
pub(crate) use links::{Link, LinkTarget, Links, SignOutLinks, UnsubscribeLinks};

/// Notifications per page.
const PAGE_SIZE: u16 = 50;
pub(crate) use sourceorigin_common::notifications::SIGN_OUT_LINK_LIFETIME;

/// One page of the inbox, newest first.
#[derive(Serialize)]
pub(crate) struct NotificationPage {
    /// The notifications.
    pub(crate) notifications: Vec<NotificationItem>,
    /// The cursor of the next, older page, when there may be one.
    pub(crate) next: Option<NotificationId>,
}

/// One notification, with what it says.
#[derive(Serialize)]
pub(crate) struct NotificationItem {
    /// Notification ID.
    pub(crate) id: NotificationId,
    /// When it was written.
    pub(crate) created_at: DateTime<Utc>,
    /// When the owner read it, unless they marked it unread since.
    pub(crate) read_at: Option<DateTime<Utc>>,
    /// The event it comes from, which the security history shows while kept.
    pub(crate) event_id: Option<EventId>,
    /// Its `kind` and facts.
    #[serde(flatten)]
    pub(crate) notification: Notification,
    /// Its subject.
    pub(crate) subject: String,
    /// What it says.
    pub(crate) body: String,
    /// What it offers to do besides reading it, which its page and email link
    /// while it can still be done.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub(crate) action: Option<NotificationAction>,
}

/// One notification, as its own page shows it.
#[derive(Serialize)]
pub(crate) struct NotificationView {
    /// The notification.
    #[serde(flatten)]
    pub(crate) item: NotificationItem,
    /// Its event's entry in the security history, while the history keeps it.
    pub(crate) history: Option<HistoryItem>,
}

/// What an inbox page shows: a page of notifications, how many are unread, and
/// which categories are emailed.
pub(crate) struct Inbox {
    /// The page.
    pub(crate) page: NotificationPage,
    /// How many notifications are unread.
    pub(crate) unread: u64,
    /// Whether each category's notifications are emailed.
    pub(crate) preferences: Vec<NotificationPreference>,
}

impl NotificationItem {
    /// The notification `stored` holds, or `None` for a kind a newer release
    /// wrote.
    fn new(stored: StoredNotification) -> Option<Self> {
        let notification = stored.notification?;
        Some(Self {
            id: stored.id,
            created_at: stored.created_at,
            read_at: stored.read_at,
            event_id: stored.event_id,
            subject: notification.subject().to_owned(),
            body: notification.body(),
            action: notification.action(),
            notification,
        })
    }

    /// Whether the owner has read it.
    pub(crate) const fn read(&self) -> bool {
        self.read_at.is_some()
    }
}

/// The inbox any administrator may also read.
impl AccountService {
    /// A page of the account's notifications, newest first, older than `before`.
    pub(crate) async fn notifications(
        &self,
        viewer: &Viewer,
        before: Option<NotificationId>,
    ) -> Result<NotificationPage, AccountError> {
        viewer.authorize(&self.database).await?;
        let batch = self
            .database
            .notifications()
            .list(viewer.user(), before, u32::from(PAGE_SIZE))
            .await?;
        Ok(Self::page(batch))
    }

    /// The page a `batch` of at most [`PAGE_SIZE`] notifications makes.
    fn page(batch: Vec<StoredNotification>) -> NotificationPage {
        let next = (batch.len() == usize::from(PAGE_SIZE))
            .then(|| batch.last().map(|stored| stored.id))
            .flatten();
        NotificationPage {
            notifications: batch
                .into_iter()
                .filter_map(NotificationItem::new)
                .collect(),
            next,
        }
    }

    /// The account's notification `id`, with its event's history entry. Reading
    /// it marks nothing read.
    pub(crate) async fn notification(
        &self,
        viewer: &Viewer,
        id: NotificationId,
    ) -> Result<NotificationView, AccountError> {
        viewer.authorize(&self.database).await?;
        let item = self
            .database
            .notifications()
            .find(viewer.user(), id)
            .await?
            .and_then(NotificationItem::new)
            .ok_or(NotificationError::NotFound)?;
        let history = match item.event_id {
            Some(event_id) => HistoryItem::find(&self.database, viewer.user(), event_id).await?,
            None => None,
        };
        Ok(NotificationView { item, history })
    }

    /// The inbox's page of notifications older than `before`, with how many are
    /// unread and the email preferences, as its pages show them, authorized once.
    pub(crate) async fn inbox(
        &self,
        viewer: &Viewer,
        before: Option<NotificationId>,
    ) -> Result<Inbox, AccountError> {
        viewer.authorize(&self.database).await?;
        let mut notifications = self.database.notifications();
        Ok(Inbox {
            page: Self::page(
                notifications
                    .list(viewer.user(), before, u32::from(PAGE_SIZE))
                    .await?,
            ),
            unread: notifications.unread(viewer.user()).await?,
            preferences: notifications.preferences(viewer.user()).await?,
        })
    }

    /// How many of the account's notifications are unread.
    pub(crate) async fn unread_notifications(&self, viewer: &Viewer) -> Result<u64, AccountError> {
        viewer.authorize(&self.database).await?;
        Ok(self.database.notifications().unread(viewer.user()).await?)
    }
}

/// The "sign me out everywhere" link of security notifications' emails.
impl AccountService {
    /// Whether the sign-out link of notification `id`'s email still works,
    /// which the page asking to use it reads first: unused, within
    /// [`SIGN_OUT_LINK_LIFETIME`]. Reads only.
    pub(crate) async fn sign_out_link_works(
        &self,
        id: NotificationId,
    ) -> Result<bool, AccountError> {
        let issued_after = Utc::now() - SIGN_OUT_LINK_LIFETIME;
        Ok(self
            .database
            .notifications()
            .sign_out_link_works(id, issued_after)
            .await?)
    }

    /// Signs the account whose notification `id` is out everywhere, from the link
    /// the notification's email carried, opened from `request`: as the owner,
    /// without a session, for an owner whose session was stolen while their
    /// passkey is out of reach. It ends every session and refresh grant, never a
    /// credential, so the worst a leaked link can do is sign the owner out. The
    /// link works once, within [`SIGN_OUT_LINK_LIFETIME`], and each use is
    /// recorded as [`SessionEvent::SignedOutEverywhere`]; returns whether it still
    /// did.
    pub(crate) async fn sign_out_everywhere(
        &self,
        id: NotificationId,
        request: RequestContext,
    ) -> Result<bool, AccountError> {
        let mut tx = self.database.begin().await?;
        let Some(user) = tx.notifications().owner(id).await? else {
            return Ok(false);
        };
        if tx.users().find_by_id_for_update(user).await?.is_none() {
            return Ok(false);
        }
        let issued_after = Utc::now() - SIGN_OUT_LINK_LIFETIME;
        if tx
            .notifications()
            .use_sign_out_link(id, issued_after)
            .await?
            .is_none()
        {
            return Ok(false);
        }
        let context = request.user_without_session(user);
        tx.record(
            &context,
            Some(user),
            DomainEvent::Session(SessionEvent::SignedOutEverywhere {
                notification_id: id,
            }),
        )
        .await?;
        Session::end_all(&mut tx, &context, user, RevocationReason::SignOutLink).await?;
        tx.commit().await?;
        Ok(true)
    }
}

/// Marking notifications read or unread, which only the owner does: the read
/// state says what they have seen. Their session is enough.
impl AccountService {
    /// Marks the owner's notification `id` read, or unread.
    pub(crate) async fn mark_notification(
        &self,
        owner: &Owner,
        id: NotificationId,
        read: bool,
    ) -> Result<(), AccountError> {
        if self
            .database
            .notifications()
            .mark(owner.user(), id, read)
            .await?
        {
            Ok(())
        } else {
            Err(NotificationError::NotFound.into())
        }
    }

    /// Marks every notification of the owner's read.
    pub(crate) async fn read_all_notifications(&self, owner: &Owner) -> Result<(), AccountError> {
        Ok(self
            .database
            .notifications()
            .mark_all_read(owner.user())
            .await?)
    }
}

/// Database-backed inbox scenarios.
#[cfg(test)]
mod tests;
