-- Deleting a session makes PostgreSQL check that no authorization code references
-- it. Without this index it reads every stored code, once per session, so cleanup's
-- batch of expired sessions slows down as codes pile up, until it times out and the
-- sessions stay. The previous release only gets faster: no query changes.
--
-- webauthn_ceremonies, federation_transactions and pending_federation reference
-- sessions without an index too. Their rows expire within 10 minutes, so they stay
-- too few to matter.
CREATE INDEX authorization_codes_session_idx ON authorization_codes (session_id);
