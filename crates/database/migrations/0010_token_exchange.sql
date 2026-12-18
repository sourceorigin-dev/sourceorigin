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

-- Consent and Connected apps show the same reachable destinations: every
-- scope a granted scope can become in up to three exchanges, each made by an
-- enabled exchange client bound to its source, by the names and descriptions
-- the target owners gave them.
CREATE FUNCTION delegated_scopes(source_id UUID, granted TEXT[]) RETURNS JSONB
LANGUAGE sql STABLE SET search_path = pg_catalog, public, pg_temp AS $$
    WITH RECURSIVE reach(resource_id, scope, hops) AS (
        SELECT source_id, g, 0 FROM unnest(granted) AS g
        UNION
        SELECT d.to_resource_id, d.to_scope, r.hops + 1
        FROM reach r
        JOIN resources f ON f.id = r.resource_id
        JOIN oidc_clients c ON c.id = f.client_id
        JOIN resource_delegations d ON (d.from_resource_id, d.from_scope) = (r.resource_id, r.scope)
        JOIN resource_scopes s ON (s.resource_id, s.name) = (d.to_resource_id, d.to_scope)
        WHERE r.hops < 3 AND NOT s.sensitive AND c.enabled
            AND c.grant_types ? 'urn:ietf:params:oauth:grant-type:token-exchange'
    ), reached AS (
        SELECT DISTINCT t.identifier, t.display_name, s.name, s.description
        FROM reach r
        JOIN resources t ON t.id = r.resource_id
        JOIN resource_scopes s ON (s.resource_id, s.name) = (r.resource_id, r.scope)
        WHERE r.hops > 0
    )
    SELECT COALESCE(jsonb_agg(jsonb_build_object(
        'target', identifier, 'target_name', display_name,
        'to_scope', name, 'description', description
    ) ORDER BY display_name, identifier, name), '[]'::jsonb)
    FROM reached
$$;
