//! The outbound delivery queue: messages for other systems, created in the
//! transaction of the event that causes them and sent later by workers.
//!
//! Delivery is at least once. A worker claims a delivery with a lease, sends it
//! outside any transaction, then records the outcome only if it still holds the
//! lease. See `docs/dev/architecture/delivery-queue.md`.

use super::{DeliveryRepository, RepositoryExecutor, Unsigned};
use crate::{DatabaseError, DatabaseTransaction, repositories::notifications::Notified};
use chrono::{DateTime, Utc};
use serde::{Serialize, de::DeserializeOwned};
use serde_json::Value;
pub use sourceorigin_common::admin::{DeliveryStatus, DeliverySummary};
use sourceorigin_common::{
    ClientId, DeliveryId, EventId, Handle, UserId,
    admin::{DeliveryKind, NotificationKind},
    events::DomainEvent,
};
use std::time::Duration;
use uuid::Uuid;

/// What a claimed delivery that does not decode into its channel's types records
/// as its error, while it waits for a release that can decode it and once it fails.
const UNDECODABLE: &str = "stored recipient or payload does not decode";
/// How long a worker that cannot decode a delivery leaves it before it is due
/// again, for a worker of either release to claim.
const UNDECODABLE_DELAY: Duration = Duration::from_secs(30);

/// A kind of outbound message, such as back-channel logout tokens: its stored
/// name, the facts it copies about each recipient, and the deliveries an event
/// causes. Auth-service implements how to send each one.
pub trait Channel: Sized + Send + Sync + 'static {
    /// Stored in `deliveries.channel`. Never rename a released channel.
    const NAME: &'static str;
    /// Facts about the recipient copied at creation, such as `client_id`, `sub` and
    /// `sid`, so a send never reads rows that may have changed since. The `email`
    /// channel's verification links are the exception: they must see later changes.
    type Recipient: Serialize + DeserializeOwned + Send + Sync;
    /// The message. Never a plaintext secret: payloads are stored as they are.
    type Payload: Serialize + DeserializeOwned + Send + Sync;

    /// The deliveries `event`, concerning `subject`, causes, with the
    /// notifications it just wrote, `notified`. Runs inside the event's
    /// transaction, which sees the rows as the change left them, or as they were
    /// for an event recorded before its change, such as `EmailRemoved`. A
    /// committed event has all its deliveries and a rolled-back one has none.
    fn deliveries(
        event: &DomainEvent,
        subject: Option<UserId>,
        notified: &[Notified],
        tx: &mut DatabaseTransaction<'_>,
    ) -> impl Future<Output = Result<Vec<NewDelivery<Self>>, DatabaseError>> + Send;
}

/// The channels [`DatabaseTransaction::record`] fans out to, as a nested list:
/// `()`, `(A, ())`, `(A, (B, ()))`. A list rather than a slice, so each channel's
/// types stay known at compile time.
pub(crate) trait Channels {
    /// Creates every listed channel's deliveries for the event `event_id`.
    fn fan_out(
        tx: &mut DatabaseTransaction<'_>,
        event_id: EventId,
        subject: Option<UserId>,
        event: &DomainEvent,
        notified: &[Notified],
    ) -> impl Future<Output = Result<(), DatabaseError>> + Send;
}

/// Every channel `record` fans out to. Add a channel here once it is implemented.
pub(crate) type Registered = (
    BackchannelLogout,
    (Email, (Announcement, (Invitation, (Scim, ())))),
);

impl Channels for () {
    /// The end of the list.
    fn fan_out(
        _: &mut DatabaseTransaction<'_>,
        _: EventId,
        _: Option<UserId>,
        _: &DomainEvent,
        _: &[Notified],
    ) -> impl Future<Output = Result<(), DatabaseError>> + Send {
        std::future::ready(Ok(()))
    }
}

impl<C: Channel, Rest: Channels> Channels for (C, Rest) {
    /// Inserts `C`'s deliveries, then the rest's.
    async fn fan_out(
        tx: &mut DatabaseTransaction<'_>,
        event_id: EventId,
        subject: Option<UserId>,
        event: &DomainEvent,
        notified: &[Notified],
    ) -> Result<(), DatabaseError> {
        for delivery in C::deliveries(event, subject, notified, tx).await? {
            tx.deliveries().insert(Some(event_id), delivery).await?;
        }
        Rest::fan_out(tx, event_id, subject, event, notified).await
    }
}

/// A delivery to create, with everything its sends need copied into it.
pub struct NewDelivery<C: Channel> {
    /// Where it goes: an endpoint URL or an address.
    pub destination: String,
    /// Facts about the recipient.
    pub recipient: C::Recipient,
    /// The message.
    pub payload: C::Payload,
}

/// A delivery a worker has claimed. Only it can record the attempt's outcome, and
/// only while no other worker has claimed the delivery since.
pub struct Delivery<C: Channel> {
    /// Its identity on every attempt: receivers deduplicate on it as a `jti` or
    /// `Message-ID`.
    pub id: DeliveryId,
    /// The event that caused it, if any.
    pub event_id: Option<EventId>,
    /// Where it goes.
    pub destination: String,
    /// Facts about the recipient, copied at creation.
    pub recipient: C::Recipient,
    /// The message.
    pub payload: C::Payload,
    /// Attempts so far, this one included.
    pub attempts: u64,
    /// When it stops being attempted: the claim's maximum age after it was
    /// created, or after an operator last retried it.
    pub expires_at: DateTime<Utc>,
    /// Proves this claim when the outcome is recorded.
    claim_token: Uuid,
}

/// A claimed delivery as stored, before its JSON decodes into the channel's types.
struct ClaimedRow {
    /// Delivery identifier.
    id: DeliveryId,
    /// The causing event.
    event_id: Option<EventId>,
    /// Where it goes.
    destination: String,
    /// The channel's recipient JSON.
    recipient: Value,
    /// The channel's payload JSON.
    payload: Value,
    /// Attempts so far, this one included.
    attempts: Unsigned,
    /// When it stops being attempted.
    expires_at: DateTime<Utc>,
}

/// How an attempt ended, as [`DeliveryRepository::finish`] records it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DeliveryOutcome {
    /// The receiver accepted it.
    Succeeded,
    /// It is attempted again at `at`.
    Retry {
        /// When the next attempt is due.
        at: DateTime<Utc>,
        /// What went wrong: a status code or an error kind, never a response body.
        error: String,
    },
    /// It is not attempted again unless an operator retries it.
    Failed {
        /// What went wrong: a status code or an error kind, never a response body.
        error: String,
    },
}

impl DeliveryOutcome {
    /// The status, next attempt and error that the outcome stores.
    fn columns(&self) -> (DeliveryStatus, Option<DateTime<Utc>>, Option<&str>) {
        match self {
            Self::Succeeded => (DeliveryStatus::Succeeded, None, None),
            Self::Retry { at, error } => (DeliveryStatus::Pending, Some(*at), Some(error)),
            Self::Failed { error } => (DeliveryStatus::Failed, None, Some(error)),
        }
    }
}

/// A channel's pending deliveries, as [`DeliveryRepository::backlog`] counts them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DeliveryBacklog {
    /// Deliveries waiting for an attempt, or being attempted.
    pub pending: u64,
    /// When the one waiting longest was created, or last retried by an operator;
    /// `None` when none is pending.
    pub oldest: Option<DateTime<Utc>>,
}

impl DeliveryRepository<'_> {
    /// Queues a delivery on channel `C`. Events' deliveries are inserted by
    /// [`DatabaseTransaction::record`]; insert directly only deliveries no event
    /// causes.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the recipient or payload cannot be serialized,
    /// or a query fails.
    pub async fn insert<C: Channel>(
        &mut self,
        event_id: Option<EventId>,
        delivery: NewDelivery<C>,
    ) -> Result<DeliveryId, DatabaseError> {
        let serialization = DatabaseError::operation;
        let recipient = serde_json::to_value(&delivery.recipient).map_err(serialization)?;
        let payload = serde_json::to_value(&delivery.payload).map_err(serialization)?;
        let id = DeliveryId::new();
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO deliveries (
                    id, event_id, channel, destination, recipient, payload, status
                ) VALUES ($1, $2, $3, $4, $5, $6, $7)",
                id.as_uuid(),
                event_id.map(EventId::as_uuid),
                C::NAME,
                delivery.destination,
                recipient,
                payload,
                DeliveryStatus::Pending.as_str(),
            )
        )?;
        Ok(id)
    }

    /// The payloads of the deliveries to `destination`, oldest first: a fixture
    /// for checking what a channel queued.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn payloads(&mut self, destination: &str) -> Result<Vec<Value>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_scalar!(
                "SELECT payload FROM deliveries WHERE destination = $1 ORDER BY created_at, id",
                destination,
            )
        )
    }

    /// Claims the longest-due delivery of channel `C` for `lease`, or returns `None` when none
    /// is due. A delivery stops being attempted `max_age` after it was created, or after an
    /// operator last retried it. Run it outside a transaction, so the claim commits before the
    /// send starts. A delivery that does not decode into `C`'s types, as a newer release's may
    /// not, is released without spending an attempt, due again 30 seconds later.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::InvalidStoredData`] for a delivery that does not decode once past
    /// `max_age`, which is marked failed, or another [`DatabaseError`] if a query fails.
    pub async fn claim<C: Channel>(
        &mut self,
        lease: Duration,
        max_age: Duration,
    ) -> Result<Option<Delivery<C>>, DatabaseError> {
        loop {
            let claim_token = Uuid::now_v7();
            let Some(row) = run!(
                self,
                fetch_optional,
                sqlx::query_as!(
                    ClaimedRow,
                    r#"UPDATE deliveries
                    SET claim_token = $2, leased_until = now() + $3, attempts = attempts + 1
                    WHERE id = (
                        SELECT d.id
                        FROM deliveries d
                        WHERE d.channel = $1
                        AND d.status = 'pending'
                        AND d.next_attempt_at <= now()
                        AND (d.leased_until IS NULL OR d.leased_until < now())
                        ORDER BY d.next_attempt_at
                        LIMIT 1
                        FOR UPDATE SKIP LOCKED
                    )
                    RETURNING
                        id AS "id: DeliveryId", event_id AS "event_id: EventId", destination,
                        recipient, payload, attempts::bigint AS "attempts!: Unsigned",
                        COALESCE(retried_at, created_at) + $4 AS "expires_at!""#,
                    C::NAME,
                    claim_token,
                    lease as _,
                    max_age as _,
                )
            )?
            else {
                return Ok(None);
            };
            let decoded = serde_json::from_value(row.recipient)
                .and_then(|recipient| Ok((recipient, serde_json::from_value(row.payload)?)));
            match decoded {
                Ok((recipient, payload)) => {
                    return Ok(Some(Delivery {
                        id: row.id,
                        event_id: row.event_id,
                        destination: row.destination,
                        recipient,
                        payload,
                        attempts: row.attempts.into(),
                        expires_at: row.expires_at,
                        claim_token,
                    }));
                }
                Err(source) if row.expires_at <= Utc::now() => {
                    let failed = DeliveryOutcome::Failed {
                        error: UNDECODABLE.into(),
                    };
                    self.record_outcome(row.id, claim_token, &failed).await?;
                    return Err(DatabaseError::InvalidStoredData {
                        column: "recipient or payload".into(),
                        source: source.into(),
                    });
                }
                Err(_) => self.leave_undecodable(row.id, claim_token).await?,
            }
        }
    }

    /// Releases the delivery `id`, which `claim_token` holds but does not decode,
    /// for a release that can decode it: refunds the claim's attempt and makes it
    /// due again after [`UNDECODABLE_DELAY`].
    async fn leave_undecodable(
        &mut self,
        id: DeliveryId,
        claim_token: Uuid,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE deliveries
                SET attempts = attempts - 1,
                    next_attempt_at = now() + $3,
                    last_error = $4,
                    claim_token = NULL,
                    leased_until = NULL
                WHERE id = $1 AND claim_token = $2",
                id.as_uuid(),
                claim_token,
                UNDECODABLE_DELAY as _,
                UNDECODABLE,
            )
        )?;
        Ok(())
    }

    /// Records how `delivery`'s attempt ended, unless its lease was lost: another
    /// worker has claimed it since, or an operator cancelled it. A lost lease's
    /// outcome is discarded, so a stale worker never overwrites a newer result.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if the lease was lost, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn finish<C: Channel>(
        &mut self,
        delivery: &Delivery<C>,
        outcome: &DeliveryOutcome,
    ) -> Result<(), DatabaseError> {
        self.record_outcome(delivery.id, delivery.claim_token, outcome)
            .await
    }

    /// Records `outcome` for the delivery `id` if `claim_token` still holds it.
    async fn record_outcome(
        &mut self,
        id: DeliveryId,
        claim_token: Uuid,
        outcome: &DeliveryOutcome,
    ) -> Result<(), DatabaseError> {
        let (status, next_attempt_at, error) = outcome.columns();
        run!(
            self,
            required,
            sqlx::query!(
                "UPDATE deliveries
                SET status = $3,
                    next_attempt_at = COALESCE($4, next_attempt_at),
                    last_error = COALESCE($5, last_error),
                    finished_at = CASE WHEN $3 = 'pending' THEN NULL ELSE now() END,
                    claim_token = NULL,
                    leased_until = NULL
                WHERE id = $1 AND claim_token = $2",
                id.as_uuid(),
                claim_token,
                status.as_str(),
                next_attempt_at,
                error,
            )
        )
    }

    /// Lists up to `limit` deliveries, newest first, optionally only those with
    /// `status` or on `channel`. Each says what it sends and to whom, from its
    /// recipient and payload: the kind of an email and of the notification it
    /// delivers, never the address one copies; the account, with its handle
    /// while it has one; and the app a logout token or a SCIM request tells,
    /// with its name.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn list(
        &mut self,
        status: Option<DeliveryStatus>,
        channel: Option<&str>,
        limit: u32,
    ) -> Result<Vec<DeliverySummary>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                DeliverySummary,
                r#"SELECT
                    d.id AS "id: DeliveryId", d.channel,
                    CASE d.channel
                        WHEN 'email' THEN COALESCE(d.payload ->> 'type', '')
                        ELSE d.channel
                    END AS "kind!: DeliveryKind",
                    CASE d.channel
                        WHEN 'email' THEN d.payload -> 'notification' ->> 'kind'
                    END AS "notification: NotificationKind",
                    account.user_id AS "user_id: UserId", h.handle AS "handle?: Handle",
                    c.id AS "client_id?: ClientId",
                    NULLIF(c.display_name, '') AS client_name,
                    d.destination, d.status AS "status: DeliveryStatus",
                    d.attempts::bigint AS "attempts!: Unsigned",
                    d.next_attempt_at, d.last_error, d.created_at, d.finished_at
                FROM deliveries d
                CROSS JOIN LATERAL (
                    SELECT CASE
                        WHEN d.channel IN ('email', 'announcement') THEN d.recipient #>> '{}'
                        WHEN d.channel IN ('backchannel_logout', 'scim') THEN d.recipient ->> 'sub'
                    END AS id
                ) stored
                CROSS JOIN LATERAL (
                    SELECT CASE
                        WHEN pg_input_is_valid(stored.id, 'uuid') THEN stored.id::uuid
                    END AS user_id
                ) account
                LEFT JOIN handles h ON h.user_id = account.user_id AND h.released_at IS NULL
                LEFT JOIN oidc_clients c
                    ON d.channel IN ('backchannel_logout', 'scim')
                    AND c.id = d.recipient ->> 'client_id'
                WHERE ($1::text IS NULL OR d.status = $1)
                AND ($2::text IS NULL OR d.channel = $2)
                ORDER BY d.created_at DESC, d.id DESC
                LIMIT $3"#,
                status.map(DeliveryStatus::as_str),
                channel,
                i64::from(limit),
            )
        )
    }

    /// How many deliveries of channel `C` are pending, and since when the one
    /// waiting longest has waited. It reads only pending rows, through
    /// `deliveries_due_idx`, so it stays cheap however many finished rows are kept.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn backlog<C: Channel>(&mut self) -> Result<DeliveryBacklog, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_as!(
                DeliveryBacklog,
                r#"SELECT
                    count(*) AS "pending!: Unsigned",
                    min(COALESCE(retried_at, created_at)) AS oldest
                FROM deliveries
                WHERE status = 'pending' AND channel = $1"#,
                C::NAME,
            )
        )
    }

    /// Makes a failed or cancelled delivery due again now, and restarts its
    /// channel's maximum age.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if no failed or cancelled delivery has
    /// this ID, or another [`DatabaseError`] if the query fails.
    pub async fn retry(&mut self, id: DeliveryId) -> Result<(), DatabaseError> {
        run!(
            self,
            required,
            sqlx::query!(
                "UPDATE deliveries
                SET status = 'pending', next_attempt_at = now(), finished_at = NULL,
                    retried_at = now()
                WHERE id = $1 AND status IN ('failed', 'cancelled')",
                id.as_uuid(),
            )
        )
    }

    /// Cancels a pending or failed delivery. An attempt in progress may still
    /// reach the receiver, but its outcome is discarded.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if no pending or failed delivery has
    /// this ID, or another [`DatabaseError`] if the query fails.
    pub async fn cancel(&mut self, id: DeliveryId) -> Result<(), DatabaseError> {
        run!(
            self,
            required,
            sqlx::query!(
                "UPDATE deliveries
                SET status = 'cancelled', finished_at = now(), claim_token = NULL
                WHERE id = $1 AND status IN ('pending', 'failed')",
                id.as_uuid(),
            )
        )
    }
}

/// Announcements' emails.
mod announcement;
pub use announcement::{Announcement, AnnouncementEmail};
/// Back-channel logout tokens.
mod backchannel;
pub use backchannel::{BackchannelLogout, LogoutRecipient};
/// Messages to account holders.
mod email;
pub use email::{Email, EmailMessage, PendingAddress, PendingRecovery};
/// Invitations' emails, to addresses of no account.
mod invitation;
pub use invitation::Invitation;
/// SCIM requests bringing apps' users up to date.
mod scim;
pub use scim::{Scim, ScimRecipient};
/// Database tests for fan-out, claims and leases.
#[cfg(test)]
mod tests;
