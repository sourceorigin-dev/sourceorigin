-- A dynamic registration may start without an owner. Once it has one, a
-- purge may clear it only on a tombstone, just as for a console registration.
CREATE FUNCTION keep_live_client_owner() RETURNS TRIGGER
LANGUAGE plpgsql SET search_path = pg_catalog, public, pg_temp AS $$
BEGIN
    RAISE EXCEPTION 'a live client cannot lose its owner' USING ERRCODE = 'check_violation';
END $$;
REVOKE EXECUTE ON FUNCTION keep_live_client_owner() FROM PUBLIC;
CREATE TRIGGER oidc_clients_keep_live_owner
    BEFORE UPDATE OF owner_id ON oidc_clients
    FOR EACH ROW WHEN (
        OLD.created_via = 'registration' AND OLD.owner_id IS NOT NULL
        AND NEW.owner_id IS NULL AND NEW.deleted_at IS NULL
    )
    EXECUTE FUNCTION keep_live_client_owner();
