//! The one place that changes OIDC client registrations and their approved
//! related origins. Each change happens in the caller's transaction, with the event
//! that records it, so the caller can check inside the same transaction that its
//! user still may make it.
//! `AdminService` uses it for the `client` command and the admin dashboard's
//! **Clients** page, `AccountService` for the clients accounts own ([`owned`]),
//! an account's purge to delete the clients it owns, and the registration
//! endpoint for the clients that register themselves.
//!
//! Nothing is cached: every request reads the registration it needs from the
//! database, so a change applies to the next request on every replica.

use chrono::{DateTime, Utc};
use sourceorigin_common::{
    ClientId, UserId,
    admin::ClientResource,
    clients::{
        AccountClientLimit, ClientField, ClientKind, ClientOwner, ClientRegistration,
        OpenRegistrationLimit, RegistrationPolicy, RelatedOrigin,
    },
    events::{
        Actor, ClientEvent, DomainEvent, EventContext, RelatedOriginEvent, RequestOrigin,
        RevocationReason,
    },
};
use sourceorigin_crypto::{ClientSecret, CryptoError, RegistrationAccessToken};
use sourceorigin_database::{DatabaseError, DatabaseTransaction, StoredOidcClient};
use std::collections::BTreeSet;
use thiserror::Error;
use url::Url;

use crate::GracePeriod;

/// What an app's owner sees of how it is used.
mod insights;
/// The clients an account owns: their policy and the owner's operations.
mod owned;
#[cfg(test)]
pub(crate) use insights::DayOfStep;
pub(crate) use insights::{AppInsights, DayOfTokens, FLOOR, Floored, Noise};
pub(crate) use owned::{
    ClientPatch, ClientSettings, InvalidSetting, NewClient, OperatorSettings, OwnedClient,
    OwnedClientError, OwnedClientView,
};

/// Live clients an account may manage at once. Deleting one frees its place.
pub(crate) const MAX_OWNED_CLIENTS: u32 = 10;
/// Clients an account may register a day, deleted ones included. A deleted client
/// stays as a tombstone forever, so this bounds how many an account can leave.
pub(crate) const MAX_DAILY_REGISTRATIONS: u32 = 20;
/// The window [`MAX_DAILY_REGISTRATIONS`] counts in.
const REGISTRATION_WINDOW: chrono::Duration = chrono::Duration::days(1);
/// The most distinct domains related origins may span. Browsers must honour at
/// least 5 (`WebAuthn` Level 3 §5.11.1) and ignore origins past their limit, so
/// staying within 5 keeps every approved origin working in every browser.
pub(crate) const MAX_RELATED_ORIGIN_DOMAINS: usize = 5;

/// Creates, updates, applies, enables, disables, rotates the secrets of, revokes
/// the registration access of and deletes clients, and approves their related
/// origins, in one transaction, attributing each change to one actor.
pub(crate) struct ClientRegistry<'a, 't> {
    /// Where the changes and their events are written; the caller commits it.
    tx: &'a mut DatabaseTransaction<'t>,
    /// Who makes the changes, and where their request came from.
    context: EventContext,
}

/// Why a client change was refused.
#[derive(Debug, Error)]
pub(crate) enum ClientRegistryError {
    /// Another client, registered or deleted, has this ID.
    #[error("client ID {id} is taken, by a registered or a deleted client")]
    Exists {
        /// The requested ID.
        id: ClientId,
        /// The uniqueness violation.
        #[source]
        source: DatabaseError,
    },
    /// No client has this ID.
    #[error("no client has ID {0}")]
    Unknown(ClientId),
    /// The client was deleted. Its ID stays reserved, so it cannot change again.
    #[error("client {0} was deleted")]
    Deleted(ClientId),
    /// The client is suspended, so it cannot be enabled until the suspension is lifted.
    #[error("client {0} is suspended; lift the suspension before enabling it")]
    Suspended(ClientId),
    /// Public clients authenticate without a secret.
    #[error("client {0} is public, so it has no secret")]
    Public(ClientId),
    /// The client did not register itself, or its token was revoked already.
    #[error("client {0} has no registration access token")]
    NoRegistrationAccess(ClientId),
    /// A confidential client applied without its secret, which its deployment
    /// must provide.
    #[error("client {0} is confidential, so applying it needs its secret")]
    MissingSecret(ClientId),
    /// The registration breaks a limit of the policy it is registered under.
    #[error(
        "client {client}: {limit}, until an operator or administrator lifts its open registration limits"
    )]
    Policy {
        /// The client.
        client: ClientId,
        /// The limit it breaks.
        #[source]
        limit: OpenRegistrationLimit,
    },
    /// An update changed the client's ID or kind, which would orphan its grants
    /// or secrets.
    #[error("client {0}'s ID and kind cannot change; register a new client instead")]
    Immutable(ClientId),
    /// An account owns the client, and the registration breaks a limit of those.
    #[error(transparent)]
    AccountOwned(#[from] AccountClientLimit),
    /// The client would be trusted while it can change its own registration, which
    /// saves it as untrusted.
    #[error(
        "client {0} cannot be trusted while it holds a registration access token, since its own next update would end the trust; revoke its registration access first"
    )]
    ManagesItself(ClientId),
    /// The client would have a reserved name while it can change its own
    /// registration, which replaces the name or is refused.
    #[error(
        "client {client} cannot have a name containing \"{brand}\", or a look-alike, while it holds a registration access token, since its own next update could not keep it; revoke its registration access first"
    )]
    ReservedName {
        /// The client.
        client: ClientId,
        /// The brand its name contains.
        brand: &'static str,
    },
    /// The account already manages [`MAX_OWNED_CLIENTS`] clients.
    #[error("an account may manage at most {MAX_OWNED_CLIENTS} clients")]
    QuotaExceeded,
    /// The account registered [`MAX_DAILY_REGISTRATIONS`] clients in the last day.
    #[error("an account may register at most {MAX_DAILY_REGISTRATIONS} clients a day")]
    DailyLimitExceeded,
    /// Only trusted clients skip consent, which inline sign-in needs.
    #[error("client {0} is not trusted, so its pages cannot sign users in themselves")]
    Untrusted(ClientId),
    /// A client's pages are on the origins of its redirect URIs.
    #[error("{origin} is not the origin of any redirect URI of client {client}")]
    NotRedirectOrigin {
        /// The origin to approve.
        origin: RelatedOrigin,
        /// The client.
        client: ClientId,
    },
    /// Browsers ignore an origin whose host has no registrable domain.
    #[error("{0} is on a public suffix, so browsers would ignore it")]
    PublicSuffix(RelatedOrigin),
    /// Browsers would ignore some approved origins.
    #[error(
        "approved origins would span {} domains ({}); browsers honour {MAX_RELATED_ORIGIN_DOMAINS}",
        .0.len(),
        .0.join(", ")
    )]
    TooManyDomains(Vec<String>),
    /// The origin is already approved, for this client or another.
    #[error("{origin} is already approved")]
    OriginApproved {
        /// The origin.
        origin: RelatedOrigin,
        /// The uniqueness violation.
        #[source]
        source: DatabaseError,
    },
    /// The origin is not approved for this client.
    #[error("{origin} is not approved for client {client}")]
    OriginNotApproved {
        /// The origin.
        origin: RelatedOrigin,
        /// The client.
        client: ClientId,
    },
    /// A secret could not be generated.
    #[error("could not generate a client secret")]
    Crypto(#[from] CryptoError),
    /// The database failed.
    #[error("client registration database operation failed")]
    Database(#[from] DatabaseError),
}

/// What [`ClientRegistry::apply`] changed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Applied {
    /// The client was not registered yet.
    Registered,
    /// Its registration or secret changed.
    Updated,
    /// It was already as given; nothing was recorded.
    Unchanged,
}

impl ClientRegistryError {
    /// Reports `NotFound` as an unknown client `id`.
    fn lookup(id: &ClientId) -> impl FnOnce(DatabaseError) -> Self {
        move |error| match error {
            DatabaseError::NotFound => Self::Unknown(id.clone()),
            error => error.into(),
        }
    }
}

impl<'a, 't> ClientRegistry<'a, 't> {
    /// Changes registrations in `tx`, recording each change as made in `context`.
    #[must_use]
    pub(crate) const fn new(tx: &'a mut DatabaseTransaction<'t>, context: EventContext) -> Self {
        Self { tx, context }
    }

    /// Registers an enabled client managed by `owner`. A confidential client gets
    /// its first secret, `secret` or a generated one, returned here once; only its
    /// digest is stored. An account may manage at most [`MAX_OWNED_CLIENTS`], and
    /// register at most [`MAX_DAILY_REGISTRATIONS`] a day.
    ///
    /// # Errors
    /// Fails if the ID is taken, the registration breaks its policy or the limits
    /// of accounts' clients, the owner's quota or daily limit is used up, a public
    /// client is given a secret, a secret cannot be generated or the database fails.
    pub(crate) async fn create(
        &mut self,
        owner: ClientOwner,
        registration: &ClientRegistration,
        secret: Option<ClientSecret>,
    ) -> Result<Option<ClientSecret>, ClientRegistryError> {
        if registration.kind == ClientKind::Public && secret.is_some() {
            return Err(ClientRegistryError::Public(registration.id.clone()));
        }
        Self::within_limits(registration, owner.user_id(), &[])?;
        if let Some(user_id) = owner.user_id() {
            self.reserve(user_id).await?;
        }
        self.tx
            .oidc()
            .create_client(registration, owner)
            .await
            .map_err(|error| match error {
                DatabaseError::Conflict(_) => ClientRegistryError::Exists {
                    id: registration.id.clone(),
                    source: error,
                },
                error => error.into(),
            })?;
        let secret = match registration.kind {
            ClientKind::Public => None,
            ClientKind::Confidential => {
                let secret = secret.map_or_else(ClientSecret::generate, Ok)?;
                self.tx
                    .oidc()
                    .insert_client_secret(&registration.id, secret.digest().as_bytes())
                    .await?;
                Some(secret)
            }
        };
        self.record(DomainEvent::Client(ClientEvent::Registered {
            client_id: registration.id.clone(),
            kind: registration.kind,
        }))
        .await?;
        Ok(secret)
    }

    /// Checks that `owner` may register one more client. Their account stays
    /// locked until the transaction ends, so concurrent registrations count one
    /// another rather than each seeing a free place.
    async fn reserve(&mut self, owner: UserId) -> Result<(), ClientRegistryError> {
        self.tx.users().find_by_id_for_update(owner).await?;
        let counts = self
            .tx
            .oidc()
            .count_owned_clients(owner, REGISTRATION_WINDOW)
            .await?;
        if counts.live >= u64::from(MAX_OWNED_CLIENTS) {
            return Err(ClientRegistryError::QuotaExceeded);
        }
        if counts.registered_recently >= u64::from(MAX_DAILY_REGISTRATIONS) {
            return Err(ClientRegistryError::DailyLimitExceeded);
        }
        Ok(())
    }

    /// Replaces client `id`'s registration with what `edit` makes of the stored one,
    /// and returns the settings that changed. The client stays locked from the read
    /// to the write, so concurrent updates cannot undo each other. Its ID, kind,
    /// owner, enabled state and secrets stay. A change that changes nothing records
    /// nothing.
    ///
    /// # Errors
    /// Fails if the client does not exist or was deleted, `edit` fails, changes
    /// the ID or kind, breaks the registration's policy or the limits of
    /// accounts' clients, or trusts a client that holds a registration access
    /// token or gives it a reserved name, or the database fails.
    pub(crate) async fn update<E: From<ClientRegistryError>>(
        &mut self,
        id: &ClientId,
        edit: impl FnOnce(&StoredOidcClient) -> Result<ClientRegistration, E>,
    ) -> Result<Vec<ClientField>, E> {
        let current = self.locked(id).await?;
        let registration = edit(&current)?;
        if registration.id != *id || registration.kind != current.kind {
            return Err(ClientRegistryError::Immutable(id.clone()).into());
        }
        self.check_change(&current, &registration).await?;
        let changed = current.changes(&registration);
        if !changed.is_empty() {
            self.replace(&registration, changed.clone()).await?;
        }
        Ok(changed)
    }

    /// Makes a client a deployment manages match `registration`, with `secret` as
    /// a confidential client's current secret: registers it, managed by operators,
    /// or updates what differs. Its other secrets keep working for `grace` at most,
    /// so the running deployment can roll out; zero revokes them now. Its enabled
    /// state and registration policy stay.
    ///
    /// # Errors
    /// Fails if `secret` is missing for a confidential client or given for a public
    /// one, the client's kind differs, it was deleted, the registration breaks its
    /// policy or the limits of accounts' clients, or trusts a client that holds a
    /// registration access token or gives it a reserved name, or the database fails.
    pub(crate) async fn apply(
        &mut self,
        mut registration: ClientRegistration,
        secret: Option<ClientSecret>,
        grace: GracePeriod,
    ) -> Result<Applied, ClientRegistryError> {
        let id = &registration.id;
        let secret = match (registration.kind, secret) {
            (ClientKind::Public, Some(_)) => return Err(ClientRegistryError::Public(id.clone())),
            (ClientKind::Confidential, None) => {
                return Err(ClientRegistryError::MissingSecret(id.clone()));
            }
            (_, secret) => secret,
        };
        let current = match self.locked(id).await {
            Err(ClientRegistryError::Unknown(_)) => {
                self.create(ClientOwner::Operator, &registration, secret)
                    .await?;
                return Ok(Applied::Registered);
            }
            current => current?,
        };
        if current.kind != registration.kind {
            return Err(ClientRegistryError::Immutable(id.clone()));
        }
        registration.registration_policy = current.registration_policy;
        self.check_change(&current, &registration).await?;
        let mut applied = Applied::Unchanged;
        let changed = current.changes(&registration);
        if !changed.is_empty() {
            self.replace(&registration, changed).await?;
            applied = Applied::Updated;
        }
        if let Some(secret) = secret
            && self.make_current(id, grace, &secret).await?
        {
            applied = Applied::Updated;
        }
        Ok(applied)
    }

    /// Refuses a `registration` of the locked client `current` that breaks
    /// [`Self::within_limits`], or that trusts it or gives it a reserved name while
    /// it holds a registration access token.
    async fn check_change(
        &mut self,
        current: &StoredOidcClient,
        registration: &ClientRegistration,
    ) -> Result<(), ClientRegistryError> {
        Self::within_limits(registration, current.owner_id, &current.resources)?;
        let Err(limit) = registration.check_account_limits() else {
            return Ok(());
        };
        let mut oidc = self.tx.oidc();
        if oidc
            .registration_token(current.id.as_str())
            .await?
            .is_none()
        {
            return Ok(());
        }
        Err(match limit {
            AccountClientLimit::Trusted(client) => ClientRegistryError::ManagesItself(client),
            AccountClientLimit::ReservedName { client, brand } => {
                ClientRegistryError::ReservedName { client, brand }
            }
        })
    }

    /// Refuses a registration that breaks the policy it is registered under, for
    /// a client with access to `resources`, or, when an account is its `owner`,
    /// the limits of accounts' clients.
    fn within_limits(
        registration: &ClientRegistration,
        owner: Option<UserId>,
        resources: &[ClientResource],
    ) -> Result<(), ClientRegistryError> {
        if owner.is_some() {
            registration.check_account_limits()?;
        }
        let policy = registration.registration_policy;
        (policy.check(registration))
            .and_then(|()| match resources {
                [] => Ok(()),
                _ => policy.admits_resources(),
            })
            .map_err(|limit| ClientRegistryError::Policy {
                client: registration.id.clone(),
                limit,
            })
    }

    /// Gives client `id` a new registration access token (RFC 7592), returned here
    /// once, and stores its digest: the token it had stops working.
    ///
    /// # Errors
    /// Fails if the client does not exist or was deleted, a token cannot be
    /// generated or the database fails.
    pub(crate) async fn issue_registration_token(
        &mut self,
        id: &ClientId,
    ) -> Result<RegistrationAccessToken, ClientRegistryError> {
        let token = RegistrationAccessToken::generate()?;
        self.tx
            .oidc()
            .set_registration_token(id, token.digest().as_bytes())
            .await
            .map_err(ClientRegistryError::lookup(id))?;
        Ok(token)
    }

    /// Revokes client `id`'s registration access token, so it no longer reads,
    /// changes or deletes the registration. Everything else about the client
    /// stays. Locks the client: an update made with the token either commits
    /// first, and the token it issued is revoked, or is refused.
    ///
    /// # Errors
    /// Fails if the client does not exist, was deleted or has no registration
    /// access token, or the database fails.
    pub(crate) async fn revoke_registration_access(
        &mut self,
        id: &ClientId,
    ) -> Result<(), ClientRegistryError> {
        self.locked(id).await?;
        if !self.tx.oidc().clear_registration_token(id).await? {
            return Err(ClientRegistryError::NoRegistrationAccess(id.clone()));
        }
        self.record(DomainEvent::Client(
            ClientEvent::RegistrationAccessRevoked {
                client_id: id.clone(),
            },
        ))
        .await
    }

    /// Writes an update checked by the caller, and records the `changed` settings.
    async fn replace(
        &mut self,
        registration: &ClientRegistration,
        changed: Vec<ClientField>,
    ) -> Result<(), ClientRegistryError> {
        self.tx.oidc().update_client(registration).await?;
        self.record(DomainEvent::Client(ClientEvent::Updated {
            client_id: registration.id.clone(),
            changed,
        }))
        .await
    }

    /// Enables or disables a client: a pause its owner can undo. A client already
    /// in that state records nothing.
    ///
    /// # Errors
    /// Fails if the client does not exist, was deleted or, to enable it, is
    /// suspended, or the database fails.
    pub(crate) async fn set_enabled(
        &mut self,
        id: &ClientId,
        enabled: bool,
    ) -> Result<(), ClientRegistryError> {
        let client = self.locked(id).await?;
        if enabled && client.suspended_at.is_some() {
            return Err(ClientRegistryError::Suspended(client.id));
        }
        let changed = self
            .tx
            .oidc()
            .set_client_enabled(id, enabled)
            .await
            .map_err(ClientRegistryError::lookup(id))?;
        if changed {
            let client_id = id.clone();
            self.record(if enabled {
                DomainEvent::Client(ClientEvent::Enabled { client_id })
            } else {
                DomainEvent::Client(ClientEvent::Disabled { client_id })
            })
            .await?;
        }
        Ok(())
    }

    /// Suspends a client, which disables it until an operator lifts the
    /// suspension, or lifts it, which leaves the client disabled for its owner to
    /// enable. Only operators call this: no owner operation does. A client
    /// already in that state records nothing.
    ///
    /// # Errors
    /// Fails if the client does not exist or was deleted, or the database fails.
    pub(crate) async fn set_suspended(
        &mut self,
        id: &ClientId,
        suspended: bool,
    ) -> Result<(), ClientRegistryError> {
        self.locked(id).await?;
        if self.tx.oidc().set_client_suspended(id, suspended).await? {
            let client_id = id.clone();
            self.record(if suspended {
                DomainEvent::Client(ClientEvent::Suspended { client_id })
            } else {
                DomainEvent::Client(ClientEvent::SuspensionLifted { client_id })
            })
            .await?;
        }
        Ok(())
    }

    /// Gives a confidential client a new secret, returned here once. Its earlier
    /// secrets keep working for `grace` at most, so it can redeploy in between;
    /// zero revokes them now.
    ///
    /// # Errors
    /// Fails if the client does not exist, was deleted or is public, a secret
    /// cannot be generated or the database fails.
    pub(crate) async fn rotate_secret(
        &mut self,
        id: &ClientId,
        grace: GracePeriod,
    ) -> Result<ClientSecret, ClientRegistryError> {
        let client = self.locked(id).await?;
        if client.kind == ClientKind::Public {
            return Err(ClientRegistryError::Public(client.id));
        }
        let secret = ClientSecret::generate()?;
        self.make_current(id, grace, &secret).await?;
        Ok(secret)
    }

    /// Deletes a client, keeping its row disabled so its ID, tokens' `aud`, is never
    /// reused. It stops working at once: its refresh families are revoked, its
    /// secrets and consents removed, and its devices signed out, each recorded as
    /// [`RevocationReason::RelyingPartyLogout`] caused by the client. A family made
    /// meanwhile never works, since refreshing needs an enabled client, and no
    /// device is approved meanwhile, since approvals share-lock client deletions.
    ///
    /// # Errors
    /// Fails if the client does not exist or was already deleted, or the database
    /// fails.
    pub(crate) async fn delete(&mut self, id: &ClientId) -> Result<(), ClientRegistryError> {
        self.delete_if(id, async |_| Ok(())).await
    }

    /// Locks client deletions, then the client's device accounts, unrevoked
    /// refresh families and the client itself. Deletes client `id` only if
    /// `authorize` succeeds in the same transaction.
    ///
    /// # Errors
    /// Returns the authorization error or any error from [`Self::delete`].
    pub(crate) async fn delete_if<E: From<ClientRegistryError>>(
        &mut self,
        id: &ClientId,
        authorize: impl AsyncFnOnce(&mut DatabaseTransaction<'_>) -> Result<(), E>,
    ) -> Result<(), E> {
        let devices = self.lock_for_deletion(std::slice::from_ref(id)).await?;
        self.locked(id).await?;
        authorize(self.tx).await?;
        self.delete_locked(id, devices).await.map_err(E::from)
    }

    /// Deletes one ownerless open registration unused since `before`. Takes the
    /// locks in [`Self::lock_for_deletion`] and locks the client. Returns `false`
    /// if none is due or the selected client is no longer eligible.
    ///
    /// # Errors
    /// Fails if the database fails.
    pub(crate) async fn delete_idle(
        &mut self,
        before: DateTime<Utc>,
    ) -> Result<bool, ClientRegistryError> {
        let Some(id) = self.tx.oidc().idle_open_client(before).await? else {
            return Ok(false);
        };
        let devices = self.lock_for_deletion(std::slice::from_ref(&id)).await?;
        let client = match self.locked(&id).await {
            Err(ClientRegistryError::Deleted(_)) => return Ok(false),
            client => client?,
        };
        if client.registration_policy != RegistrationPolicy::Open
            || client.last_used_at.unwrap_or(client.created_at) > before
        {
            return Ok(false);
        }
        self.delete_locked(&id, devices).await?;
        Ok(true)
    }

    /// Deletes locked client `id` and revokes its device sessions for the locked
    /// accounts in `devices`. Fails if the client is missing or the database fails.
    async fn delete_locked(
        &mut self,
        id: &ClientId,
        devices: Vec<UserId>,
    ) -> Result<(), ClientRegistryError> {
        self.tx
            .oidc()
            .delete_client(id)
            .await
            .map_err(ClientRegistryError::lookup(id))?;
        let context = EventContext {
            actor: Actor::Client {
                client_id: id.clone(),
            },
            origin: RequestOrigin::default(),
            reason: None,
        };
        let reason = RevocationReason::RelyingPartyLogout {
            client_id: id.clone(),
        };
        for user in devices {
            (self.tx.revoke_device_sessions(&context, id, user, &reason)).await?;
        }
        self.record(DomainEvent::Client(ClientEvent::Deleted {
            client_id: id.clone(),
        }))
        .await
    }

    /// Locks what deleting `clients` changes before the clients themselves: client
    /// deletions, then the accounts signed in to them on a device, in ID order,
    /// then the clients' refresh families. Returns the accounts, which no device
    /// approval adds to until the transaction ends. A transaction that locks an
    /// account or a session before deleting a client takes
    /// [`OidcRepository::lock_client_deletions`](sourceorigin_database::OidcRepository::lock_client_deletions),
    /// then these accounts, before it.
    ///
    /// # Errors
    /// Fails if the database fails.
    async fn lock_for_deletion(
        &mut self,
        clients: &[ClientId],
    ) -> Result<Vec<UserId>, ClientRegistryError> {
        self.tx.oidc().lock_client_deletions().await?;
        let devices = self.tx.sessions().lock_device_accounts(clients).await?;
        self.tx.tokens().lock_client_families(clients).await?;
        Ok(devices)
    }

    /// Makes `secret` the locked confidential client `id`'s secret without an end,
    /// adding it unless it already is one, and makes its other secrets stop at
    /// `grace` from now at the latest. Records the rotation and returns `true` if
    /// either changed anything.
    async fn make_current(
        &mut self,
        id: &ClientId,
        grace: GracePeriod,
        secret: &ClientSecret,
    ) -> Result<bool, ClientRegistryError> {
        let digest = secret.digest();
        let added = !self
            .tx
            .oidc()
            .has_lasting_secret(id, digest.as_bytes())
            .await?;
        if added {
            self.tx
                .oidc()
                .insert_client_secret(id, digest.as_bytes())
                .await?;
        }
        let (previous_expire_at, capped) = self
            .tx
            .oidc()
            .cap_client_secrets(id, grace.duration(), Some(digest.as_bytes()))
            .await?;
        if added || capped {
            self.record(DomainEvent::Client(ClientEvent::SecretRotated {
                client_id: id.clone(),
                previous_expire_at,
            }))
            .await?;
        }
        Ok(added || capped)
    }

    /// Approves `origin` for client `id`'s pages to sign users in with passkeys
    /// for `rp_id`, auth's `WebAuthn` RP ID. The client must be trusted and have a
    /// redirect URI on the origin, and approved origins must stay within the
    /// domains every browser honours.
    ///
    /// # Errors
    /// Fails if the client does not exist or breaks a rule above, the origin is
    /// already approved or the database fails.
    pub(crate) async fn approve_origin(
        &mut self,
        id: &ClientId,
        origin: &RelatedOrigin,
        rp_id: &str,
    ) -> Result<(), ClientRegistryError> {
        let client = self.locked(id).await?;
        if !client.trusted {
            return Err(ClientRegistryError::Untrusted(client.id));
        }
        let on_origin = |uri: &String| {
            Url::parse(uri).is_ok_and(|uri| uri.origin().ascii_serialization() == origin.as_str())
        };
        if !client.redirect_uris.iter().any(on_origin) {
            return Err(ClientRegistryError::NotRedirectOrigin {
                origin: origin.clone(),
                client: client.id,
            });
        }
        self.tx.oidc().lock_related_origins().await?;
        let mut domains = BTreeSet::new();
        for approved in self.tx.oidc().related_origins().await? {
            domains.extend(Self::domain(&approved.origin, rp_id)?);
        }
        domains.extend(Self::domain(origin, rp_id)?);
        if domains.len() > MAX_RELATED_ORIGIN_DOMAINS {
            return Err(ClientRegistryError::TooManyDomains(
                domains.into_iter().collect(),
            ));
        }
        self.tx
            .oidc()
            .approve_related_origin(id, origin)
            .await
            .map_err(|error| match error {
                DatabaseError::Conflict(_) => ClientRegistryError::OriginApproved {
                    origin: origin.clone(),
                    source: error,
                },
                error => error.into(),
            })?;
        self.record(DomainEvent::RelatedOrigin(RelatedOriginEvent::Approved {
            client_id: id.clone(),
            origin: origin.clone().into(),
        }))
        .await
    }

    /// Removes `origin` from client `id`'s approved origins. Ceremonies its pages
    /// already started can no longer finish.
    ///
    /// # Errors
    /// Fails if the client is unknown or deleted, the origin is not approved for it,
    /// or the database fails.
    pub(crate) async fn remove_origin(
        &mut self,
        id: &ClientId,
        origin: &RelatedOrigin,
    ) -> Result<(), ClientRegistryError> {
        self.locked(id).await?;
        if !self.tx.oidc().remove_related_origin(id, origin).await? {
            return Err(ClientRegistryError::OriginNotApproved {
                origin: origin.clone(),
                client: id.clone(),
            });
        }
        self.record(DomainEvent::RelatedOrigin(RelatedOriginEvent::Removed {
            client_id: id.clone(),
            origin: origin.clone().into(),
        }))
        .await
    }

    /// The domain label browsers count for `origin` against their related-origins
    /// limit (`WebAuthn` Level 3 §5.11.1): its registrable domain's first label, e.g.
    /// `example` for `https://app.example.co.uk`. Browsers count every listed origin,
    /// those within `rp_id` included. They skip one without a registrable domain,
    /// such as `localhost`, so that works only within `rp_id`, which browsers allow
    /// without the list, and counts nothing.
    fn domain(origin: &RelatedOrigin, rp_id: &str) -> Result<Option<String>, ClientRegistryError> {
        let host = origin.host();
        match psl::domain_str(host).and_then(|domain| domain.split('.').next()) {
            Some(label) => Ok(Some(label.to_owned())),
            None if host == rp_id || host.ends_with(&format!(".{rp_id}")) => Ok(None),
            None => Err(ClientRegistryError::PublicSuffix(origin.clone())),
        }
    }

    /// Locks client `id` for the rest of the transaction, then reads it. A deleted
    /// client is refused: nothing may change it again.
    async fn locked(&mut self, id: &ClientId) -> Result<StoredOidcClient, ClientRegistryError> {
        self.tx
            .oidc()
            .lock_client(id)
            .await
            .map_err(ClientRegistryError::lookup(id))?;
        let client = self
            .tx
            .oidc()
            .find_client(id.as_str())
            .await?
            .ok_or_else(|| ClientRegistryError::Unknown(id.clone()))?;
        if client.deleted_at.is_some() {
            return Err(ClientRegistryError::Deleted(client.id));
        }
        Ok(client)
    }

    /// Records `event`, about no account, as made in this registry's context.
    async fn record(&mut self, event: DomainEvent) -> Result<(), ClientRegistryError> {
        self.tx.record(&self.context, None, event).await?;
        Ok(())
    }
}

/// Changes made while auth serves requests apply to the next request.
#[cfg(test)]
mod tests;
