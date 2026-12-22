//! Resource authentication and incoming scope mappings.

use super::{
    ClientId, DatabaseError, Delegation, RepositoryExecutor, ResourceId, ResourceIdentifier,
    ResourceRepository, ResourceScope,
};
use sourceorigin_common::{UserId, protocol::oauth::Scopes};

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

    /// Locks the resources that `clients` authenticate as until the transaction
    /// ends, in ID order. A change to a resource locks it before families and
    /// clients, so deleting a client, which clears its bindings, takes these first.
    ///
    /// # Errors
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn lock_bound(&mut self, clients: &[ClientId]) -> Result<(), DatabaseError> {
        self.executor.require_transaction()?;
        let clients: Vec<&str> = clients.iter().map(ClientId::as_str).collect();
        run!(
            self,
            fetch_all,
            sqlx::query_scalar!(
                "SELECT id FROM resources WHERE client_id = ANY($1) ORDER BY id FOR UPDATE",
                &clients as &[&str],
            )
        )?;
        Ok(())
    }

    /// Locks the resources `owner` manages until the transaction ends, in ID order,
    /// before a purge changes families and clients, as [`Self::lock_bound`] does.
    ///
    /// # Errors
    /// Returns [`DatabaseError::OutsideTransaction`] outside a transaction, or
    /// another [`DatabaseError`] if the query fails.
    pub async fn lock_owned(&mut self, owner: UserId) -> Result<(), DatabaseError> {
        self.executor.require_transaction()?;
        run!(
            self,
            fetch_all,
            sqlx::query_scalar!(
                "SELECT id FROM resources WHERE owner_id = $1 ORDER BY id FOR UPDATE",
                owner.as_uuid(),
            )
        )?;
        Ok(())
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

    /// Adds or removes an incoming mapping. Returns whether a row changed.
    ///
    /// # Errors
    /// Returns a database error if the write fails.
    pub async fn delegate(
        &mut self,
        source: ResourceId,
        target: ResourceId,
        mapping: &Delegation,
        revoke: bool,
    ) -> Result<bool, DatabaseError> {
        let from = mapping.from_scope.as_str();
        let to = mapping.to_scope.as_str();
        if revoke {
            run!(
                self,
                changed_one,
                sqlx::query!(
                "DELETE FROM resource_delegations WHERE from_resource_id = $1 AND from_scope = $2
                    AND to_resource_id = $3 AND to_scope = $4",
                source.as_uuid(), from, target.as_uuid(), to
            )
            )
        } else {
            run!(self, changed_one, sqlx::query!(
                "INSERT INTO resource_delegations (from_resource_id, from_scope, to_resource_id, to_scope)
                 VALUES ($1, $2, $3, $4) ON CONFLICT DO NOTHING",
                source.as_uuid(), from, target.as_uuid(), to
            ))
        }
    }

    /// Lists the mappings managed by the target's owner.
    pub(super) async fn delegations(
        &mut self,
        target: ResourceId,
    ) -> Result<Vec<Delegation>, DatabaseError> {
        run!(
            self,
            fetch_all,
            sqlx::query_as!(
                Delegation,
                r#"SELECT r.identifier AS "source: ResourceIdentifier", d.from_scope AS "from_scope: ResourceScope",
                d.to_scope AS "to_scope: ResourceScope"
            FROM resource_delegations d JOIN resources r ON r.id = d.from_resource_id
            WHERE to_resource_id = $1 ORDER BY r.identifier, d.from_scope, d.to_scope"#,
                target.as_uuid()
            )
        )
    }

    /// Reads the mappings for this hop, holding them and the scope flags until commit.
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
            FOR SHARE OF d, s"#,
                source.as_uuid(),
                target.as_uuid()
            )
        )?;
        Ok(DelegationPolicy(rows))
    }
}
