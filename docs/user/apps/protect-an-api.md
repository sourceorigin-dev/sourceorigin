# Protecting an API

An API protected by Origin Auth accepts the access tokens Origin Auth issues,
and checks on each request that the token is valid and grants what the request
needs. Both SDKs do this for you, with the API's scopes declared as types, so a
misspelled scope doesn't compile.

The code on this page comes from the SDKs' examples,
[`examples/notes.rs`](https://github.com/sourceorigin-dev/sourceorigin/blob/main/crates/auth-sdk/examples/notes.rs)
and
[`examples/resource.ts`](https://github.com/sourceorigin-dev/sourceorigin/blob/main/packages/auth/examples/resource.ts).

## Before you start

- [Register your API](apis.md#register-the-api),
  [define its scopes](apis.md#define-its-scopes), such as `notes:read` and
  `notes:write`, and [give access](apis.md#give-an-app-access) to the apps that
  call it. Your API accepts the tokens whose `aud` is its identifier, the
  `https` address you gave it, such as the examples'
  `https://notes.example/api`. Apps ask for those tokens by naming it.
- An app's own backend that needs no scopes of its own can skip registering,
  and accept the tokens the app gets without naming an API instead: they are
  addressed to its client ID, and carry only Origin Auth's own four scopes.
  [How sign-in works](how-sign-in-works.md#tokens) explains the tokens.
- Add an SDK to your API, as [signing in with Rust](sign-in-rust.md#before-you-start)
  or [with TypeScript](sign-in-typescript.md#before-you-start) shows. The Rust
  layer and extractors below need its `axum` feature.

## Validate tokens

Each request sends its access token as `Authorization: Bearer <token>`. The SDKs
read it from that header only. They check the token's signature against Origin
Auth's keys, its issuer, its `aud` and its times, with 30 seconds of leeway for
clock skew.

### Rust

Declare the API's scopes once with `scopes!`:

```rust
{{#include ../../../crates/auth-sdk/examples/notes.rs:scopes}}
```

Add a `BearerLayer` for the API's identifier, the `aud` its tokens carry:

```rust
{{#include ../../../crates/auth-sdk/examples/notes.rs:issuer}}
{{#include ../../../crates/auth-sdk/examples/notes.rs:api}}
```

Use your API's identifier in place of `https://notes.example/api`.

Then take what each handler needs:

```rust
{{#include ../../../crates/auth-sdk/examples/notes.rs:handlers}}
```

- `Scoped<S>` requires the scopes `S`, one or a tuple of them. A request without a
  token gets `401`, naming the scopes, and a token without them gets `403`
  `insufficient_scope`.
- `Authenticated` requires a valid token, and nothing more.
- Each holds the validated `AccessToken`. Its `subject()` is the user it acts for,
  `Subject::User`, or `Subject::Client` for an
  [app acting for itself](service-tokens.md).

A request without a token passes through the layer, so public routes can share
the router: only the extractors refuse it. Outside axum, `ResourceValidator`
validates a token string with `validate::<S>(token)`.

### TypeScript

Declare the API's scopes with `defineScopes`, and make a resource for the API's
identifier, the `aud` its tokens carry:

```ts
import { AuthError, Issuer, defineScopes } from '@sourceorigin/auth';

{{#include ../../../packages/auth/examples/resource.ts:resource}}
```

Use your API's identifier in place of `https://notes.example/api`.

Then authenticate each request:

```ts
{{#include ../../../packages/auth/examples/resource.ts:handle}}
```

- `authenticate(request, ...scopes)` validates the request's token and requires
  the scopes. A request without a token is refused, naming the scopes.
  `validate(token)` validates a token string.
- `token.require(...scopes)` requires more scopes later, and `token.has(scope)`
  checks one without throwing. A scope you didn't declare doesn't compile.
- `token.subject` is `{ kind: 'user', id }`, or `{ kind: 'client', id }` for an
  [app acting for itself](service-tokens.md).
- Every failure is an `AuthError`. `toResponse()` answers with its status and
  `WWW-Authenticate` challenge.

## Scopes

An API's own scopes, such as `notes:read`, are the ones you define when you
[register it](apis.md#define-its-scopes). An app gets them only once you
[give it access](apis.md#give-an-app-access) with them, and names your API when
it signs users in or [asks for a token as itself](service-tokens.md). Tokens
addressed to an app's own client ID carry only `openid`, `profile`, `email` and
`offline_access`. An API that accepts those checks the user, not a scope: take
`Authenticated` in Rust, and `authenticate(request)` without scopes in
TypeScript.

## Ask for a recent passkey

An operation that needs a stronger or more recent sign-in checks the token's
authentication, and answers with a step-up challenge when it falls short. The
TypeScript example does this with `requireAuthentication`. In Rust, the
`RequireAuthentication<P>` extractor does it for a policy `P`.
[Step-up authentication](step-up.md) explains how to choose the requirement and
how clients answer the challenge.

## Read your own claims

A resource can also read claims that Origin Auth doesn't define, such as a
tenant, from the tokens it validates:

- In Rust, `issuer.resource(...).with_claims::<X>()` deserializes them into `X`,
  which the token holds as `extra()`.
- In TypeScript, the resource's `claims` option reads them into `token.extra`:
  `claims: (claims) => ({ tenant: String(claims.tenant) })`. Throwing fails the
  token with `invalid_claims`.

## Verify tokens from another issuer

`KeyCache` verifies JSON Web Signatures against any JWKS URL, such as Google's.
It fetches the keys again once for an unknown key ID, and at most every 30
seconds:

```ts
import { Jws, KeyCache } from '@sourceorigin/auth';

const keys = new KeyCache('https://www.googleapis.com/oauth2/v3/certs');
const jws = Jws.parse(token);
await keys.verify(jws, jws.requireAlgorithm(['RS256']));
const claims: unknown = JSON.parse(new TextDecoder().decode(jws.payload));
```

In Rust, `KeyCache::new(jwks_uri, http)` and `Jws` do the same, where `http` is
a `reqwest::ClientBuilder` for proxies or extra trusted roots. The SDK re-exports
the `reqwest` it uses, as `sourceorigin_auth::reqwest`. Either way, the
JWKS URL must use `https`, and the SDKs follow no redirect and give up on a
request after 10 seconds, whatever the HTTP client you give them. In TypeScript,
`KeyCache`'s `requestDeadline` option sets another deadline, in milliseconds.

To pin keys, or verify without the network, give a parsed `KeySet` to
`KeyCache.fixed` in TypeScript, or `KeyCache::fixed` in Rust: it never fetches, so
a key ID the set lacks fails with `unknown_key`.

## Check that it works

1. Call the API without a token. It answers `401`, with a `WWW-Authenticate`
   header that names the scopes the route needs, if it needs any.
2. Call it with an access token that an app with access got by naming your
   API, as `Authorization: Bearer <token>`. It answers.
3. Call it with a token lacking a scope. It answers `403`, with
   `error="insufficient_scope"`.

## Troubleshooting

- **Every token is refused with `invalid_token`:** check the identifier. It must
  equal the token's `aud` exactly: your API's identifier for a
  [registered API](apis.md), or your app's client ID for tokens the app got for
  itself.
- **The API answers `503`:** it could not fetch Origin Auth's signing keys.
  While Origin Auth is unreachable, the SDKs keep verifying with the keys they
  last fetched, for up to 15 minutes after those keys' cache lifetime ends. Past
  that, they refuse every token until Origin Auth is reachable again, since the
  old keys may include a revoked one.
- **A Rust handler answers `500`:** the route is missing `BearerLayer`.
