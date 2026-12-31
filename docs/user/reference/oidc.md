# OpenID Connect

auth.sourceorigin.dev is an OpenID Connect provider. This page lists what it
implements, for an app that talks to it directly or through an OIDC library.

## Discovery

Discovery is served at both `/.well-known/openid-configuration` (OIDC) and
`/.well-known/oauth-authorization-server` (RFC 8414, read by OAuth-only and MCP
clients); the two are the same document. JWKS is `/.well-known/jwks.json`. All three
are cacheable for an hour and readable from any origin, without credentials.
Every authorization response redirected to a client, success or error, carries
`iss` (RFC 9207), so clients that use several issuers can reject mix-ups; discovery
advertises `authorization_response_iss_parameter_supported`.

| Endpoint | Path | Discovery field |
| --- | --- | --- |
| Authorization | `/oauth/authorize` | `authorization_endpoint` |
| Pushed authorization | `/oauth/par` | `pushed_authorization_request_endpoint` |
| Device authorization | `/oauth/device_authorization` | `device_authorization_endpoint` |
| Token | `/oauth/token` | `token_endpoint` |
| Introspection | `/oauth/introspect` | `introspection_endpoint` |
| Revocation | `/oauth/revoke` | `revocation_endpoint` |
| Registration | `/oauth/register` | `registration_endpoint` |
| UserInfo | `/oidc/userinfo` | `userinfo_endpoint` |
| Logout | `/oidc/logout` | `end_session_endpoint` |
| Signing keys | `/.well-known/jwks.json` | `jwks_uri` |

## Pushed authorization requests

A client may push its authorization request (RFC 9126) instead of sending it
through the browser: it posts the usual parameters to `/oauth/par`, authenticated
as at the token endpoint, and receives a `request_uri` valid for 60 seconds. The
browser then opens `/oauth/authorize?client_id=…&request_uri=…`. The `request_uri`
works once, only for that client, and auth ignores every other parameter sent
with it, even malformed ones. A pushed request names its client with `client_id`,
even when it authenticates with HTTP Basic, and is validated exactly like a
browser one, but its errors come back as JSON. Discovery advertises `pushed_authorization_request_endpoint`.
Client-hosted request objects (`request` and `request_uri` from RFC 9101) are not
supported.

## Device authorization

An app registered for the device grant signs a device without a browser in
(RFC 8628): see
[signing in on a device without a browser](../apps/device-sign-in.md). The
device posts `client_id` and `scope`, and `resource` for tokens for an
[API](#apis-and-the-resource-parameter), to `/oauth/device_authorization`,
authenticated as at the token endpoint, and receives a `device_code`, a
`user_code`, the `verification_uri` where the user types the user code, and
`verification_uri_complete`, which fills it in. Both codes last 10 minutes.
Discovery advertises `device_authorization_endpoint`.

The device then polls the token endpoint with
`grant_type=urn:ietf:params:oauth:grant-type:device_code` and its
`device_code`, no more often than every `interval` seconds. It gets
`authorization_pending` until the user decides, `slow_down` for a poll that came
too soon, which adds 5 seconds to the interval from then on, `access_denied`
once the user refused, `expired_token` once the codes expired, and the tokens
once the user approved. A device code collects its tokens once: afterwards, and
for any other client, it is `invalid_grant`.

The user always approves on Origin Auth's page, which names the app and what it
asks for, whether or not they approved the app before. The approval creates a
session for the device alone, which ends apart from the browser that approved
it: 30 days after the device's last refresh, and 365 days after the approval
at the latest. The device's tokens carry that session as `sid`, report how
the browser that approved signed in, and never report `phr`: someone can be
tricked into approving a code shown on another's device.

## Dynamic registration

A client registers itself by posting its metadata as JSON to `/oauth/register`
(RFC 7591), and reads, replaces and deletes its registration at the
`registration_client_uri` it gets back, with its `registration_access_token`
as a Bearer token (RFC 7592). `GET` returns the same token. `HEAD` checks it
and returns no body. A successful `PUT` replaces the token and `DELETE`
invalidates it. Once the token is
[revoked](../apps/dynamic-registration.md#revoke-a-leaked-token), each of them
answers `401` with `invalid_token`.

With an initial access token, `grant_types` can include `authorization_code`
and `refresh_token`. Send the initial access token as a Bearer credential
only when registering. Use the registration access token to manage the client.

A client without an initial access token can register only where operators
allow [open registration](../apps/dynamic-registration.md#limits-of-open-registration).
Its limits apply to later updates too. Origin Auth ignores software statements.
Discovery advertises `registration_endpoint`.

## Errors

Errors use the codes of RFC 6749 §4.1.2.1 and §5.2, RFC 6750 §3.1, RFC 8628
§3.5, RFC 7591 §3.2.2 (`invalid_redirect_uri` and `invalid_client_metadata`),
RFC 8707 §2 (`invalid_target`), RFC 9126 §4 and RFC 9101 §7
(`invalid_request_uri`), OIDC Core §3.1.2.6, and OpenID Connect Unmet
Authentication Requirements 1.0 (`unmet_authentication_requirements`), with an
`error_description`. Until Origin Auth has checked the client and its
`redirect_uri`, it explains an authorization or logout request's error on its
own page, and never sends the browser to an unverified URI. Once it has, the error
goes back to the redirect URI with `iss`, and `state` only if the request had one.
Auth checks `state` is at most 512 bytes before sending any error back with it.

When client authentication fails at the token, introspection, revocation, pushed
authorization or device authorization endpoint, `invalid_client` answers `401`
with a `WWW-Authenticate: Basic` challenge if the request sent an `Authorization`
header, and `400` if it sent none. [Introspection](#introspection) also refuses
some clients that authenticated.

`UserInfo` reads the token from `Authorization: Bearer` only, as the SDKs do. It
challenges a missing token (no header, or another scheme) at `401` without an error code, a
malformed header (`Bearer` without a token, or more than one `Authorization`
header) with `invalid_request` at `400`, a rejected token with `invalid_token` at
`401`, and a token without the `openid` scope with `insufficient_scope` at `403`. Token responses carry
`Cache-Control: no-store` and `Pragma: no-cache`.

## PKCE

A public client must send an S256 PKCE challenge (`code_challenge` and
`code_challenge_method=S256`) with every authorization request. A confidential
client may leave PKCE out, as RFC 9700 §2.1.1 allows: it authenticates with its
secret when it redeems the code, and OpenID Connect's `nonce`, when it sends
one, binds the ID token to its request. Without PKCE, send a `nonce` and check
it, as RFC 9700 asks, so a stolen code can't be injected. A challenge a
confidential client sends is enforced like any other, and a code issued without
one can't be redeemed with a `code_verifier`, so an attacker can't strip PKCE
from a request. Discovery advertises `S256` in
`code_challenge_methods_supported`. The SDKs always send PKCE.

## Logout

RP-initiated logout (`end_session_endpoint`, `/oidc/logout`) takes `GET` or a
form `POST`. Post it when it carries an `id_token_hint`, as the SDKs do, so the ID
token stays out of URLs. Auth answers with its own page asking the user to
confirm, which posts the request back. Auth then signs the browser out and sends
it to the registered `post_logout_redirect_uri` with any `state`. The hint may
be an expired ID token. With a verified `id_token_hint`, it also ends the
session the hint's `sid` names if that session has no cookie at auth: a passkey
sign-in on the app's own page, or a device the app signed in with a code. Logout
ends any other session only from its own browser, so an ID token ends no more
than the sign-in it was issued for. A hint auth can't verify doesn't block the
logout: the user can still sign out, but the browser stays on auth's sign-in page. The page says so, and also
when the hint names another account than the one signed in. Every app that
received tokens from an ended session, and registered a [back-channel logout
URI](../apps/back-channel-logout.md), is told.

## Codes, tokens and consent

The endpoints implement code exchange, RS256 ID/access tokens, userinfo, opt-in
refresh tokens, revocation, RP-initiated and back-channel logout. A code
is tried once: a redemption by another client, with another `redirect_uri` or a
wrong `code_verifier` expires it and records `code_redemption_failed`, so it
can't be tried again. Every step of an authorization checks the client's registration
as it is then, under a share lock when it issues a code or tokens: a client
disabled, suspended or changed meanwhile gets nothing it no longer allows. An access token is
for one audience, its `aud`: the client itself, or the
[API the request named](#apis-and-the-resource-parameter). Only requested claims are released;
an account without a confirmed primary address has no `email` claim. Browser
clients should keep tokens in memory and use SSO again after reload.

Each app is registered with the grant types it may use: `authorization_code`,
`refresh_token`, `urn:ietf:params:oauth:grant-type:device_code`,
`client_credentials` and `urn:ietf:params:oauth:grant-type:token-exchange`. An app without `authorization_code` is refused with
`unauthorized_client` when it starts a sign-in. A token request names its grant
in `grant_type` and sends that grant's parameters: one that is missing is
refused with `invalid_request`, and a `grant_type` Origin Auth doesn't know
with `unsupported_grant_type`.

Refresh tokens are issued only when the app has the `refresh_token` grant type
and the request asks for `offline_access`: a confidential client has it by
default, and a public one doesn't. A public client's refresh token
rotates: each refresh answers with a new one, and presenting a spent one revokes
the whole grant, so a stolen copy is caught as soon as both are used. The one
exception is a refresh repeated within 10 seconds, such as two tabs refreshing
at once or a retry after a lost response: presenting the token just replaced
answers with the same new one, as long as that one hasn't been used yet. A confidential
client keeps its token, and a refresh answers with none: without the client's
secret the token is useless, so it needs no rotation (RFC 9700 §4.14), and a
refresh writes nothing.

Consent is remembered per user, client, audience and scope; explicitly trusted
clients bypass consent. A remembered consent doesn't skip the page for a public
client's private-use scheme, HTTP loopback port 80 or a loopback port it didn't
register, which any app on the device may claim (RFC 8252 §8.6). The consent page names
the host, or private-use scheme, the app sends the browser back to and the
signed-in account, which can switch to another. It labels apps under
[open registration limits](../apps/dynamic-registration.md#limits-of-open-registration)
and apps registered by accounts as unverified. When an account registered
the app, the warning includes its handle. For an API, it names the API
and its identifier, and describes each of its scopes as the API's owner did.
Users see the apps they consented to, or whose refresh
grants still work, and remove an app's access, in
[connected apps](../account/connected-apps.md). Removing it also ends its
refresh grants, signs out the devices signed in to it with a code, and stops
its outstanding codes working. An administrator removes
one the same way from the account's Connected apps page on the dashboard, and an
operator with `auth-service account <user> apps remove <client-id>`, each with a
reason the owner sees in their history.

## APIs and the `resource` parameter

An API registered with Origin Auth is a resource (RFC 8707): an identifier, the
scopes it defines, and the clients it admits, each with the scopes it may
request. [Registering an API](../apps/apis.md) shows how.

An authorization request, pushed or not, and a device authorization request
take one `resource` parameter, the API's identifier. The access token's `aud` is
then that identifier, and `scope` may list the API's scopes the client was
granted, beside Origin Auth's own. Without `resource`, the audience is the
client itself, and only Origin Auth's scopes are allowed. The ID token's `aud`
is always the client.

| Error | When |
| --- | --- |
| `invalid_target` | `resource` isn't an `https` URI without query or fragment, names no registered API, or names one the client has no access to. |
| `invalid_scope` | `scope` lists a scope the client may not request for that audience. |

A token request for the `authorization_code` or `refresh_token` grant may
repeat `resource`. It must be the one the grant was issued for: another is
`invalid_target`, and the code or refresh token is not used up. A refresh may
narrow `scope`, and keeps its audience.

When a client loses its access to an API, or the API is deleted, the refresh
tokens issued for it stop working. One that holds a scope the client may no
longer request is refused at its next use.

## Client credentials

A confidential client registered for `client_credentials` gets an access token
for itself (RFC 6749 §4.4): see
[calling an API as your app](../apps/service-tokens.md). It posts
`grant_type=client_credentials` to the token endpoint with its HTTP Basic
credentials and `resource`, and may send `scope`.

The token is for the [API](#apis-and-the-resource-parameter) `resource` names,
which the client must have access to; leaving `resource` out is
`invalid_request`. `scope` lists scopes of that API the client was granted, and every one of
them when it is left out. Origin Auth's own scopes are refused, since they
describe a user.

The access token follows RFC 9068 §2.2: `sub` and `client_id` are both the
client's ID, `aud` is the API's identifier, and it carries no `sid`,
`auth_time`, `acr`, `amr` or profile claim. It lasts five minutes. The response
has no refresh token and no ID token. `UserInfo` refuses the token.

| Error | When |
| --- | --- |
| `unauthorized_client` | The client isn't registered for the grant. A public client never is. |
| `invalid_target` | The client has no access to the `resource`. |
| `invalid_scope` | A scope isn't one the client was granted for that API. |

## Token exchange

For [delegated calls](../apps/delegation.md), the source API authenticates with
HTTP Basic and posts form fields to `/oauth/token`
([RFC 8693](https://www.rfc-editor.org/rfc/rfc8693)).

| Field | Value |
| --- | --- |
| `grant_type` | `urn:ietf:params:oauth:grant-type:token-exchange` |
| `subject_token` | A live Origin Auth user access token for this API |
| `subject_token_type` | `urn:ietf:params:oauth:token-type:access_token` |
| `resource` | One other registered API's exact identifier |
| `scope` | Optional space-separated subset, of at most 16, of the target scopes mapped from the token's scopes; without it, all of them. Sensitive scopes are excluded. |
| `requested_token_type` | Optional, same value as `subject_token_type` |

`actor_token`, `actor_token_type` and `audience` are refused. The response includes
`access_token`, `token_type=Bearer`, `issued_token_type` equal to the access
token type URN, `expires_in` and `scope`. The new token preserves `sub`, `sid`,
`auth_time`, `acr`, `amr` and the original grant reference (`grant_client_id`,
`grant_aud`, `grant_gen` and, when present, `grant_family`). It has a new
`jti`, the target's `aud` and the exchanging client's `client_id`.
`act.sub` identifies that client. Earlier actors nest under `act.act` up to
three actors in all. Profile and email claims do not travel downstream.

## Introspection

A resource's confidential client posts `token` to `/oauth/introspect` with
HTTP Basic credentials ([RFC 7662](https://www.rfc-editor.org/rfc/rfc7662)).
An optional `token_type_hint` is ignored. A valid access token for that API
returns `active: true` and its claims. Other tokens, including those for another
audience, return only `{"active":false}`. A client that
authenticates but isn't an API's confidential client gets `invalid_client` at
`400`, without a challenge. Local JWT validation alone cannot see revocation.

## Authentication claims

ID and access tokens report how the browser session behind the grant
authenticated:

| Claim | Values |
| --- | --- |
| `acr` | `phr` once a passkey confirmed the session, which a passkey sign-in does: phishing-resistant multi-factor authentication ([OpenID Connect EAP ACR Values](https://openid.net/specs/openid-connect-eap-acr-values-1_0.html)). `urn:sourceorigin:acr:social` for a session signed in with GitHub or Google only, the provider's authentication, whatever it was; and for one signed in with a recovered passkey until its recovery settles |
| `amr` | Every method the session used (RFC 8176): `pop`, `mfa` and `user` for a passkey, which proves possession of a key and requires user verification; `fed` for a provider sign-in. RFC 8176 registers no value for federation, so `fed` is SourceOrigin's own. It says how, not how strongly: gate on `acr` |
| `auth_time` | The latest authentication at the session's `acr`: its last passkey confirmation, or else its sign-in |

`phr` satisfies a `urn:sourceorigin:acr:social` requirement, not the reverse. Both values
are listed in discovery's `acr_values_supported`. An authorization request may send
`acr_values` in order of preference: the first known value becomes its target, and
unknown values are ignored. A session below the target signs in again, on a login
page offering only passkeys for `phr`; with `prompt=none` the request fails with
`login_required`. If a passkey sign-in for the request still falls short, as a
recovered passkey does, the request fails with `unmet_authentication_requirements`
rather than asking again. With no known value, the tokens report what the session
reached.

Signing in again (`prompt=login`, `max_age`, a target) re-authenticates the
browser's session rather than starting another, so `sid` stays the same: a passkey
confirms it, and a social sign-in renews it only before any passkey confirmation,
since it would lower `acr`. Every re-authentication, including a passkey
confirmation for a settings change, replaces the session cookie, so a copied cookie
never gains the new authentication. Signing in as another account revokes the previous
session. A refresh token keeps reporting the authentication of the code it came
from, even after the session re-authenticates.

An API that needs a stronger or more recent sign-in answers with an RFC 9470
step-up challenge, and its client signs the user in again with that challenge's
`acr_values` and `max_age`. [Step-up authentication](../apps/step-up.md)
explains how to choose a requirement and handle the challenge.
