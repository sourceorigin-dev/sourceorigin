-- Apps that take their users' lifecycle over SCIM 2.0 (RFC 7644): auth is the
-- SCIM client and pushes each account holding a consent for the client to the
-- app's SCIM endpoint. The bearer token is sealed under the key-encryption key,
-- bound to the client's ID, as signing keys are; it is never stored in the clear.
-- Deleting the client deletes its target, and with it what auth knows of the
-- accounts it pushed.
CREATE TABLE scim_targets (
    client_id TEXT PRIMARY KEY REFERENCES oidc_clients(id) ON DELETE CASCADE,
    base_url TEXT NOT NULL CHECK (base_url LIKE 'https://%'),
    sealed_token BYTEA NOT NULL,
    deprovision TEXT NOT NULL DEFAULT 'deactivate' CHECK (deprovision IN ('deactivate', 'delete')),
    enabled BOOLEAN NOT NULL DEFAULT TRUE,
    -- What the last failed request ended with: a status code or an error kind.
    last_error TEXT,
    last_error_at TIMESTAMPTZ,
    last_success_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

-- The SCIM User each account is at each target, as the app last acknowledged
-- it. No foreign key to users: once an account is purged, this row is what lets
-- its SCIM delivery delete the app's user, and that delivery deletes the row.
CREATE TABLE scim_resources (
    client_id TEXT NOT NULL REFERENCES scim_targets(client_id) ON DELETE CASCADE,
    user_id UUID NOT NULL,
    remote_id TEXT NOT NULL CHECK (remote_id <> ''),
    pushed JSONB NOT NULL,
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (client_id, user_id)
);
CREATE INDEX scim_resources_user_idx ON scim_resources (user_id);
