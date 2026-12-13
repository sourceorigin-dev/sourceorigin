//! The project side of a name. Profile writes and project writes contend on
//! the same primary key and skeleton. Only a hold has a deadline.
use super::{DatabaseError, Handle, HandleRepository, RepositoryExecutor, UserId};
use sourceorigin_common::project_names::{
    ProjectId, ProjectName, ProjectReservation, ReservationId, TransferName,
};

/// Project bindings returned from the registry.
macro_rules! projects {
    ($($query:tt)*) => {
        query_record!(
            ProjectName,
            r#"handle AS "name!: Handle", project_id AS "project_id!: ProjectId",
            reservation_id AS "reservation_id!: ReservationId", hold_until AS expires_at,
            owner_revision AS "owner_revision!""#,
            $($query)*
        )
    };
}

impl HandleRepository<'_> {
    /// Whether a project without a profile keeps this name or a look-alike from
    /// the account. Signup passes no account.
    ///
    /// # Errors
    /// Returns a database error if the lookup fails.
    pub async fn project_blocks_profile(
        &mut self,
        handle: &Handle,
        account: Option<UserId>,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT EXISTS(SELECT FROM handles WHERE skeleton = handle_skeleton($1)
                AND claimed_at IS NULL AND (hold_until IS NULL OR hold_until > clock_timestamp())
                AND (handle <> $1 OR project_owner_id IS NULL OR project_owner_id IS DISTINCT FROM $2))
                AS "blocked!""#,
                handle.as_str(),
                account.map(UserId::as_uuid),
            )
        )
    }

    /// Lists the account's live reservations, including confirmed names.
    ///
    /// # Errors
    /// Returns a database error if a query or decoding fails.
    pub async fn projects_of(&mut self, owner: UserId) -> Result<Vec<ProjectName>, DatabaseError> {
        run!(
            self,
            fetch_all,
            projects!(
                "SELECT",
                "FROM handles WHERE project_owner_id = $1
             AND (hold_until IS NULL OR hold_until > clock_timestamp()) ORDER BY handle",
                owner.as_uuid(),
            )
        )
    }

    /// Returns the project's live hold or confirmed name, if any, without
    /// locking any rows. The caller must already hold the owner's lock.
    ///
    /// # Errors
    /// Returns a database error outside a transaction or on query failure.
    pub async fn existing_project(
        &mut self,
        owner: UserId,
        project: ProjectId,
    ) -> Result<Option<ProjectName>, DatabaseError> {
        self.executor.require_transaction()?;
        run!(
            self,
            fetch_optional,
            projects!(
                "SELECT",
                "FROM handles WHERE project_owner_id = $1 AND project_id = $2
                 AND (hold_until IS NULL OR hold_until > clock_timestamp())",
                owner.as_uuid(),
                project.as_uuid(),
            )
        )
    }

    /// Takes a shared lock on the project, waiting for any pending confirmation
    /// or transfer to commit or roll back. Returns the project name if the
    /// owner matches and the name is confirmed or its hold is still live.
    /// Otherwise returns `None`.
    ///
    /// # Errors
    /// Returns a database error if the query or decoding fails.
    pub async fn project(
        &mut self,
        owner: UserId,
        project: ProjectId,
    ) -> Result<Option<ProjectName>, DatabaseError> {
        run!(
            self,
            fetch_optional,
            projects!(
                "WITH locked AS MATERIALIZED (
                    SELECT * FROM handles WHERE project_id = $2 FOR SHARE
                ) SELECT",
                "FROM locked WHERE project_owner_id = $1
                 AND (hold_until IS NULL OR hold_until > clock_timestamp())",
                owner.as_uuid(),
                project.as_uuid(),
            )
        )
    }

    /// Holds the name for fifteen minutes. Call after locking the owner and
    /// checking retries and reserved names. Locks expired holds matching
    /// the name, a look-alike or the project ID. Returns `None` if another
    /// project holds the name or a profile blocks it. Only the owner's
    /// exact current or retained handle can pair with the project.
    ///
    /// # Errors
    /// Returns a conflict if a unique constraint rejects a competing claim
    /// or project ID, or a database error outside a transaction or on query failure.
    pub async fn hold_project(
        &mut self,
        owner: UserId,
        project: ProjectId,
        name: &Handle,
    ) -> Result<Option<ProjectName>, DatabaseError> {
        self.executor.require_transaction()?;
        run!(self, fetch_optional, projects!(
            "INSERT INTO handles (handle, claimed_at, project_owner_id, project_id, reservation_id, hold_until)
             SELECT $1, NULL, $2, $3, $4, clock_timestamp() + interval '15 minutes'
             WHERE NOT EXISTS (
                SELECT FROM handles WHERE skeleton = handle_skeleton($1) AND claimed_at IS NOT NULL
                    AND (handle <> $1 OR user_id IS DISTINCT FROM $2)
             )
             ON CONFLICT (handle) DO UPDATE SET project_owner_id = $2, project_id = $3,
                reservation_id = $4, hold_until = EXCLUDED.hold_until
             WHERE handles.user_id = $2 AND (handles.project_id IS NULL OR handles.hold_until <= clock_timestamp())
             RETURNING",
            "",
            name.as_str(), owner.as_uuid(), project.as_uuid(), ReservationId::new().as_uuid(),
        ))
    }

    /// Locks this attempt before testing the deadline or changing either binding.
    ///
    /// # Errors
    /// Returns a database error outside a transaction or on query failure.
    pub async fn lock_project(
        &mut self,
        key: ProjectReservation,
    ) -> Result<Option<ProjectName>, DatabaseError> {
        self.executor.require_transaction()?;
        run!(
            self,
            fetch_optional,
            projects!("SELECT",
            "FROM handles WHERE project_owner_id = $1 AND project_id = $2 AND reservation_id = $3
             FOR UPDATE",
            key.owner_id.as_uuid(), key.project_id.as_uuid(), key.reservation_id.as_uuid(),
        )
        )
    }

    /// Confirms a locked, unexpired hold exactly once. Returns false if it expired.
    ///
    /// # Errors
    /// Returns a database error outside a transaction or on query failure.
    pub async fn confirm_project(
        &mut self,
        key: ProjectReservation,
    ) -> Result<bool, DatabaseError> {
        self.executor.require_transaction()?;
        run!(
            self,
            changed_one,
            sqlx::query!(
                "UPDATE handles SET hold_until = NULL
             WHERE project_owner_id = $1 AND project_id = $2 AND reservation_id = $3
                AND hold_until > clock_timestamp()",
                key.owner_id.as_uuid(),
                key.project_id.as_uuid(),
                key.reservation_id.as_uuid(),
            )
        )
    }

    /// Locks and removes the matching unconfirmed hold, preserving any profile.
    ///
    /// # Errors
    /// Returns a database error if the query fails.
    pub async fn release_project(&mut self, key: ProjectReservation) -> Result<(), DatabaseError> {
        run!(self, execute, sqlx::query!(
            "WITH held AS (
                SELECT handle, claimed_at FROM handles WHERE project_owner_id = $1
                    AND project_id = $2 AND reservation_id = $3 AND hold_until IS NOT NULL FOR UPDATE
             ), removed AS (
                DELETE FROM handles USING held
                WHERE handles.handle = held.handle AND held.claimed_at IS NULL
             )
             UPDATE handles SET project_owner_id = NULL, project_id = NULL, reservation_id = NULL, hold_until = NULL
             FROM held WHERE handles.handle = held.handle AND held.claimed_at IS NOT NULL",
            key.owner_id.as_uuid(), key.project_id.as_uuid(), key.reservation_id.as_uuid(),
        ))?;
        Ok(())
    }

    /// Transfers a confirmed project and returns its name with the new ownership revision.
    /// Returns `None` for an unconfirmed project, an unchanged owner or a
    /// mismatch in the reservation, revision or consent.
    ///
    /// # Errors
    /// Returns a database error outside a transaction or on query failure.
    pub async fn transfer_project(
        &mut self,
        transfer: &TransferName,
    ) -> Result<Option<ProjectName>, DatabaseError> {
        self.executor.require_transaction()?;
        let key = transfer.reservation;
        run!(
            self,
            fetch_optional,
            projects!(
                "UPDATE handles SET project_owner_id = $4, owner_revision = owner_revision + 1
             WHERE project_owner_id = $1 AND project_id = $2 AND reservation_id = $3
               AND hold_until IS NULL AND (user_id IS NULL OR user_id = $4 OR user_id = $5)
               AND owner_revision = $6 AND project_owner_id <> $4
             RETURNING",
                "",
                key.owner_id.as_uuid(),
                key.project_id.as_uuid(),
                key.reservation_id.as_uuid(),
                transfer.new_owner_id.as_uuid(),
                transfer.consenting_profile_id.map(UserId::as_uuid),
                transfer.owner_revision,
            )
        )
    }
}
