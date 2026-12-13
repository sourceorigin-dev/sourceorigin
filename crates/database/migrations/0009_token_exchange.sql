-- A resource authenticates as one confidential client. Access to an API as
-- a consumer never gives a client the authority to act as that API.
ALTER TABLE resources ADD COLUMN client_id TEXT REFERENCES oidc_clients(id);
CREATE INDEX resources_client_idx ON resources (client_id) WHERE client_id IS NOT NULL;
ALTER TABLE oidc_clients ADD CONSTRAINT exchange_confidential
    CHECK (client_type = 'confidential' OR NOT grant_types ? 'urn:ietf:params:oauth:grant-type:token-exchange');

-- Dropping either scope removes the permission, even if its name is reused.
ALTER TABLE resource_scopes ADD COLUMN sensitive BOOLEAN NOT NULL DEFAULT FALSE;
CREATE TABLE resource_delegations (
    from_resource_id UUID NOT NULL,
    from_scope TEXT NOT NULL,
    to_resource_id UUID NOT NULL,
    to_scope TEXT NOT NULL,
    PRIMARY KEY (from_resource_id, from_scope, to_resource_id, to_scope),
    FOREIGN KEY (from_resource_id, from_scope) REFERENCES resource_scopes ON DELETE CASCADE,
    FOREIGN KEY (to_resource_id, to_scope) REFERENCES resource_scopes ON DELETE CASCADE,
    CHECK (from_resource_id <> to_resource_id)
);
CREATE INDEX resource_delegations_target_idx ON resource_delegations (to_resource_id, to_scope);

-- Withdrawal deletes consent. A fresh generation on insertion keeps an old
-- token inactive even after reapproval. Implicit grants for trusted apps
-- never count as a user's explicit approval.
ALTER TABLE oidc_consents
    ADD COLUMN generation UUID NOT NULL DEFAULT uuidv7(),
    ADD COLUMN implicit BOOLEAN NOT NULL DEFAULT FALSE,
    DROP CONSTRAINT oidc_consents_pkey,
    ADD PRIMARY KEY (user_id, client_id, audience, implicit);

-- Consent and Connected apps show the same reachable destinations.
CREATE FUNCTION delegated_scopes(source_id UUID, granted TEXT[]) RETURNS JSONB
LANGUAGE sql STABLE SET search_path = pg_catalog, public, pg_temp AS $$
    SELECT COALESCE(jsonb_agg(jsonb_build_object(
        'from_scope', d.from_scope, 'target', t.identifier, 'to_scope', d.to_scope
    ) ORDER BY t.identifier, d.from_scope, d.to_scope), '[]'::jsonb)
    FROM resource_delegations d
    JOIN resources t ON t.id = d.to_resource_id
    JOIN resource_scopes s ON (s.resource_id, s.name) = (d.to_resource_id, d.to_scope)
    WHERE d.from_resource_id = source_id AND d.from_scope = ANY(granted) AND NOT s.sensitive
$$;
