-- Consent and Connected apps name each API a granted scope reaches, and
-- describe each scope there, as the target owners did, rather than showing
-- the scope that leads there.
CREATE OR REPLACE FUNCTION delegated_scopes(source_id UUID, granted TEXT[]) RETURNS JSONB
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
