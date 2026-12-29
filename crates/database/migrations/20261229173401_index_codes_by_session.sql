-- Deleting a session makes PostgreSQL check that no authorization code references
-- it. Without this index it reads every stored code, once per session, so cleanup's
-- batch of expired sessions slows down as codes pile up, until it times out and the
-- sessions stay. The previous release needs no change, but writes to
-- authorization_codes, so sign-ins to apps, wait while the index is built.
--
-- webauthn_ceremonies, federation_transactions and pending_federation reference
-- sessions without an index too. Their rows expire within 10 minutes, so they stay
-- too few to matter at the traffic we expect.
CREATE INDEX authorization_codes_session_idx ON authorization_codes (session_id);
