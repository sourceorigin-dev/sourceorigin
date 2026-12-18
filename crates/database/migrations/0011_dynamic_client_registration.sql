-- Dynamic client registration (RFC 7591/7592). A client that registered itself
-- manages its registration with a registration access token, of which only the
-- SHA-256 digest is stored, replaced on every update. A client registered
-- without a token, in open mode, keeps the 'open' policy until an operator or
-- administrator lifts it: `RegistrationPolicy::check` holds its limits for every
-- writer, and this constraint the two the schema can see.
ALTER TABLE oidc_clients
    ADD COLUMN registration_policy TEXT NOT NULL DEFAULT 'standard'
        CHECK (registration_policy IN ('standard', 'open')),
    ADD COLUMN registration_token_digest BYTEA
        CHECK (octet_length(registration_token_digest) = 32),
    ADD CONSTRAINT oidc_clients_open_registration_public
        CHECK (registration_policy = 'standard' OR (client_type = 'public' AND NOT trusted));

-- A deleted client's registration access token stops working with it.
CREATE OR REPLACE FUNCTION scrub_deleted_client() RETURNS TRIGGER
LANGUAGE plpgsql SET search_path = pg_catalog, public, pg_temp AS $$
BEGIN
    NEW.display_name := '';
    NEW.backchannel_logout_uri := NULL;
    NEW.registration_token_digest := NULL;
    DELETE FROM oidc_redirect_uris WHERE client_id = NEW.id;
    RETURN NEW;
END $$;
