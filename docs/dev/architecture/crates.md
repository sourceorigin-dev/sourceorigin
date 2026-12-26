# Crates

This page describes what each library crate in `crates/` holds, behind which
features, and which workspace crates it depends on. Read it to find where a
type belongs before you add one. The [overview](overview.md#crates) sums each
crate up in a line.

## `sourceorigin-common`

`crates/common` is the one home for shared types. It depends on no other
workspace crate.

With no features, it holds what the SDKs read:

- the IDs tokens carry: `UserId`, `SessionId`, `TokenId`, `DeliveryId` and
  `ClientId`;
- error-chain formatting (`ErrorChain`) and hex decoding (`hex`);
- under `protocol`, the wire types shared with the SDKs: token claims,
  metadata, JWK sets, OAuth and OIDC vocabulary and errors, bearer challenges,
  step-up requirements, SDK error codes and the constants both SDKs apply, the
  same-origin rule for browser requests, and the `return_to` rule for the paths
  a sign-in goes back to.

The `server` feature adds what auth and sourceorigin.dev share beyond them:

- the other IDs, handles, account status, authentication methods, providers
  and `Personal<T>`;
- the rule every name a person chooses follows (`is_valid_name` and
  `MAX_NAME_CHARS`);
- the vocabulary macros, `str_enum!` and `open_str_enum!`;
- the client registration types (`clients`);
- the project names the SourceOrigin catalog reserves (`project_names`);
- the public IP ranges, the only ones auth delivers to (`net`);
- under `protocol`, auth's views of an account (`api`), and the security,
  isolation and `Cache-Control` headers every response of auth and
  sourceorigin.dev carries (`headers`, `isolation`).

The other features each add one part. `admin`, `events` and `similarity` turn
on `server`.

| Feature | Adds |
| --- | --- |
| `admin` | The views of administration, which the admin dashboard shows, the CLI prints as JSON and the database crate decodes into |
| `client-spans` | `SendTraced`, client spans around `reqwest` requests, for auth and the SDK. It also makes every rustls client on the default provider offer the hybrid post-quantum key exchange first, over TLS 1.3 |
| `config` | Environment variables, validated origins and secret references; see [adding a configuration variable](../extending/configuration-variable.md) |
| `email` | Email address normalization |
| `events` | Domain events, the notifications they give owners, and the alerts administrators see |
| `similarity` | Look-alike detection for handles and client names |
| `sqlx` | Decoding its IDs and vocabularies from columns. Only the database crate enables it |

## `sourceorigin-crypto`

`crates/crypto` holds every cryptographic primitive, built on `aws-lc-rs`, so
they can be audited together. It depends on `sourceorigin-common`.

With no features, it holds what the SDK uses: random secrets, digests, HMAC,
constant-time comparison, PKCE challenges, RS256 verification and AES-256-GCM
sealing. The SDK takes its randomness, hashes, token signature checks and
cookie sealing from it, which is why it is published under Apache-2.0 like the
SDK.

The `server` feature adds what only auth uses: the check of a PKCE verifier,
client secrets, RS256 signing, key sets, the key-encryption key that seals keys
at rest, Ed25519 signed notes for audit checkpoints, and SCRAM-SHA-256 verifiers
of database passwords.

Application code uses its types, such as `Secret`, `Digest`, `Pkce`,
`Rs256Key`, `SigningKeySet`, `KeyEncryptionKey`, `NoteKey` and `ScramVerifier`.
`aws-lc-rs` is the workspace's one cryptographic library: the crypto crate
builds on it, and it is rustls's provider for every TLS client (reqwest, SQLx
and lettre). Over TLS 1.3, those clients offer the hybrid post-quantum key
exchange `X25519MLKEM768` first: `sourceorigin-common`'s `client-spans` feature
turns on rustls's `prefer-post-quantum`, which a test of that crate checks.
OpenSSL is in the tree only because webauthn-rs needs it, and auth-service
names it only to build it vendored. `deny.toml` lists the only crates that may
depend on each of these libraries.

## `sourceorigin-auth`

`crates/auth-sdk` is the public Rust SDK, following [SDK design](sdk.md): token
validation, typed scopes, login, and the JWKS cache auth also uses for Google.
Its `axum` feature adds extractors, a bearer layer and login routes over an
application's own session backend.

Since it is published, it depends on only two workspace crates:
`sourceorigin-common`, with `client-spans` alone, and `sourceorigin-crypto`,
with no features.

## `sourceorigin-database`

`crates/database` is the only crate that runs SQL: PostgreSQL connections,
migrations, typed repositories, transactions, and the storage vocabulary, such
as `CeremonyKind` and `OidcRedirectKind`. [The PostgreSQL boundary](database.md)
describes it.

It depends on `sourceorigin-common`, `sourceorigin-crypto` and
`sourceorigin-telemetry`, which reports each committed event as a log line and
an analytics row, and samples its pool's connections.

## `sourceorigin-telemetry`

`crates/telemetry` holds logs and traces, following [telemetry](telemetry.md),
analytics signals, following [analytics](analytics.md), and the HTTP layer
every router uses. It depends on `sourceorigin-common`.

## `sourceorigin-ui`

`crates/ui` holds the Topcoat components and layouts of auth's server-rendered
pages, and the HTML and plain-text bodies of its emails: the strings they show,
titles and notices included, and the changes and queries their forms and links
send.

Its components render plain data: `sourceorigin-common` IDs, vocabularies and
events, or plain rows such as `EmailRow` or `ClientRow` that the pages map the
service's views into. They take URLs as props, and know nothing of the domain,
the database or HTTP.

Its modules:

| Module | Holds |
| --- | --- |
| `layout` | The document and its frames: the shell of a signed-in page, a sidebar of `NavItem`s beside the page and a status bar below it, which the account's pages (`account`) and the admin dashboard (`dashboard_frame`) both fill; `auth_shell`, the narrow column of the pages a signed-out browser sees; and `site_shell`, the frame of sourceorigin.dev's own pages |
| `form` | What every form shares, including the `Checkbox` and `Lines` types for values a form sends as text |
| `clients` | The client views the developer console shares with the dashboard, and the names of the steps of signing in to one |
| `settings`, `developers`, `admin` | Each area's pages, an overview first, with the forms they render, such as the dashboard's `DraftAnnouncement` |
| `login` | The sign-in pages: signing in, creating an account, and linking a provider to an existing one |
| `oidc` | The pages of OAuth and OpenID Connect flows: consent, a device's sign-in, logout, the link a flow goes on by, and why one can't go on |
| `recovery` | The pages a recovery's links open, and what the account's pages ask while a recovery can be undone |
| `resources` | The developer console's pages of the APIs an account registered |
| `email` | What each email says, as blocks, and the HTML and plain-text bodies made from them |
| `charts` | The charts it draws as SVG, each with a table of its numbers, and `Charted`, what a page of them shows: the dashboard's Analytics and trace pages, and each app's Insights |
| `icons` | The inline glyphs |
| `asset` | The files pages link, embedded in the executable: the stylesheet, `STYLESHEET`, under a path naming its content, and the `FONTS` it links, under paths naming their version, which the admin dashboard serves with its own |

The theme and the sidebar's width are `Preferences`. A page's forms post them as
a `PreferenceChange`, cookies keep them, and the stylesheet reads them on the
root element, so they work without scripts. On phones, a checkbox the
stylesheet reads opens the sidebar as a drawer.

It depends only on `sourceorigin-common` (with `admin`, `events` and `server`),
`chrono`, `serde`, `serde_json`, `serde_urlencoded`, `tracing`, `url` and
Topcoat's `view`, so it compiles beside the database crate rather than after
it.

### Who names ui's types

Dependencies point one way: ui uses `sourceorigin-common`'s types, and auth's
services never name ui's. A service's inputs, rules, views, outcomes and errors
are its own types or common's. The pages in `apps/auth/src/web` convert
between them and ui's, such as a rotation form's `Grace` into the service's
`GracePeriod`.

Outside `src/web`, only what answers a browser or renders an email names ui:

- a redirect to a page writes that page's query, as federation's callback and
  the OIDC flows write `LoginQuery`;
- the security layer renders its error page, and keeps the preference and
  notice cookies;
- `assets` serves ui's files, and declares auth's scripts as its `Asset`s, whose
  names `vitals` reads;
- the email deliverer renders each email's bodies;
- the configuration finds sourceorigin.dev's policies at the `Policies::PATHS`
  that site serves them at.
