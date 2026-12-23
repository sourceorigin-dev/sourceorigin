CREATE TABLE registration_tokens (
    id UUID PRIMARY KEY,
    owner_id UUID REFERENCES users(id) ON DELETE CASCADE,
    secret_digest BYTEA NOT NULL UNIQUE CHECK (octet_length(secret_digest) = 32),
    label TEXT NOT NULL CHECK (char_length(label) BETWEEN 1 AND 80),
    remaining_uses INTEGER CHECK (remaining_uses >= 0),
    expires_at TIMESTAMPTZ NOT NULL,
    revoked_at TIMESTAMPTZ,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CHECK (expires_at > created_at AND expires_at <= created_at + interval '2160 hours')
);

CREATE INDEX registration_tokens_by_owner ON registration_tokens (owner_id, created_at DESC);

ALTER TABLE oidc_clients ADD COLUMN initial_token_id UUID
    REFERENCES registration_tokens(id) ON DELETE SET NULL;

CREATE INDEX oidc_clients_by_initial_token ON oidc_clients (initial_token_id)
    WHERE initial_token_id IS NOT NULL;
