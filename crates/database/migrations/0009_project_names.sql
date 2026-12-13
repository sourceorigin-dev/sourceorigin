-- The primary key and generated skeleton arbitrate every claim, including a
-- race between signup and a project. A project can be the first to claim a
-- name. In that case there is no profile claim date, even after owner purge.
-- Existing profiles keep their dates. Leave the catalog listener disabled
-- until every Auth instance understands rows without a profile.
ALTER TABLE handles
    ALTER COLUMN claimed_at DROP NOT NULL,
    ADD COLUMN project_id UUID UNIQUE,
    ADD COLUMN project_owner_id UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN reservation_id UUID UNIQUE,
    ADD COLUMN hold_until TIMESTAMPTZ,
    ADD CONSTRAINT name_has_binding CHECK (
        claimed_at IS NOT NULL OR (project_id IS NOT NULL AND user_id IS NULL AND released_at IS NULL)
    ),
    ADD CONSTRAINT project_has_reservation CHECK (
        (project_id IS NOT NULL AND reservation_id IS NOT NULL)
        OR (project_id IS NULL AND reservation_id IS NULL AND project_owner_id IS NULL AND hold_until IS NULL)
    );

CREATE INDEX handles_projects_by_owner ON handles (project_owner_id) WHERE project_owner_id IS NOT NULL;
CREATE INDEX handles_expiring ON handles (hold_until) WHERE hold_until IS NOT NULL;

-- A new claim can reuse an abandoned name immediately, before the next cleanup
-- batch. Never delete a profile, including a renamed or purged one.
CREATE FUNCTION discard_abandoned_name() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, public, pg_temp AS $$
BEGIN
    DELETE FROM handles
    WHERE skeleton = handle_skeleton(NEW.handle) AND claimed_at IS NULL
        AND hold_until <= clock_timestamp();
    RETURN NEW;
END $$;
CREATE TRIGGER handles_discard_abandoned
    BEFORE INSERT ON handles FOR EACH ROW EXECUTE FUNCTION discard_abandoned_name();
