-- A native app's private-use redirect URI, such as com.example.app:/callback, has
-- no origin browsers send, so its origin is NULL and no Origin header matches it.
--
-- Restoring the release before this one is unsafe once a public client has
-- registered a private-use redirect URI: that release would still send codes to
-- it, but would skip the consent page on the user's saved consent, which any app
-- on the device claiming the scheme could then use (RFC 8252 §8.6). It also
-- refuses to update such a client. Remove those URIs before restoring it
-- (`auth-service client update <id> --remove-redirect-uri <uri>`).
ALTER TABLE oidc_redirect_uris ALTER COLUMN origin DROP NOT NULL;
