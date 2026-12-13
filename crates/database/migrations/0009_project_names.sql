-- The primary key and generated skeleton arbitrate every claim, including a
-- race between signup and a project. A project can be the first to claim a
-- name. In that case there is no profile claim date, even after owner purge.
-- Existing profiles keep their dates. Leave the catalog listener disabled
-- until every Auth instance understands rows without a profile.
ALTER TABLE handles
    ALTER COLUMN claimed_at DROP NOT NULL,
    ADD COLUMN project_id UUID UNIQUE,
    ADD COLUMN project_owner_id UUID REFERENCES users(id) ON DELETE SET NULL,
    ADD COLUMN owner_revision BIGINT NOT NULL DEFAULT 0,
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

-- Reuse an abandoned name or project ID immediately, before the next cleanup
-- batch. Never delete a profile, including a renamed or purged one.
CREATE FUNCTION discard_abandoned_name() RETURNS trigger
LANGUAGE plpgsql SET search_path = pg_catalog, public, pg_temp AS $$
DECLARE
    expired RECORD;
BEGIN
    -- Two projects can retry with each other's expired names. Lock both
    -- rows in the same order whichever of the two names was requested.
    FOR expired IN
        SELECT handle, claimed_at, project_id FROM handles
        WHERE (skeleton = handle_skeleton(NEW.handle) OR project_id = NEW.project_id)
            AND hold_until <= clock_timestamp()
        ORDER BY handle FOR UPDATE
    LOOP
        IF expired.claimed_at IS NULL THEN
            DELETE FROM handles WHERE handle = expired.handle;
        ELSIF expired.project_id = NEW.project_id AND expired.handle <> NEW.handle THEN
            UPDATE handles SET project_owner_id = NULL, project_id = NULL, reservation_id = NULL, hold_until = NULL
            WHERE handle = expired.handle;
        END IF;
    END LOOP;
    RETURN NEW;
END $$;
CREATE TRIGGER handles_discard_abandoned
    BEFORE INSERT ON handles FOR EACH ROW EXECUTE FUNCTION discard_abandoned_name();
