//! One name and look-alike skeleton for a profile, a project, or both.
//!
//! A profile has a `claimed_at` date. Renaming sets `released_at` and keeps
//! that name for the same account. Only names without a live project can
//! return to the pool on operator release or a year after account purge.

/// Project bindings on the same unique names.
mod projects;

use super::{HandleRepository, RepositoryExecutor};
use crate::{DatabaseError, DatabaseTransaction};
use chrono::{DateTime, Utc};
use sourceorigin_common::{
    AccountRef, Handle, UserId,
    admin::{ReleasedHandle, ReservedHandle},
};
use std::collections::HashMap;

/// A handle row.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredHandle {
    /// The handle.
    pub handle: Handle,
    /// Its account, or `None` once the account is purged.
    pub user_id: Option<UserId>,
    /// When it was claimed, or first claimed if its owner reclaimed it.
    pub claimed_at: DateTime<Utc>,
    /// When it stopped being its account's handle, or `None` while it is.
    pub released_at: Option<DateTime<Utc>>,
}

/// A handle an administrator reserved, and why.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StoredReservation {
    /// The reserved handle.
    pub handle: Handle,
    /// Who or what it is kept for.
    pub reason: String,
    /// When it was reserved.
    pub reserved_at: DateTime<Utc>,
}

/// A [`query_record!`] returning [`StoredHandle`]s, read as `h`.
macro_rules! handles {
    ($($query:tt)*) => {
        query_record!(
            StoredHandle,
            r#"h.handle AS "handle: Handle", h.user_id AS "user_id: UserId", h.claimed_at AS "claimed_at!",
            h.released_at"#,
            $($query)*
        )
    };
}

impl From<StoredReservation> for ReservedHandle {
    /// The reservation as administrators see it.
    fn from(row: StoredReservation) -> Self {
        Self {
            handle: row.handle,
            reason: row.reason,
            reserved_at: row.reserved_at,
        }
    }
}

impl HandleRepository<'_> {
    /// Finds the current or retained profile handle with the same skeleton as
    /// `handle`. A project without a profile returns `None`.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn holder(&mut self, handle: &Handle) -> Result<Option<StoredHandle>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            handles!(
                "SELECT",
                "FROM handles h
                WHERE h.skeleton = handle_skeleton($1) AND h.claimed_at IS NOT NULL",
                handle.as_str(),
            )
        )
    }

    /// Lists the handles `user_id` holds or held, the current one first, then the
    /// others, most recently claimed first.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn of_user(&mut self, user_id: UserId) -> Result<Vec<StoredHandle>, DatabaseError> {
        run!(
            self,
            fetch_all,
            handles!(
                "SELECT",
                "FROM handles h
                WHERE h.user_id = $1
                ORDER BY h.released_at IS NOT NULL, h.claimed_at DESC",
                user_id.as_uuid(),
            )
        )
    }

    /// The current handles of those of `accounts` that exist, by account.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn current_of(
        &mut self,
        accounts: &[UserId],
    ) -> Result<HashMap<UserId, Handle>, DatabaseError> {
        let ids: Vec<_> = accounts.iter().map(|id| id.as_uuid()).collect();
        let rows = run!(
            self,
            fetch_all,
            sqlx::query!(
                r#"SELECT user_id AS "user_id!: UserId", handle AS "handle: Handle"
                FROM handles WHERE user_id = ANY($1) AND released_at IS NULL"#,
                &ids,
            )
        )?;
        Ok(rows
            .into_iter()
            .map(|row| (row.user_id, row.handle))
            .collect())
    }

    /// Lists every account's current handle, by handle.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn list_current(&mut self) -> Result<Vec<StoredHandle>, DatabaseError> {
        run!(
            self,
            fetch_all,
            handles!(
                "SELECT",
                "FROM handles h
                WHERE h.released_at IS NULL AND h.user_id IS NOT NULL
                ORDER BY h.handle",
            )
        )
    }

    /// Lists released handles, including purged accounts' last handles, in
    /// alphabetical order, each with the account that held it. Skips live project
    /// holds and confirmed project names.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn list_released(&mut self) -> Result<Vec<ReleasedHandle>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                ReleasedHandle,
                r#"SELECT h.handle AS "handle: Handle",
                    CASE
                        WHEN h.user_id IS NOT NULL THEN ROW(h.user_id, current.handle)
                    END AS "account: AccountRef",
                    h.released_at
                FROM handles h
                LEFT JOIN handles current
                    ON current.user_id = h.user_id AND current.released_at IS NULL
                WHERE h.released_at IS NOT NULL
                    AND (h.project_id IS NULL OR h.hold_until <= clock_timestamp())
                ORDER BY h.handle"#,
            )
        )
    }

    /// Finds the reservation sharing `handle`'s skeleton: the handle itself, or the
    /// one it looks like. Skeletons are unique, so there is at most one.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn reservation(
        &mut self,
        handle: &Handle,
    ) -> Result<Option<StoredReservation>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            sqlx::query_as!(
                StoredReservation,
                r#"SELECT handle AS "handle: Handle", reason, reserved_at
                FROM reserved_handles
                WHERE skeleton = handle_skeleton($1)"#,
                handle.as_str(),
            )
        )
    }

    /// Lists the handles administrators reserved, by handle.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or a row is invalid.
    pub async fn list_reserved(&mut self) -> Result<Vec<StoredReservation>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                StoredReservation,
                r#"SELECT handle AS "handle: Handle", reason, reserved_at
                FROM reserved_handles
                ORDER BY handle"#,
            )
        )
    }

    /// Reserves `handle` for `reason`. Returns `false`, having changed nothing, if
    /// it or a look-alike is reserved already.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn reserve(&mut self, handle: &Handle, reason: &str) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "INSERT INTO reserved_handles (handle, reason) VALUES ($1, $2)
                ON CONFLICT DO NOTHING",
                handle.as_str(),
                reason,
            )
        )
    }

    /// Removes the reservation of `handle`, and returns whether there was one.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails.
    pub async fn unreserve(&mut self, handle: &Handle) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "DELETE FROM reserved_handles WHERE handle = $1",
                handle.as_str(),
            )
        )
    }

    /// Deletes and returns a released handle if no live hold or confirmed
    /// project protects it. Returns `None` if no handle qualifies.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError`] if the query fails or the row is invalid.
    pub async fn delete_released(
        &mut self,
        handle: &Handle,
    ) -> Result<Option<StoredHandle>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            handles!(
                "DELETE FROM handles h
                WHERE h.handle = $1 AND h.released_at IS NOT NULL
                    AND (h.project_id IS NULL OR h.hold_until <= clock_timestamp())
                RETURNING",
                "",
                handle.as_str(),
            )
        )
    }

    /// Releases the account's current handle.
    async fn release_current(&mut self, user_id: UserId) -> Result<(), DatabaseError> {
        run!(
            self,
            execute,
            sqlx::query!(
                "UPDATE handles SET released_at = now()
                WHERE user_id = $1 AND released_at IS NULL",
                user_id.as_uuid(),
            )
        )?;
        Ok(())
    }

    /// Claims a free handle, reclaims the account's released handle or pairs it
    /// with the account's own project. Returns `false` if the exact name is
    /// taken and [`DatabaseError::Conflict`] if a look-alike blocks it.
    async fn claim(&mut self, user_id: UserId, handle: &Handle) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "INSERT INTO handles (handle, user_id) VALUES ($1, $2)
                ON CONFLICT (handle) DO UPDATE SET user_id = $2, released_at = NULL,
                    claimed_at = COALESCE(handles.claimed_at, EXCLUDED.claimed_at)
                WHERE (handles.user_id = $2 AND handles.released_at IS NOT NULL)
                   OR (handles.claimed_at IS NULL AND handles.project_owner_id = $2)",
                handle.as_str(),
                user_id.as_uuid(),
            )
        )
    }
}

impl DatabaseTransaction<'_> {
    /// Gives the account `user_id` the handle `handle`: releases its current one, claims the new
    /// one or reclaims its own released row, and bumps its profile version. Returns `false`,
    /// having changed nothing, if another account holds or held `handle`, or it looks like another
    /// handle. Callers lock the account first, and roll back on `false` or an error.
    ///
    /// # Errors
    ///
    /// Returns [`DatabaseError::Conflict`] if a concurrent transaction claimed `handle` or a
    /// look-alike, or another [`DatabaseError`] if a query fails. The transaction is then aborted.
    pub async fn rename_handle(
        &mut self,
        user_id: UserId,
        handle: &Handle,
    ) -> Result<bool, DatabaseError> {
        if let Some(holder) = self.handles().holder(handle).await?
            && (holder.handle != *handle || holder.user_id != Some(user_id))
        {
            return Ok(false);
        }
        self.handles().release_current(user_id).await?;
        if !self.handles().claim(user_id, handle).await? {
            return Ok(false);
        }
        self.users().handle_changed(user_id).await?;
        Ok(true)
    }
}

/// Renames, reclaims and their races, against the schema's keys.
#[cfg(test)]
mod tests;
