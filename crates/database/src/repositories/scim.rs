//! SCIM targets, the apps auth pushes accounts to over SCIM 2.0, and the SCIM
//! User each account is at each of them. See the SCIM section of
//! `docs/dev/architecture/delivery-queue.md`.

use super::{JsonArray, RepositoryExecutor, ScimRepository, Unsigned};
use crate::DatabaseError;
use serde_json::Value;
use sourceorigin_common::{
    AccountStatus, ClientId, Handle, UserId,
    admin::{ScimDeprovision, ScimTarget},
};

/// A target to set: where its app's SCIM endpoint is, the token it takes, sealed,
/// and what becomes of an account the app may no longer have.
#[derive(Clone, Debug)]
pub struct InsertScimTarget<'a> {
    /// The app's SCIM base URL, which `/Users` follows.
    pub base_url: &'a str,
    /// The bearer token, sealed under the key-encryption key.
    pub sealed_token: &'a [u8],
    /// What becomes of an account the app may no longer have.
    pub deprovision: ScimDeprovision,
}

/// Where a SCIM delivery for an account goes: an enabled target the account holds
/// a consent for, or was pushed to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScimDestination {
    /// The target's client.
    pub client_id: ClientId,
    /// The account.
    pub user_id: UserId,
    /// The target's base URL, when the delivery was created.
    pub base_url: String,
}

/// Everything one SCIM send reads: the target as it is now, the account as it is
/// now, and what the app last acknowledged of it.
#[derive(Clone, Debug)]
pub struct ScimState {
    /// The target's base URL now.
    pub base_url: String,
    /// The bearer token, sealed under the key-encryption key.
    pub sealed_token: Vec<u8>,
    /// What becomes of an account the app may no longer have.
    pub deprovision: ScimDeprovision,
    /// Whether the target is enabled.
    pub enabled: bool,
    /// The account, unless it was purged.
    pub account: Option<ScimAccount>,
    /// The app's user for the account, as it last acknowledged it.
    pub resource: Option<ScimResource>,
}

/// An account as a SCIM send reads it: what its user may release, and whether the
/// app may have it.
#[derive(Clone, Debug)]
pub struct ScimAccount {
    /// Whether the account can sign in.
    pub status: AccountStatus,
    /// Its current handle.
    pub handle: Handle,
    /// Its display name.
    pub display_name: String,
    /// Its primary verified address, if it has one.
    pub email: Option<String>,
    /// The scopes it approved for the client, across every audience; `None`
    /// while it holds no consent for the client.
    pub scopes: Option<Vec<String>>,
}

/// The app's user for an account, as the app last acknowledged it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScimResource {
    /// The app's SCIM `id` for the user.
    pub remote_id: String,
    /// The SCIM User auth last sent and the app acknowledged.
    pub pushed: Value,
}

/// A target's sealed token, which `keys rewrap` seals again.
#[derive(Clone, Debug)]
pub struct SealedScimToken {
    /// The target's client.
    pub client_id: ClientId,
    /// The bearer token, sealed under the key-encryption key.
    pub sealed_token: Vec<u8>,
}

/// One row of [`ScimRepository::state`], before it is split into its parts.
struct StateRow {
    /// See [`ScimState::base_url`].
    base_url: String,
    /// See [`ScimState::sealed_token`].
    sealed_token: Vec<u8>,
    /// See [`ScimState::deprovision`].
    deprovision: ScimDeprovision,
    /// See [`ScimState::enabled`].
    enabled: bool,
    /// The account's status, unless it was purged.
    status: Option<AccountStatus>,
    /// The account's handle, unless it was purged.
    handle: Option<Handle>,
    /// The account's display name, unless it was purged.
    display_name: Option<String>,
    /// See [`ScimAccount::email`].
    email: Option<String>,
    /// Whether the account holds a consent for the client.
    consented: bool,
    /// The scopes of its consents.
    scopes: Option<JsonArray<String>>,
    /// See [`ScimResource::remote_id`].
    remote_id: Option<String>,
    /// See [`ScimResource::pushed`].
    pushed: Option<Value>,
}

impl ScimRepository<'_> {
    /// Sets `client`'s target, replacing any it had: enabled, with no error
    /// recorded. Keeps what auth knows of the accounts it pushed when the base
    /// URL is unchanged, and forgets it otherwise.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if a query fails, e.g. for an unknown client.
    pub async fn set_target(
        &mut self,
        client: &ClientId,
        target: &InsertScimTarget<'_>,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "DELETE FROM scim_resources r USING scim_targets t
                WHERE r.client_id = t.client_id AND t.client_id = $1 AND t.base_url <> $2",
                client.as_str(),
                target.base_url,
            )
        )?;
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO scim_targets (client_id, base_url, sealed_token, deprovision)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT (client_id) DO UPDATE
                SET base_url = EXCLUDED.base_url, sealed_token = EXCLUDED.sealed_token,
                    deprovision = EXCLUDED.deprovision, enabled = TRUE, last_error = NULL,
                    last_error_at = NULL, updated_at = now()",
                client.as_str(),
                target.base_url,
                target.sealed_token,
                target.deprovision.as_str(),
            )
        )?;
        Ok(())
    }

    /// `client`'s target, with how many accounts it holds a user for, or `None`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn target(&mut self, client: &ClientId) -> Result<Option<ScimTarget>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_as!(
                ScimTarget,
                r#"SELECT
                    t.client_id AS "client_id: ClientId", t.base_url,
                    t.deprovision AS "deprovision: ScimDeprovision", t.enabled,
                    t.last_error, t.last_error_at, t.last_success_at,
                    (SELECT count(*) FROM scim_resources r WHERE r.client_id = t.client_id)
                        AS "provisioned!: Unsigned",
                    t.created_at, t.updated_at
                FROM scim_targets t
                WHERE t.client_id = $1"#,
                client.as_str(),
            )
        )
    }

    /// Enables or disables `client`'s target. Enabling clears its last error.
    /// Returns whether it changed.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if the client has no target, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn set_enabled(
        &mut self,
        client: &ClientId,
        enabled: bool,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"UPDATE scim_targets t
                SET enabled = $2, updated_at = now(),
                    last_error = CASE WHEN $2 THEN NULL ELSE t.last_error END,
                    last_error_at = CASE WHEN $2 THEN NULL ELSE t.last_error_at END
                FROM (SELECT client_id, enabled FROM scim_targets WHERE client_id = $1 FOR UPDATE)
                    previous
                WHERE t.client_id = previous.client_id
                RETURNING previous.enabled <> $2 AS "changed!""#,
                client.as_str(),
                enabled,
            )
        )
    }

    /// Disables `client`'s target because its app refused it, recording `error`.
    /// Returns whether it was enabled until now.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn pause(&mut self, client: &ClientId, error: &str) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "UPDATE scim_targets
                SET enabled = FALSE, last_error = $2, last_error_at = now(), updated_at = now()
                WHERE client_id = $1 AND enabled",
                client.as_str(),
                error,
            )
        )
    }

    /// Removes `client`'s target, with what auth knows of the accounts it pushed.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if the client has no target, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn remove_target(&mut self, client: &ClientId) -> Result<(), DatabaseError> {
        run!(
            self,
            required,
            sqlx::query!(
                "DELETE FROM scim_targets WHERE client_id = $1",
                client.as_str()
            )
        )
    }

    /// Records the outcome of a request to `client`'s app: a success when
    /// `error` is `None`, else a failure with `error`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn record_outcome(
        &mut self,
        client: &ClientId,
        error: Option<&str>,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE scim_targets
                SET last_success_at = CASE WHEN $2::text IS NULL THEN now() ELSE last_success_at END,
                    last_error = COALESCE($2, last_error),
                    last_error_at = CASE WHEN $2::text IS NULL THEN last_error_at ELSE now() END
                WHERE client_id = $1",
                client.as_str(),
                error,
            )
        )?;
        Ok(())
    }

    /// Every target's sealed token, by client.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn sealed_tokens(&mut self) -> Result<Vec<SealedScimToken>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                SealedScimToken,
                r#"SELECT client_id AS "client_id: ClientId", sealed_token
                FROM scim_targets ORDER BY client_id FOR UPDATE"#,
            )
        )
    }

    /// Replaces `client`'s sealed token with `sealed_token`, the same token sealed
    /// again.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::NotFound`] if the client has no target, or another
    /// [`DatabaseError`] if the query fails.
    pub async fn reseal(
        &mut self,
        client: &ClientId,
        sealed_token: &[u8],
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            required,
            sqlx::query!(
                "UPDATE scim_targets SET sealed_token = $2 WHERE client_id = $1",
                client.as_str(),
                sealed_token,
            )
        )
    }

    /// The enabled targets a delivery about `user` goes to: those of live clients,
    /// only `client`'s when given, where the account holds a consent or was
    /// pushed.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn destinations(
        &mut self,
        user: UserId,
        client: Option<&ClientId>,
    ) -> Result<Vec<ScimDestination>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                ScimDestination,
                r#"SELECT t.client_id AS "client_id: ClientId", $1::uuid AS "user_id!: UserId",
                    t.base_url
                FROM scim_targets t
                JOIN oidc_clients c ON c.id = t.client_id AND c.deleted_at IS NULL
                WHERE t.enabled
                AND ($2::text IS NULL OR t.client_id = $2)
                AND (
                    EXISTS (
                        SELECT FROM oidc_consents o WHERE o.client_id = t.client_id AND o.user_id = $1
                    )
                    OR EXISTS (
                        SELECT FROM scim_resources r
                        WHERE r.client_id = t.client_id AND r.user_id = $1
                    )
                )
                ORDER BY t.client_id"#,
                user.as_uuid(),
                client.map(ClientId::as_str),
            )
        )
    }

    /// Every account a sync of `client`'s enabled target pushes: those holding a
    /// consent for it, and those it was pushed to. Empty while the target is
    /// disabled or the client deleted.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn sync_destinations(
        &mut self,
        client: &ClientId,
    ) -> Result<Vec<ScimDestination>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                ScimDestination,
                r#"SELECT t.client_id AS "client_id: ClientId", account.user_id AS "user_id!: UserId",
                    t.base_url
                FROM scim_targets t
                JOIN oidc_clients c ON c.id = t.client_id AND c.deleted_at IS NULL
                CROSS JOIN LATERAL (
                    SELECT user_id FROM oidc_consents WHERE client_id = t.client_id
                    UNION
                    SELECT user_id FROM scim_resources WHERE client_id = t.client_id
                ) account
                WHERE t.client_id = $1 AND t.enabled
                ORDER BY account.user_id"#,
                client.as_str(),
            )
        )
    }

    /// Takes the lock on `user`'s user at `client`'s app for the rest of the
    /// transaction, unless another transaction holds it: one SCIM send at a time
    /// per account and app. Returns whether it was taken.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn try_lock(
        &mut self,
        client: &ClientId,
        user: UserId,
    ) -> Result<bool, DatabaseError> {
        self.executor.require_transaction()?;
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT pg_try_advisory_xact_lock(hashtext($1), hashtext($2::uuid::text))
                    AS "locked!""#,
                client.as_str(),
                user.as_uuid(),
            )
        )
    }

    /// What a SCIM send about `user` to `client`'s target reads, or `None` once
    /// the target is gone.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn state(
        &mut self,
        client: &ClientId,
        user: UserId,
    ) -> Result<Option<ScimState>, DatabaseError> {
        let row = run!(
            self,
            fetch_optional,
            sqlx::query_as!(
                StateRow,
                r#"SELECT
                    t.base_url, t.sealed_token, t.deprovision AS "deprovision: ScimDeprovision",
                    t.enabled, u.status AS "status?: AccountStatus", h.handle AS "handle?: Handle",
                    u.display_name AS "display_name?",
                    (
                        SELECT e.normalized_email FROM user_emails e
                        WHERE e.user_id = u.id AND e.is_primary AND e.verified_at IS NOT NULL
                    ) AS email,
                    EXISTS (
                        SELECT FROM oidc_consents o WHERE o.client_id = $1 AND o.user_id = $2
                    ) AS "consented!",
                    (
                        SELECT jsonb_agg(DISTINCT scope.value ORDER BY scope.value)
                        FROM oidc_consents o, jsonb_array_elements_text(o.scopes) scope
                        WHERE o.client_id = $1 AND o.user_id = $2
                    ) AS "scopes: JsonArray<String>",
                    r.remote_id AS "remote_id?", r.pushed AS "pushed?"
                FROM scim_targets t
                LEFT JOIN users u ON u.id = $2
                LEFT JOIN handles h ON h.user_id = u.id AND h.released_at IS NULL
                LEFT JOIN scim_resources r ON r.client_id = t.client_id AND r.user_id = $2
                WHERE t.client_id = $1"#,
                client.as_str(),
                user.as_uuid(),
            )
        )?;
        Ok(row.map(StateRow::into_state))
    }

    /// Records that `client`'s app holds `user` as `remote_id`, as `pushed`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn save_resource(
        &mut self,
        client: &ClientId,
        user: UserId,
        resource: &ScimResource,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "INSERT INTO scim_resources (client_id, user_id, remote_id, pushed)
                VALUES ($1, $2, $3, $4)
                ON CONFLICT (client_id, user_id) DO UPDATE
                SET remote_id = EXCLUDED.remote_id, pushed = EXCLUDED.pushed, updated_at = now()",
                client.as_str(),
                user.as_uuid(),
                resource.remote_id,
                resource.pushed,
            )
        )?;
        Ok(())
    }

    /// Forgets `client`'s app's user for `user`, once the app holds none.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn forget_resource(
        &mut self,
        client: &ClientId,
        user: UserId,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "DELETE FROM scim_resources WHERE client_id = $1 AND user_id = $2",
                client.as_str(),
                user.as_uuid(),
            )
        )?;
        Ok(())
    }
}

impl StateRow {
    /// Splits the row into the target, the account and the app's user.
    fn into_state(self) -> ScimState {
        let account = match (self.status, self.handle, self.display_name) {
            (Some(status), Some(handle), Some(display_name)) => Some(ScimAccount {
                status,
                handle,
                display_name,
                email: self.email,
                scopes: self
                    .consented
                    .then(|| self.scopes.map_or_default(Vec::from)),
            }),
            _ => None,
        };
        let resource = self
            .remote_id
            .zip(self.pushed)
            .map(|(remote_id, pushed)| ScimResource { remote_id, pushed });
        ScimState {
            base_url: self.base_url,
            sealed_token: self.sealed_token,
            deprovision: self.deprovision,
            enabled: self.enabled,
            account,
            resource,
        }
    }
}
