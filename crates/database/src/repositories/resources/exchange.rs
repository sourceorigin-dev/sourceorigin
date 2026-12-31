//! Resource authentication and incoming scope mappings.

use super::{
    ClientId, DatabaseError, Delegation, RepositoryExecutor, ResourceId, ResourceIdentifier,
    ResourceRepository, ResourceScope, UserId,
};
use sourceorigin_common::{
    Handle,
    admin::{DelegationTerms, IncomingDelegation, OutgoingDelegation},
    protocol::oauth::Scopes,
    resources::Offer,
};

/// The [`DelegationTerms`] of a listed mapping's row.
macro_rules! terms {
    ($row:ident) => {
        DelegationTerms {
            owner_id: $row.owner_id,
            owner_handle: $row.owner_handle,
            from_description: $row.from_description,
            to_description: $row.to_description,
            sensitive: $row.sensitive,
        }
    };
}

/// The target API's non-sensitive mappings for a single source API.
pub struct DelegationPolicy(Vec<Mapping>);

/// One pair of registered scopes.
struct Mapping {
    /// Required on the subject token.
    source: ResourceScope,
    /// Available at the target.
    target: ResourceScope,
}

impl DelegationPolicy {
    /// The target scopes reachable from the scopes on this particular token.
    #[must_use]
    pub fn permitted(&self, subject: &Scopes) -> Scopes {
        self.0
            .iter()
            .filter(|row| subject.contains(row.source.as_str()))
            .map(|row| row.target.clone())
            .collect()
    }
}

impl ResourceRepository<'_> {
    /// Sets or clears the client that authenticates as this API.
    ///
    /// # Errors
    /// Returns a database error if the resource is missing or the write fails.
    pub async fn bind(
        &mut self,
        id: ResourceId,
        client: Option<&ClientId>,
    ) -> Result<(), DatabaseError> {
        run!(
            self,
            required,
            sqlx::query!(
                "UPDATE resources SET client_id = $2, updated_at = now() WHERE id = $1",
                id.as_uuid(),
                client.map(ClientId::as_str)
            )
        )
    }

    /// Whether this client represents any API.
    ///
    /// # Errors
    /// Returns a database error if the query fails.
    pub async fn represents_api(&mut self, client: &ClientId) -> Result<bool, DatabaseError> {
        run!(
            self,
            fetch_one,
            sqlx::query_scalar!(
                r#"SELECT EXISTS(SELECT FROM resources WHERE client_id = $1) AS "bound!""#,
                client.as_str()
            )
        )
    }

    /// Sets whether exchange must exclude this scope. Returns whether it exists.
    ///
    /// # Errors
    /// Returns a database error if the write fails.
    pub async fn sensitivity(
        &mut self,
        id: ResourceId,
        name: &ResourceScope,
        sensitive: bool,
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "UPDATE resource_scopes SET sensitive = $3 WHERE resource_id = $1 AND name = $2",
                id.as_uuid(),
                name.as_str(),
                sensitive
            )
        )
    }

    /// Adds the mapping of `source`'s `from` to `target`'s `to`, accepted already
    /// when `accepted`; an existing one stays as it is. Returns whether it is new.
    ///
    /// # Errors
    /// Returns a database error if the write fails.
    pub async fn offer(
        &mut self,
        source: ResourceId,
        target: ResourceId,
        (from, to): (&ResourceScope, &ResourceScope),
        accepted: bool,
    ) -> Result<bool, DatabaseError> {
        run!(self, changed_one, sqlx::query!(
            "INSERT INTO resource_delegations (from_resource_id, from_scope, to_resource_id, to_scope, accepted_at)
             VALUES ($1, $2, $3, $4, CASE WHEN $5 THEN now() END) ON CONFLICT DO NOTHING",
            source.as_uuid(), from.as_str(), target.as_uuid(), to.as_str(), accepted
        ))
    }

    /// Accepts the mapping of `source`'s `from` to `target`'s `to`. Returns
    /// whether it was waiting for an answer.
    ///
    /// # Errors
    /// Returns a database error if the write fails.
    pub async fn accept(
        &mut self,
        source: ResourceId,
        target: ResourceId,
        (from, to): (&ResourceScope, &ResourceScope),
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "UPDATE resource_delegations SET accepted_at = now()
             WHERE from_resource_id = $1 AND from_scope = $2 AND to_resource_id = $3
                AND to_scope = $4 AND accepted_at IS NULL",
                source.as_uuid(),
                from.as_str(),
                target.as_uuid(),
                to.as_str()
            )
        )
    }

    /// Removes the mapping of `source`'s `from` to `target`'s `to`, accepted or
    /// not. Returns whether it existed.
    ///
    /// # Errors
    /// Returns a database error if the write fails.
    pub async fn withdraw(
        &mut self,
        source: ResourceId,
        target: ResourceId,
        (from, to): (&ResourceScope, &ResourceScope),
    ) -> Result<bool, DatabaseError> {
        run!(
            self,
            changed_one,
            sqlx::query!(
                "DELETE FROM resource_delegations WHERE from_resource_id = $1 AND from_scope = $2
                AND to_resource_id = $3 AND to_scope = $4",
                source.as_uuid(),
                from.as_str(),
                target.as_uuid(),
                to.as_str()
            )
        )
    }

    /// Lists the mappings managed by the target's owner, with their sources'
    /// names and managers, and what the scopes mean.
    pub(super) async fn delegations(
        &mut self,
        target: ResourceId,
    ) -> Result<Vec<IncomingDelegation>, DatabaseError> {
        let rows = run!(
            self,
            fetch_all,
            sqlx::query!(
                r#"SELECT r.display_name AS source_name, r.identifier AS "source: ResourceIdentifier",
                d.from_scope AS "from_scope: ResourceScope", d.to_scope AS "to_scope: ResourceScope",
                d.accepted_at IS NOT NULL AS "accepted!",
                r.owner_id AS "owner_id: UserId", h.handle AS "owner_handle?: Handle",
                f.description AS from_description, t.description AS to_description, t.sensitive
            FROM resource_delegations d JOIN resources r ON r.id = d.from_resource_id
            JOIN resource_scopes f ON (f.resource_id, f.name) = (d.from_resource_id, d.from_scope)
            JOIN resource_scopes t ON (t.resource_id, t.name) = (d.to_resource_id, d.to_scope)
            LEFT JOIN handles h ON h.user_id = r.owner_id AND h.released_at IS NULL
            WHERE to_resource_id = $1 ORDER BY r.display_name, r.identifier, d.from_scope, d.to_scope"#,
                target.as_uuid()
            )
        )?;
        Ok(rows
            .into_iter()
            .map(|row| IncomingDelegation {
                source_name: row.source_name,
                mapping: Delegation {
                    source: row.source,
                    from_scope: row.from_scope,
                    to_scope: row.to_scope,
                },
                terms: terms!(row),
                accepted: row.accepted,
            })
            .collect())
    }

    /// Lists the mappings other APIs offer `source`, accepted or not, with the
    /// targets' IDs, names and managers, and what the scopes mean.
    pub(super) async fn outgoing(
        &mut self,
        source: ResourceId,
    ) -> Result<Vec<OutgoingDelegation>, DatabaseError> {
        let rows = run!(
            self,
            fetch_all,
            sqlx::query!(
                r#"SELECT r.id AS "target_id: ResourceId", r.display_name AS target_name,
                r.identifier AS "target: ResourceIdentifier",
                d.from_scope AS "from_scope: ResourceScope", d.to_scope AS "to_scope: ResourceScope",
                d.accepted_at IS NOT NULL AS "accepted!",
                r.owner_id AS "owner_id: UserId", h.handle AS "owner_handle?: Handle",
                f.description AS from_description, t.description AS to_description, t.sensitive
            FROM resource_delegations d JOIN resources r ON r.id = d.to_resource_id
            JOIN resource_scopes f ON (f.resource_id, f.name) = (d.from_resource_id, d.from_scope)
            JOIN resource_scopes t ON (t.resource_id, t.name) = (d.to_resource_id, d.to_scope)
            LEFT JOIN handles h ON h.user_id = r.owner_id AND h.released_at IS NULL
            WHERE from_resource_id = $1 ORDER BY r.display_name, r.identifier, d.from_scope, d.to_scope"#,
                source.as_uuid()
            )
        )?;
        Ok(rows
            .into_iter()
            .map(|row| OutgoingDelegation {
                target_id: row.target_id,
                target_name: row.target_name,
                offer: Offer {
                    target: row.target,
                    from_scope: row.from_scope,
                    to_scope: row.to_scope,
                },
                terms: terms!(row),
                accepted: row.accepted,
            })
            .collect())
    }

    /// Reads the mappings for this hop, holding them and the scope flags until commit.
    /// Locks each mapping before its scope, in primary key order.
    ///
    /// # Errors
    /// Returns a database error outside a transaction or if the query fails.
    pub async fn delegation_policy(
        &mut self,
        source: ResourceId,
        target: ResourceId,
    ) -> Result<DelegationPolicy, DatabaseError> {
        self.executor.require_transaction()?;
        let rows = run!(
            self,
            fetch_all,
            sqlx::query_as!(
                Mapping,
                r#"SELECT d.from_scope AS "source: ResourceScope", d.to_scope AS "target: ResourceScope"
            FROM resource_delegations d
            JOIN resource_scopes s ON (s.resource_id, s.name) = (d.to_resource_id, d.to_scope)
            WHERE d.from_resource_id = $1 AND d.to_resource_id = $2 AND NOT s.sensitive
                AND d.accepted_at IS NOT NULL
            ORDER BY d.from_scope, d.to_scope
            FOR SHARE OF d, s"#,
                source.as_uuid(),
                target.as_uuid()
            )
        )?;
        Ok(DelegationPolicy(rows))
    }
}
