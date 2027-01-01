//! Storage for typed domain events, and the personal data kept apart from them.
//!
//! An event row holds only non-identifying content, so it can be kept and hashed
//! into the audit chain (see `repositories/audit`). Personal data, the client IP,
//! user agent family, an administrator's reason and every [`Personal`] payload
//! value, lives in a separate row that retention and account purges delete; reads
//! then return [`Personal::Erased`] in its place.

use super::{EventRepository, KindProbe, RepositoryExecutor, Unsigned};
use crate::{DatabaseError, telemetry::Committed};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use sourceorigin_common::{
    ClientId, EventId, Personal, SessionId, TraceId, UserId,
    events::{Actor, Browser, DomainEvent, EventContext, Platform, RequestOrigin, UserAgentFamily},
};
use sourceorigin_telemetry::Telemetry;
use sqlx::types::{Json, Uuid};
use std::net::IpAddr;

/// Key under which a [`Personal`] value serializes; matches its serde rename.
const PERSONAL_KEY: &str = "$personal";
/// What a [`Personal`] value leaves in the stored payload; matches the serde
/// rename of [`Personal::Erased`].
const ERASED: &str = "$erased";

/// An event's place in the order events are sealed in, `(txid, sequence)`: the
/// safe order of `in_safe_order!`, in which no event can later appear before one
/// already read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct EventCursor {
    /// The writing transaction's ID.
    pub(crate) txid: i64,
    /// The event's position in insertion order.
    pub(crate) sequence: i64,
}

/// Which events [`EventRepository::list`] returns. The default matches every event.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EventFilter {
    /// Only events concerning this account.
    pub subject: Option<UserId>,
    /// Only events of this kind, the serde tag of a [`DomainEvent`] variant, e.g.
    /// `session_revoked`.
    pub kind: Option<String>,
    /// No events of this kind, e.g. `account_viewed`.
    pub except_kind: Option<String>,
    /// Only events recorded before this one, to page through older events. With a
    /// `subject`, the cursor must be one of that account's events.
    pub before: Option<EventId>,
    /// Only this event.
    pub id: Option<EventId>,
    /// How many matching events to skip, newest first: the dashboard pages by
    /// number, while readers that follow the stream page by `before`.
    pub offset: u32,
}

/// A recorded event with its personal data merged back in.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredEvent {
    /// Event identifier.
    pub id: EventId,
    /// When it was recorded.
    pub occurred_at: DateTime<Utc>,
    /// Who caused it.
    pub actor: RecordedActor,
    /// The account it concerns, if any. The account may no longer exist.
    pub subject: Option<UserId>,
    /// The trace of the request or job that recorded it, to find in telemetry.
    pub trace_id: Option<TraceId>,
    /// What happened.
    pub event: RecordedEvent,
    /// Where the request came from, until its personal data is deleted.
    pub origin: Personal<RequestOrigin>,
    /// Why an administrator or operator made the change, as they wrote it; `None`
    /// when none was given, or once its personal data is deleted.
    pub reason: Option<String>,
}

impl StoredEvent {
    /// The client it concerns, or else the one that caused it, if this release
    /// knows its event and actor.
    #[must_use]
    pub fn client_id(&self) -> Option<&ClientId> {
        (self.event.known())
            .and_then(DomainEvent::client_id)
            .or(self.actor.known().and_then(Actor::client_id))
    }
}

/// What a stored event says happened. A deploy keeps the previous release serving
/// while the next one starts, and a rollback runs it again, so a release reads
/// events newer releases wrote: kinds it does not know, or a known kind in a newer
/// payload version. Those read as [`Self::Unknown`] instead of failing, and each
/// reader decides what to do with them. Only reads produce one: `record` takes a
/// [`DomainEvent`], so this release never writes an unknown event.
///
/// Serializes as stored: `{"kind": …, "data": …}`, with the `version` of unknown events.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum RecordedEvent {
    /// An event this release knows.
    Known(DomainEvent),
    /// An event a newer release wrote.
    Unknown {
        /// The serde tag of its [`DomainEvent`] variant in that release.
        kind: String,
        /// Its payload version.
        version: i16,
        /// Its data, with personal values merged back as for a known event.
        data: Value,
    },
}

impl RecordedEvent {
    /// The event, if this release knows it.
    #[must_use]
    pub const fn known(&self) -> Option<&DomainEvent> {
        match self {
            Self::Known(event) => Some(event),
            Self::Unknown { .. } => None,
        }
    }
}

/// Who a stored event says caused it. Like [`RecordedEvent`], a release reads
/// actors newer releases recorded: a type it does not know, or a known type
/// naming a value it does not know, such as a new [`JobName`] of an
/// [`Actor::System`]. Those read as [`Self::Unknown`] instead of failing, and each
/// reader decides what to do with them. An alert update's author reads by the
/// same rule. Only reads produce one: `record` takes an [`EventContext`], whose
/// actor is an [`Actor`], and an alert update's author is one too.
///
/// Serializes as stored.
///
/// [`JobName`]: sourceorigin_common::events::JobName
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(untagged)]
pub enum RecordedActor {
    /// An actor this release knows.
    Known(Actor),
    /// An actor a newer release recorded, as stored.
    Unknown(Value),
}

impl RecordedActor {
    /// The actor, if this release knows it.
    #[must_use]
    pub const fn known(&self) -> Option<&Actor> {
        match self {
            Self::Known(actor) => Some(actor),
            Self::Unknown(_) => None,
        }
    }
}

impl TryFrom<Value> for RecordedActor {
    type Error = serde_json::Error;

    /// Decodes a stored actor, an event's or an alert update's author: one this
    /// release does not know reads as [`Self::Unknown`], and a known one that
    /// does not decode fails.
    fn try_from(stored: Value) -> Result<Self, Self::Error> {
        match KindProbe::known_flat(&stored) {
            Some(actor) => actor.map(Self::Known),
            None => Ok(Self::Unknown(stored)),
        }
    }
}

/// A checked `sqlx::query_as!` returning [`EventRow`]s, whose columns are written
/// only here: every event column, joined with the event's personal data, from
/// `domain_events e` and `event_personal_data p`. `$rest` filters and orders,
/// e.g. `select_events!("WHERE e.kind = $1 LIMIT 1", kind)`.
macro_rules! select_events {
    ($rest:literal $(, $arg:expr)* $(,)?) => {
        sqlx::query_as!(
            EventRow,
            r#"SELECT
                e.id AS "id: EventId", e.occurred_at, e.kind, e.version, e.payload,
                e.actor,
                e.subject_user_id AS "subject_user_id: UserId",
                e.trace_id AS "trace_id: TraceId",
                p.event_id IS NOT NULL AS "personal!", p.client_ip AS "client_ip?: IpAddr",
                p.user_agent_family AS "browser?: Browser",
                p.platform AS "platform?: Platform",
                p.details AS "details?", p.reason AS "reason?"
            FROM domain_events e
            LEFT JOIN event_personal_data p ON p.event_id = e.id
            "# + $rest
            $(, $arg)*
        )
    };
}

/// An event joined with its personal data, as [`select_events!`] reads it.
struct EventRow {
    /// Event identifier.
    id: EventId,
    /// When it was recorded.
    occurred_at: DateTime<Utc>,
    /// The serde tag of the [`DomainEvent`] variant.
    kind: String,
    /// The payload version it was written in.
    version: i16,
    /// The variant's data, with `"$erased"` where personal values were.
    payload: Value,
    /// Who caused it, as [`RecordedActor`] decodes it.
    actor: Value,
    /// The account it concerns.
    subject_user_id: Option<UserId>,
    /// The trace that recorded it.
    trace_id: Option<TraceId>,
    /// Whether the personal data row still exists.
    personal: bool,
    /// The client's IP address.
    client_ip: Option<IpAddr>,
    /// The client's browser, stored in `user_agent_family`.
    browser: Option<Browser>,
    /// The client's platform; `None` in rows written before it was recorded.
    platform: Option<Platform>,
    /// Personal payload values by JSON pointer.
    details: Option<Value>,
    /// Why an administrator or operator acted.
    reason: Option<String>,
}

impl TryFrom<EventRow> for StoredEvent {
    type Error = DatabaseError;

    /// Restores the event's personal values, if they are still stored, and decodes
    /// it. A kind or version this release does not know reads as
    /// [`RecordedEvent::Unknown`], and an actor as [`RecordedActor::Unknown`]; a
    /// known one that does not decode fails.
    fn try_from(row: EventRow) -> Result<Self, DatabaseError> {
        let invalid = |column: &str, source: serde_json::Error| DatabaseError::InvalidStoredData {
            column: column.into(),
            source: source.into(),
        };
        let mut payload = row.payload;
        let origin = if row.personal {
            serde_json::from_value::<PersonalDetails>(row.details.unwrap_or_default())
                .map_err(|source| invalid("details", source))?
                .restore(&mut payload);
            Personal::Value(RequestOrigin {
                client_ip: row.client_ip,
                user_agent_family: row.browser.map(|browser| UserAgentFamily {
                    browser,
                    platform: row.platform.unwrap_or(Platform::Other),
                }),
            })
        } else {
            Personal::Erased
        };
        let tagged = Value::Object(Map::from_iter([
            ("kind".to_owned(), Value::String(row.kind.clone())),
            ("data".to_owned(), payload.clone()),
        ]));
        let event = match KindProbe::versioned(tagged, row.version, DomainEvent::version)
            .map_err(|source| invalid("payload", source))?
        {
            Some(event) => RecordedEvent::Known(event),
            None => RecordedEvent::Unknown {
                kind: row.kind,
                version: row.version,
                data: payload,
            },
        };
        let actor =
            RecordedActor::try_from(row.actor).map_err(|source| invalid("actor", source))?;
        Ok(Self {
            id: row.id,
            occurred_at: row.occurred_at,
            actor,
            subject: row.subject_user_id,
            trace_id: row.trace_id,
            event,
            origin,
            reason: row.reason,
        })
    }
}

/// A serialized [`DomainEvent`], split into its kind and data.
#[derive(Deserialize)]
struct TaggedEvent {
    /// The variant's serde tag.
    kind: String,
    /// The variant's data.
    data: Value,
}

/// Which verifications of the audit chain
/// [`EventRepository::newest_audit_verification`] reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verifications {
    /// Every one.
    Any,
    /// Those made with the environment's own keys, not keys given with `--key`,
    /// which say nothing of its checkpoints.
    OwnKeys,
}

/// The [`Personal`] values of one payload, keyed by their JSON pointer, as stored
/// in `event_personal_data.details`.
#[derive(Default, Serialize, Deserialize)]
struct PersonalDetails(Map<String, Value>);

impl PersonalDetails {
    /// Moves every `{"$personal": value}` out of `payload`, leaving `"$erased"`.
    fn extract(payload: &mut Value) -> Self {
        let mut details = Self::default();
        details.walk(payload, String::new());
        details
    }

    /// Extracts the personal values under `value`, found at `pointer`.
    fn walk(&mut self, value: &mut Value, pointer: String) {
        match value {
            Value::Object(object) if object.len() == 1 && object.contains_key(PERSONAL_KEY) => {
                let personal = object.remove(PERSONAL_KEY).unwrap_or_default();
                self.0.insert(pointer, personal);
                *value = Value::String(ERASED.to_owned());
            }
            Value::Object(object) => {
                for (key, child) in object {
                    let key = key.replace('~', "~0").replace('/', "~1");
                    self.walk(child, format!("{pointer}/{key}"));
                }
            }
            Value::Array(items) => {
                for (index, child) in items.iter_mut().enumerate() {
                    self.walk(child, format!("{pointer}/{index}"));
                }
            }
            Value::Null | Value::Bool(_) | Value::Number(_) | Value::String(_) => {}
        }
    }

    /// Puts each stored value back where [`Self::extract`] found it. Only an
    /// `"$erased"` slot is filled, so stored personal data can never replace a
    /// value of the payload, which the audit chain covers.
    fn restore(self, payload: &mut Value) {
        for (pointer, personal) in self.0 {
            if let Some(slot) = payload
                .pointer_mut(&pointer)
                .filter(|slot| slot.as_str() == Some(ERASED))
            {
                *slot = Value::Object(Map::from_iter([(PERSONAL_KEY.to_owned(), personal)]));
            }
        }
    }
}

/// The rows of events to insert, one vector per column.
#[derive(Default)]
struct EventRows {
    /// Their IDs.
    ids: Vec<Uuid>,
    /// Their kinds.
    kinds: Vec<String>,
    /// Their payloads' versions.
    versions: Vec<i16>,
    /// Their payloads, without personal values.
    payloads: Vec<Value>,
    /// The accounts they concern.
    subjects: Vec<Option<Uuid>>,
    /// The clients they, or their actor, name.
    clients: Vec<Option<String>>,
    /// The sessions they, or their actor, name.
    sessions: Vec<Option<Uuid>>,
    /// Their payloads' personal values.
    details: Vec<Json<PersonalDetails>>,
}

impl EventRows {
    /// Adds the row of `recorded`, caused by `actor`.
    fn push(&mut self, actor: &Actor, recorded: &Committed) -> Result<(), DatabaseError> {
        let Committed {
            id, subject, event, ..
        } = recorded;
        let serialization = DatabaseError::operation;
        let TaggedEvent { kind, mut data } =
            serde_json::from_value(serde_json::to_value(event).map_err(serialization)?)
                .map_err(serialization)?;
        self.details.push(Json(PersonalDetails::extract(&mut data)));
        self.ids.push(id.as_uuid());
        self.kinds.push(kind);
        self.versions.push(event.version());
        self.payloads.push(data);
        self.subjects.push(subject.map(UserId::as_uuid));
        self.clients
            .push((event.client_id().or(actor.client_id())).map(ClientId::to_string));
        self.sessions
            .push((event.session_id().or(actor.session_id())).map(SessionId::as_uuid));
        Ok(())
    }
}

impl EventRepository<'_> {
    /// Writes `events`, caused as `context` says, in their order, and their personal
    /// data. Only [`DatabaseTransaction`](crate::DatabaseTransaction) calls it, so
    /// both rows always commit or roll back with the change they describe. The
    /// events keep the current trace ID, which links them to the request's telemetry.
    pub(crate) async fn insert(
        &mut self,
        context: &EventContext,
        events: &[Committed],
    ) -> Result<(), DatabaseError> {
        let mut rows = EventRows::default();
        for event in events {
            rows.push(&context.actor, event)?;
        }
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO domain_events (
                    id, kind, version, payload, actor, subject_user_id, client_id, session_id,
                    trace_id
                )
                SELECT id, kind, version, payload, $8, subject, client, session, $9
                FROM unnest(
                    $1::uuid[], $2::text[], $3::smallint[], $4::jsonb[], $5::uuid[], $6::text[],
                    $7::uuid[]
                ) WITH ORDINALITY
                    AS e(id, kind, version, payload, subject, client, session, position)
                ORDER BY position",
                &rows.ids,
                &rows.kinds,
                &rows.versions,
                &rows.payloads,
                &rows.subjects as _,
                &rows.clients as _,
                &rows.sessions as _,
                Json(&context.actor) as _,
                Telemetry::current_trace_id().map(String::from),
            )
        )?;
        let reason = context.reason.as_deref();
        self.insert_personal(&rows.ids, &context.origin, &rows.details, reason)
            .await
    }

    /// Writes the personal data of the events `ids`: where their request came from,
    /// each payload's personal values, `details`, and their reason.
    async fn insert_personal(
        &mut self,
        ids: &[Uuid],
        origin: &RequestOrigin,
        details: &[Json<PersonalDetails>],
        reason: Option<&str>,
    ) -> Result<(), DatabaseError> {
        let family = origin.user_agent_family;
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO event_personal_data (
                    event_id, client_ip, user_agent_family, platform, details, reason
                )
                SELECT id, $2, $3, $4, details, $6
                FROM unnest($1::uuid[], $5::jsonb[]) AS e(id, details)",
                ids,
                origin.client_ip as _,
                family.map(|family| family.browser.as_str()),
                family.map(|family| family.platform.as_str()),
                details as _,
                reason,
            )
        )?;
        Ok(())
    }

    /// Counts the events matching `filter`, whatever its `before` and `offset`:
    /// how many a numbered page is of.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn count(&mut self, filter: &EventFilter) -> Result<u64, DatabaseError> {
        Ok(run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "count!: Unsigned"
                FROM domain_events
                WHERE ($1::uuid IS NULL OR subject_user_id = $1)
                AND ($2::text IS NULL OR kind = $2)
                AND ($3::text IS NULL OR kind <> $3)
                AND ($4::uuid IS NULL OR id = $4)"#,
                filter.subject.map(UserId::as_uuid),
                filter.kind.as_deref(),
                filter.except_kind.as_deref(),
                filter.id.map(EventId::as_uuid),
            )
        )?
        .into())
    }

    /// Lists up to `limit` events matching `filter`, newest first, after its
    /// `offset`. A `before` event that does not exist, or concerns another account
    /// than `subject`, matches nothing.
    ///
    /// Newest means last in the order events are sealed in, `(txid, sequence)`,
    /// which `audit verify` checks against the chain, so sealed history is listed
    /// in chain order. `sequence` alone is not covered by the chain.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a stored event does not decode.
    pub async fn list(
        &mut self,
        filter: &EventFilter,
        limit: u32,
    ) -> Result<Vec<StoredEvent>, DatabaseError> {
        run!(
            self,
            fetch_all,
            select_events!(
                r#"WHERE ($1::uuid IS NULL OR e.subject_user_id = $1)
                AND ($2::text IS NULL OR e.kind = $2)
                AND (
                    $3::uuid IS NULL
                    OR (e.txid, e.sequence) < (
                        SELECT txid, sequence FROM domain_events
                        WHERE id = $3
                        AND ($1::uuid IS NULL OR subject_user_id = $1)
                    )
                )
                AND ($5::uuid IS NULL OR e.id = $5)
                AND ($7::text IS NULL OR e.kind <> $7)
                ORDER BY e.txid DESC, e.sequence DESC
                LIMIT $4 OFFSET $6"#,
                filter.subject.map(UserId::as_uuid),
                filter.kind.as_deref(),
                filter.before.map(EventId::as_uuid),
                i64::from(limit),
                filter.id.map(EventId::as_uuid),
                i64::from(filter.offset),
                filter.except_kind.as_deref(),
            )
        )?
        .into_iter()
        .map(StoredEvent::try_from)
        .collect()
    }

    /// The newest `audit_chain_verified` event of those `counted`, by when it was
    /// recorded. The kind is written into the query, not bound, so every plan
    /// reads the `(kind, occurred_at)` index: one entry, however many events
    /// there are, or as many as the newest verifications that were left out.
    /// After the clock steps back, an older verification can read as the newest
    /// until the next one is recorded.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the stored event does not decode.
    pub async fn newest_audit_verification(
        &mut self,
        counted: Verifications,
    ) -> Result<Option<StoredEvent>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            select_events!(
                r#"WHERE e.kind = 'audit_chain_verified'
                AND ($1 OR e.payload ->> 'keys' IS DISTINCT FROM 'given')
                ORDER BY e.occurred_at DESC
                LIMIT 1"#,
                counted == Verifications::Any,
            )
        )?
        .map(StoredEvent::try_from)
        .transpose()
    }

    /// Counts the events of any of `kinds`, the serde tags of [`DomainEvent`]
    /// variants, recorded since `since`: every account's, or only those
    /// concerning `subject`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn count_since(
        &mut self,
        subject: Option<UserId>,
        kinds: &[String],
        since: DateTime<Utc>,
    ) -> Result<u64, DatabaseError> {
        Ok(run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "count!: Unsigned"
                FROM domain_events
                WHERE occurred_at >= $1
                AND kind = ANY($2)
                AND ($3::uuid IS NULL OR subject_user_id = $3)"#,
                since,
                kinds,
                subject.map(UserId::as_uuid),
            )
        )?
        .into())
    }

    /// Whether `actor` caused an event of `kind`, a [`DomainEvent`] variant's serde
    /// tag, concerning `subject` since `since`: how a view is recorded once an hour.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn caused_since(
        &mut self,
        actor: &Actor,
        subject: UserId,
        kind: &str,
        since: DateTime<Utc>,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                    SELECT 1 FROM domain_events
                    WHERE kind = $1 AND occurred_at >= $2 AND subject_user_id = $3
                    AND actor = $4
                ) AS "caused!""#,
                kind,
                since,
                subject.as_uuid(),
                Json(actor) as _,
            )
        )
    }

    /// Lists the events concerning an account, newest first, for tests of what an
    /// operation recorded.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a stored event does not decode.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn history_for_user(
        &mut self,
        user_id: UserId,
        limit: u32,
    ) -> Result<Vec<StoredEvent>, DatabaseError> {
        let filter = EventFilter {
            subject: Some(user_id),
            ..EventFilter::default()
        };
        self.list(&filter, limit).await
    }

    /// Lists the events concerning a client, newest first, for tests of client changes.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a stored event does not decode.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn history_for_client(
        &mut self,
        client_id: &ClientId,
        limit: u32,
    ) -> Result<Vec<StoredEvent>, DatabaseError> {
        run!(
            self,
            fetch_all,
            select_events!(
                r#"WHERE e.client_id = $1
                ORDER BY e.txid DESC, e.sequence DESC
                LIMIT $2"#,
                client_id.as_str(),
                i64::from(limit),
            )
        )?
        .into_iter()
        .map(StoredEvent::try_from)
        .collect()
    }

    /// Writes an event about `subject` as another release would, with any `kind`,
    /// `version`, `payload` and `actor`, for tests of what this release reads
    /// back. It keeps `origin` as its personal data, or none without one; personal
    /// data is only recorded with its event, so pass `origin` in a transaction.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn insert_written_elsewhere(
        &mut self,
        subject: UserId,
        kind: &str,
        version: i16,
        payload: &Value,
        actor: &Value,
        origin: Option<&RequestOrigin>,
    ) -> Result<EventId, DatabaseError> {
        let id = EventId::new();
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO domain_events (id, kind, version, payload, actor, subject_user_id)
                VALUES ($1, $2, $3, $4, $5, $6)",
                id.as_uuid(),
                kind,
                version,
                payload,
                actor,
                subject.as_uuid(),
            )
        )?;
        if let Some(origin) = origin {
            let details = [Json(PersonalDetails::default())];
            self.insert_personal(&[id.as_uuid()], origin, &details, None)
                .await?;
        }
        Ok(id)
    }
}

/// Database tests for recording and personal data.
#[cfg(test)]
mod tests;
