//! The event log, the audit chain that signs it, and the outbound deliveries
//! events cause.

use super::AdminService;
use crate::{
    AuditKeys,
    admin::{AdminError, Operator, Reason},
    audit::{AuditChain, AuditPage, AuditVerification},
};
use sourceorigin_common::{
    AccountRef, ApiRef, ClientId, ClientRef, DeliveryId, Handle, Personal, ResourceId, UserId,
    admin::{DeliveryChannel, Event, EventPage, EventSearch, Paging},
    events::{AccountEvent, Actor, AuditEvent, DeliveryEvent, DomainEvent, RequestOrigin},
};
use sourceorigin_database::{Database, DeliveryStatus, DeliverySummary, EventFilter, StoredEvent};
use std::collections::HashMap;

/// Events per page.
const EVENT_PAGE_SIZE: u16 = 50;

impl AdminService {
    /// Returns the page of the events matching `search`, newest first. Views of
    /// accounts are left out unless the search asks for them, names their kind,
    /// or names one event by its ID.
    pub(crate) async fn events(
        &self,
        operator: &Operator,
        search: EventSearch,
    ) -> Result<EventPage, AdminError> {
        let database = self.database.read(operator).await?;
        let viewed = DomainEvent::Account(AccountEvent::Viewed {}).kind();
        let views = search.views || search.kind.is_some() || search.id.is_some();
        let mut filter = EventFilter {
            id: search.id,
            subject: search.user,
            except_kind: (!views).then(|| viewed.to_owned()),
            kind: search.kind.map(|kind| kind.as_str().to_owned()),
            ..EventFilter::default()
        };
        let mut events = database.events();
        let total = events.count(&filter).await?;
        let paging = Paging::new(search.page, total, u32::from(EVENT_PAGE_SIZE));
        filter.offset = u32::try_from(paging.offset()).unwrap_or(u32::MAX);
        let stored = events.list(&filter, u32::from(EVENT_PAGE_SIZE)).await?;
        let names = Names::of(database, &stored).await?;
        let events = stored
            .into_iter()
            .map(|stored| names.event(stored))
            .collect::<Result<_, _>>()?;
        Ok(EventPage { events, paging })
    }

    /// Recomputes the audit chain and checks every checkpoint against `keys`, and
    /// records what it found, which the dashboard's audit page shows. A broken
    /// chain is a result, naming where it breaks.
    pub(crate) async fn verify_audit_chain(
        &self,
        operator: &Operator,
        keys: &AuditKeys,
    ) -> Result<AuditVerification, AdminError> {
        let database = self.database.read(operator).await?;
        let verification = AuditChain::new(database.clone()).verify(keys).await?;
        let mut tx = database.begin().await?;
        operator.hold_rights(&mut tx).await?;
        AuditChain::record(tx, &operator.reading(), &verification).await?;
        Ok(verification)
    }

    /// The chain as stored, the newest verification [`Self::verify_audit_chain`]
    /// recorded, and `page` of the checkpoints after the anchor, newest first, or
    /// the first page without one, with whether the chain may be pruned through
    /// each, by the rules [`Self::prune_audit_chain`] applies to that
    /// verification. Verifies nothing.
    pub(crate) async fn audit_page(
        &self,
        operator: &Operator,
        page: Option<u32>,
    ) -> Result<AuditPage, AdminError> {
        let database = self.database.read(operator).await?;
        Ok(AuditChain::new(database.clone()).page(page).await?)
    }

    /// Deletes every event through the checkpoint at `through`, which becomes the
    /// anchor the remaining chain extends, once the chain verifies against `keys`
    /// through it, and returns how many events it deleted. Checkpoints are kept, so
    /// the pruned history stays signed. Auth's own role may not delete events, so
    /// this needs a connection as the schema owner.
    pub(crate) async fn prune_audit_chain(
        &self,
        operator: &Operator,
        keys: &AuditKeys,
        through: u64,
        reason: Reason,
    ) -> Result<u64, AdminError> {
        let database = self.database.read(operator).await?;
        AuditChain::new(database.clone())
            .check_prunable(keys, through)
            .await?;
        let mut tx = self.database.begin().await?;
        let deleted = tx.prune_audit_chain(through).await?;
        let pruned = DomainEvent::Audit(AuditEvent::HistoryPruned { through, deleted });
        Self::finish(tx, operator, &reason, None, vec![pruned]).await?;
        Ok(deleted)
    }

    /// Lists outbound deliveries, newest first, with `status` and on `channel` when
    /// given, at most `limit`.
    pub(crate) async fn list_deliveries(
        &self,
        operator: &Operator,
        status: Option<DeliveryStatus>,
        channel: Option<DeliveryChannel>,
        limit: u32,
    ) -> Result<Vec<DeliverySummary>, AdminError> {
        let database = self.database.read(operator).await?;
        Ok(database
            .deliveries()
            .list(status, channel.map(DeliveryChannel::as_str), limit)
            .await?)
    }

    /// Attempts a failed or cancelled delivery again now, for `reason`.
    pub(crate) async fn retry_delivery(
        &self,
        operator: &Operator,
        id: DeliveryId,
        reason: Reason,
    ) -> Result<(), AdminError> {
        let mut tx = self.database.begin().await?;
        tx.deliveries()
            .retry(id)
            .await
            .map_err(AdminError::delivery(id, "failed or cancelled"))?;
        let retried = DomainEvent::Delivery(DeliveryEvent::Retried { delivery_id: id });
        Self::finish(tx, operator, &reason, None, vec![retried]).await
    }

    /// Cancels a pending or failed delivery, for `reason`.
    pub(crate) async fn cancel_delivery(
        &self,
        operator: &Operator,
        id: DeliveryId,
        reason: Reason,
    ) -> Result<(), AdminError> {
        let mut tx = self.database.begin().await?;
        tx.deliveries()
            .cancel(id)
            .await
            .map_err(AdminError::delivery(id, "pending or failed"))?;
        let cancelled = DomainEvent::Delivery(DeliveryEvent::Cancelled { delivery_id: id });
        Self::finish(tx, operator, &reason, None, vec![cancelled]).await
    }
}

/// The current names of the accounts, apps and APIs a page of events mentions.
struct Names {
    /// The handles, by account. An account purged since has none.
    accounts: HashMap<UserId, Handle>,
    /// The apps' names, by client. A deleted client has none.
    clients: HashMap<ClientId, String>,
    /// The APIs' names, by resource. A deleted resource has none.
    apis: HashMap<ResourceId, String>,
}

impl Names {
    /// Those `events` mention, each kind read at once.
    async fn of(database: &Database, events: &[StoredEvent]) -> Result<Self, AdminError> {
        let (mut accounts, mut clients, mut apis) = (Vec::new(), Vec::new(), Vec::new());
        for event in events {
            accounts.extend(event.subject);
            accounts.extend(event.actor.known().and_then(Actor::user_id));
            clients.extend(event.client_id().cloned());
            apis.extend(event.event.known().and_then(DomainEvent::resource_id));
        }
        Ok(Self {
            accounts: database.handles().current_of(&accounts).await?,
            clients: database.oidc().client_names(&clients).await?,
            apis: database.resources().names(&apis).await?,
        })
    }

    /// `stored` as administrators see it, with the names of what it mentions.
    fn event(&self, stored: StoredEvent) -> Result<Event, serde_json::Error> {
        let account = |id: UserId| AccountRef {
            id,
            name: self.accounts.get(&id).cloned(),
        };
        let existing = |id: &UserId| Some(account(*id)).filter(|account| account.name.is_some());
        let (administrator, user) = match stored.actor.known() {
            Some(Actor::Admin { user_id, .. }) => (existing(user_id), None),
            Some(Actor::User { user_id, .. }) => (None, existing(user_id)),
            _ => (None, None),
        };
        let client = stored.client_id().map(|id| ClientRef {
            id: id.clone(),
            name: self.clients.get(id).cloned(),
        });
        let api = stored.event.known().and_then(DomainEvent::resource_id);
        let (origin, erased) = match stored.origin {
            Personal::Value(origin) => (origin, false),
            Personal::Erased => (RequestOrigin::default(), true),
        };
        Ok(Event {
            id: stored.id,
            occurred_at: stored.occurred_at,
            actor: serde_json::to_value(stored.actor)?,
            administrator,
            user,
            subject: stored.subject.map(account),
            client,
            api: api.map(|id| ApiRef {
                id,
                name: self.apis.get(&id).cloned(),
            }),
            trace_id: stored.trace_id,
            event: serde_json::to_value(stored.event)?,
            reason: stored.reason,
            ip: origin.client_ip,
            device: origin.user_agent_family,
            erased,
        })
    }
}
