# Authorization flow

This page explains how auth runs OpenID Connect inside: what it stores at each
step of an authorization, how codes become tokens, and how refresh tokens,
revocation, userinfo and logout work. Read it before changing anything under
`apps/auth/src/oidc`. For the protocol as apps see it, read the
[OpenID Connect reference](../../user/reference/oidc.md) instead.

| Module | Holds |
| --- | --- |
| `oidc/mod.rs` | `OidcApplication`, its routes, the discovery document, client authentication and opaque tokens |
| `oidc/error.rs` | `OAuthError`, its status and `WWW-Authenticate` challenge, and the client redirect carrying it |
| `oidc/authorize/` | Authorization requests, pushed requests, the sign-in requirements and the consent decision |
| `oidc/inline.rs` | Completing a pushed request from a passkey sign-in on an app's own page |
| `oidc/policy.rs` | `ClientPolicy`, the check of the client's current registration |
| `oidc/device.rs` | The device authorization grant: its endpoint, the user's decision and the device's polls |
| `oidc/token/mod.rs` | The token, revocation and userinfo endpoints |
| `oidc/logout.rs` | RP-initiated logout, validated when its page asks to confirm it and again when the user confirms |
| `oidc/hint.rs` | `id_token_hint`, read alike by authorization and logout |
| `web/auth/` | The sign-in, consent, device and logout pages the flow sends the browser to |

```text
app ──/oauth/par──▶ pending request (60 s) ──request_uri──┐
browser ──/oauth/authorize──▶ pending request (10 min) ◀──┘ claimed once
        │ session falls short?  ──▶ /login ─┐
        │ consent needed?       ──▶ /authorize (consent page)
        ▼                                    │ /oauth/authorize/resume
     code (2 min) ──redirect──▶ app ◀───────┘
app ──/oauth/token──▶ access + ID token (5 min), refresh family
```

## Opaque tokens

Pending requests, codes, refresh tokens and device codes are opaque tokens,
written `<prefix>_<id>.<secret>` (`OpaqueToken`). The prefix, `par_v1`, `pac_v1`,
`prt_v1` or `pdc_v1`, binds a token to one purpose, so a code never passes as a
refresh token. The ID names the row. Only an HMAC of the secret is stored, under the
current token digest key, with that key's fingerprint; a lookup accepts the
digest under every configured key, so a change of key breaks nothing
([token digest keys](keys.md#token-digest-keys)).

## Pending authorizations

`/oauth/authorize` (`OidcApplication::authorize`) takes a request by query or
form post. It reads a pushed request's `client_id` and `request_uri` first, so no
other parameter can fail it. Otherwise it finds the client, which must be
enabled, matches `redirect_uri` against its registration (exactly, but for the
port of a public client's HTTP loopback IP, RFC 8252 §7.3), and bounds
`state`. Until then an error answers as OAuth error JSON, which a browser's
navigation reads on auth's error page; from then on, every error goes back to the
client's redirect URI with `iss`, and `state` if the request had one
(`ClientRedirect`).

`AuthorizationParameters::validate` checks the rest the same way for browser and
pushed requests, one named step per check: no request object and no
`response_mode` but `query`, an `id_token_hint` that auth signed for this
client, which names the only account that may answer
([read as logout reads it](#id-token-hints)), `response_type=code`
(`unsupported_response_type` for another), a client whose grant types include
`authorization_code` (`unauthorized_client` otherwise), an
S256 PKCE challenge, which only a confidential client may leave out, `state`, the scopes the client may request for the
[audience the request names](#audiences-and-resources), `nonce`,
`max_age` and `prompt`. It returns a `ValidatedAuthorization`, whose `store`
saves the request and returns its token. The request is stored in
`authorization_requests` for ten minutes, with its first known `acr_values`
entry as its target `acr`. The browser carries its opaque token, the
transaction, from then on.

A client registered to push its requests is refused here with
`unauthorized_client`.

### Audiences and resources

A grant has one audience, stored as text on the request, the code, the consent
and the refresh family: the client's own ID, or the identifier of a resource
(RFC 8707), an API registered in `resources` with the scopes it defines
(`resource_scopes`) and the clients it admits (`client_resource_access`).

`Scopes::requested` reads the one `resource` parameter of an authorization or
device authorization request. Without it, the audience is the client and the
scopes must be among the client's `allowed_scopes`, which hold only auth's own.
With it, the client must have access to that resource (`invalid_target`
otherwise), and each scope must be one of auth's the client allows or one of
the resource's it was granted (`invalid_scope`). `StoredOidcClient::scopes_for`
answers both from the client's row, which carries its resources, so
`ClientPolicy` checks them again at every later step from the same read.

The token endpoint accepts `resource` on a code exchange and a refresh, and
`Scopes::same_target` refuses one that is not the grant's audience before
anything is consumed.

Nothing references a resource by key from a grant. `ResourceRepository`
therefore ends the grants itself, in the statement that removes what they rely
on: revoking a client's access ends its families and consents for the resource, and
deleting a resource revokes every family and deletes every consent for it.
`ResourceRegistry` (`apps/auth/src/resources`) is the one place that changes
resources, for the console, the dashboard, the `resource` command and the purge
of their owner, and records each change's event.

A change to what a client may request of a resource (granting, revoking,
removing a scope, deleting the resource) first locks the clients it concerns:
granting and revoking lock only the client they name, the others every client the
resource admits. It locks their families for the resource, then their rows, in ID
order. A token being issued holds its client's row share-locked through issuance
(`ClientPolicy::share`), so the change waits for it, and a request that comes
after sees the change. A token exchange also holds the delegations it relies on,
which removing a scope or deleting the resource locks before it deletes them.

### Pushed requests

`/oauth/par` (`push_authorization`) authenticates the client as the token
endpoint does, validates the parameters the same way, and stores the request
for 60 seconds, answering `request_uri` with the token after
`urn:ietf:params:oauth:request_uri:`. Errors are JSON, since no browser is
involved.

The browser then brings `request_uri` and `client_id` to `/oauth/authorize`,
which ignores every other parameter. Claiming it (`claim`) works once, only for
that client: it gives the request a new secret and ten more minutes, and records
when it was claimed as when it started, so `prompt=login` and `max_age` count
from there.

### Dynamic registration

`oidc/registration.rs` serves `/oauth/register` (RFC 7591) and
`/oauth/register/{client_id}` (RFC 7592), a security class of their own
(`Endpoint::Registration`) with their own rate budget, that reads no cookie. A
request's JSON becomes the `ClientSettings` the developer console validates,
and every change goes through `ClientRegistry`, as the console's do. The
client's registration access token is a `RegistrationAccessToken` whose SHA-256
digest is stored in `oidc_clients.registration_token_digest`. Reads check
the digest under a shared client lock. Updates and deletions check it under
the write lock. `DELETE` first checks the token without locking. The registry
then locks the accounts connected to the client, as a refresh locks its account
first. The endpoint locks the client and checks the token again, and only then
does the registry delete it.
`GET` returns the verified token from the request. Axum handles `HEAD`
through the same handler and removes the body. A successful `PUT` rotates
the token and `DELETE` clears its digest.

`ClientRegistry::revoke_registration_access` clears the digest too, under the
client's write lock and without locking refresh families. An update made with
the token either commits first, and the token it issued is revoked, or finds no
digest and is refused. A `DELETE` that passed its first check is refused the
same way.

Origin Auth checks the Bearer header before opening a registration transaction.
Only open registration accepts a missing header. The SHA-256 digest of the
entire initial access token identifies a row in `registration_tokens`.
Registration locks its active owner, if any, before
checking the console quotas. The same transaction conditionally spends one
use, checks expiry and revocation again, and links the client to its token.
If another request spent the last use, the new client rolls back too.

`ClientRegistration::registration_policy` holds open registration's limits.
`ClientRegistry` checks them (`RegistrationPolicy::check`) on every create,
update and apply, and `ResourceRegistry` refuses to grant such a client a
resource (`RegistrationPolicy::admits_resources`), so no path, an operator's
included, writes a registration that breaks them; only an operator's update that sets
`RegistrationPolicy::Standard` lifts them.

## Sign-in and consent

`continue_authorization` decides where the browser goes. Every step that reads a
pending request first checks it against the client's registration as it is now
(`ClientPolicy`), so a client disabled, suspended or changed meanwhile leads the
browser nowhere it no longer allows.

1. **Does the session meet the request?** `session_satisfies` checks the hinted
   account, a sign-in after the request started for `prompt=login` or
   `max_age=0`, and the target `acr` and a positive `max_age` as a
   `StepUpRequirement`, the rule resources apply. The session's `acr` and
   `auth_time` come from [`SessionAuthentication`](sessions.md#authentication-claims).
2. **If not**, the browser goes to `/login?transaction=…`, with the target `acr`,
   so the page offers only the methods that reach it. Once signed in, the sign-in
   page continues the authorization in-process, or a provider's callback resumes
   it at `/oauth/authorize/resume`. With `prompt=none`, the client gets
   `login_required` instead. A passkey that signed in for this request but still
   falls short, as a recovered passkey in probation does, ends it with
   `unmet_authentication_requirements`, so the browser does not loop.
3. **A recovery that can be undone.** A sign-in made for the request, to an
   account with a recovery that can still be undone, first asks on the sign-in
   page whether it was the owner's.
4. **Consent.** A trusted client, or one the account already consented to for
   these scopes and audience, skips the consent page unless `prompt=consent`
   asks for it. Saved consent counts only for a redirect URI registered exactly,
   and never for a public client's private-use scheme or HTTP loopback URI
   without a port, which names port 80
   (`StoredOidcClient::remembers_consent_for`, RFC 8252 §8.6). A loopback port
   registered exactly keeps it, as a browser app's in local development does,
   though another app could listen there while the client's isn't running.
   Otherwise the browser goes to `/authorize?transaction=…`, or the client gets
   `consent_required` for `prompt=none`.

`decide` (`authorize/consent.rs`) consumes the pending request, whether the
consent page posted the decision or consent was implicit. An approval locks the
account and the session first, so a consent never commits after its session
ended, then share-locks the client (`ClientPolicy::share`) and checks its policy
again. An explicit approval the account hadn't already given saves the consent,
per account, client, audience and scopes, and records `ConsentGranted`. A denial
redirects with `access_denied`.

Each step a sign-in passes, from `requested` through `sign_in` and `consent` to
`authorized` or `denied`, is an `authorization_steps` row
([analytics](analytics.md#consent)). A `prompt=none` request, a browser that
sends Global Privacy Control and a signed-in account that left usage statistics
count nothing. Each app's Insights read these rows.

### Codes

An approval issues an authorization code (`issue_code`), stored in
`authorization_codes` for two minutes. It is bound to the client, the redirect
URI, the PKCE challenge, the nonce, the scopes and audience, and the session, and
it copies the session's `SessionAuthentication` as it is then.

### On an app's own page

A trusted client may complete a pushed request with a passkey sign-in on its own
page, from an approved related origin ([passkey sign-in on your own
pages](../../user/apps/passkey-sign-in.md)). The ceremony claims the request
(`claim_inline`) and, once the passkey signed in, consumes it and issues its code
(`complete_inline`), which goes back to the page as JSON with `state` and `iss`.
The client must still be trusted and the origin approved. A request that needs
auth's own pages answers `interaction_required` instead, and the app sends the
browser to auth: one with `prompt=consent` or `prompt=none`, a sign-in that falls
short of it, or an account with a recovery that can still be undone.

## The token endpoint

`/oauth/token` (`token/mod.rs`) first authenticates the client
(`authenticate_client`). A public client sends its ID alone. A confidential one
sends HTTP Basic credentials, compared in constant time with the digests of
every active secret, so the previous secrets work during a rotation's grace
period.

Only then does it parse `grant_type` and read the grant's own parameters, each
grant into a type of its own (`CodeExchange`, `Refresh`, `DeviceRedemption`,
`ClientCredentials`, `Exchange`), so a failed authentication answers before a bad grant. A
parameter the grant needs and the request lacks is `invalid_request`. The
handler matches `GrantType` exhaustively, so a grant the metadata advertises
can't go unhandled.

### Exchanging a code

`exchange_code` runs in one transaction:

1. It locks the code's account, then the code (`lock_code`), and checks that the
   form redeems it: the same client, the same `redirect_uri`, and a
   `code_verifier` matching its PKCE challenge, or none for a code issued
   without one. A failed check expires the code
   and records `CodeRedemptionFailed`, so a code is tried once. The account is
   locked whatever its status, and a disabled one isn't refused here. Its code
   fails as any other would: another client presenting it gets the usual
   rejection, and a replay of it is recorded.
2. It consumes the code, if its session and account are still active. A code
   redeemed before is a replay: the refresh families issued from it are revoked
   and `CodeReplayed` is recorded, before the request is rejected. The browser session stays signed in, since a leaked code
   exposes the client's callback, not the session cookie.
3. It locks the session, which must still be active, share-locks the client and
   checks its policy, and, for an untrusted client, reads the consent again, so
   a consent withdrawn since the code was issued fails the exchange.
4. It signs the tokens, with the claims the scopes release, and records
   `GrantEvent::Issued`.

Tokens are signed with the current key set ([keys](keys.md)). The access token
(`at+jwt`) is for the request's audience; an ID token is issued when the scopes
include `openid`, with the request's nonce. Both last five minutes
(`ACCESS_TOKEN_SECONDS`) and report the code's authentication, not the
session's current one. Once the transaction commits, each response is a
`tokens_issued` [analytics](analytics.md) row, with its grant type, its client
and which tokens it carried.

### Client credentials

`client_credentials` (`token/mod.rs`) issues a confidential client a token for
itself: for the resource it names, which it must always name, since any
resource's owner may admit a client and so change which would be its only
one. It gets the scopes of it the
client was granted. It reads the client again, its row share-locked until the
token is signed (`ClientPolicy::share`), so a change to the client or to its
access waits for the token, or is seen by it. Nothing is stored and no event is
recorded: the grant is the client's access to the resource, which granting it
recorded. Its response is a `tokens_issued` row, as every grant's is.

`AccessGrant` builds the claims every access token has: client, audience,
scopes and times, with the subject it is given and no session, authentication
or profile. A user's grant (`TokenGrant::issue`) adds those; the client's own
token uses the claims as they are, with the client's ID as `sub` (RFC 9068
§2.2), so it can't carry a user's.

Only a confidential client may be registered with the grant:
`ClientKind::grant_types` refuses it for a public one, and a `CHECK` on
`oidc_clients` holds it for every writer.

### Delegated access

`oidc/token/exchange.rs` shares `inspect` between exchange and introspection.
It verifies the signed `at+jwt`, requires exactly one audience bound to the
authenticated client and checks the issuing client. For a user token,
`active_grant` checks the account, session, original client, resource access,
consent generation and any refresh family. A token uses the user's explicit
grant when it covers the scopes. Otherwise a trusted client's token uses a
separate implicit grant, in `oidc_implicit_grants`, which cannot satisfy an
explicit consent check. It ends when the client stops being trusted or loses
access to the API, and its access tokens stay inactive even if that returns.
Refresh grants last through a loss of trust, but can't be used until the client
is trusted again or the user approves it. `oidc_grants` is the view over both. Approving a device code leaves an
implicit grant and its generation intact.
Deleting a consent and granting it again gives it a new UUID generation.

`resources.client_id` identifies the API. A row in `client_resource_access`
only allows direct requests. The target owner edits `resource_delegations`
through `ResourceRegistry`. A row counts once `accepted_at` is set: at once when
one owner has both APIs, otherwise when the source's owner accepts it
(`ResourceRegistry::answer`). Both scope keys cascade on deletion.
`DelegationPolicy::permitted` maps only scopes on this token, excluding
sensitive targets. Exchange rejects an empty result or any requested addition.
The SQL function `delegated_scopes` gives consent and Connected apps the same
reach: each scope a granted scope can become in up to three exchanges, following
only APIs whose bound client is enabled and has the grant type.

The new token keeps the original `GrantRef` and authentication, prepends the
client to `act` and expires when the subject token or its session expires,
whichever comes first. Introspection and further exchanges refuse it once any
client in its `act` chain is disabled. Up to three actors
can appear. `GrantEvent::Exchanged` records each hop in the user's history.
See the [protocol reference](../../user/reference/oidc.md#token-exchange).

### Refresh families

A refresh token is issued only when the client's grant types include
`refresh_token` and the scopes include `offline_access`. The exchange creates a refresh family
(`refresh_token_families`): one grant, tied to its session, to the code it came
from and to the code's authentication. A device authorization's family has no
code, and is tied to the device's own session. Its tokens expire with the session.

`redeem_refresh` (`crates/database/src/repositories/tokens`) locks the token's
account, session, family and client, in that order, and keeps the locks until
the new tokens commit, so a refresh waits for a logout or a disablement and then
fails on it. What it does depends on the client's kind:

- A **public** client's token rotates: it is consumed, and the response carries
  its replacement in the same family. Presenting a consumed token is a replay:
  the family is revoked and `GrantEvent::Revoked` records `refresh_replay`, so neither
  the thief nor the client refreshes again.
- A **confidential** client keeps its token, which is useless without the
  client's secret, so its refresh writes nothing.

Either way, the refresh of a device's session renews the session, and the token
its client keeps ([expiry](sessions.md#expiry-and-revocation)).

A public client's retry is not a replay. Two tabs refreshing at once, or a
client retrying after a lost response, present the same token moments apart. A
token consumed less than `REFRESH_REUSE_SECONDS` (10) ago, whose successor is
still unused, is answered with that same successor, and the refresh writes
nothing. Two concurrent refreshes queue on the family's lock, so the second
finds the successor the first committed: they never mint two. Only the family's
previous token qualifies: once the successor rotates in turn, or the window has
passed, the old token is a replay.

A successor names the token it replaced (`refresh_tokens.predecessor_id`,
unique), and only its digest is stored, like every token's. To answer a retry
with it, auth derives a successor's secret rather than drawing it at random: an
HMAC of the replaced token's secret, under a key derived from the token digest
key and keyed by the successor's ID (`TokenDigestKeys::successor`). A retry
presents the replaced token, so auth derives the successor again and checks it
against the stored digest. The database holds nothing usable, not even sealed:
deriving a successor takes both the key and the token it replaced. Successors
form a chain, though. Anyone with the key, the successor IDs from a database
read and any earlier token of a family, however old, can derive its live token.
So a spent token is only harmless while the key stays secret.

A family whose client no longer has the `refresh_token` grant type, access to
its audience or its scopes is revoked on its next use (`policy_rejected`). A refresh may narrow the scopes,
never add any. The new tokens keep reporting the family's original
authentication (OIDC Core §12.2).

A family ends with its session: revoking a session revokes its families in the
same transaction ([sessions](sessions.md#expiry-and-revocation)), and removing an
app's access, deleting a client or disabling an account revokes theirs.

## Device authorization

The device grant (RFC 8628, `oidc/device.rs`) signs a device in without a
browser on it. It keeps one row of `device_authorizations` per request, with
two codes.

```text
device ──/oauth/device_authorization──▶ pending (10 min): device code, user code
user ───/device, types the user code──▶ approval screen ──▶ approved: device session
device ──/oauth/token, device code────▶ pending… slow_down… ──▶ tokens, redeemed
```

`/oauth/device_authorization` (`authorize_device`) authenticates the client as
the token endpoint does. The client must have the device grant type
(`unauthorized_client` otherwise), and the scopes must be the client's. It
answers a device code, an opaque token, and a user code (`UserCode`): eight
letters of RFC 8628 §6.1's alphabet, drawn without bias, about 34.5 bits. Only
digests are stored, both under the token digest key: the user code is first
derived into a secret of an opaque token's length, under a context of its own.

### The decision

The device page (`web/auth/device.rs`) asks a signed-in browser for the code,
then shows what the device asks (`device_request`), then takes the decision
(`decide_device`). A code in the page's link only fills the field in: the
approval screen always shows, for a trusted client and a remembered consent
too, since the code may be an attacker's (RFC 8628 §5.4). Each lookup by user
code spends the browser's `device` budget, per IP address and per session,
whatever it finds ([rate limit](request-lifecycle.md#rate-limit)).

`decide_device` share-locks client deletions (`LockKey::ClientDeletion`), so
none misses the device it signs in, then locks the account and the session, as
consent does, then the
authorization by its user code, and share-locks the client to check its policy
again (`ClientPolicy::allows_device`). An approval saves the consent, records
`ConsentGranted` and `DeviceAuthorized`, and creates the device's own session
([sessions](sessions.md#signing-in)). A refusal marks the row denied.

### Polls

The device polls `/oauth/token` with its device code (`redeem_device`). Each
poll locks the row its code names. These answers also record the poll, so the
next one is judged against it:

- `slow_down`, for a poll that comes sooner than the row's interval after the
  last while the user hasn't decided. It adds five seconds to that interval.
- `authorization_pending`, `access_denied` and `expired_token`.
- `invalid_grant` for a code already redeemed.
- The tokens themselves.

These answers record nothing:

- `invalid_grant` for an unknown code, or another client's.
- `invalid_target` for a `resource` other than the authorization's.
- `invalid_grant` for an approval whose tokens can't be issued now (see
  below). It stays approved, so a later poll is judged again: it collects the
  tokens once what refused it is undone, or answers `expired_token` once the
  code expires.

Each of these tells the device to stop polling (RFC 8628 §3.5). Recording
another client's poll, or an `invalid_target` one, would let a request the
authorization refuses slow down its device's next poll. Recording a refused
approval's poll would change no later answer: the interval grows only while the
user hasn't decided.

A poll reads who approved before it locks anything, and locks that account
first, as a code exchange does. An approval that lands between that read and
the row's lock reads as still pending, so no poll ever waits for an account
while it holds the row that account's decision waits for.

Once approved, the poll issues the tokens as a code exchange does: the account
and the device's session must be active, the client must still allow the grant,
and an untrusted client must still have the consent. It marks the row redeemed,
starts the device session's 30 days, which each refresh renews, records the client among the session's
(`oidc_session_clients`) and `GrantEvent::Issued`, and creates a refresh family when
the client and scopes allow one. The tokens report the authentication the
device's session copied from the approving one, which is never `phr` (see
[sessions](sessions.md#signing-in)).

## Revocation and userinfo

`/oauth/revoke` (RFC 7009) authenticates the client, revokes the family of the
refresh token it sends if that token is its own, and records `GrantEvent::Revoked`
(`client_revoked`). When the token's session is a device's that signed in to this
client with a code, it ends that session too, as a `RelyingPartyLogout`, so the
device leaves the user's devices list. It locks the account first, as a refresh
does. It answers `200` whatever the token, so it reveals nothing.
Local validation accepts access tokens until expiry, within five minutes.
Exchange and introspection check revocation immediately.

`/oidc/userinfo` reads `Authorization` with `BearerCredentials`, as the Rust
SDK's `BearerLayer` does, verifies the bearer access token against the current
key set and issuer, requires the `openid` scope, and answers the profile claims the token
itself carries, released by its scopes. It reads nothing from the database.

## Logout

RP-initiated logout takes two requests:

1. `/oidc/logout`, by query or a form `POST`, which apps send cross-site, answers
   the page asking to confirm the request (`logout_request`), served by the pages
   (`web/auth/oidc.rs`) under the protocol's own security class. It validates
   the request: a `client_id` matching the `id_token_hint`'s audience, and a
   `post_logout_redirect_uri` registered exactly for that client. A hint is
   read as [authorization reads it](#id-token-hints). One auth can't verify is
   ignored rather than blocking the logout: the request then names no client,
   and the browser goes back to sign-in, not to the redirect URI. The page says
   so, and says when the hint names another account than the browser's. It
   carries the request's parameters as hidden fields of its form, so an ID token
   never sits in a page's address.
2. The form posts them to `/logout`, which validates them again. An app posts
   its request cross-site, without auth's `SameSite=Lax` cookie, so its page
   can't tell whose browser it is: when the hint names another account than the
   browser's and the page didn't warn, `/logout` shows the page again, warning,
   with a `warned` field. Otherwise it signs the browser out (`end_session`),
   recording `RelyingPartyLogout` with the client that asked, or `Logout` when
   none is named. It also revokes the session the hint's `sid` names, if it is
   the hinted account's sign-in on that app's own page, or a device the app
   signed in with a code (`is_inline_for`): such a session has no cookie, so no
   browser could end it. A session with a cookie
   ends only through its own browser: an ID token alone ends only the sign-in on
   the app's page it was issued for. The browser goes on to the redirect URI
   with `state`, or to sign-in.

A request with no parameters signs the browser out of auth itself: the settings
post one to `/logout`, and the admin dashboard's signed-out page links to
`/logout`, whose page asks first.

Signing out revokes the session, which tells every app that received tokens from
it ([back-channel logout](sessions.md#back-channel-logout)).

### ID token hints

Authorization and logout read an `id_token_hint` the same way
(`OidcApplication::id_token_hint`, in `src/oidc/hint.rs`). Auth must have signed
it, with a published or retired key, as an ID token from its own issuer whose
`nbf` and `iat` are not in the future, by the check every token auth reads passes
(`protocol::registered` in `sourceorigin-common`). Expiry doesn't count: an
expired ID token still names its account, and RP-Initiated Logout §2 asks logout
to accept one. Its claims must still decode as an ID token's, a numeric `exp`
included, with one client ID as its audience and an account ID as its `sub`;
otherwise the request is refused with `invalid_request`. The two differ only on a
hint auth can't verify: authorization refuses it, and logout goes on without it.

## Discovery

`OidcApplication::metadata` builds the discovery document once at startup, from
the `ALL` lists of the enums the endpoints parse into, so nothing is advertised
that is not handled. It is served at `/.well-known/openid-configuration` and
`/.well-known/oauth-authorization-server`, and JWKS at `/.well-known/jwks.json`
from the current key set; all three are cacheable for an hour.
