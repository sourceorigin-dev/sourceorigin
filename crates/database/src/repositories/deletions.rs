//! Accounts scheduled for deletion, their restore tokens, and the purge that
//! deletes them.

use super::{AccountDeletionRepository, RepositoryExecutor, Unsigned};
use crate::DatabaseError;
use chrono::{DateTime, Duration, Utc};
use sourceorigin_common::{PasskeyId, UserId, admin::PurgeFailure};

/// A restore token's account, and the passkey whose sign-in it continues.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RestoreToken {
    /// The account scheduled for deletion.
    pub user_id: UserId,
    /// The passkey that signed in, which restoring signs in with.
    pub passkey_id: PasskeyId,
}

/// An account scheduled for deletion.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AccountDeletion {
    /// The account.
    pub user_id: UserId,
    /// When the deletion was scheduled.
    pub requested_at: DateTime<Utc>,
    /// When the purge job may delete the account.
    pub purge_after: DateTime<Utc>,
}

impl AccountDeletionRepository<'_> {
    /// Schedules the account's purge for `purge_after`. Callers lock the account
    /// and set its status to `deleting` in the same transaction.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::Conflict`] if the account is already scheduled, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn schedule(
        &mut self,
        user_id: UserId,
        purge_after: DateTime<Utc>,
    ) -> Result<AccountDeletion, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_as!(
                AccountDeletion,
                r#"INSERT INTO account_deletions (user_id, purge_after)
                VALUES ($1, $2)
                RETURNING user_id AS "user_id: UserId", requested_at, purge_after"#,
                user_id.as_uuid(),
                purge_after,
            )
        )
    }

    /// Finds the account's scheduled deletion.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn find(
        &mut self,
        user_id: UserId,
    ) -> Result<Option<AccountDeletion>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_as!(
                AccountDeletion,
                r#"SELECT user_id AS "user_id: UserId", requested_at, purge_after
                FROM account_deletions
                WHERE user_id = $1"#,
                user_id.as_uuid(),
            )
        )
    }

    /// Cancels the account's scheduled deletion and its restore token. Returns
    /// `false` if none was scheduled. Callers reactivate the account.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn cancel(&mut self, user_id: UserId) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "DELETE FROM account_deletions WHERE user_id = $1",
                user_id.as_uuid(),
            )
        )
    }

    /// Lists up to `limit` accounts that are due: past their grace period, and
    /// past their next attempt if a purge failed, longest-due first, so accounts
    /// that keep failing wait their backoff behind the others. The purge job locks
    /// and rechecks each one before purging it.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn due(&mut self, limit: u32) -> Result<Vec<UserId>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_scalar!(
                r#"SELECT user_id AS "user_id: UserId"
                FROM account_deletions
                WHERE greatest(next_attempt_at, purge_after) <= now()
                ORDER BY greatest(next_attempt_at, purge_after)
                LIMIT $1"#,
                i64::from(limit),
            )
        )
    }

    /// Records a failed purge of the account with its error, and delays the next
    /// attempt by `backoff` doubled for each earlier failure, up to `max_backoff`.
    /// Does nothing if the account is no longer due, as when it was restored and
    /// scheduled again since the attempt, so a new schedule starts without failures.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn record_failure(
        &mut self,
        user_id: UserId,
        error: &str,
        backoff: Duration,
        max_backoff: Duration,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE account_deletions
                SET attempts = attempts + 1, last_error = $2,
                    -- The exponent stops at 30, so no backoff overflows an interval.
                    next_attempt_at = now() + least(
                        $3::bigint * power(2, least(attempts, 30)), $4::bigint
                    ) * interval '1 second'
                WHERE user_id = $1 AND purge_after <= now()",
                user_id.as_uuid(),
                error,
                backoff.num_seconds(),
                max_backoff.num_seconds(),
            )
        )?;
        Ok(())
    }

    /// Finds why the account's purge keeps failing, if it failed since its
    /// deletion was scheduled.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn failure(
        &mut self,
        user_id: UserId,
    ) -> Result<Option<PurgeFailure>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_as!(
                PurgeFailure,
                r#"SELECT attempts::bigint AS "attempts!: Unsigned",
                    last_error AS "last_error!", next_attempt_at AS "next_attempt_at!"
                FROM account_deletions
                WHERE user_id = $1 AND attempts > 0"#,
                user_id.as_uuid(),
            )
        )
    }

    /// Counts the accounts whose purge failed at least `attempts` times in a row.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn count_failing(&mut self, attempts: u16) -> Result<u64, DatabaseError> {
        Ok(run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT count(*) AS "count!: Unsigned"
                FROM account_deletions
                WHERE attempts >= $1"#,
                i32::from(attempts),
            )
        )?
        .into())
    }

    /// Stores the digest of a restore token for the account, replacing any earlier
    /// one, valid until `expires_at`, continuing `passkey`'s sign-in. Returns the
    /// scheduled deletion, or `None` if the account is not scheduled.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn issue_restore_token(
        &mut self,
        user_id: UserId,
        digest: &[u8],
        passkey: PasskeyId,
        expires_at: DateTime<Utc>,
    ) -> Result<Option<AccountDeletion>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_as!(
                AccountDeletion,
                r#"UPDATE account_deletions
                SET restore_token_digest = $2, restore_passkey_id = $3,
                    restore_token_expires_at = $4
                WHERE user_id = $1
                RETURNING user_id AS "user_id: UserId", requested_at, purge_after"#,
                user_id.as_uuid(),
                digest,
                passkey.as_uuid(),
                expires_at,
            )
        )
    }

    /// Finds the account whose unexpired restore token has this digest, and the
    /// passkey it continues, while that passkey is active: one revoked since, as an
    /// undone recovery's, restores nothing. Restoring cancels the deletion, so a
    /// token restores at most once.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn find_by_restore_token(
        &mut self,
        digest: &[u8],
    ) -> Result<Option<RestoreToken>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_as!(
                RestoreToken,
                r#"SELECT
                    d.user_id AS "user_id: UserId", d.restore_passkey_id AS "passkey_id!: PasskeyId"
                FROM account_deletions d
                JOIN passkey_credentials p
                    ON p.id = d.restore_passkey_id AND p.user_id = d.user_id
                    AND p.revoked_at IS NULL
                WHERE d.restore_token_digest = $1
                AND d.restore_token_expires_at > now()"#,
                digest,
            )
        )
    }

    /// Deletes the account and everything that identifies its person. Returns `false` if the
    /// account does not exist. Callers first lock the administrator list, so purges take turns,
    /// then the account, then its [apps' and APIs' families](crate::TokenRepository::lock_owned_families),
    /// and record its last events afterwards.
    ///
    /// It deletes the rows that reference the account without cascading, its APIs, the account
    /// itself (which cascades and releases its handles), its deliveries, and last the personal
    /// data of every event it is the subject or actor of. Those events keep only pseudonymous IDs.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if a statement fails.
    pub async fn purge(&mut self, user_id: UserId) -> Result<bool, DatabaseError> {
        self.executor.require_transaction()?;
        let id = user_id.as_uuid();
        macro_rules! delete {
            ($($statement:literal,)+) => {
                $(run!(self, execute, sqlx::query!($statement, id))?;)+
            };
        }
        delete!(
            "DELETE FROM refresh_token_families WHERE user_id = $1",
            "DELETE FROM authorization_codes WHERE user_id = $1",
            "DELETE FROM authorization_requests WHERE hinted_user_id = $1",
            "DELETE FROM oidc_consents WHERE user_id = $1",
            "WITH free AS (
                SELECT f.id FROM refresh_token_families f
                JOIN resources r ON r.identifier = f.audience
                WHERE r.owner_id = $1 AND f.revoked_at IS NULL
                FOR UPDATE OF f SKIP LOCKED
            )
            UPDATE refresh_token_families f
            SET revoked_at = now()
            FROM free
            WHERE f.id = free.id",
            "WITH locked AS (
                SELECT c.user_id, c.client_id, c.audience FROM oidc_consents c
                JOIN resources r ON r.identifier = c.audience
                WHERE r.owner_id = $1
                ORDER BY c.user_id, c.client_id, c.audience
                FOR UPDATE OF c
            )
            DELETE FROM oidc_consents c USING locked
            WHERE (c.user_id, c.client_id, c.audience)
                = (locked.user_id, locked.client_id, locked.audience)",
            "SELECT FROM client_resource_access a
            JOIN resources r ON r.id = a.resource_id
            WHERE r.owner_id = $1
            ORDER BY a.client_id, a.resource_id
            FOR UPDATE OF a",
            "SELECT FROM oidc_implicit_grants g
            JOIN resources r ON r.id = g.resource_id
            WHERE r.owner_id = $1
            ORDER BY g.user_id, g.client_id, g.resource_id
            FOR UPDATE OF g",
            "DELETE FROM resources WHERE owner_id = $1",
            "DELETE FROM sessions WHERE user_id = $1",
            "DELETE FROM administrators WHERE user_id = $1",
            "SELECT FROM announcements a
            JOIN announcement_recipients r ON r.announcement_id = a.id
            WHERE r.user_id = $1 AND NOT a.everyone
            ORDER BY a.id FOR UPDATE OF a",
            "DELETE FROM announcements a
            USING announcement_recipients r
            WHERE r.announcement_id = a.id AND r.user_id = $1 AND NOT a.everyone
            AND NOT EXISTS (
                SELECT FROM announcement_recipients other
                WHERE other.announcement_id = a.id AND other.user_id <> $1
            )",
            "DELETE FROM registration_tokens WHERE owner_id = $1",
        );
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE event_personal_data p
                SET details = p.details - '/origin' - '/inline/origin'
                FROM domain_events e
                JOIN oidc_clients c ON c.id = e.client_id
                WHERE p.event_id = e.id AND c.owner_id = $1
                AND p.details ?| ARRAY['/origin', '/inline/origin']",
                id,
            )
        )?;
        let purged = run!(
            self,
            changed_one,
            sqlx::query!("DELETE FROM users WHERE id = $1", id)
        )?;
        delete!(
            "DELETE FROM deliveries
            WHERE (channel = 'email' OR channel = 'announcement')
            AND recipient = to_jsonb($1::uuid::text)",
            "DELETE FROM event_personal_data p
            USING domain_events e
            WHERE p.event_id = e.id
            AND (e.subject_user_id = $1 OR e.actor ->> 'user_id' = $1::text)",
        );
        run!(
            self,
            execute,
            sqlx::query!(
                "DELETE FROM announcements a
                WHERE NOT a.everyone
                AND NOT EXISTS (SELECT FROM announcement_recipients r WHERE r.announcement_id = a.id)"
            )
        )?;
        Ok(purged)
    }
}

/// Database tests for scheduling, restore tokens and the purge.
#[cfg(test)]
mod tests;
