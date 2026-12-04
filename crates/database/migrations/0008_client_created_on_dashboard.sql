-- created_via records 'dashboard' for a client an administrator registers on the
-- admin dashboard, which was recorded as 'cli' until now. The clients registered
-- there before keep 'cli': which path registered them was not recorded.
ALTER TABLE oidc_clients
    DROP CONSTRAINT oidc_clients_created_via_check,
    ADD CONSTRAINT oidc_clients_created_via_check
        CHECK (created_via IN ('cli', 'dashboard', 'account', 'registration'));
