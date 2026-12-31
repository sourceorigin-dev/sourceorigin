# How sign-in works

This page covers what you need to know before you sign users in to your own app
with their Origin Account, and which SDK to pick. The
[OpenID Connect reference](../reference/oidc.md) has the details.

## auth.sourceorigin.dev is an OpenID Connect provider

Your app sends the user to auth.sourceorigin.dev. The user signs in there with a
passkey, GitHub or Google, and Origin Auth sends them back to your app with a
one-time code. Your app then exchanges the code for tokens. This is OpenID
Connect's authorization code flow, with PKCE.

Any OpenID Connect library sets itself up from the issuer, `https://auth.sourceorigin.dev`.
It reads the endpoints from the discovery document at
`https://auth.sourceorigin.dev/.well-known/openid-configuration`.

## Apps

An app, which OpenID Connect calls a client, is what you register in the
[developer console](register-an-app.md). Origin Auth gives it a client ID. An
app is one of two kinds, and its kind never changes:

- **Web app with a backend.** Its server keeps a client secret, and uses it to
  exchange codes and refresh tokens.
- **Browser or native app.** A single-page, mobile or desktop app can't hide a
  secret, so it proves each exchange with PKCE alone.

A browser or native app must send PKCE (S256) with every sign-in. A web app with
a backend should too, and the SDKs always do, but it may leave PKCE out: its
secret already proves each exchange.

## Redirect URIs

A redirect URI is the page of your app that Origin Auth sends the user back to,
with the code. Origin Auth matches it exactly, so register every one your app
uses. It uses HTTPS, or HTTP on a loopback IP for a native app, which matches on
any port. A native app may use its own URL scheme instead
([native apps](native-apps.md)).

An app can also register post-logout URIs: pages Origin Auth may send the user
back to after they sign out.

Send the user to Origin Auth in the window they are using, as the SDKs do.
Origin Auth's pages never show inside a frame, and a page that opens them in a
popup loses its handle on the popup, so OIDC libraries' popup sign-in, such as
`signinPopup`, doesn't work.

## Scopes

Scopes say what your app asks to receive about the user:

| Scope | What the app receives |
| --- | --- |
| `openid` | Sign-in itself: an ID token naming the user by a stable account ID, `sub`. The SDKs always request it |
| `profile` | The user's handle (`preferred_username`), display name (`name`), profile picture URL (`picture`) and `profile_version`, which changes whenever these do |
| `email` | The account's primary email address (`email`, with `email_verified`). An account without one has no `email` claim |
| `offline_access` | A refresh token, if the app is allowed refresh tokens |

Apps registered in the developer console request these four for themselves. An
API's own scopes, such as `notes:read`, come from the API: its owner
[gives the app access](apis.md#give-an-app-access) to them, and the app names
the API when it signs in.

## Tokens

A sign-in gives your app up to three tokens:

- **The ID token** says who signed in, and how: with which scopes' claims, `acr`,
  `amr` and `auth_time`. Your app validates it once, at sign-in. It expires after
  five minutes.
- **The access token** is what your app sends to an API, as
  `Authorization: Bearer <token>`. It is a signed JWT, and it expires after five
  minutes. Its `aud` names the API it is for: an
  [API you registered](apis.md), when the sign-in names it, and otherwise the
  app's own client ID.
- **The refresh token** gets new access tokens without sending the user back to
  Origin Auth. It comes only with `offline_access`, for an app allowed refresh
  tokens. It works until the user's session at Origin Auth ends, 30 days after
  they signed in, or until it is revoked, as when the user signs out or removes
  the app's access.
  A device signed in with a code
  [stays signed in longer](device-sign-in.md#keep-the-device-signed-in).

A browser or native app gets a new refresh token with every refresh, and the old
one stops working. A web app with a backend keeps the same one.

## Consent

The first time a user signs in to your app, Origin Auth asks for their consent
and lists what the app will receive, and what it may do with the API it asks
tokens for. Origin Auth remembers their answer for each scope and each API, so
a new one asks again. Apps registered in the console are never trusted to skip
that first ask, and their consent page says they are unverified, registered by
your handle. A sign-in that returns to a [native app](native-apps.md) on an
HTTP loopback port it didn't register or port 80, or to its own scheme, asks
every time.

Users can remove an app's access under **Connected apps** in their settings. The
app then asks for consent again at its next sign-in.

## Choose an SDK

| Your app | Use |
| --- | --- |
| A server built with axum | The Rust SDK, `sourceorigin-auth`: [signing in with Rust](sign-in-rust.md) |
| A server that answers standard `Request`s with `Response`s: Node, Bun, Cloudflare Workers, Hono, SvelteKit | `@sourceorigin/auth/server`: [signing in with TypeScript](sign-in-typescript.md) |
| A page with no server | `@sourceorigin/auth/browser`: [browser apps](browser-apps.md) |
| An API that accepts access tokens | Either SDK: [protecting an API](protect-an-api.md) |
| A desktop app or command-line tool that can open a browser | Either SDK: [native and command-line apps](native-apps.md) |
| A command-line tool, TV app or other device without a browser | Plain HTTPS requests, which no SDK runs: [signing in on a device](device-sign-in.md) |
| A worker or job that calls an API as itself | Plain HTTPS requests, which no SDK runs: [calling an API as your app](service-tokens.md) |
| Anything else, such as a mobile app | Any OpenID Connect library, with the issuer `https://auth.sourceorigin.dev` |

The server SDKs need a web app with a backend. A browser app is a browser or
native app.
