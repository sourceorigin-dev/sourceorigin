//! Initial access tokens for dynamic client registration.

use super::{
    ClientId, DatabaseError, JsonArray, OidcRepository, RepositoryExecutor, TokenId, UserId,
};
use crate::repositories::Unsigned;
use sourceorigin_common::{
    Handle,
    admin::{RegistrationToken, TokenClient},
};

impl OidcRepository<'_> {
    /// Stores an initial access token by its digest, valid for `seconds`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the insert fails.
    pub async fn create_initial_token(
        &mut self,
        id: TokenId,
        owner: Option<UserId>,
        digest: &[u8],
        label: &str,
        seconds: i32,
        uses: Option<i32>,
    ) -> Result<(), DatabaseError> {
        run!(self, execute, sqlx::query!(
            "INSERT INTO registration_tokens(id, owner_id, secret_digest, label, expires_at, remaining_uses)
             VALUES ($1, $2, $3, $4, now() + make_interval(secs => $5::integer), $6)",
             id.as_uuid(), owner.map(UserId::as_uuid), digest, label, seconds, uses,
        ))?;
        Ok(())
    }

    /// Lists initial access tokens for one account or all owners, newest first.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn initial_tokens(
        &mut self,
        owner: Option<UserId>,
    ) -> Result<Vec<RegistrationToken>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                RegistrationToken,
                r#"SELECT t.id AS "id: TokenId", t.owner_id AS "owner_id: UserId",
                h.handle AS "owner_handle?: Handle", t.label,
                t.created_at, t.expires_at, t.revoked_at, t.remaining_uses,
                (SELECT COALESCE(jsonb_agg(jsonb_build_object('id', c.id, 'name', c.display_name)
                         ORDER BY c.created_at, c.id), '[]')
                 FROM oidc_clients c WHERE c.initial_token_id = t.id) AS "clients!: JsonArray<TokenClient>"
            FROM registration_tokens t
            LEFT JOIN handles h ON h.user_id = t.owner_id AND h.released_at IS NULL
            WHERE $1::uuid IS NULL OR t.owner_id = $1
            ORDER BY t.created_at DESC, t.id DESC"#,
                owner.map(UserId::as_uuid),
            )
        )
    }

    /// How many of `owner`'s initial access tokens can still register a client.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn count_usable_initial_tokens(
        &mut self,
        owner: UserId,
    ) -> Result<u64, DatabaseError> {
        Ok(run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "count!: Unsigned" FROM registration_tokens
            WHERE owner_id = $1 AND revoked_at IS NULL
            AND expires_at > clock_timestamp() AND remaining_uses IS DISTINCT FROM 0"#,
                owner.as_uuid(),
            )
        )?
        .into())
    }

    /// Returns the ID and optional owner of the usable token matching `digest`.
    /// [`Self::consume_initial_token`] checks eligibility again under lock.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn initial_token(
        &mut self,
        digest: &[u8],
    ) -> Result<Option<(TokenId, Option<UserId>)>, DatabaseError> {
        let row = run!(
            self,
            fetch_optional,
            sqlx::query!(
                r#"SELECT id AS "id: TokenId", owner_id AS "owner_id: UserId"
            FROM registration_tokens WHERE secret_digest = $1 AND revoked_at IS NULL
            AND expires_at > clock_timestamp() AND remaining_uses IS DISTINCT FROM 0"#,
                digest,
            )
        )?;
        Ok(row.map(|row| (row.id, row.owner_id)))
    }

    /// Locks the new `client`, then token `id`, and links them, spending one use if limited.
    /// Returns false without spending a use if the token is unusable or the
    /// client is missing or already linked. Lock its owner first, if any.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] outside a transaction or if a query fails.
    pub async fn consume_initial_token(
        &mut self,
        id: TokenId,
        client: &ClientId,
    ) -> Result<bool, DatabaseError> {
        self.executor.require_transaction()?;
        run!(self, changed_one, sqlx::query!(
            "WITH target AS (
              SELECT id FROM oidc_clients WHERE id = $2 AND initial_token_id IS NULL FOR UPDATE
            ), used AS (
              UPDATE registration_tokens SET remaining_uses = remaining_uses - 1
              WHERE id = $1 AND revoked_at IS NULL AND expires_at > clock_timestamp()
                AND remaining_uses IS DISTINCT FROM 0 AND EXISTS (SELECT FROM target) RETURNING id
            ) UPDATE oidc_clients SET initial_token_id = used.id FROM used WHERE oidc_clients.id = $2",
            id.as_uuid(), client.as_str(),
        ))
    }

    /// Locks the owner's account, if any, then revokes the token. Supplying
    /// `owner` restricts revocation to that account's tokens.
    /// Returns the token’s optional owner.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] for an unknown, revoked or differently
    /// owned token, or another [`DatabaseError`] if the update fails.
    pub async fn revoke_initial_token(
        &mut self,
        id: TokenId,
        owner: Option<UserId>,
    ) -> Result<Option<UserId>, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"UPDATE registration_tokens SET revoked_at = now()
            WHERE id = $1 AND revoked_at IS NULL AND ($2::uuid IS NULL OR owner_id = $2)
              AND (owner_id IS NULL OR EXISTS (
                  SELECT FROM users WHERE id = registration_tokens.owner_id FOR NO KEY UPDATE
              ))
            RETURNING owner_id AS "owner_id: UserId""#,
                id.as_uuid(),
                owner.map(UserId::as_uuid),
            )
        )
    }

    /// Makes token `id` expire now: a fixture for expiry.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the update fails.
    #[cfg(any(test, feature = "test-util"))]
    pub async fn expire_initial_token(&mut self, id: TokenId) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE registration_tokens SET expires_at = clock_timestamp() WHERE id = $1",
                id.as_uuid(),
            )
        )?;
        Ok(())
    }
}
