//! Client registrations, their secrets, and the origins of public clients.
//!
//! Registrations are written only from a [`ClientRegistration`], whose types have
//! already validated every field. Reads return the stored strings, so a row
//! written under older rules still loads.

use super::OidcRedirectKind;
use crate::{
    DatabaseError, DatabaseTransaction, LockKey,
    repositories::{JsonArray, OidcRepository, RepositoryExecutor, Unsigned},
};
use chrono::{DateTime, Duration, Utc};
use serde::Serialize;
use sourceorigin_common::{
    AccountRef, ClientId, ClientRef, ClientSecretId, TokenId, UserId,
    admin::{ApprovedOrigin, Client, ClientDetail, SecretLifetime},
    clients::{
        BackchannelLogoutUri, ClientField, ClientKind, ClientOwner, ClientRegistration, CreatedVia,
        RedirectUri, RegistrationPolicy, RelatedOrigin,
    },
    protocol::oauth::GrantType,
    resources::ClientResource,
};
use sqlx::types::Json;
use std::{
    collections::{BTreeSet, HashMap},
    ops::{Deref, DerefMut},
};

/// A registered client with its URI allowlists. A deleted client is still
/// returned, disabled, with its `deleted_at`, but without its name, redirect URIs
/// or back-channel logout URI, which the `oidc_clients_scrub_deleted` trigger erases.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoredOidcClient {
    /// Client identifier.
    pub id: ClientId,
    /// Name shown on consent screens; empty once the client is deleted.
    pub display_name: String,
    /// Public, or confidential with secrets.
    pub kind: ClientKind,
    /// Allowed authorization redirect URIs, as [`Self::redirects_to`] matches them.
    pub redirect_uris: Vec<String>,
    /// Exact allowed post-logout redirect URIs.
    pub post_logout_uris: Vec<String>,
    /// The scopes auth itself defines that the client may request.
    pub allowed_scopes: Vec<String>,
    /// The resources the client may request tokens for, beside itself, each with
    /// the scopes of the resource it may request.
    pub resources: Vec<ClientResource>,
    /// The grants the client may use at the token endpoint.
    pub grant_types: Vec<GrantType>,
    /// Disabled clients are rejected everywhere.
    pub enabled: bool,
    /// Whether the client skips the consent screen.
    pub trusted: bool,
    /// Whether the client must push its authorization requests.
    pub require_pushed_authorization_requests: bool,
    /// Where logout tokens are posted when a session it holds tokens from ends.
    pub backchannel_logout_uri: Option<String>,
    /// When the client was registered.
    pub created_at: DateTime<Utc>,
    /// When its registration last changed.
    pub updated_at: DateTime<Utc>,
    /// The account that manages it; `None` when none does.
    pub owner: Option<AccountRef>,
    /// How it was registered.
    pub created_via: CreatedVia,
    /// The registration token it registered itself with, while the token is kept.
    pub registration_token_id: Option<TokenId>,
    /// When a token was last issued to it, to within an hour.
    pub last_used_at: Option<DateTime<Utc>>,
    /// When it was deleted. Its row stays, disabled, so its ID is never reused.
    pub deleted_at: Option<DateTime<Utc>>,
    /// When an operator suspended it. A suspended client stays disabled, and its
    /// owner cannot enable it.
    pub suspended_at: Option<DateTime<Utc>>,
    /// The limits it is registered under.
    pub registration_policy: RegistrationPolicy,
}

/// How many clients an owner manages, and how many it registered recently.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct OwnedClientCounts {
    /// Clients that are not deleted.
    pub live: u64,
    /// Clients registered within the window asked for, deleted ones included.
    pub registered_recently: u64,
}

impl StoredOidcClient {
    /// The settings that writing `registration` over this client would change;
    /// empty if it is stored exactly so. Lists compare as sets, since only their
    /// members matter. The ID and kind never change, so they are not compared.
    #[must_use]
    pub fn changes(&self, registration: &ClientRegistration) -> Vec<ClientField> {
        /// The URIs as written.
        fn uris(uris: &[RedirectUri]) -> Vec<&str> {
            uris.iter().map(RedirectUri::as_str).collect()
        }
        let same = |stored: &[String], given: &[&str]| {
            let mut stored: Vec<&str> = stored.iter().map(String::as_str).collect();
            let mut given = given.to_vec();
            stored.sort_unstable();
            given.sort_unstable();
            stored == given
        };
        let scopes = OidcRepository::scopes(registration);
        [
            (
                ClientField::DisplayName,
                self.display_name == registration.display_name.as_str(),
            ),
            (
                ClientField::RedirectUris,
                same(&self.redirect_uris, &uris(&registration.redirect_uris)),
            ),
            (
                ClientField::PostLogoutUris,
                same(
                    &self.post_logout_uris,
                    &uris(&registration.post_logout_uris),
                ),
            ),
            (
                ClientField::AllowedScopes,
                same(&self.allowed_scopes, &scopes),
            ),
            (
                ClientField::GrantTypes,
                BTreeSet::from_iter(&self.grant_types)
                    == BTreeSet::from_iter(&*registration.grant_types),
            ),
            (ClientField::Trusted, self.trusted == registration.trusted),
            (
                ClientField::RequirePushedAuthorizationRequests,
                self.require_pushed_authorization_requests
                    == registration.require_pushed_authorization_requests,
            ),
            (
                ClientField::BackchannelLogoutUri,
                self.backchannel_logout_uri.as_deref()
                    == registration
                        .backchannel_logout_uri
                        .as_ref()
                        .map(BackchannelLogoutUri::as_str),
            ),
            (
                ClientField::RegistrationPolicy,
                self.registration_policy == registration.registration_policy,
            ),
        ]
        .into_iter()
        .filter_map(|(field, same)| (!same).then_some(field))
        .collect()
    }
}

impl StoredOidcClient {
    /// The ID of the account that manages it; `None` when none does.
    #[must_use]
    pub fn owner_id(&self) -> Option<UserId> {
        self.owner.as_ref().map(|owner| owner.id)
    }

    /// Whether an authorization response may be sent to `requested`, as
    /// [`ClientKind::redirects_to`] matches it against each registered URI.
    #[must_use]
    pub fn redirects_to(&self, requested: &str) -> bool {
        self.redirect_uris
            .iter()
            .any(|registered| self.kind.redirects_to(registered, requested))
    }

    /// Whether a user's saved consent may stand in for them when a sign-in comes
    /// back to `requested`: only for a URI registered exactly, as any app on
    /// the device may listen on a loopback port the client didn't register, and,
    /// for a public client, which can't prove who redeems its code, not one that
    /// [`RedirectUri::refuses_saved_consent`] (RFC 8252 §8.6).
    #[must_use]
    pub fn remembers_consent_for(&self, requested: &str) -> bool {
        self.redirect_uris
            .iter()
            .any(|registered| registered == requested)
            && requested.parse().is_ok_and(|uri: RedirectUri| {
                self.kind != ClientKind::Public || !uri.refuses_saved_consent()
            })
    }

    /// The scopes a grant of this client for `audience` may hold, or `None` when
    /// the client may not ask for tokens for `audience`. Its own ID is an
    /// audience it may always ask for, with the scopes auth defines; a resource
    /// is one once the client has access to it, which adds the resource's scopes
    /// it may request.
    #[must_use]
    pub fn scopes_for(&self, audience: &str) -> Option<Vec<&str>> {
        let resource = self
            .resources
            .iter()
            .find(|access| access.resource == audience)
            .map(|access| access.scopes.as_slice());
        Self::grantable(self.id.as_str(), &self.allowed_scopes, resource, audience)
    }

    /// [`Self::scopes_for`], from the columns of a client `id`: the scopes auth
    /// defines that it may request, `allowed`, and the scopes it may request of
    /// the resource `audience` names, `resource`, if it has access to one.
    pub(crate) fn grantable<'a>(
        id: &str,
        allowed: &'a [String],
        resource: Option<&'a [String]>,
        audience: &str,
    ) -> Option<Vec<&'a str>> {
        let resource = match resource {
            Some(scopes) => scopes,
            None if audience == id => &[],
            None => return None,
        };
        Some(allowed.iter().chain(resource).map(String::as_str).collect())
    }
}

impl From<StoredOidcClient> for Client {
    /// Shows the client without its secrets, only the authentication method its kind implies.
    fn from(client: StoredOidcClient) -> Self {
        Self {
            token_endpoint_auth_method: client.kind.auth_method(),
            id: client.id,
            display_name: client.display_name,
            redirect_uris: client.redirect_uris,
            post_logout_uris: client.post_logout_uris,
            allowed_scopes: client.allowed_scopes,
            resources: client.resources,
            grant_types: client.grant_types,
            enabled: client.enabled,
            trusted: client.trusted,
            require_pushed_authorization_requests: client.require_pushed_authorization_requests,
            backchannel_logout_uri: client.backchannel_logout_uri,
            registration_policy: client.registration_policy,
            owner: client.owner,
            created_via: client.created_via,
            registration_token_id: client.registration_token_id,
            last_used_at: client.last_used_at,
            suspended_at: client.suspended_at,
            deleted_at: client.deleted_at,
        }
    }
}

impl From<StoredClientSecret> for SecretLifetime {
    /// Keeps its ID and lifetime.
    fn from(secret: StoredClientSecret) -> Self {
        Self {
            id: secret.id,
            created_at: secret.created_at,
            expires_at: secret.expires_at,
        }
    }
}

/// One of a confidential client's secrets. Its digest stays in the database.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct StoredClientSecret {
    /// Secret identifier.
    pub id: ClientSecretId,
    /// When the secret was generated.
    pub created_at: DateTime<Utc>,
    /// When a rotation made it stop working; `None` while it has no end.
    pub expires_at: Option<DateTime<Utc>>,
}

/// The `oidc_redirect_uris` rows of a registration, as parallel arrays for `unnest`.
struct RedirectRows {
    /// Each URI.
    uris: Vec<String>,
    /// Its [`OidcRedirectKind`].
    kinds: Vec<String>,
    /// Its origin, which public clients' CORS looks up; `None` for a private-use
    /// scheme, which has none.
    origins: Vec<Option<String>>,
}

impl RedirectRows {
    /// Lists the authorization, then the post-logout redirect URIs.
    fn new(registration: &ClientRegistration) -> Self {
        let rows: Vec<(&RedirectUri, OidcRedirectKind)> = registration
            .redirect_uris
            .iter()
            .map(|uri| (uri, OidcRedirectKind::Authorization))
            .chain(
                registration
                    .post_logout_uris
                    .iter()
                    .map(|uri| (uri, OidcRedirectKind::PostLogout)),
            )
            .collect();
        Self {
            uris: rows.iter().map(|(uri, _)| uri.to_string()).collect(),
            kinds: rows.iter().map(|(_, kind)| kind.to_string()).collect(),
            origins: rows.iter().map(|(uri, _)| uri.origin()).collect(),
        }
    }
}

/// A transaction that locked the deletion of some clients, and the only way to delete
/// them: client deletions, then the accounts connected to the clients, are locked.
/// [`DatabaseTransaction::lock_client_deletion`] and
/// [`DatabaseTransaction::lock_owned_deletions`] make one. It borrows the transaction,
/// which can't be committed or rolled back directly while this is in use, and lends it for
/// the changes between two deletions. Never replace the lent transaction.
pub struct ClientDeletionLocked<'a, 't> {
    /// The transaction that holds the locks.
    tx: &'a mut DatabaseTransaction<'t>,
    /// The clients still to delete.
    clients: std::vec::IntoIter<ClientId>,
}

impl ClientDeletionLocked<'_, '_> {
    /// The client [`Self::delete_next`] deletes, `None` once each is deleted.
    #[must_use]
    pub fn next_client(&self) -> Option<&ClientId> {
        self.clients.as_slice().first()
    }

    /// Deletes [`Self::next_client`], leaving its row as a tombstone so its ID is never
    /// reused: disables it, revokes its refresh families, and removes its secrets, consents,
    /// access to resources and, by triggers, its related origins, name, redirect URIs and
    /// back-channel logout URI. Pending authorization requests and codes stop working. The
    /// caller first locks the client, so this sees what the grants in progress commit; a
    /// family another transaction holds is skipped.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if no client is left, or it is unknown or already
    /// deleted, or another [`DatabaseError`] if the query fails.
    pub async fn delete_next(&mut self) -> Result<(), DatabaseError> {
        let id = self.clients.next().ok_or(DatabaseError::NotFound)?;
        self.tx.oidc().delete_client(&id).await
    }
}

impl<'t> Deref for ClientDeletionLocked<'_, 't> {
    type Target = DatabaseTransaction<'t>;

    fn deref(&self) -> &Self::Target {
        self.tx
    }
}

impl DerefMut for ClientDeletionLocked<'_, '_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.tx
    }
}

impl<'t> DatabaseTransaction<'t> {
    /// Locks the deletion of client `id` until the transaction ends: client deletions,
    /// then every account connected to it by a device's session, a consent or an implicit
    /// grant, in ID order. Call it before the transaction locks any account, session or client.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if a query fails.
    pub async fn lock_client_deletion(
        &mut self,
        id: &ClientId,
    ) -> Result<ClientDeletionLocked<'_, 't>, DatabaseError> {
        self.oidc().lock_client_deletions().await?;
        let clients = vec![id.clone()];
        self.users().lock_connected(&clients, None).await?;
        Ok(ClientDeletionLocked {
            tx: self,
            clients: clients.into_iter(),
        })
    }

    /// Locks the deletion of every client `owner` manages, as
    /// [`Self::lock_client_deletion`] does for one, with the accounts connected to the
    /// owner's APIs, to purge the owner. The caller locked client deletions, then the
    /// owner's account.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if a query fails.
    pub async fn lock_owned_deletions(
        &mut self,
        owner: UserId,
    ) -> Result<ClientDeletionLocked<'_, 't>, DatabaseError> {
        self.oidc().lock_client_deletions().await?;
        let clients = self.oidc().list_owned_clients(owner).await?;
        let clients: Vec<_> = clients.into_iter().map(|client| client.id).collect();
        self.users().lock_connected(&clients, Some(owner)).await?;
        Ok(ClientDeletionLocked {
            tx: self,
            clients: clients.into_iter(),
        })
    }
}

impl OidcRepository<'_> {
    /// Registers a new, enabled client managed by `owner`. A confidential client
    /// has no secret until [`Self::insert_client_secret`] adds one.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::Conflict`] if the ID is taken, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn create_client(
        &mut self,
        registration: &ClientRegistration,
        owner: ClientOwner,
    ) -> Result<(), DatabaseError> {
        let redirects = RedirectRows::new(registration);
        run!(
            self,
            execute,
            sqlx::query!(
                "WITH client AS (
                    INSERT INTO oidc_clients (
                        id, display_name, client_type, allowed_scopes,
                        grant_types, trusted, owner_id, created_via,
                        require_pushed_authorization_requests, backchannel_logout_uri,
                        registration_policy
                    ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $12, $13, $14)
                    RETURNING id
                )
                INSERT INTO oidc_redirect_uris (client_id, uri, kind, origin)
                SELECT client.id, r.uri, r.kind, r.origin
                FROM client, unnest($9::text[], $10::text[], $11::text[]) AS r(uri, kind, origin)",
                registration.id.as_str(),
                registration.display_name.as_str(),
                registration.kind.as_str(),
                Json(Self::scopes(registration)) as _,
                Json(&*registration.grant_types) as _,
                registration.trusted,
                owner.user_id().map(UserId::as_uuid),
                owner.created_via().as_str(),
                &redirects.uris,
                &redirects.kinds,
                &redirects.origins as _,
                registration.require_pushed_authorization_requests,
                registration
                    .backchannel_logout_uri
                    .as_ref()
                    .map(BackchannelLogoutUri::as_str),
                registration.registration_policy.as_str(),
            )
        )?;
        Ok(())
    }

    /// Replaces a client's registration and redirect URIs. Its kind, owner, enabled
    /// state, secrets and audiences stay: `ClientRegistry` refuses to change a kind.
    /// One that is not trusted loses its implicit grants.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] for an unknown or deleted client, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn update_client(
        &mut self,
        registration: &ClientRegistration,
    ) -> Result<(), DatabaseError> {
        let redirects = RedirectRows::new(registration);
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                "WITH client AS (
                    UPDATE oidc_clients
                    SET display_name = $2,
                        allowed_scopes = $3,
                        grant_types = $4,
                        trusted = $5,
                        require_pushed_authorization_requests = $9,
                        backchannel_logout_uri = $10,
                        registration_policy = $11,
                        updated_at = now()
                    WHERE id = $1 AND deleted_at IS NULL
                    RETURNING id
                ),
                desired (uri, kind, origin) AS (
                    SELECT * FROM unnest($6::text[], $7::text[], $8::text[])
                ),
                upserted AS (
                    INSERT INTO oidc_redirect_uris (client_id, uri, kind, origin)
                    SELECT client.id, d.uri, d.kind, d.origin
                    FROM client, desired d
                    ON CONFLICT (client_id, uri, kind) DO UPDATE SET origin = EXCLUDED.origin
                ),
                removed AS (
                    DELETE FROM oidc_redirect_uris r
                    USING client
                    WHERE r.client_id = client.id
                    AND NOT EXISTS (
                        SELECT 1 FROM desired d WHERE d.uri = r.uri AND d.kind = r.kind
                    )
                ),
                untrusted AS (
                    DELETE FROM oidc_implicit_grants g
                    USING (
                        SELECT user_id, resource_id FROM oidc_implicit_grants
                        WHERE client_id = $1 AND NOT $5
                        ORDER BY user_id, resource_id
                        FOR UPDATE
                    ) held
                    WHERE g.client_id = $1
                    AND (g.user_id, g.resource_id) = (held.user_id, held.resource_id)
                )
                SELECT id FROM client",
                registration.id.as_str(),
                registration.display_name.as_str(),
                Json(Self::scopes(registration)) as _,
                Json(&*registration.grant_types) as _,
                registration.trusted,
                &redirects.uris,
                &redirects.kinds,
                &redirects.origins as _,
                registration.require_pushed_authorization_requests,
                registration
                    .backchannel_logout_uri
                    .as_ref()
                    .map(BackchannelLogoutUri::as_str),
                registration.registration_policy.as_str(),
            )
        )?;
        Ok(())
    }

    /// Makes `digest` the SHA-256 digest of live client `id`'s registration
    /// access token, so the token it replaces stops working.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] for an unknown or deleted client, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn set_registration_token(
        &mut self,
        id: &ClientId,
        digest: &[u8; 32],
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                "UPDATE oidc_clients SET registration_token_digest = $2
                WHERE id = $1 AND deleted_at IS NULL
                RETURNING id",
                id.as_str(),
                digest.as_slice(),
            )
        )?;
        Ok(())
    }

    /// Clears the digest of client `id`'s registration access token, so the token
    /// stops working. Returns whether the client had one.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn clear_registration_token(&mut self, id: &ClientId) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "UPDATE oidc_clients SET registration_token_digest = NULL
                WHERE id = $1 AND registration_token_digest IS NOT NULL",
                id.as_str(),
            )
        )
    }

    /// The SHA-256 digest of client `id`'s registration access token, or `None`
    /// if it has none: it did not register itself, its token was revoked, it was
    /// deleted, or is unknown.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn registration_token(&mut self, id: &str) -> Result<Option<Vec<u8>>, DatabaseError> {
        Ok(run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                "SELECT registration_token_digest FROM oidc_clients WHERE id = $1",
                id,
            )
        )?
        .flatten())
    }

    /// Share-locks client `id` until the transaction ends and returns the digest
    /// of its registration access token. Returns `None` if the client did not
    /// register itself, its token was revoked, it was deleted or is unknown.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction or
    /// another [`DatabaseError`] if the query fails.
    pub async fn share_registration_token(
        &mut self,
        id: &ClientId,
    ) -> Result<Option<Vec<u8>>, DatabaseError> {
        self.executor.require_transaction()?;
        Ok(run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                "SELECT registration_token_digest FROM oidc_clients WHERE id = $1 FOR SHARE",
                id.as_str(),
            )
        )?
        .flatten())
    }

    /// The allowed scopes as stored, a JSON array of strings.
    fn scopes(registration: &ClientRegistration) -> Vec<&'static str> {
        registration
            .allowed_scopes
            .iter()
            .map(|scope| scope.as_str())
            .collect()
    }

    /// Enables or disables a client. Returns whether that changed its state.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] for an unknown client, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn set_client_enabled(
        &mut self,
        id: &ClientId,
        enabled: bool,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"UPDATE oidc_clients c
                SET enabled = $2, updated_at = now()
                FROM (SELECT id, enabled FROM oidc_clients WHERE id = $1 FOR NO KEY UPDATE) previous
                WHERE c.id = previous.id
                RETURNING previous.enabled <> $2 AS "changed!""#,
                id.as_str(),
                enabled,
            )
        )
    }

    /// Deletes client `id`, as [`ClientDeletionLocked::delete_next`] says, which alone
    /// calls it.
    async fn delete_client(&mut self, id: &ClientId) -> Result<(), DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                "WITH client AS (
                    UPDATE oidc_clients
                    SET deleted_at = now(), enabled = FALSE, updated_at = now()
                    WHERE id = $1 AND deleted_at IS NULL
                    RETURNING id
                ),
                secrets AS (
                    DELETE FROM oidc_client_secrets s USING client WHERE s.client_id = client.id
                ),
                consents AS (
                    DELETE FROM oidc_consents c USING client WHERE c.client_id = client.id
                ),
                bindings AS (
                    UPDATE resources SET client_id = NULL FROM client
                    WHERE resources.client_id = client.id
                ),
                access AS (
                    DELETE FROM client_resource_access a USING client
                    WHERE a.client_id = client.id
                ),
                families AS (
                    UPDATE refresh_token_families f
                    SET revoked_at = now()
                    FROM client, LATERAL (
                        SELECT id FROM refresh_token_families
                        WHERE client_id = client.id AND revoked_at IS NULL
                        ORDER BY id
                        FOR UPDATE SKIP LOCKED
                    ) free
                    WHERE f.id = free.id
                )
                SELECT id FROM client",
                id.as_str(),
            )
        )?;
        Ok(())
    }

    /// How many clients `owner` manages, deleted ones aside, and how many it
    /// registered in the last `window`, deleted ones included.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn count_owned_clients(
        &mut self,
        owner: UserId,
        window: Duration,
    ) -> Result<OwnedClientCounts, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_as!(
                OwnedClientCounts,
                r#"SELECT
                    count(*) FILTER (WHERE deleted_at IS NULL) AS "live!: Unsigned",
                    count(*) FILTER (
                        WHERE created_at > now() - $2::bigint * interval '1 second'
                    ) AS "registered_recently!: Unsigned"
                FROM oidc_clients
                WHERE owner_id = $1"#,
                owner.as_uuid(),
                window.num_seconds(),
            )
        )
    }

    /// Suspends a client, which also disables it, or lifts its suspension, which
    /// leaves it disabled. Returns whether that changed its state.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn set_client_suspended(
        &mut self,
        id: &ClientId,
        suspended: bool,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "UPDATE oidc_clients
                SET suspended_at = CASE WHEN $2 THEN now() END,
                    enabled = enabled AND NOT $2,
                    updated_at = now()
                WHERE id = $1 AND (suspended_at IS NULL) = $2",
                id.as_str(),
                suspended,
            )
        )
    }

    /// Returns the ID of the ownerless open registration idle the longest,
    /// if its last use was on or before `before`.
    /// A client that has never received a token counts from registration.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the ID is invalid.
    pub async fn idle_open_client(
        &mut self,
        before: DateTime<Utc>,
    ) -> Result<Option<ClientId>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                r#"SELECT id AS "id: ClientId" FROM oidc_clients
                WHERE deleted_at IS NULL AND created_via = 'registration'
                AND registration_policy = 'open' AND owner_id IS NULL
                AND coalesce(last_used_at, created_at) <= $1
                ORDER BY coalesce(last_used_at, created_at), id LIMIT 1"#,
                before,
            )
        )
    }

    /// Records every token issuance for ownerless dynamic registrations
    /// and at most one per hour for other clients.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn touch_client(&mut self, id: &ClientId) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE oidc_clients
                SET last_used_at = greatest(last_used_at, clock_timestamp())
                WHERE id = $1
                AND ((created_via = 'registration' AND owner_id IS NULL)
                    OR last_used_at IS NULL OR last_used_at < now() - interval '1 hour')",
                id.as_str(),
            )
        )?;
        Ok(())
    }

    /// Locks a client's row until the transaction ends, so changes that read the
    /// client before writing it, such as an update or a rotation, run one at a time.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction,
    /// [`DatabaseError::NotFound`] for an unknown client, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn lock_client(&mut self, id: &ClientId) -> Result<(), DatabaseError> {
        self.executor.require_transaction()?;
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                "SELECT id FROM oidc_clients WHERE id = $1 FOR NO KEY UPDATE",
                id.as_str(),
            )
        )?;
        Ok(())
    }

    /// Finds a client, as [`Self::find_client`] does, once its row is
    /// share-locked until the transaction ends: no change to the client commits
    /// before then, while other transactions acting on it under the same lock, such
    /// as code exchanges and refresh rotations, run alongside. `None` if it is
    /// unknown.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if a query fails or the row is invalid.
    pub async fn share_client(
        &mut self,
        id: &ClientId,
    ) -> Result<Option<StoredOidcClient>, DatabaseError> {
        self.executor.require_transaction()?;
        let found = run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                "SELECT id FROM oidc_clients WHERE id = $1 FOR SHARE",
                id.as_str(),
            )
        )?;
        match found {
            Some(_) => self.find_client(id.as_str()).await,
            None => Ok(None),
        }
    }

    /// Finds a client, enabled or not, with its URI allowlists.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn find_client(
        &mut self,
        id: &str,
    ) -> Result<Option<StoredOidcClient>, DatabaseError> {
        Ok(self.clients(Some(id), None).await?.pop())
    }

    /// The names of those of `clients` that aren't deleted, by client.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn client_names(
        &mut self,
        clients: &[ClientId],
    ) -> Result<HashMap<ClientId, String>, DatabaseError> {
        let ids: Vec<_> = clients.iter().map(ToString::to_string).collect();
        let rows = run!(
            self,
            fetch_all,
            sqlx::query!(
                r#"SELECT id AS "id: ClientId", display_name
                FROM oidc_clients WHERE id = ANY($1) AND display_name <> ''"#,
                &ids,
            )
        )?;
        Ok(rows
            .into_iter()
            .map(|row| (row.id, row.display_name))
            .collect())
    }

    /// Lists every client, enabled, disabled or deleted, by ID.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn list_clients(&mut self) -> Result<Vec<StoredOidcClient>, DatabaseError> {
        self.clients(None, None).await
    }

    /// Lists the clients `owner` manages, deleted ones aside, by ID.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn list_owned_clients(
        &mut self,
        owner: UserId,
    ) -> Result<Vec<StoredOidcClient>, DatabaseError> {
        self.clients(None, Some(owner)).await
    }

    /// The client with ID `id`, or every client when `id` is `None`, by ID. With
    /// an `owner`, only the live clients it manages.
    async fn clients(
        &mut self,
        id: Option<&str>,
        owner: Option<UserId>,
    ) -> Result<Vec<StoredOidcClient>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                StoredOidcClient,
                r#"SELECT
                    c.id AS "id: ClientId", c.display_name, c.client_type AS "kind: ClientKind",
                    c.enabled, c.grant_types AS "grant_types: JsonArray<GrantType>", c.trusted,
                    c.require_pushed_authorization_requests, c.backchannel_logout_uri,
                    c.created_at, c.updated_at,
                    CASE WHEN c.owner_id IS NOT NULL THEN ROW(c.owner_id, (
                        SELECT handle FROM handles
                        WHERE user_id = c.owner_id AND released_at IS NULL
                    )) END AS "owner: AccountRef",
                    c.created_via AS "created_via: CreatedVia",
                    c.initial_token_id AS "registration_token_id: TokenId",
                    c.last_used_at, c.deleted_at, c.suspended_at,
                    c.registration_policy AS "registration_policy: RegistrationPolicy",
                    c.allowed_scopes AS "allowed_scopes: JsonArray<String>",
                    (
                        SELECT COALESCE(
                            jsonb_agg(
                                jsonb_build_object('resource', api.identifier, 'scopes', a.scopes)
                                ORDER BY api.identifier
                            ),
                            '[]'
                        )
                        FROM client_resource_access a
                        JOIN resources api ON api.id = a.resource_id
                        WHERE a.client_id = c.id
                    ) AS "resources!: JsonArray<ClientResource>",
                    COALESCE(
                        jsonb_agg(r.uri ORDER BY r.uri) FILTER (WHERE r.kind = 'authorization'),
                        '[]'::jsonb
                    ) AS "redirect_uris!: JsonArray<String>",
                    COALESCE(
                        jsonb_agg(r.uri ORDER BY r.uri) FILTER (WHERE r.kind = 'post_logout'),
                        '[]'::jsonb
                    ) AS "post_logout_uris!: JsonArray<String>"
                FROM oidc_clients c
                LEFT JOIN oidc_redirect_uris r ON r.client_id = c.id
                WHERE ($1::text IS NULL OR c.id = $1)
                AND ($2::uuid IS NULL OR (c.owner_id = $2 AND c.deleted_at IS NULL))
                GROUP BY c.id
                ORDER BY c.id"#,
                id,
                owner.map(UserId::as_uuid),
            )
        )
    }

    /// Whether an enabled public client has an authorization redirect URI on
    /// `origin`, serialized as browsers send it in an `Origin` header.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn public_client_origin(&mut self, origin: &str) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                    SELECT 1
                    FROM oidc_redirect_uris r
                    JOIN oidc_clients c ON c.id = r.client_id
                    WHERE r.origin = $1
                    AND r.kind = 'authorization'
                    AND c.enabled
                    AND c.client_type = 'public'
                ) AS "allowed!""#,
                origin,
            )
        )
    }

    /// Adds a secret, by its SHA-256 digest, to a client.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the client does not exist or the query fails.
    pub async fn insert_client_secret(
        &mut self,
        id: &ClientId,
        digest: &[u8; 32],
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO oidc_client_secrets (id, client_id, secret_digest)
                VALUES ($1, $2, $3)",
                ClientSecretId::new().as_uuid(),
                id.as_str(),
                digest.as_slice(),
            )
        )?;
        Ok(())
    }

    /// Makes the client's secrets that still work stop at `now() + grace` at the
    /// latest, except the one whose digest is `keep`, and returns that time and
    /// whether any secret's end moved. An expired secret stays expired, and a
    /// secret that already stops earlier keeps its earlier end.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn cap_client_secrets(
        &mut self,
        id: &ClientId,
        grace: Duration,
        keep: Option<&[u8; 32]>,
    ) -> Result<(DateTime<Utc>, bool), DatabaseError> {
        let capped = run!(
            self,
            fetch_one,
            sqlx::query!(
                r#"WITH cap AS (SELECT now() + $2::bigint * interval '1 second' AS at),
                capped AS (
                    UPDATE oidc_client_secrets
                    SET expires_at = cap.at
                    FROM cap
                    WHERE client_id = $1
                    AND (expires_at IS NULL OR expires_at > cap.at)
                    AND secret_digest IS DISTINCT FROM $3
                    RETURNING 1
                )
                SELECT at AS "at!", EXISTS (SELECT 1 FROM capped) AS "capped!" FROM cap"#,
                id.as_str(),
                grace.num_seconds(),
                keep.map(<[u8; 32]>::as_slice),
            )
        )?;
        Ok((capped.at, capped.capped))
    }

    /// Whether the client has a secret with digest `digest` that no rotation has
    /// given an end yet.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn has_lasting_secret(
        &mut self,
        id: &ClientId,
        digest: &[u8; 32],
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                    SELECT 1 FROM oidc_client_secrets
                    WHERE client_id = $1 AND secret_digest = $2 AND expires_at IS NULL
                ) AS "lasting!""#,
                id.as_str(),
                digest.as_slice(),
            )
        )
    }

    /// The digests of the client's secrets that still work.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn active_secret_digests(&mut self, id: &str) -> Result<Vec<Vec<u8>>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_scalar!(
                "SELECT secret_digest
                FROM oidc_client_secrets
                WHERE client_id = $1
                AND (expires_at IS NULL OR expires_at > now())",
                id,
            )
        )
    }

    /// The client `id` as its admin page shows it, with its secrets, deleted or
    /// not, or `None` if no client ever had this ID.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if a query fails or a row is invalid.
    pub async fn client_detail(
        &mut self,
        id: &ClientId,
    ) -> Result<Option<ClientDetail>, DatabaseError> {
        let Some(client) = self.find_client(id.as_str()).await? else {
            return Ok(None);
        };
        let secrets = self.client_secrets(id).await?;
        let registration_access = self.registration_token(id.as_str()).await?.is_some();
        Ok(Some(ClientDetail {
            kind: client.kind,
            created_at: client.created_at,
            updated_at: client.updated_at,
            registration_access,
            client: client.into(),
            secrets: secrets.into_iter().map(Into::into).collect(),
        }))
    }

    /// Every secret of the client, expired ones included, oldest first.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn client_secrets(
        &mut self,
        id: &ClientId,
    ) -> Result<Vec<StoredClientSecret>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                StoredClientSecret,
                r#"SELECT id AS "id: ClientSecretId", created_at, expires_at
                FROM oidc_client_secrets
                WHERE client_id = $1
                ORDER BY created_at, id"#,
                id.as_str(),
            )
        )
    }

    /// Locks the approved related origins until the transaction ends, so approvals,
    /// which count the domains of every approved origin, run one at a time.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn lock_related_origins(&mut self) -> Result<(), DatabaseError> {
        self.executor.lock(LockKey::RelatedOrigins).await
    }

    /// Locks client deletions until the transaction ends, so they run one at a time.
    /// A deletion takes it before any account it locks.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn lock_client_deletions(&mut self) -> Result<(), DatabaseError> {
        self.executor.lock(LockKey::ClientDeletion).await
    }

    /// Share-locks client deletions until the transaction ends, so none runs
    /// meanwhile. A device's approval takes it before the account, so no device
    /// signs in to a client while its deletion ends the client's devices, and so
    /// does a change to an API, which locks its rows in another order.
    ///
    /// # Errors
    ///
    /// As [`Self::lock_client_deletions`].
    pub async fn share_client_deletions(&mut self) -> Result<(), DatabaseError> {
        self.executor.share(LockKey::ClientDeletion).await
    }

    /// Every approved related origin, by origin.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn related_origins(&mut self) -> Result<Vec<ApprovedOrigin>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                ApprovedOrigin,
                r#"SELECT
                    o.origin AS "origin: RelatedOrigin",
                    ROW(c.id, NULLIF(c.display_name, '')) AS "client!: ClientRef",
                    o.approved_at
                FROM client_webauthn_origins o JOIN oidc_clients c ON c.id = o.client_id
                ORDER BY o.origin"#,
            )
        )
    }

    /// Approves `origin` for client `id`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::Conflict`] if the origin is already approved, for
    /// this client or another, or another [`DatabaseError`] if the query fails.
    pub async fn approve_related_origin(
        &mut self,
        id: &ClientId,
        origin: &RelatedOrigin,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO client_webauthn_origins (origin, client_id) VALUES ($1, $2)",
                origin.as_str(),
                id.as_str(),
            )
        )?;
        Ok(())
    }

    /// Removes `origin` from client `id`'s approved origins, and returns whether it
    /// was approved for it.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn remove_related_origin(
        &mut self,
        id: &ClientId,
        origin: &RelatedOrigin,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "DELETE FROM client_webauthn_origins WHERE origin = $1 AND client_id = $2",
                origin.as_str(),
                id.as_str(),
            )
        )
    }

    /// The client whose pages on `origin`, serialized as browsers send it in an
    /// `Origin` header, may sign users in: an enabled, trusted client the origin
    /// is approved for. Its trust and redirect URIs may change after approval, so
    /// both are checked again here.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn related_origin_client(
        &mut self,
        origin: &str,
    ) -> Result<Option<ClientId>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                r#"SELECT c.id AS "id: ClientId"
                FROM client_webauthn_origins o
                JOIN oidc_clients c ON c.id = o.client_id
                WHERE o.origin = $1
                AND c.enabled
                AND c.trusted
                AND EXISTS (
                    SELECT 1
                    FROM oidc_redirect_uris r
                    WHERE r.client_id = c.id
                    AND r.kind = 'authorization'
                    AND r.origin = o.origin
                )"#,
                origin,
            )
        )
    }
}
