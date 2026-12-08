//! Each account's inbox: its notifications, newest first, and whether its owner
//! read them. [`DatabaseTransaction::record`](crate::DatabaseTransaction::record)
//! writes the notification an event gives its subject in the event's transaction.

use super::{KindProbe, NotificationRepository, RepositoryExecutor, Unsigned};
use crate::DatabaseError;
use chrono::{DateTime, Utc};
use serde::Serialize;
use serde_json::Value;
use sourceorigin_common::{
    EventId, NotificationId, UserId,
    notifications::{EmailCategory, Notification, NotificationPreference},
};

/// A notification of an account's inbox, as stored.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoredNotification {
    /// Notification identifier.
    pub id: NotificationId,
    /// The event it comes from, which audit pruning may have deleted since.
    pub event_id: Option<EventId>,
    /// What it says; `None` for a kind a newer release wrote, which this one
    /// cannot show.
    pub notification: Option<Notification>,
    /// When it was written.
    pub created_at: DateTime<Utc>,
    /// When its owner last read it, unless they marked it unread since.
    pub read_at: Option<DateTime<Utc>>,
}

/// A notification `record` just wrote, which the channels its event fans out to
/// see: the `email` channel sends it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Notified {
    /// The account whose inbox it is in.
    pub user_id: UserId,
    /// The notification's ID, which its page's path names.
    pub id: NotificationId,
    /// What it says.
    pub notification: Notification,
}

/// A notification row as stored, whatever its kind: the inbox decodes it into a
/// [`StoredNotification`], and the export writes it as it is, so one a newer
/// release wrote is exported too.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct NotificationRecord {
    /// Notification ID.
    pub id: NotificationId,
    /// When it was written.
    pub created_at: DateTime<Utc>,
    /// When its owner last read it, unless they marked it unread since.
    pub read_at: Option<DateTime<Utc>>,
    /// The event it comes from, if any.
    pub event_id: Option<EventId>,
    /// What it says, as stored: `{"kind": …, …}`.
    #[serde(flatten)]
    pub payload: Value,
}

/// A [`query_record!`] returning [`NotificationRecord`]s, read as `n`.
macro_rules! notifications {
    ($($query:tt)*) => {
        query_record!(
            NotificationRecord,
            r#"n.id AS "id: NotificationId", n.created_at, n.read_at,
            n.event_id AS "event_id: EventId", n.payload"#,
            $($query)*
        )
    };
}
pub(crate) use notifications;

impl TryFrom<NotificationRecord> for StoredNotification {
    type Error = DatabaseError;

    /// Decodes the payload. A kind this release does not know reads as `None`;
    /// a known one that does not decode fails.
    fn try_from(row: NotificationRecord) -> Result<Self, DatabaseError> {
        let notification = KindProbe::known(row.payload)
            .transpose()
            .map_err(|source| DatabaseError::InvalidStoredData {
                column: "payload".into(),
                source: source.into(),
            })?;
        Ok(Self {
            id: row.id,
            event_id: row.event_id,
            notification,
            created_at: row.created_at,
            read_at: row.read_at,
        })
    }
}

impl NotificationRepository<'_> {
    /// Writes `notification` to `user_id`'s inbox, unread, from the event
    /// `event_id`, if it comes from one. An account purged meanwhile, as one a
    /// request still in flight records an event about, gets none, and `None`
    /// says so: nobody reads its inbox.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if it cannot be serialized or written.
    pub async fn insert(
        &mut self,
        user_id: UserId,
        event_id: Option<EventId>,
        notification: &Notification,
    ) -> Result<Option<NotificationId>, DatabaseError> {
        let payload = serde_json::to_value(notification).map_err(DatabaseError::operation)?;
        let id = NotificationId::new();
        let inserted = run!(
            self,
            changed_one,
            sqlx::query!(
                "INSERT INTO notifications (id, user_id, event_id, payload)
                SELECT $1, $2, $3, $4 WHERE EXISTS (SELECT 1 FROM users WHERE id = $2)",
                id.as_uuid(),
                user_id.as_uuid(),
                event_id.map(EventId::as_uuid),
                payload,
            )
        )?;
        Ok(inserted.then_some(id))
    }

    /// Up to `limit` of `user_id`'s notifications, newest first, older than
    /// `before`, one of theirs. Notifications written together share a time, so
    /// the order breaks ties by ID and a page never skips or repeats one. A
    /// `before` that is not theirs reads nothing.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a payload does not decode.
    pub async fn list(
        &mut self,
        user_id: UserId,
        before: Option<NotificationId>,
        limit: u32,
    ) -> Result<Vec<StoredNotification>, DatabaseError> {
        let rows = run!(
            self,
            fetch_all,
            notifications!(
                "SELECT",
                "FROM notifications n
                WHERE n.user_id = $1
                    AND ($2::uuid IS NULL OR (n.created_at, n.id) < (
                        SELECT created_at, id FROM notifications WHERE id = $2 AND user_id = $1
                    ))
                ORDER BY n.created_at DESC, n.id DESC
                LIMIT $3",
                user_id.as_uuid(),
                before.map(NotificationId::as_uuid),
                i64::from(limit),
            )
        )?;
        rows.into_iter().map(StoredNotification::try_from).collect()
    }

    /// `user_id`'s notification `id`, if it is theirs.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or its payload does not decode.
    pub async fn find(
        &mut self,
        user_id: UserId,
        id: NotificationId,
    ) -> Result<Option<StoredNotification>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            notifications!(
                "SELECT",
                "FROM notifications n WHERE n.user_id = $1 AND n.id = $2",
                user_id.as_uuid(),
                id.as_uuid(),
            )
        )?
        .map(StoredNotification::try_from)
        .transpose()
    }

    /// How many of `user_id`'s notifications are unread.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn unread(&mut self, user_id: UserId) -> Result<u64, DatabaseError> {
        Ok(run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "count!: Unsigned"
                FROM notifications
                WHERE user_id = $1 AND read_at IS NULL"#,
                user_id.as_uuid(),
            )
        )?
        .into())
    }

    /// Marks `user_id`'s notification `id` read, keeping when it was first read,
    /// or unread. Returns whether they have it.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn mark(
        &mut self,
        user_id: UserId,
        id: NotificationId,
        read: bool,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "UPDATE notifications
                SET read_at = CASE WHEN $3 THEN coalesce(read_at, now()) END
                WHERE user_id = $1 AND id = $2",
                user_id.as_uuid(),
                id.as_uuid(),
                read,
            )
        )
    }

    /// Whether `user_id` receives each category's email, its default, on, where
    /// they never chose.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn preferences(
        &mut self,
        user_id: UserId,
    ) -> Result<Vec<NotificationPreference>, DatabaseError> {
        let chosen = run!(
            self,
            fetch_all,
            sqlx::query_as!(
                NotificationPreference,
                r#"SELECT category AS "category: EmailCategory", email
                FROM notification_preferences WHERE user_id = $1"#,
                user_id.as_uuid(),
            )
        )?;
        Ok(EmailCategory::ALL
            .into_iter()
            .map(|category| NotificationPreference {
                category,
                email: chosen
                    .iter()
                    .find(|chosen| chosen.category == category)
                    .is_none_or(|chosen| chosen.email),
            })
            .collect())
    }

    /// Sets `user_id`'s `preference`. Returns whether it changed what they
    /// receive. Run it in a transaction holding the account's lock, so a
    /// concurrent change waits and finds it already made.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if a query fails or a row is invalid.
    pub async fn set_preference(
        &mut self,
        user_id: UserId,
        preference: NotificationPreference,
    ) -> Result<bool, DatabaseError> {
        let current = self.preferences(user_id).await?;
        if current.contains(&preference) {
            return Ok(false);
        }
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO notification_preferences (user_id, category, email)
                VALUES ($1, $2, $3)
                ON CONFLICT (user_id, category)
                DO UPDATE SET email = EXCLUDED.email, updated_at = now()",
                user_id.as_uuid(),
                preference.category.as_str(),
                preference.email,
            )
        )?;
        Ok(true)
    }

    /// The account whose notification `id` is, if it exists.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn owner(&mut self, id: NotificationId) -> Result<Option<UserId>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                r#"SELECT user_id AS "user_id: UserId" FROM notifications WHERE id = $1"#,
                id.as_uuid(),
            )
        )
    }

    /// Uses the "sign me out everywhere" link of notification `id`'s email, once:
    /// marks it used and returns its account, unless it was used already or the
    /// notification was written before `issued_after`, when its link expired.
    /// Run it in the transaction that signs the account out, holding the
    /// account's lock, so a failure leaves the link unused.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn use_sign_out_link(
        &mut self,
        id: NotificationId,
        issued_after: DateTime<Utc>,
    ) -> Result<Option<UserId>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                r#"UPDATE notifications SET signed_out_at = now()
                WHERE id = $1 AND signed_out_at IS NULL AND created_at > $2
                RETURNING user_id AS "user_id: UserId""#,
                id.as_uuid(),
                issued_after,
            )
        )
    }

    /// Whether the "sign me out everywhere" link of notification `id`'s email
    /// still works: unused, and the notification written after `issued_after`.
    /// Reads only, for the page that asks before using it.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn sign_out_link_works(
        &mut self,
        id: NotificationId,
        issued_after: DateTime<Utc>,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                    SELECT FROM notifications
                    WHERE id = $1 AND signed_out_at IS NULL AND created_at > $2
                ) AS "works!""#,
                id.as_uuid(),
                issued_after,
            )
        )
    }

    /// Moves notification `id` back to `created_at`, for tests of what expires.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn backdate(
        &mut self,
        id: NotificationId,
        created_at: DateTime<Utc>,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE notifications SET created_at = $2 WHERE id = $1",
                id.as_uuid(),
                created_at,
            )
        )?;
        Ok(())
    }

    /// Marks every unread notification of `user_id`'s read.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn mark_all_read(&mut self, user_id: UserId) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE notifications SET read_at = now()
                WHERE user_id = $1 AND read_at IS NULL",
                user_id.as_uuid(),
            )
        )?;
        Ok(())
    }
}

#[cfg(test)]
mod tests;
