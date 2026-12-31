//! The one place that changes resources: the APIs access tokens are issued for
//! (RFC 8707), the scopes each defines, and the clients each admits. Each change
//! happens in the caller's transaction, with the event that records it, so the
//! caller can check inside the same transaction that its user still may make it.
//! `AdminService` uses it for the `resource` command and the dashboard,
//! `AccountService` for the resources accounts own ([`owned`]), and a purge to
//! delete those of its account.
//!
//! Nothing is cached: every request reads the access it needs from the database,
//! so a change applies to the next request on every replica.

use crate::clients::PolicyBreach;
use sourceorigin_common::{
    ClientId, InvalidClientId, ResourceId, UserId,
    admin::Resource,
    clients::{
        ClientKind, ClientOwner, DisplayName, InvalidDisplayName, InvalidScopeDescription,
        ReservedDisplayName, ScopeDescription,
    },
    events::{DomainEvent, EventContext, ResourceChange, ResourceEvent},
    protocol::resource::{
        InvalidResourceIdentifier, InvalidResourceScope, ResourceIdentifier, ResourceScope,
    },
    resources::Delegation,
};
use sourceorigin_database::{DatabaseError, DatabaseTransaction};
use thiserror::Error;

/// The resources an account owns: the owner's operations.
mod owned;
pub(crate) use owned::{OwnedResource, OwnedResourceError};

/// Resources an account may manage at once. Deleting one frees its place.
const MAX_OWNED_RESOURCES: u32 = 10;
/// Scopes a resource may define.
const MAX_RESOURCE_SCOPES: usize = 32;

/// Registers, renames and deletes resources, defines their scopes and grants
/// clients access to them, in one transaction, attributing each change to one
/// actor.
pub(crate) struct ResourceRegistry<'a, 't> {
    /// Where the changes and their events are written; the caller commits it.
    tx: &'a mut DatabaseTransaction<'t>,
    /// Who makes the changes, and where their request came from.
    context: EventContext,
}

/// A change to a resource that exists: every one the console, the dashboard and
/// the `resource` command make, so all three go through [`ResourceRegistry::edit`].
#[derive(Clone, Debug)]
pub(crate) enum ResourceEdit {
    /// Give it another name.
    Rename(DisplayName),
    /// Define a scope, or describe it anew.
    PutScope(ResourceScope, ScopeDescription),
    /// Remove a scope, by name.
    RemoveScope(String),
    /// Let a client ask for its tokens, with these scopes of it.
    Grant(ClientId, Vec<ResourceScope>),
    /// End a client's access to it.
    Revoke(ClientId),
    /// Set or clear the confidential client that represents this API.
    Bind(Option<ClientId>),
    /// Include or exclude a scope from exchange.
    Sensitivity(ResourceScope, bool),
    /// Offer or revoke an incoming scope mapping.
    Delegate {
        /// The incoming permission.
        mapping: Delegation,
        /// Whether to remove it.
        revoke: bool,
    },
    /// Accept or decline, as the source API, a mapping another API offers.
    Answer {
        /// The API offering it.
        target: ResourceId,
        /// The scope this API's tokens must carry.
        from_scope: ResourceScope,
        /// The scope offered at the target.
        to_scope: ResourceScope,
        /// Whether to accept it; declining removes it.
        accept: bool,
    },
    /// Delete it for good.
    Delete,
}

/// What a form's field holds that is not what it asks for. Each says what the
/// field takes, for the form to show.
#[derive(Debug, Error)]
pub(crate) enum InvalidResourceInput {
    /// The identifier is not an absolute https URI.
    #[error(transparent)]
    Identifier(#[from] InvalidResourceIdentifier),
    /// The name is blank or too long.
    #[error(transparent)]
    Name(#[from] InvalidDisplayName),
    /// A scope is not one a resource may define.
    #[error(transparent)]
    Scope(#[from] InvalidResourceScope),
    /// A scope's description is blank or too long.
    #[error(transparent)]
    Description(#[from] InvalidScopeDescription),
    /// The client ID is not one.
    #[error(transparent)]
    Client(#[from] InvalidClientId),
}

/// A resource to register: its identifier and the name consent screens show.
pub(crate) struct NewResource {
    /// The identifier, which its tokens carry as their audience.
    pub(crate) identifier: ResourceIdentifier,
    /// The name.
    pub(crate) name: DisplayName,
}

impl NewResource {
    /// The resource a form typed, its fields trimmed.
    ///
    /// # Errors
    /// Fails if the identifier or the name is not one.
    pub(crate) fn typed(identifier: &str, name: &str) -> Result<Self, InvalidResourceInput> {
        Ok(Self {
            identifier: identifier.trim().parse()?,
            name: name.trim().parse()?,
        })
    }
}

/// The edits a form typed, its fields trimmed: the console's and the dashboard's
/// forms read theirs here.
impl ResourceEdit {
    /// Renaming to `name`.
    ///
    /// # Errors
    /// Fails if the name is blank or too long.
    pub(crate) fn rename(name: &str) -> Result<Self, InvalidResourceInput> {
        Ok(Self::Rename(name.trim().parse()?))
    }

    /// Defining the scope `name`, which `description` describes.
    ///
    /// # Errors
    /// Fails if either is not one.
    pub(crate) fn put_scope(name: &str, description: &str) -> Result<Self, InvalidResourceInput> {
        Ok(Self::PutScope(
            name.trim().parse()?,
            description.trim().parse()?,
        ))
    }

    /// Granting the client `client` the scopes `scopes` lists, separated by
    /// spaces.
    ///
    /// # Errors
    /// Fails if the client ID or a scope is not one.
    pub(crate) fn grant(client: &str, scopes: &str) -> Result<Self, InvalidResourceInput> {
        let scopes = scopes
            .split_whitespace()
            .map(str::parse)
            .collect::<Result<_, _>>()?;
        Ok(Self::Grant(client.trim().parse()?, scopes))
    }

    /// The API's confidential client, or no client for a blank field.
    pub(crate) fn bind(client: &str) -> Result<Self, InvalidResourceInput> {
        let client = client.trim();
        Ok(Self::Bind(
            (!client.is_empty()).then(|| client.parse()).transpose()?,
        ))
    }

    /// The mapping the target owner authorizes or revokes.
    pub(crate) fn delegate(
        source: &str,
        from: &str,
        to: &str,
        revoke: bool,
    ) -> Result<Self, InvalidResourceInput> {
        Ok(Self::Delegate {
            mapping: Delegation {
                source: source.trim().parse()?,
                from_scope: from.trim().parse()?,
                to_scope: to.trim().parse()?,
            },
            revoke,
        })
    }

    /// Accepting or declining the offer of the scope `to` at the API `target`
    /// for tokens carrying `from`.
    ///
    /// # Errors
    /// Fails if a scope is not one.
    pub(crate) fn answer(
        target: ResourceId,
        from: &str,
        to: &str,
        accept: bool,
    ) -> Result<Self, InvalidResourceInput> {
        Ok(Self::Answer {
            target,
            from_scope: from.trim().parse()?,
            to_scope: to.trim().parse()?,
            accept,
        })
    }

    /// Ending the access of the client `client`.
    ///
    /// # Errors
    /// Fails if the client ID is not one.
    pub(crate) fn revoke(client: &str) -> Result<Self, InvalidResourceInput> {
        Ok(Self::Revoke(client.trim().parse()?))
    }
}

/// Why a change to a resource was refused.
#[derive(Debug, Error)]
pub(crate) enum ResourceRegistryError {
    /// Another resource has this identifier.
    #[error("resource {identifier} is already registered")]
    Exists {
        /// The requested identifier.
        identifier: ResourceIdentifier,
        /// The uniqueness violation.
        #[source]
        source: DatabaseError,
    },
    /// No such resource exists.
    #[error("no such resource is registered")]
    Unknown,
    /// An account's resource may not be named after a reserved brand.
    #[error(transparent)]
    ReservedName(#[from] ReservedDisplayName),
    /// An account's resource may not be at a reserved brand's address.
    #[error("addresses whose host contains \"{0}\", or a look-alike, are reserved")]
    ReservedIdentifier(&'static str),
    /// The account already manages [`MAX_OWNED_RESOURCES`] resources.
    #[error("an account may manage at most {MAX_OWNED_RESOURCES} resources")]
    QuotaExceeded,
    /// The resource already defines [`MAX_RESOURCE_SCOPES`] scopes.
    #[error("a resource may define at most {MAX_RESOURCE_SCOPES} scopes")]
    TooManyScopes,
    /// The resource does not define this scope.
    #[error("the resource defines no scope {0}")]
    UnknownScope(String),
    /// No client that could be granted access has this ID.
    #[error("no client has ID {0}")]
    UnknownClient(ClientId),
    /// The client has no access to the resource.
    #[error("client {0} has no access to the resource")]
    NoAccess(ClientId),
    /// The client keeps open registration's limits, which admit no resource.
    #[error(transparent)]
    Policy(#[from] PolicyBreach),
    /// Only a confidential client of the same owner may represent this resource.
    #[error("use a confidential client managed by this API’s owner")]
    InvalidBinding,
    /// No API is registered at the identifier a delegation change names: its
    /// source, or the target the `resource answer` command names.
    #[error("no API is registered at {0}")]
    UnknownApi(ResourceIdentifier),
    /// Delegation requires a different API.
    #[error("choose a different API")]
    SameResource,
    /// The delegation to answer or end does not exist.
    #[error("there is no such delegation")]
    UnknownDelegation,
    /// The database failed.
    #[error("resource database operation failed")]
    Database(#[from] DatabaseError),
}

impl<'a, 't> ResourceRegistry<'a, 't> {
    /// Changes resources in `tx`, recording each change as made in `context`. The
    /// caller locks client deletions before anything else in `tx`: shared, or
    /// exclusively for a purge.
    #[must_use]
    pub(crate) const fn new(tx: &'a mut DatabaseTransaction<'t>, context: EventContext) -> Self {
        Self { tx, context }
    }

    /// Registers the resource `identifier`, named `name`, managed by `owner`, and
    /// returns its ID. An account may manage at most [`MAX_OWNED_RESOURCES`], and
    /// may not name one after a reserved brand, nor place it on such a brand's
    /// host, either of which would read as that brand's own on the consent page.
    ///
    /// # Errors
    /// Fails if the identifier is taken, the name or the identifier's host is
    /// reserved for an account, the
    /// owner's quota is used up, or the database fails.
    pub(crate) async fn create(
        &mut self,
        owner: ClientOwner,
        identifier: &ResourceIdentifier,
        name: &DisplayName,
    ) -> Result<ResourceId, ResourceRegistryError> {
        if let Some(user_id) = owner.user_id() {
            name.ensure_unreserved()?;
            if let Some(brand) = identifier.reserved_brand() {
                return Err(ResourceRegistryError::ReservedIdentifier(brand));
            }
            self.reserve(user_id).await?;
        }
        let id = ResourceId::new();
        self.tx
            .resources()
            .create(id, identifier, name, owner)
            .await
            .map_err(|error| match error {
                DatabaseError::Conflict(_) => ResourceRegistryError::Exists {
                    identifier: identifier.clone(),
                    source: error,
                },
                error => error.into(),
            })?;
        let registered = DomainEvent::Resource(ResourceEvent::Registered { resource_id: id });
        self.tx.record(&self.context, None, registered).await?;
        Ok(id)
    }

    /// Checks that `owner` may register one more resource. Their account stays
    /// locked until the transaction ends, so concurrent registrations count one
    /// another.
    async fn reserve(&mut self, owner: UserId) -> Result<(), ResourceRegistryError> {
        self.tx.users().find_by_id_for_update(owner).await?;
        if self.tx.resources().count_owned(owner).await? >= u64::from(MAX_OWNED_RESOURCES) {
            return Err(ResourceRegistryError::QuotaExceeded);
        }
        Ok(())
    }

    /// Makes `edit` to the resource `id`, and records the event the edit
    /// answers, about no account, as made in this registry's context. An edit
    /// that changes nothing answers none.
    ///
    /// # Errors
    /// Fails as the method making the edit does.
    pub(crate) async fn edit(
        &mut self,
        id: ResourceId,
        edit: ResourceEdit,
    ) -> Result<(), ResourceRegistryError> {
        let event = match edit {
            ResourceEdit::Rename(name) => self.rename(id, &name).await?,
            ResourceEdit::PutScope(name, description) => {
                self.put_scope(id, &name, &description).await?
            }
            ResourceEdit::RemoveScope(name) => Some(self.remove_scope(id, &name).await?),
            ResourceEdit::Grant(client, scopes) => Some(self.grant(&client, id, &scopes).await?),
            ResourceEdit::Revoke(client) => Some(self.revoke(&client, id).await?),
            ResourceEdit::Bind(client) => self.bind(id, client.as_ref()).await?,
            ResourceEdit::Sensitivity(scope, sensitive) => {
                self.locked(id).await?;
                if !self
                    .tx
                    .resources()
                    .sensitivity(id, &scope, sensitive)
                    .await?
                {
                    return Err(ResourceRegistryError::UnknownScope(scope.to_string()));
                }
                Some(DomainEvent::Resource(ResourceEvent::Sensitivity {
                    resource_id: id,
                    scope,
                    sensitive,
                }))
            }
            ResourceEdit::Delegate { mapping, revoke } => {
                self.delegate(id, mapping, revoke).await?
            }
            ResourceEdit::Answer {
                target,
                from_scope,
                to_scope,
                accept,
            } => {
                self.answer(id, target, (&from_scope, &to_scope), accept)
                    .await?
            }
            ResourceEdit::Delete => {
                self.delete(id).await?;
                None
            }
        };
        if let Some(event) = event {
            self.tx.record(&self.context, None, event).await?;
        }
        Ok(())
    }

    /// Sets or clears the API's client. Locks the resource for update and takes
    /// a shared lock on a new client. Rejects a client unless it is confidential
    /// and has the same owner.
    async fn bind(
        &mut self,
        id: ResourceId,
        client: Option<&ClientId>,
    ) -> Result<Option<DomainEvent>, ResourceRegistryError> {
        let resource = self.locked(id).await?;
        if resource.client_id.as_ref() == client {
            return Ok(None);
        }
        if let Some(client) = client {
            let registered = self.tx.oidc().share_client(client).await?;
            if !registered.is_some_and(|c| {
                c.kind == ClientKind::Confidential
                    && c.owner_id == resource.owner_id
                    && c.deleted_at.is_none()
            }) {
                return Err(ResourceRegistryError::InvalidBinding);
            }
        }
        self.tx.resources().bind(id, client).await?;
        Ok(Some(DomainEvent::Resource(ResourceEvent::Binding {
            resource_id: id,
            client_id: client.cloned(),
        })))
    }

    /// Offers or revokes the delegation `mapping` to the target `id`, under both
    /// APIs' locks, and answers the event to record: none when nothing changed.
    /// An offer between two APIs of one owner is accepted at once; any other
    /// waits for the source API's owner ([`Self::answer`]).
    ///
    /// # Errors
    /// Fails if no API is at the source, it is `id` itself, `id` does not exist,
    /// either API lacks its scope, the delegation to revoke does not exist, or
    /// the database fails.
    async fn delegate(
        &mut self,
        id: ResourceId,
        mapping: Delegation,
        revoke: bool,
    ) -> Result<Option<DomainEvent>, ResourceRegistryError> {
        let source = &mapping.source;
        let found = self
            .tx
            .resources()
            .find_by_identifier(source.as_str())
            .await?
            .ok_or_else(|| ResourceRegistryError::UnknownApi(source.clone()))?;
        let (target, source) = self.pair(id, found.id).await?;
        for (resource, name) in [(source.id, &mapping.from_scope), (id, &mapping.to_scope)] {
            if !self
                .tx
                .resources()
                .scopes(resource)
                .await?
                .iter()
                .any(|scope| scope.name == name.as_str())
            {
                return Err(ResourceRegistryError::UnknownScope(name.to_string()));
            }
        }
        let scopes = (&mapping.from_scope, &mapping.to_scope);
        let mut resources = self.tx.resources();
        let changed = if revoke {
            resources.withdraw(source.id, id, scopes).await?
        } else {
            let accepted = source.owner_id == target.owner_id;
            resources.offer(source.id, id, scopes, accepted).await?
        };
        if revoke && !changed {
            return Err(ResourceRegistryError::UnknownDelegation);
        }
        Ok(
            changed.then_some(DomainEvent::Resource(ResourceEvent::Delegation {
                resource_id: id,
                mapping,
                revoked: revoke,
            })),
        )
    }

    /// Accepts or declines, as the source `id`, the delegation of the first of
    /// `scopes` to the second at `target`, under both APIs' locks, and answers the
    /// event to record: none when it was accepted already. Declining removes it,
    /// accepted or not.
    ///
    /// # Errors
    /// Fails if `target` is `id` itself, either API or the offer does not exist,
    /// or the database fails.
    async fn answer(
        &mut self,
        id: ResourceId,
        target: ResourceId,
        scopes: (&ResourceScope, &ResourceScope),
        accept: bool,
    ) -> Result<Option<DomainEvent>, ResourceRegistryError> {
        self.pair(id, target).await?;
        let mut resources = self.tx.resources();
        let source = resources.detail(id).await?;
        let offer = source
            .and_then(|source| Some(source.offered(target, scopes)?.offer.clone()))
            .ok_or(ResourceRegistryError::UnknownDelegation)?;
        let changed = if accept {
            resources.accept(id, target, scopes).await?
        } else {
            resources.withdraw(id, target, scopes).await?
        };
        Ok(
            changed.then_some(DomainEvent::Resource(ResourceEvent::DelegationAnswered {
                resource_id: id,
                offer,
                accepted: accept,
            })),
        )
    }

    /// The resource `id` and the other API of a delegation, `other`, both locked
    /// in ID order.
    ///
    /// # Errors
    /// Fails if `other` is `id` itself, either does not exist, or the database
    /// fails.
    async fn pair(
        &mut self,
        id: ResourceId,
        other: ResourceId,
    ) -> Result<(Resource, Resource), ResourceRegistryError> {
        if other == id {
            return Err(ResourceRegistryError::SameResource);
        }
        if id.as_uuid() < other.as_uuid() {
            let this = self.locked(id).await?;
            Ok((this, self.locked(other).await?))
        } else {
            let other = self.locked(other).await?;
            Ok((self.locked(id).await?, other))
        }
    }

    /// Renames the resource `id`, and answers the event to record: none for a
    /// name it already has.
    ///
    /// # Errors
    /// Fails if the resource does not exist, the name is reserved for the account
    /// that owns it, or the database fails.
    async fn rename(
        &mut self,
        id: ResourceId,
        name: &DisplayName,
    ) -> Result<Option<DomainEvent>, ResourceRegistryError> {
        let resource = self.locked(id).await?;
        if resource.owner_id.is_some() {
            name.ensure_unreserved()?;
        }
        if resource.display_name == name.as_str() {
            return Ok(None);
        }
        self.tx.resources().rename(id, name).await?;
        Ok(Some(DomainEvent::Resource(ResourceEvent::Updated {
            resource_id: id,
            change: Some(ResourceChange::Renamed),
        })))
    }

    /// Deletes the resource `id` for good: no client gets tokens for it any
    /// more, and the refresh grants and consents for it end.
    ///
    /// # Errors
    /// Fails if the resource does not exist or the database fails.
    async fn delete(&mut self, id: ResourceId) -> Result<(), ResourceRegistryError> {
        self.locked(id).await?;
        self.lock_admitted(&[id]).await?;
        self.delete_locked(&[id]).await
    }

    /// Locks the clients that the resources `owner` manages admit, as
    /// [`Self::lock_clients`] does, and returns those resources, for
    /// [`Self::delete_locked`]. The caller locked client deletions, so no other
    /// change to a resource runs.
    ///
    /// # Errors
    /// Fails if the database fails.
    pub(crate) async fn lock_owned(
        &mut self,
        owner: UserId,
    ) -> Result<Vec<ResourceId>, ResourceRegistryError> {
        let resources = self.tx.resources().list(Some(owner)).await?;
        let ids: Vec<ResourceId> = resources.iter().map(|resource| resource.id).collect();
        self.lock_admitted(&ids).await?;
        Ok(ids)
    }

    /// Deletes the resources `ids`, whose admitted clients the caller locked, with
    /// every grant for them, and records each deletion.
    ///
    /// # Errors
    /// Fails if another transaction holds a refresh family for one that the first
    /// lock missed, or the database fails.
    pub(crate) async fn delete_locked(
        &mut self,
        ids: &[ResourceId],
    ) -> Result<(), ResourceRegistryError> {
        self.tx.resources().delete(ids).await?;
        for &resource_id in ids {
            let deleted = DomainEvent::Resource(ResourceEvent::Deleted { resource_id });
            self.tx.record(&self.context, None, deleted).await?;
        }
        Ok(())
    }

    /// Defines the scope `name` of the resource `id`, described as `description`,
    /// or describes it anew, and answers the event to record: none for a
    /// description it already has.
    ///
    /// # Errors
    /// Fails if the resource does not exist, already defines
    /// [`MAX_RESOURCE_SCOPES`] others, or the database fails.
    async fn put_scope(
        &mut self,
        id: ResourceId,
        name: &ResourceScope,
        description: &ScopeDescription,
    ) -> Result<Option<DomainEvent>, ResourceRegistryError> {
        self.locked(id).await?;
        let defined = self.tx.resources().scopes(id).await?;
        let scope = name.to_string();
        let change = match defined.iter().find(|known| known.name == scope) {
            Some(known) if known.description == description.as_str() => return Ok(None),
            Some(_) => ResourceChange::ScopeDescribed { scope },
            None if defined.len() >= MAX_RESOURCE_SCOPES => {
                return Err(ResourceRegistryError::TooManyScopes);
            }
            None => ResourceChange::ScopeAdded { scope },
        };
        self.tx.resources().put_scope(id, name, description).await?;
        Ok(Some(DomainEvent::Resource(ResourceEvent::Updated {
            resource_id: id,
            change: Some(change),
        })))
    }

    /// Removes the scope `name` from the resource `id`, and from what every
    /// client may request of it. Refresh grants that hold it are refused at their
    /// next use.
    ///
    /// # Errors
    /// Fails if the resource does not exist or defines no such scope, or the
    /// database fails.
    async fn remove_scope(
        &mut self,
        id: ResourceId,
        name: &str,
    ) -> Result<DomainEvent, ResourceRegistryError> {
        self.locked(id).await?;
        self.lock_admitted(&[id]).await?;
        if !self.tx.resources().remove_scope(id, name).await? {
            return Err(ResourceRegistryError::UnknownScope(name.to_owned()));
        }
        Ok(DomainEvent::Resource(ResourceEvent::Updated {
            resource_id: id,
            change: Some(ResourceChange::ScopeRemoved {
                scope: name.to_owned(),
            }),
        }))
    }

    /// Lets `client` ask for tokens for the resource `id` with `scopes`, each of
    /// which the resource must define. They replace any the client could request
    /// before: a refresh grant holding one it loses is refused at its next use.
    ///
    /// # Errors
    /// Fails if the resource or the client does not exist, the client was
    /// deleted or keeps open registration's limits, the resource does not define
    /// a scope, or the database fails.
    async fn grant(
        &mut self,
        client: &ClientId,
        id: ResourceId,
        scopes: &[ResourceScope],
    ) -> Result<DomainEvent, ResourceRegistryError> {
        self.locked(id).await?;
        let defined = self.tx.resources().scopes(id).await?;
        if let Some(unknown) = scopes
            .iter()
            .find(|scope| !defined.iter().any(|known| known.name == scope.as_str()))
        {
            return Err(ResourceRegistryError::UnknownScope(unknown.to_string()));
        }
        let unknown = || ResourceRegistryError::UnknownClient(client.clone());
        match self.lock_clients(std::slice::from_ref(client), &[id]).await {
            Err(ResourceRegistryError::Database(DatabaseError::NotFound)) => return Err(unknown()),
            locked => locked?,
        }
        let registered = self.tx.oidc().find_client(client.as_str()).await?;
        let Some(registered) = registered.filter(|client| client.deleted_at.is_none()) else {
            return Err(unknown());
        };
        (registered.registration_policy)
            .admits_resources()
            .map_err(|limit| PolicyBreach {
                client: client.clone(),
                limit,
            })?;
        self.tx.resources().grant_access(client, id, scopes).await?;
        Ok(DomainEvent::Resource(ResourceEvent::AccessGranted {
            resource_id: id,
            client_id: client.clone(),
            scopes: scopes.iter().map(ResourceScope::to_string).collect(),
        }))
    }

    /// Ends `client`'s access to the resource `id`: it gets no more tokens for
    /// it, and its refresh grants for it are revoked.
    ///
    /// # Errors
    /// Fails if the resource does not exist, the client had no access to it, or
    /// the database fails.
    async fn revoke(
        &mut self,
        client: &ClientId,
        id: ResourceId,
    ) -> Result<DomainEvent, ResourceRegistryError> {
        self.locked(id).await?;
        match self.lock_clients(std::slice::from_ref(client), &[id]).await {
            Err(ResourceRegistryError::Database(DatabaseError::NotFound)) => {
                return Err(ResourceRegistryError::NoAccess(client.clone()));
            }
            locked => locked?,
        }
        if !self.tx.resources().revoke_access(client, id).await? {
            return Err(ResourceRegistryError::NoAccess(client.clone()));
        }
        Ok(DomainEvent::Resource(ResourceEvent::AccessRevoked {
            resource_id: id,
            client_id: client.clone(),
        }))
    }

    /// Locks the clients the resources `ids` admit, as [`Self::lock_clients`] does.
    async fn lock_admitted(&mut self, ids: &[ResourceId]) -> Result<(), ResourceRegistryError> {
        let mut admitted = Vec::new();
        for id in ids {
            let detail = self.tx.resources().detail(*id).await?;
            let access = detail.into_iter().flat_map(|detail| detail.access);
            admitted.extend(access.map(|access| access.client_id));
        }
        self.lock_clients(&admitted, ids).await
    }

    /// Locks `clients` until the transaction ends, their refresh families for the
    /// resources `ids` first, as a refresh does, then their rows in ID order. A
    /// change to what they may request of these then waits for a token being
    /// issued to one of them, which holds its row share-locked, and a token request
    /// that comes after sees the change.
    async fn lock_clients(
        &mut self,
        clients: &[ClientId],
        ids: &[ResourceId],
    ) -> Result<(), ResourceRegistryError> {
        let mut clients = clients.to_vec();
        clients.sort();
        clients.dedup();
        self.tx.tokens().lock_client_families(&clients, ids).await?;
        for client in &clients {
            self.tx.oidc().lock_client(client).await?;
        }
        Ok(())
    }

    /// The resource `id`, locked until the transaction ends, so changes to it
    /// take turns.
    async fn locked(&mut self, id: ResourceId) -> Result<Resource, ResourceRegistryError> {
        self.tx
            .resources()
            .lock(id)
            .await?
            .ok_or(ResourceRegistryError::Unknown)
    }
}

/// Resources against a real database, through their registry.
#[cfg(test)]
mod tests;
