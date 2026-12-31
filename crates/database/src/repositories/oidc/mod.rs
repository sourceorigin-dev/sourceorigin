//! Client registrations, authorization requests, codes and consent.

use super::{JsonArray, OidcRepository, RepositoryExecutor};
use crate::{DatabaseError, SessionAuthentication};
use chrono::{DateTime, Utc};
use sourceorigin_common::{
    ClientId, ClientRef, SessionId, TokenId, UserId,
    admin::{Consent, GrantedResource},
    protocol::{claims::Acr, oauth::Interaction},
};
use sqlx::types::Json;

sourceorigin_common::str_enum! {
    /// Purpose of a registered OIDC continuation.
    pub enum OidcRedirectKind {
        /// Receives the authorization code.
        Authorization = "authorization",
        /// Receives the browser after RP-initiated logout.
        PostLogout = "post_logout",
    }
}

/// An app that keeps access to an account, as [`OidcRepository::list_apps`]
/// finds it: its consents and live refresh grants, merged.
#[derive(Clone, Debug)]
pub struct StoredApp {
    /// The client.
    pub client_id: ClientId,
    /// The name its consent screen shows.
    pub name: String,
    /// Whether it is first-party, signing in without the consent screen.
    pub trusted: bool,
    /// What the account consented to or granted it.
    pub scopes: Vec<String>,
    /// The resources it has tokens for, each with the scopes of it granted.
    pub resources: Vec<GrantedResource>,
    /// Whether it holds a refresh grant, so it can act while the user is away.
    pub offline: bool,
}

/// A validated authorization request, stored while the user logs in and
/// consents. A pushed one waits for the browser to claim it first.
#[derive(Clone, Debug)]
pub struct InsertAuthorizationRequest {
    /// Request identifier.
    pub id: TokenId,
    /// Digest of the request secret: the browser's, or the `request_uri`'s for a
    /// pushed request.
    pub secret_digest: Vec<u8>,
    /// Whether the client pushed the request (RFC 9126), so the browser must claim
    /// it with [`OidcRepository::claim_pushed_authorization_request`].
    pub pushed: bool,
    /// Fingerprint of the digest key that made `secret_digest`.
    pub digest_key: String,
    /// Requesting client.
    pub client_id: ClientId,
    /// Registered redirect URI to answer on.
    pub redirect_uri: String,
    /// The client's opaque `state` parameter, if it sent one.
    pub client_state: Option<String>,
    /// The client's `nonce` parameter, echoed in the ID token.
    pub nonce: Option<String>,
    /// PKCE `S256` code challenge; `None` when a confidential client sent none.
    pub pkce_challenge: Option<String>,
    /// Requested scopes.
    pub scopes: Vec<String>,
    /// Requested token audience.
    pub audience: String,
    /// The pages `prompt` forces or forbids.
    pub interaction: Interaction,
    /// `max_age` in seconds since the last authentication.
    pub max_age: Option<i64>,
    /// Account the client asked for, kept across login and consent.
    pub hinted_user_id: Option<UserId>,
    /// Class the session must reach, chosen from `acr_values`.
    pub target_acr: Option<Acr>,
    /// When the request stops being accepted.
    pub expires_at: DateTime<Utc>,
}

/// A [`query_record!`] returning [`StoredAuthorizationRequest`]s, read as `r`,
/// with their client as `c`. A pushed request started when the browser claimed
/// it, any other when it was created.
macro_rules! authorization_requests {
    ($($query:tt)*) => {
        query_record!(
            StoredAuthorizationRequest,
            r#"r.id AS "id: TokenId", r.pushed, r.client_id AS "client_id: ClientId",
            c.display_name AS client_display_name,
            r.redirect_uri, r.client_state, r.nonce, r.pkce_challenge,
            r.scopes AS "scopes: JsonArray<String>", r.audience,
            r.interaction AS "interaction: Interaction", r.max_age,
            r.hinted_user_id AS "hinted_user_id: UserId",
            r.target_acr AS "target_acr: Acr",
            COALESCE(r.claimed_at, r.created_at) AS "started_at!""#,
            $($query)*
        )
    };
}

/// A pending authorization request. Whether its client's current policy still
/// allows it is the caller's to check.
#[derive(Clone, Debug)]
pub struct StoredAuthorizationRequest {
    /// Request identifier.
    pub id: TokenId,
    /// Whether the client pushed it (RFC 9126), rather than the browser bringing
    /// its parameters.
    pub pushed: bool,
    /// Requesting client.
    pub client_id: ClientId,
    /// The client's current consent-screen name.
    pub client_display_name: String,
    /// Registered redirect URI to answer on.
    pub redirect_uri: String,
    /// The client's opaque `state` parameter, if it sent one.
    pub client_state: Option<String>,
    /// The client's `nonce` parameter.
    pub nonce: Option<String>,
    /// PKCE `S256` code challenge; `None` when a confidential client sent none.
    pub pkce_challenge: Option<String>,
    /// Requested scopes.
    pub scopes: Vec<String>,
    /// Requested token audience.
    pub audience: String,
    /// The pages `prompt` forces or forbids.
    pub interaction: Interaction,
    /// `max_age` in seconds since the last authentication.
    pub max_age: Option<i64>,
    /// Account the client asked for.
    pub hinted_user_id: Option<UserId>,
    /// Class the session must reach, chosen from `acr_values`.
    pub target_acr: Option<Acr>,
    /// When the browser arrived with the request: when it was stored, or claimed
    /// if pushed. Only a sign-in since then is fresh.
    pub started_at: DateTime<Utc>,
}

/// A single-use authorization code, bound to its client, redirect URI, PKCE
/// challenge and session.
#[derive(Clone, Debug)]
pub struct InsertAuthorizationCode {
    /// Code identifier.
    pub id: TokenId,
    /// Digest of the code secret.
    pub secret_digest: Vec<u8>,
    /// Fingerprint of the digest key that made `secret_digest`.
    pub digest_key: String,
    /// Client the code was issued to.
    pub client_id: ClientId,
    /// Authorizing account.
    pub user_id: UserId,
    /// Session that authorized the code.
    pub session_id: SessionId,
    /// Redirect URI the code was delivered to.
    pub redirect_uri: String,
    /// PKCE `S256` code challenge; `None` when a confidential client sent none.
    pub pkce_challenge: Option<String>,
    /// The client's `nonce` parameter.
    pub nonce: Option<String>,
    /// Granted scopes.
    pub scopes: Vec<String>,
    /// Granted token audience.
    pub audience: String,
    /// How the session had authenticated when the code was issued.
    pub authentication: SessionAuthentication,
    /// When the code stops being accepted.
    pub expires_at: DateTime<Utc>,
}

/// A code locked by [`OidcRepository::lock_code`] or taken by
/// [`OidcRepository::consume_code`]. The caller checks the client, redirect URI and
/// PKCE verifier against the locked code before consuming it.
#[derive(Clone, Debug)]
pub struct ConsumedAuthorizationCode {
    /// Code identifier, recorded on the refresh family the exchange creates.
    pub id: TokenId,
    /// Client the code was issued to.
    pub client_id: ClientId,
    /// Authorizing account.
    pub user_id: UserId,
    /// Session that authorized the code.
    pub session_id: SessionId,
    /// Redirect URI the code was delivered to.
    pub redirect_uri: String,
    /// PKCE `S256` code challenge; `None` when a confidential client sent none.
    pub pkce_challenge: Option<String>,
    /// The client's `nonce` parameter.
    pub nonce: Option<String>,
    /// Granted scopes.
    pub scopes: Vec<String>,
    /// Granted token audience.
    pub audience: String,
    /// How the session had authenticated when the code was issued.
    pub authentication: SessionAuthentication,
}

/// A [`query_record!`] returning [`ConsumedAuthorizationCode`]s, read as `c`.
macro_rules! authorization_codes {
    ($($query:tt)*) => {
        query_record!(
            ConsumedAuthorizationCode,
            r#"c.id AS "id: TokenId", c.client_id AS "client_id: ClientId",
            c.user_id AS "user_id: UserId",
            c.session_id AS "session_id: SessionId", c.redirect_uri, c.pkce_challenge,
            c.nonce, c.scopes AS "scopes: JsonArray<String>", c.audience,
            c.authentication AS "authentication: SessionAuthentication""#,
            $($query)*
        )
    };
}

/// Why [`OidcRepository::consume_code`] could not redeem a code.
#[derive(Debug, thiserror::Error)]
pub enum CodeRedemptionError {
    /// The database failed.
    #[error(transparent)]
    Database(#[from] DatabaseError),
    /// The code is unknown or expired, or its session or account no longer
    /// allows it.
    #[error("the authorization code is invalid")]
    Invalid,
    /// The code was already redeemed; any refresh families issued from it are
    /// now revoked.
    #[error("the authorization code was replayed")]
    Replay {
        /// Account whose grant was revoked.
        user_id: UserId,
        /// The refresh families this replay revoked; empty if the code produced
        /// none, or they were already revoked.
        revoked_families: Vec<TokenId>,
    },
}

impl OidcRepository<'_> {
    /// Stores an authorization request.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the insert fails, e.g. for an unknown client.
    pub async fn insert_authorization_request(
        &mut self,
        input: &InsertAuthorizationRequest,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO authorization_requests (
                    id, secret_digest, client_id, redirect_uri, client_state,
                    nonce, pkce_challenge, scopes, audience, interaction,
                    max_age, expires_at, hinted_user_id, target_acr, pushed, digest_key
                ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13, $14, $15, $16)",
                input.id.as_uuid(),
                input.secret_digest,
                input.client_id.as_str(),
                input.redirect_uri,
                input.client_state,
                input.nonce,
                input.pkce_challenge,
                Json(&input.scopes) as _,
                input.audience,
                input.interaction.as_str(),
                input.max_age,
                input.expires_at,
                input.hinted_user_id.map(UserId::as_uuid),
                input.target_acr.map(Acr::as_str),
                input.pushed,
                input.digest_key,
            )
        )?;
        Ok(())
    }

    /// Claims a pushed request for the browser, once: it must be `client`'s, and
    /// neither claimed nor expired, and its digest any of `digests`, one per
    /// accepted digest key. Its secret becomes `new_digest`, made by the digest key
    /// `new_digest_key`, so the `request_uri` stops working, and it now expires at
    /// `expires_at`. Returns `None` if no such request exists.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn claim_pushed_authorization_request(
        &mut self,
        id: TokenId,
        digests: &[Vec<u8>],
        client: &str,
        new_digest: &[u8],
        new_digest_key: &str,
        expires_at: DateTime<Utc>,
    ) -> Result<Option<StoredAuthorizationRequest>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            authorization_requests!(
                r#"UPDATE authorization_requests r
                SET claimed_at = now(), secret_digest = $4, digest_key = $5, expires_at = $6
                FROM oidc_clients c
                WHERE r.id = $1
                AND r.secret_digest = ANY($2)
                AND r.client_id = $3
                AND r.pushed
                AND r.claimed_at IS NULL
                AND r.consumed_at IS NULL
                AND r.expires_at > now()
                AND c.id = r.client_id
                AND c.enabled
                RETURNING"#,
                "",
                id.as_uuid(),
                digests,
                client,
                new_digest,
                new_digest_key,
                expires_at,
            )
        )
    }

    /// Finds an unconsumed, unexpired request by its id and secret digest, which
    /// may be any of `digests`: one per accepted digest key. A pushed request must
    /// be claimed first. Whether its client still allows it is the caller's to
    /// check.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn find_authorization_request(
        &mut self,
        id: TokenId,
        digests: &[Vec<u8>],
    ) -> Result<Option<StoredAuthorizationRequest>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            authorization_requests!(
                "SELECT",
                "FROM authorization_requests r
                JOIN oidc_clients c ON c.id = r.client_id
                WHERE r.id = $1
                AND r.secret_digest = ANY($2)
                AND r.consumed_at IS NULL
                AND r.expires_at > now()
                AND (NOT r.pushed OR r.claimed_at IS NOT NULL)",
                id.as_uuid(),
                digests,
            )
        )
    }

    /// Consumes a request. A pushed request must be claimed first. Whether its
    /// client still allows it is the caller's to check, with the client
    /// share-locked, before the transaction commits.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if no such request exists, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn consume_authorization_request(
        &mut self,
        id: TokenId,
        digests: &[Vec<u8>],
    ) -> Result<StoredAuthorizationRequest, DatabaseError> {
        run!(
            self,
            fetch_one,
            authorization_requests!(
                "UPDATE authorization_requests r
                SET consumed_at = now()
                FROM oidc_clients c
                WHERE r.id = $1
                AND r.secret_digest = ANY($2)
                AND r.consumed_at IS NULL
                AND r.expires_at > now()
                AND (NOT r.pushed OR r.claimed_at IS NOT NULL)
                AND c.id = r.client_id
                RETURNING",
                "",
                id.as_uuid(),
                digests,
            )
        )
    }

    /// Stores an issued authorization code.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the insert fails.
    pub async fn insert_code(
        &mut self,
        input: &InsertAuthorizationCode,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO authorization_codes (
                    id, secret_digest, client_id, user_id, session_id, redirect_uri,
                    pkce_challenge, nonce, scopes, audience, expires_at, authentication, digest_key
                ) VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, $11, $12, $13)",
                input.id.as_uuid(),
                input.secret_digest,
                input.client_id.as_str(),
                input.user_id.as_uuid(),
                input.session_id.as_uuid(),
                input.redirect_uri,
                input.pkce_challenge,
                input.nonce,
                Json(&input.scopes) as _,
                input.audience,
                input.expires_at,
                Json(&input.authentication) as _,
                input.digest_key,
            )
        )?;
        Ok(())
    }

    /// The account a code matching `id` and one of `digests` was issued to, read
    /// without a lock: a code's account never changes, so an exchange locks the
    /// account before it consumes the code.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn code_user(
        &mut self,
        id: TokenId,
        digests: &[Vec<u8>],
    ) -> Result<Option<UserId>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                r#"SELECT user_id AS "user_id: UserId"
                FROM authorization_codes
                WHERE id = $1 AND secret_digest = ANY($2)"#,
                id.as_uuid(),
                digests,
            )
        )
    }

    /// Consumes an unexpired code once, while its session and account are still active. Whether
    /// its client still allows it is the caller's to check, with the client share-locked.
    ///
    /// Redeeming a consumed code as the authenticated `client_id` it was issued to is a replay
    /// (RFC 6749 section 4.1.2): the refresh families issued from it are revoked in this
    /// transaction, which the caller commits even though the exchange fails.
    ///
    /// # Errors
    ///
    /// Returns [`CodeRedemptionError::Replay`] after revoking the code's refresh families,
    /// [`CodeRedemptionError::Invalid`] if the code is otherwise not usable, or
    /// [`CodeRedemptionError::Database`] outside a transaction or if a query fails.
    pub async fn consume_code(
        &mut self,
        id: TokenId,
        digests: &[Vec<u8>],
        client_id: &ClientId,
    ) -> Result<ConsumedAuthorizationCode, CodeRedemptionError> {
        self.executor.require_transaction()?;
        let code = run!(
            self,
            fetch_optional,
            authorization_codes!(
                "UPDATE authorization_codes c
                SET consumed_at = now()
                FROM sessions s, users u
                WHERE c.id = $1
                AND c.secret_digest = ANY($2)
                AND c.consumed_at IS NULL
                AND c.expires_at > now()
                AND s.id = c.session_id
                AND s.revoked_at IS NULL
                AND s.expires_at > now()
                AND u.id = c.user_id
                AND u.status = 'active'
                RETURNING",
                "",
                id.as_uuid(),
                digests,
            )
        )?;
        match code {
            Some(code) => Ok(code),
            None => Err(
                match self.revoke_replayed_code(id, digests, client_id).await? {
                    Some((user_id, revoked_families)) => CodeRedemptionError::Replay {
                        user_id,
                        revoked_families,
                    },
                    None => CodeRedemptionError::Invalid,
                },
            ),
        }
    }

    /// The unconsumed, unexpired code matching `id` and one of `digests`, its row
    /// locked until the transaction ends, so the caller checks its client, redirect
    /// and verifier before [`Self::consume_code`] or [`Self::expire_code`] decides
    /// it, and no other redemption of it runs meanwhile. Lock the account first.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn lock_code(
        &mut self,
        id: TokenId,
        digests: &[Vec<u8>],
    ) -> Result<Option<ConsumedAuthorizationCode>, DatabaseError> {
        self.executor.require_transaction()?;
        run!(
            self,
            fetch_optional,
            authorization_codes!(
                "SELECT",
                "FROM authorization_codes c
                WHERE c.id = $1
                AND c.secret_digest = ANY($2)
                AND c.consumed_at IS NULL
                AND c.expires_at > now()
                FOR UPDATE",
                id.as_uuid(),
                digests,
            )
        )
    }

    /// Expires code `id`, locked with [`Self::lock_code`], so a code whose
    /// redemption failed is never redeemed: `-infinity` is past for every
    /// transaction, however early it began. Consuming it instead would record its
    /// client as holding tokens from the session, and so tell it of the session's
    /// logout, though nothing was issued.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn expire_code(&mut self, id: TokenId) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE authorization_codes SET expires_at = '-infinity' WHERE id = $1",
                id.as_uuid(),
            )
        )?;
        Ok(())
    }

    /// Revokes the refresh families issued from an already consumed code and
    /// returns its account and the families it revoked, or `None` if `id`,
    /// `digests` and `client_id` match no
    /// consumed code. Matching the secret digest and client means neither a guessed
    /// code ID nor a leaked code presented by another client can revoke a grant.
    async fn revoke_replayed_code(
        &mut self,
        id: TokenId,
        digests: &[Vec<u8>],
        client_id: &ClientId,
    ) -> Result<Option<(UserId, Vec<TokenId>)>, DatabaseError> {
        let Some(code) = run!(
            self,
            fetch_optional,
            sqlx::query!(
                r#"SELECT user_id AS "user_id: UserId", consumed_at IS NOT NULL AS "consumed!"
                FROM authorization_codes
                WHERE id = $1
                AND secret_digest = ANY($2)
                AND client_id = $3
                FOR SHARE"#,
                id.as_uuid(),
                digests,
                client_id.as_str(),
            )
        )?
        .filter(|code| code.consumed) else {
            return Ok(None);
        };
        let revoked = run!(
            self,
            fetch_all,
            sqlx::query_scalar!(
                r#"WITH locked AS (
                    SELECT id FROM refresh_token_families
                    WHERE authorization_code_id = $1 AND revoked_at IS NULL
                    ORDER BY id
                    FOR UPDATE
                )
                UPDATE refresh_token_families f
                SET revoked_at = now()
                FROM locked
                WHERE f.id = locked.id AND f.revoked_at IS NULL
                RETURNING f.id AS "id: TokenId""#,
                id.as_uuid(),
            )
        )?;
        Ok(Some((code.user_id, revoked)))
    }

    /// Reports whether the user already consented to all of `scopes` for this
    /// client and audience.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn consented(
        &mut self,
        user: UserId,
        client: &ClientId,
        audience: &str,
        scopes: &[String],
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT EXISTS (
                    SELECT
                    FROM oidc_consents
                    WHERE user_id = $1
                    AND client_id = $2
                    AND audience = $3
                    AND scopes @> $4
                ) AS "consented!""#,
                user.as_uuid(),
                client.as_str(),
                audience,
                Json(scopes) as _,
            )
        )
    }

    /// The generation of the grant that covers `scopes`: the user's explicit
    /// approval if it does, which outlasts the app's trust, or else a trusted app's
    /// implicit one, made on first use. `None` without either.
    ///
    /// # Errors
    /// Returns a database error if the query fails.
    pub async fn grant_generation(
        &mut self,
        user: UserId,
        client: &ClientId,
        audience: &str,
        scopes: &[String],
    ) -> Result<Option<TokenId>, DatabaseError> {
        let covering = self.covering_grant(user, client, audience, scopes).await?;
        if covering.is_some() {
            return Ok(covering);
        }
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO oidc_implicit_grants (user_id, client_id, resource_id, scopes)
                SELECT $1, c.id, r.id, $4
                FROM oidc_clients c
                JOIN client_resource_access a ON a.client_id = c.id
                JOIN resources r ON r.id = a.resource_id
                WHERE c.id = $2 AND c.trusted AND r.identifier = $3
                ON CONFLICT (user_id, client_id, resource_id) DO UPDATE SET scopes = (
                    SELECT jsonb_agg(DISTINCT value)
                    FROM jsonb_array_elements(oidc_implicit_grants.scopes || EXCLUDED.scopes)
                )",
                user.as_uuid(),
                client.as_str(),
                audience,
                Json(scopes) as _,
            )
        )?;
        self.covering_grant(user, client, audience, scopes).await
    }

    /// The generation of the usable grant that covers `scopes`, an explicit one
    /// first.
    async fn covering_grant(
        &mut self,
        user: UserId,
        client: &ClientId,
        audience: &str,
        scopes: &[String],
    ) -> Result<Option<TokenId>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                r#"SELECT g.generation AS "generation!: TokenId"
                FROM oidc_grants g JOIN oidc_clients c ON c.id = g.client_id
                WHERE g.user_id = $1 AND g.client_id = $2 AND g.audience = $3
                    AND g.scopes @> $4 AND (NOT g.implicit OR c.trusted)
                ORDER BY g.implicit LIMIT 1"#,
                user.as_uuid(),
                client.as_str(),
                audience,
                Json(scopes) as _
            )
        )
    }

    /// The expiry of the original session if it and the grant are still active.
    ///
    /// # Errors
    /// Returns a database error if the query fails.
    pub async fn active_grant(
        &mut self,
        user: UserId,
        session: SessionId,
        client: &ClientId,
        audience: &str,
        generation: TokenId,
        family: Option<TokenId>,
    ) -> Result<Option<DateTime<Utc>>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                "SELECT s.expires_at FROM oidc_grants g
                JOIN users u ON u.id = g.user_id AND u.status = 'active'
                JOIN sessions s ON s.user_id = u.id AND s.id = $2
                JOIN oidc_clients c ON c.id = g.client_id AND c.enabled
                JOIN resources r ON r.identifier = g.audience
                JOIN client_resource_access a ON a.resource_id = r.id AND a.client_id = c.id
                WHERE g.user_id = $1 AND g.client_id = $3 AND g.audience = $4 AND g.generation = $5
                    AND (NOT g.implicit OR c.trusted)
                    AND s.revoked_at IS NULL AND s.expires_at > now()
                    AND ($6::uuid IS NULL OR EXISTS (
                        SELECT FROM refresh_token_families f
                        WHERE f.id = $6 AND f.revoked_at IS NULL AND f.user_id = u.id
                            AND f.client_id = c.id AND f.session_id = s.id AND f.audience = g.audience
                    ))",
                user.as_uuid(),
                session.as_uuid(),
                client.as_str(),
                audience,
                generation.as_uuid(),
                family.map(TokenId::as_uuid)
            )
        )
    }

    /// Lists the user's remembered consents, by client and audience.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn list_consents(&mut self, user: UserId) -> Result<Vec<Consent>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                Consent,
                r#"SELECT ROW(c.id, NULLIF(c.display_name, '')) AS "client!: ClientRef",
                    g.audience AS "audience!", g.implicit AS "implicit!",
                    g.scopes AS "scopes!: JsonArray<String>"
                FROM oidc_grants g JOIN oidc_clients c ON c.id = g.client_id
                WHERE g.user_id = $1
                ORDER BY g.client_id, g.audience, g.implicit"#,
                user.as_uuid(),
            )
        )
    }

    /// Adds `scopes` to the user's consent for this client and audience.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn save_consent(
        &mut self,
        user: UserId,
        client: &ClientId,
        audience: &str,
        scopes: &[String],
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO oidc_consents (user_id, client_id, audience, scopes)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT (user_id, client_id, audience) DO UPDATE SET scopes = (
                    SELECT jsonb_agg(DISTINCT value)
                    FROM jsonb_array_elements(oidc_consents.scopes || EXCLUDED.scopes)
                ) WHERE NOT oidc_consents.scopes @> EXCLUDED.scopes",
                user.as_uuid(),
                client.as_str(),
                audience,
                Json(scopes) as _,
            )
        )?;
        Ok(())
    }

    /// Withdraws the user's consents to `client`, or to every client when `None`,
    /// and returns the clients they were given to, each once.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn revoke_consents(
        &mut self,
        user: UserId,
        client: Option<&ClientId>,
    ) -> Result<Vec<ClientId>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_scalar!(
                r#"WITH revoked AS (
                    DELETE FROM oidc_consents c
                    USING (
                        SELECT client_id, audience FROM oidc_consents
                        WHERE user_id = $1 AND ($2::TEXT IS NULL OR client_id = $2)
                        ORDER BY client_id, audience
                        FOR UPDATE
                    ) held
                    WHERE c.user_id = $1
                    AND (c.client_id, c.audience) = (held.client_id, held.audience)
                    RETURNING c.client_id
                ),
                implicit AS (
                    DELETE FROM oidc_implicit_grants g
                    USING (
                        SELECT client_id, resource_id FROM oidc_implicit_grants
                        WHERE user_id = $1 AND ($2::TEXT IS NULL OR client_id = $2)
                        ORDER BY client_id, resource_id
                        FOR UPDATE
                    ) held
                    WHERE g.user_id = $1
                    AND (g.client_id, g.resource_id) = (held.client_id, held.resource_id)
                    RETURNING g.client_id
                )
                SELECT client_id AS "client_id!: ClientId"
                FROM (SELECT * FROM revoked UNION SELECT * FROM implicit) ended
                ORDER BY 1"#,
                user.as_uuid(),
                client.map(ClientId::as_str),
            )
        )
    }

    /// Expires the user's unredeemed codes for `client`, in ID order, under the
    /// account lock the caller holds. An exchange locks the account before its
    /// code, so none is mid-exchange here; a code another transaction still holds,
    /// such as cleanup's, is skipped rather than waited for. Codes this
    /// transaction already sees expired are included, and all expire at
    /// `-infinity`: an exchange whose transaction started earlier, and waits for
    /// the account, reads expiry against its own earlier `now()`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn expire_codes(
        &mut self,
        user: UserId,
        client: &ClientId,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "WITH free AS (
                    SELECT id FROM authorization_codes
                    WHERE user_id = $1
                    AND client_id = $2
                    AND consumed_at IS NULL
                    ORDER BY id
                    FOR UPDATE SKIP LOCKED
                )
                UPDATE authorization_codes c
                SET expires_at = '-infinity'
                FROM free
                WHERE c.id = free.id",
                user.as_uuid(),
                client.as_str(),
            )
        )?;
        Ok(())
    }

    /// Lists the enabled clients the user consented to, or whose refresh grant
    /// from a live session still works, by name: the apps that keep access to
    /// the account. A trusted client the user only signed in to holds nothing
    /// that outlives its access tokens, so it is not listed; one that used an
    /// API for the user is listed while it stays trusted. A refresh grant for an
    /// API is listed only while the client is trusted or a consent covers it.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn list_apps(&mut self, user: UserId) -> Result<Vec<StoredApp>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                StoredApp,
                r#"WITH granted AS (
                    SELECT g.client_id, g.audience, g.scopes, FALSE AS refresh
                    FROM oidc_grants g JOIN oidc_clients c ON c.id = g.client_id
                    WHERE g.user_id = $1 AND (NOT g.implicit OR c.trusted)
                    UNION ALL
                    SELECT f.client_id, f.audience, f.scopes, TRUE
                    FROM refresh_token_families f
                    JOIN sessions session ON session.id = f.session_id
                    JOIN oidc_clients c ON c.id = f.client_id
                    WHERE f.user_id = $1
                    AND f.revoked_at IS NULL
                    AND session.revoked_at IS NULL
                    AND session.expires_at > now()
                    AND (f.audience = f.client_id OR c.trusted OR EXISTS (
                        SELECT FROM oidc_consents g
                        WHERE g.user_id = f.user_id AND g.client_id = f.client_id
                            AND g.audience = f.audience AND g.scopes @> f.scopes
                    ))
                )
                SELECT
                    c.id AS "client_id!: ClientId", c.display_name AS "name!", c.trusted AS "trusted!",
                    COALESCE(
                        jsonb_agg(DISTINCT s.scope) FILTER (WHERE s.scope IS NOT NULL),
                        '[]'
                    ) AS "scopes!: JsonArray<String>",
                    COALESCE(
                        (
                            SELECT jsonb_agg(api.granted ORDER BY api.granted->>'display_name')
                            FROM (
                                SELECT jsonb_build_object(
                                    'identifier', r.identifier,
                                    'display_name', r.display_name,
                                    'delegations', delegated_scopes(
                                        r.id,
                                        array_agg(DISTINCT d.name) FILTER (WHERE a.scopes ? d.name)
                                    ),
                                    'scopes', COALESCE(
                                        jsonb_agg(DISTINCT jsonb_build_object(
                                            'name', d.name, 'description', d.description
                                        )) FILTER (WHERE d.name IS NOT NULL),
                                        '[]'::jsonb
                                    )
                                ) AS granted
                                FROM granted own
                                JOIN resources r ON r.identifier = own.audience
                                LEFT JOIN resource_scopes d
                                    ON d.resource_id = r.id AND own.scopes ? d.name
                                LEFT JOIN client_resource_access a
                                    ON a.resource_id = r.id AND a.client_id = c.id
                                WHERE own.client_id = c.id
                                GROUP BY r.id
                            ) api
                        ),
                        '[]'::jsonb
                    ) AS "resources!: JsonArray<GrantedResource>",
                    bool_or(g.refresh) AS "offline!"
                FROM granted g
                JOIN oidc_clients c ON c.id = g.client_id
                LEFT JOIN LATERAL jsonb_array_elements_text(g.scopes) AS s(scope) ON TRUE
                WHERE c.enabled
                GROUP BY c.id, c.display_name, c.trusted
                ORDER BY c.display_name, c.id"#,
                user.as_uuid(),
            )
        )
    }

    /// Returns the user's verified email for the `email` claim, preferring the
    /// primary address.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn primary_email(&mut self, user: UserId) -> Result<Option<String>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_scalar!(
                "SELECT normalized_email
                FROM user_emails
                WHERE user_id = $1
                AND verified_at IS NOT NULL
                ORDER BY is_primary DESC, created_at
                LIMIT 1",
                user.as_uuid(),
            )
        )
    }

    /// The clients that received tokens from `session`, registered a back-channel
    /// logout URI and aren't deleted, with the session's account. A trigger records
    /// each client when it redeems a code.
    pub(crate) async fn logout_clients(
        &mut self,
        session: SessionId,
    ) -> Result<Vec<LogoutClient>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                LogoutClient,
                r#"SELECT
                    c.id AS "client_id: ClientId",
                    c.backchannel_logout_uri AS "backchannel_logout_uri!",
                    s.user_id AS "user_id: UserId"
                FROM oidc_session_clients sc
                JOIN oidc_clients c ON c.id = sc.client_id
                JOIN sessions s ON s.id = sc.session_id
                WHERE sc.session_id = $1
                AND c.backchannel_logout_uri IS NOT NULL
                AND c.deleted_at IS NULL
                ORDER BY c.id"#,
                session.as_uuid(),
            )
        )
    }
}

/// A client to send a logout token to when a session it holds tokens from ends.
pub(crate) struct LogoutClient {
    /// The client.
    pub(crate) client_id: ClientId,
    /// Where it receives logout tokens.
    pub(crate) backchannel_logout_uri: String,
    /// The session's account, the token's `sub`.
    pub(crate) user_id: UserId,
}
/// Client registrations, secrets and the origins of public clients.
mod clients;
mod initial_tokens;
pub use clients::{ClientDeletionLocked, OwnedClientCounts, StoredClientSecret, StoredOidcClient};
/// Device authorizations and their polls.
mod device;
pub use device::{
    DeviceAuthorizationState, InsertDeviceAuthorization, PendingDeviceAuthorization,
    PolledDeviceAuthorization,
};
/// Database-backed client registration and migration scenarios.
#[cfg(test)]
mod tests;
