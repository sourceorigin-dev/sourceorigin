-- Cleanup visits the least recently used open registrations first.
CREATE INDEX oidc_clients_idle_open_idx ON oidc_clients (coalesce(last_used_at, created_at), id)
    WHERE deleted_at IS NULL AND created_via = 'registration'
    AND registration_policy = 'open' AND owner_id IS NULL;
