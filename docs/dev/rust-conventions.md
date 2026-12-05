# Rust conventions

Keep implementations simple. Follow neighbouring modules and share repeated logic.

## Crates

- `sourceorigin-common` (`crates/common`): the one home for shared types, depending on
  no other workspace crate. With no features it holds what the SDKs read: the IDs
  tokens carry (`UserId`, `SessionId`, `TokenId`, `DeliveryId`, `ClientId`),
  error-chain formatting, hex decoding (`hex`), and under `protocol` the wire types shared with the
  SDKs: token claims, metadata, JWK sets, OAuth/OIDC vocabulary and errors, bearer
  challenges, step-up requirements, SDK error codes and the constants both SDKs
  apply, the same-origin rule for browser requests and the `return_to` rule for
  paths a sign-in goes back to. The `server` feature adds what auth and
  sourceorigin.dev share beyond them: the other IDs, handles, account status,
  authentication methods, providers, `Personal<T>`, the rule every name a person
  chooses follows (`is_valid_name` and `MAX_NAME_CHARS`), `str_enum!` and
  `open_str_enum!`, the client registration types (`clients`), the public IP
  ranges, the only ones auth delivers to (`net`), and under `protocol` the bodies
  of auth's settings API (`api`) and the security, isolation and `Cache-Control`
  headers every response of auth and sourceorigin.dev carries (`headers`,
  `isolation`). The rest are features, `admin`, `events` and `similarity`
  enabling `server`: `admin` (the views of administration, which the admin dashboard
  shows, the CLI prints as JSON and the database crate decodes into),
  `client-spans` (`SendTraced`, client spans around `reqwest` requests, for auth
  and the SDK, and the hybrid post-quantum key exchange first over TLS 1.3 on
  every rustls client on the default provider), `config` (environment variables, validated origins, secret
  references), `email` (address normalization), `events` (domain events, the
  notifications they give owners and the alerts administrators see),
  `similarity` (look-alike detection for handles and client names) and `sqlx`
  (column decoding, enabled only by the database crate).
- `sourceorigin-crypto` (`crates/crypto`): with no features, what the SDK uses:
  random secrets, digests, HMAC, constant-time comparison, PKCE challenges, RS256
  verification and AES-256-GCM sealing. The `server` feature adds what only auth
  uses: the check of a PKCE verifier, client secrets, RS256 signing, key sets, the key-encryption key that seals keys at rest,
  Ed25519 signed notes, for audit checkpoints, and SCRAM-SHA-256 verifiers of
  database passwords.
- `sourceorigin-auth` (`crates/auth-sdk`): the public Rust SDK, following
  [sdk.md](architecture/sdk.md): token validation, typed scopes, login and the JWKS cache auth
  also uses for Google; its `axum` feature adds extractors, a bearer layer and
  login routes over an application's own session backend. Among the workspace
  crates it depends only on `sourceorigin-common`, with `client-spans` alone, and
  `sourceorigin-crypto`, with no features, since it is published.
- `sourceorigin-repository` (`crates/database`): the only SQLx consumer; PostgreSQL
  connections, migrations, typed repositories, transactions and storage
  vocabulary. It depends on `sourceorigin-telemetry`, to report each committed
  event as a log line and an analytics row, and samples of its pool's
  connections.
- `sourceorigin-telemetry` (`crates/telemetry`): logs and traces, following
  [telemetry.md](architecture/telemetry.md), and analytics signals, following
  [analytics.md](architecture/analytics.md).
- `sourceorigin-ui` (`crates/ui`): the Topcoat components and layouts of auth's
  server-rendered pages and of its emails' HTML and plain-text bodies, the
  strings they show, titles and notices included, and
  the changes and queries their forms and links send. They render plain data,
  `sourceorigin-common` IDs, vocabularies and events, or plain rows such as `EmailRow`
  or `ClientRow` that the pages map the service's views into, and take URLs as
  props; they know nothing of the domain, the database or HTTP. Dependencies
  point one way: ui uses `sourceorigin-common`'s types, and auth's services never
  name ui's. A service's inputs, rules, views, outcomes and errors are its own
  types or common's, and the pages in `src/web` convert between them and ui's,
  such as a rotation form's `Grace` into the service's `GracePeriod`. Outside
  `src/web`, only what answers a browser or renders an email names ui: a
  redirect to a page writes that page's query, as federation's callback and the
  OIDC flows write `LoginQuery`; the security layer renders its error page and keeps the preference and notice cookies,
  `assets` serves ui's files, the email deliverer renders each email's bodies,
  and the configuration finds sourceorigin.dev's policies at the
  `Policies::PATHS` that site serves them at. `layout` holds
  the document and the two frames: the shell of a signed-in page, a sidebar of
  `NavItem`s beside the page and a status bar below it, which the account's
  pages (`account`) and the admin dashboard (`dashboard_frame`) both fill, and
  `auth_shell`, the narrow column of the pages a signed-out browser sees. The
  theme and the sidebar's width are `Preferences` the page's forms post as a
  `PreferenceChange` and cookies keep, read on the root element by the
  stylesheet, so they work without scripts; on phones, a checkbox the stylesheet
  reads opens the sidebar as a drawer. `form` holds what every form shares,
  including the `Checkbox` and `Lines` types for values a form sends as text;
  `clients` the client views the console shares with the dashboard, and the
  names of the steps of signing in to one; `settings`,
  `developers` and `admin` each area's pages, an overview first, with the forms
  they render, such as the dashboard's `DraftAnnouncement`; `charts` the
  charts it draws as SVG, each with a table of its numbers, and `Charted`, what
  a page of them shows: the dashboard's Analytics and trace pages and each
  app's Insights; `icons` the
  inline glyphs; `asset` the files pages link, embedded in the executable: the
  stylesheet, `STYLESHEET`, under a path naming its content, and the `FONTS` it
  links, under paths naming their version, which the admin dashboard serves
  with its own, and the document sourceorigin.dev's pages share. It depends only on
  `sourceorigin-common` (with `admin`, `events` and `server`), `chrono`, `serde`, `serde_json`,
  `serde_urlencoded`, `tracing`, `url` and Topcoat's `view`, so it compiles
  beside the database crate.

Application code uses `Secret`, `Digest`, `Pkce`, `Rs256Key`, `SigningKeySet`,
`KeyEncryptionKey`, `NoteKey` and `ScramVerifier` instead of calling
`aws-lc-rs` directly. Environment reads go through `Variable`.
Keep cryptographic implementations in the crypto crate so they can be audited
together. It is Apache-2.0, like the SDK, so the SDK uses it too, for its
randomness, hashes, token signature checks and cookie sealing.

The workspace has one cryptographic library, `aws-lc-rs`: the crypto crate
builds on it, and it is rustls's provider for every TLS client (reqwest, SQLx
and lettre). Over TLS 1.3, those clients offer the hybrid post-quantum key
exchange `X25519MLKEM768` first: `sourceorigin-common`'s `client-spans` feature turns on
rustls's `prefer-post-quantum`, which a test of that crate checks. Don't add
another library, such as `ring`, `openssl`, `sha2` or `rand`.
OpenSSL is in the tree only because webauthn-rs needs it, and auth-service names
it only to build it vendored. `deny.toml` bans these crates and lists the only
dependencies that may bring `sha2`, `rand`, `openssl` and `aws-lc-rs`, and the only
crates that may use `sqlx`; `just audit` fails on any other path to them, and on
`ring` entirely.

Hold a secret in a type that zeroizes it when dropped: the crypto crate's
`Secret` and `ClientSecret`, `SecretBytes` for configured secrets, `secrecy`'s
`SecretString`, or `secrecy::zeroize::Zeroizing` around a buffer such as a
decrypted private key. Read a configured secret with `SecretBytes::text`, the
one rule every text secret follows; only the token digest keys use their raw
bytes.

## Configuration

There is no development mode. Use `just preview` for development over HTTPS through
piqueld. Every environment needs HTTPS URLs, a key-encryption key and a token
digest key.

Declare each environment variable as a `Variable` constant beside its configuration
section. `ConfigurationError` names the variable, explains how to fix it and keeps
the underlying failure as a typed `ConfigurationCause`. auth-service's sections
return its own `ConfigError`, whose `ConfigCause` holds the failures only auth and
its dependencies name: its `VariableExt` rejects a value with `refuse` or `because`,
and `parse_or_with` and `parse_optional_with` parse a type whose error is one of
them. See [adding a configuration variable](extending/configuration-variable.md).
Parse configuration into validated types such as `Origin`
at startup; downstream code uses those values without revalidation.
Nothing else reads the environment: Clippy bans `std::env::var`, `var_os` and `vars`
(`clippy.toml`), and `Variable::os` is the one read. A flag or a setting that is not
text uses `Variable::raw` or `Variable::is_set`.
OIDC clients are not configuration: they live in the database (see below).

`AuthConfig` combines one section per application, such as `PasskeyConfig`,
`FederationConfig`, `OidcConfig`, `EmailConfig` and `AuditConfig`, each with
`from_environment`. Use `Config` and `ConfigError` suffixes for feature settings.
`SecretReference` resolves `env://` and `file://` references into redacted bytes;
`SecretBytes::text` reads their text, without one trailing line ending. Load persistent keys and provider secrets before serving.

## Applications and routes

Every HTTP feature owns an `XApplication` with `new(database, &config)` and
`routes(self) -> Router`. Infallible constructors return `Self`; fallible ones return
`Result<Self, XConfigError>`. Handlers and helpers live in `impl XApplication` blocks,
which may span files. Put domain errors and their HTTP mapping in `error.rs`.

Validation belongs on the value it produces, such as `ReturnTo::parse` or
`NormalizedEmail::parse`. Use methods on real owning types; reserve free functions
for trivial helpers with no natural owner. Avoid structs used only as namespaces
when an existing type can own the operations.

`apps/auth-service/src/routes.rs` owns HTTP paths used by routers, discovery,
redirects and endpoint policy. Browser handlers use `Session`, `OptionalSession`
or `Confirmed` extractors, with `FromRef<Application> for Database`. They resolve
it with `Session::resolve`, which records its activity, so no handler does. `Confirmed`
requires a recent passkey confirmation when the request arrives; account
operations check it again under the account lock with `Owner::lock_confirmed`.
Code that only needs the session locked against logout uses `Session::lock`.
Protocol and conditional flows may use `Session` methods directly. Create sessions
inside the account transaction, and end them with `Session::revoke`, which records
one event per session; set cookies after commit with `BrowserCookie::set_on`
and clear them with `clear_on`. Both preserve other Set-Cookie headers. A page
never sets or clears a flow cookie: the federation operation it calls returns the
change as a `FlowCookie`, which the page applies to its response. Pages write only
the notice cookie, with `BrowserCookie::set_notice_on`, the theme and sidebar
preferences, with `set_preferences_on` from `POST /preferences`, and the session
cookie only through `AccountService::sign_out`, whose `SignedOut` clears it on the
response.

`AuthConfig::router` builds applications without writing to the database, so tests
build two on one database as replicas (`Replicas` in `src/tests.rs`).
The router installs origin/CSRF checks, rate limits, a limit on requests in
flight, a deadline and browser isolation headers. Public-client origins for CORS are looked up per request.

Server-rendered pages live in `src/web` (`WebApplication`). Each page path in
`routes::page` gets a Topcoat `RouteFn` for `GET`, showing the page, and one for
`POST`, its form's result; axum mounts the Topcoat router with `route_service` on
those paths only, and their twins ending in a slash, which Topcoat redirects, never
as the fallback, so the security layer classifies them as pages, by the route
template they match (`/developers/clients/{id}`), with a request context and the
`page` budget. A page handler resolves who
acts, calls the service in-process and renders `sourceorigin-ui` components, or returns
a `Failure`, which `WebApplication::answer` turns into the page explaining it. A
form that succeeds answers `303`. Pages use no Topcoat browser runtime, `suspense`, `live!`
or `asset!`, and register every route explicitly. Their Content-Security-Policy,
which the security layer sets on every response, loads only the stylesheet, its
typefaces and the vitals, passkey, picture, search, copy and client form scripts embedded
under `/assets/`, auth's own profile pictures and the `blob:` of one
being chosen, lets the scripts fetch only auth itself (`connect-src 'self'`), for the passkey
ceremonies and the vitals script's report,
and lets forms post only to auth and to where they redirect, since browsers apply
`form-action` to a form's redirects: the consent and logout pages' redirect
targets, the enabled providers' authorization origins on the sign-in and sign-in
methods pages, whose forms go on to the provider, and, when a sign-in continues an
authorization, the client's redirect origin. A target no policy can name, such as an IP address, gets
a page linking there instead of the `303`. The security layer accepts a
page's form only from auth's own pages (`BrowserRequest::is_same_origin`): plain
forms send no CSRF header, and send `Origin: null` under `Referrer-Policy:
no-referrer`.

`WebApplication::render` wraps a page a signed-out browser sees in the auth
shell, and `render_document` a page that brings its own shell, as the account's
pages do; both read the browser's `Preferences` from the `Theme` and `Sidebar`
cookies, which `POST /preferences` sets and sends the browser back from, to the
path its form named. The dashboard has the same page on its own origin.

Each page of the signed-in account, a settings tab (`src/web/settings`) or a
developer console page (`src/web/developers`), is an `AccountPage`
(`src/web/account.rs`): its section, path, the change its form posts, its query, how
it makes a change and how it renders. `WebApplication::show` and `submit` serve
them all the same way; the address verification page, reached from its emailed
link, has its own `verify` and `confirm_address`. They find who acts with
`AccountService::owner`, and a page renders for a `Reader`, the owner and how recently
they confirmed with a passkey; a settings page reads through `Viewer::from(&owner)`,
and a change takes the owner, as a `Subject` when an administrator may make it too.
A console page acts on the owner's client its path names: one that is not theirs,
or does not exist, is a `Failure::Missing`, a `404`. Each page's change and query are types in
`sourceorigin-ui`, such as `SignInChange` and `SignInState`: forms and links serialize
them, and the page deserializes the same types, so a field's name is written once.
A change names itself in a hidden `action` field, as an internally tagged enum, so
its fields must deserialize from text. A change that succeeds answers `303` to the
page, which says once what it did, from a short-lived cookie, so no link can claim
a change; or on to where it leads, such as the provider a link starts at, what a
report left to undo, or the apps after one is deleted. A change that makes a secret
renders the page at `200` with it, so it is in no URL, cookie or history entry, and
pages are never cached. One that fails renders the page again, with the change's
row open, what was typed into it and the service's message, beside its input when
it names a setting. A
query that does not parse opens nothing, and a form that does not decode changes
nothing, logging why at debug level. A page whose form uploads a file, the
profile's, reads its `multipart/form-data` itself (`AccountPage::decode`), under
a body limit of its own.

The sign-in pages (`src/web/auth/login`), `/login` and `/register`, serve signed-out
browsers, so they are pages of their own rather than `AccountPage`s. Their query,
`LoginQuery`, is the one auth's pages, flows and invitation links serialize for
every link to them; it
parses field by field, so a bad value drops only itself, never the `transaction` or
`return_to` it continues. One `Step` comes from the query, the pending social sign-in and the
session: signing in, signing up, or linking a provider. A browser already signed in
that `/login` would only ask to sign in again goes on to its path at once, unless the
page says why something failed, or an authorization or the query's `acr` asks more of
its session. The server decides where a
sign-in continues, an authorization or a path, renders it into each form's action,
and answers the form with it: an authorization continues in-process and goes on
through the onward page when no policy can name its client. A provider's sign-in for
such a client links to the provider rather than redirecting there, since a provider
the user already allowed sends the browser straight back and on to the client. A
passkey ceremony runs in the browser through the passkey script, then posts the
form's change: signing in or up changes nothing and continues, and linking while
signed out links once the sign-in succeeds. While the account has a recovery that
can be undone, every sign-in that continues an authorization first asks whether it
was the owner's: `OidcApplication::continue_authorization` sends a session that
signed in for the authorization to the sign-in page's question, whose form goes on.
The recovery pages (`src/web/auth/recovery`), `/recover` and `/recover/undo`, which a
recovery's emails link to, serve signed-out browsers too, so they are pages of their
own as well.

The passkey script (`apps/auth-service/assets/passkey.js`) wires the pages' forms by
their attributes. It keeps a form marked `data-submit-once` from posting twice, and
confirms with a passkey before posting one marked `data-passkey-confirm`, which a
page marks while the session has no recent confirmation. A `data-passkey-sign-in`
form signs in with a passkey, with its `handle` when typed, and a
`data-passkey-register` form creates the account and its passkey; both then post. A
`data-passkey-enroll` form runs the passkey enrollment, then posts, so its page says
so. A `data-passkey-recover` form enrolls a passkey with the recovery link's token
its attribute carries, so the form's post never sends the token again, and a
`data-passkey-undo` form undoes the recovery its attribute names with an older
passkey; both then post, the undo saying whether it signed the browser in. A
`data-fragment-form` copies the link's fragment into its inputs as it posts, so an
emailed link's token never reaches the server in a URL. A ceremony form's or a
fragment form's button starts disabled, with a `data-unavailable` note saying why,
until the script finds it can work. While a ceremony runs, its form's button is
disabled and says it waits for the passkey, and the form's last error hides. A
`data-dismiss` element shows unless the browser's local storage holds its key,
which a `data-dismisses` button with that key stores, with the time, as it hides
the element; without local storage, it shows on every page. With
`data-dismiss-days`, a dismissal lapses after that many days. Inside a
`data-dismiss-limit` element, only that many show at once, so dismissing one shows
the next. A hint renders hidden, so it never flashes once dismissed, and the
recovery question renders shown, so it asks without scripts too. A
`data-replace-url` element makes a page that shows a secret reload by `GET`, and
the copy script (`assets/copy.js`) makes a `data-copy` button copy a value. The
scripts are plain JavaScript, embedded as written: `tsc` checks their JSDoc
types, and ESLint lints them as it does the browser tests.

Administrative operations are methods of `AdminService` (`src/admin/service`);
the admin dashboard's pages (`src/web/admin`) and the CLI's commands (`src/cli`)
are thin adapters that
say which `Operator` acts. Every method takes that `Operator` and checks it itself,
so a caller in the same process needs no check of its own: a read first calls
`Operator::authorize_read` (rights, session and a passkey sign-in), and a change
calls `Operator::authorize` (the same, with a recent confirmation) after its last
write. Every change also takes the operator's `Reason`: `Operator::context`, the
only way to attribute a change's events, needs one, and so does
`AdminService::finish`, which every change commits through. A read records with
`Operator::reading`, which has none. A test runs every read as an administrator
who may no longer read. Each
operation joins `AdminOperation`: the admin router
maps it to its route, or to none when only the CLI runs it, and every CLI command
names the operation it runs. A test parses a command line for each operation and
checks that it names that operation. The router's match is exhaustive, so a new
operation does not compile until the dashboard handles it. The test's match of
operations to command lines is exhaustive too, so the tests don't compile until
the operation has a command line, and fail until a CLI command runs it.

Account operations are methods of `AccountService` (`src/account`), written with
their setting's module, such as `src/passkey`. Each takes the account and who acts
on it:

- an `Owner`, for what only the owner may do, such as adding a passkey or an
  address, or managing the account's clients. Only the session cookie builds one,
  so these cannot be called for an administrator. Verifying an address is
  authorized by its link's token instead, and takes an optional `Owner`: it refuses
  a browser signed in to another account, and records the owner as the actor when
  theirs confirms it. Signing a browser out is authorized by its session cookie
  alone: `AccountService::sign_out` takes the request's headers;
- a `Subject`, for changes an administrator may also make: the owner, or an
  `Operator` with the reason it must give;
- a `Viewer`, for reads, which need no reason. For an operator,
  `Viewer::authorize` calls `Operator::authorize_read`, as every admin read does,
  and records the read as a view through `Operator::record_view`, which skips
  it when the same administrator session or operator viewed the account within
  the hour, so a page reading several settings, or reloaded, records one; an
  owner's reads are not recorded. It returns `Authorized`, which only it
  builds: readers that take one share a single authorization, as
  `AccountService::holdings` reads the passkeys, addresses and identities a
  page's history names.

Only the extractors and `AccountService::owner`, which pages call, build an owner's
`Owner`, from the session cookie; their `Subject` and `Viewer` come from it, or
from the extractors. Only `DashboardSignIn`, from the dashboard's session cookie,
builds an `Operator::Admin`. Routes whose operation needs a recent confirmation extract
`ConfirmedOwner` or `ConfirmedSubject` instead, which check it before the path and
body, so the browser is asked to confirm before any other error. Each operation says what it needs: it locks with `lock`, or
`lock_confirmed` when the owner must have confirmed with a passkey recently
(operators confirm their own before committing), records events with `context`,
and ends a `Subject`'s change with `Subject::commit`, which checks an
administrator again. The owner's router serves each shared `AccountOperation`, and
the `account` command has a command for each, under the same exhaustive matches and
test as `AdminOperation`. A new setting either joins `AccountOperation`, if it only
views, edits or removes, or takes an `Owner`.

`ClientRegistry` (`src/clients/mod.rs`) is the only code that changes OIDC clients: it
creates, updates, enables, disables, deletes and rotates the secrets of clients,
recording each change's event. It works in the caller's transaction, so an
operation can lock its actor's session and check its passkey confirmation in the
transaction that makes the change. It takes a `ClientRegistration` from
`sourceorigin_common::clients`, whose field types validate themselves, so invalid input
never reaches the repository. `AdminService` (for the `client` command) and the
owner's `AccountService` operations (`src/clients/owned.rs`), which the developer
console calls, use it, and a registration API (RFC 7591) should too. The owner's input types there are the policy for
clients accounts own: they hold no ID or trust, only standard scopes and no
reserved brand in their name, and an invalid one names its field (`InvalidSetting`). Every
owner operation looks the client up as the owner's first, so any other client is
not found, and nothing checks ownership again. Clients are read from the database on each
request and nothing is cached, so changes apply at once on every replica.

Periodic work implements `ExclusiveJob` in `apps/auth-service/src/jobs/mod.rs`,
and `Jobs::start` schedules it. A job receives only its locked `ExclusiveConnection`,
never the `Database`, so everything it does happens while it holds the lock.
Messages for other systems are never sent from handlers: the event's channels queue
them, and delivery workers send them. See [the delivery queue](architecture/delivery-queue.md).

## Errors

Return explicit `thiserror` errors. Preserve sources with `#[source]` or `#[from]`;
use `?` when a conversion already exists. Do not use `Result<_, ()>` or production
`expect`, `unwrap` or `panic!`. Drop a source only when it contains a secret or
can quote personal data, and explain that exception in the code. Gate test helpers with `#[cfg(test)]`.
Clippy enforces this: it denies `unwrap`, `todo!` and `unimplemented!`
everywhere, and `expect`, `panic!` and `dbg!` outside tests (`clippy.toml`).
The library crates in `crates/` never print (`print_stdout`, `print_stderr`): they
return errors, and the application decides where output goes.

Helpers return the feature's domain error. Browser handlers return `ApiError`
through `From<DomainError>`; that exhaustive mapping owns public statuses and
messages. OAuth endpoints return `OAuthError`. Log internal failures once at the
HTTP boundary through `ApiError::log_error`, which includes the source chain.
Log any other error as `error = %ErrorChain(&error)`, never `?error`: a type's
`Debug` can quote personal data, as PostgreSQL's does (see
[telemetry](architecture/telemetry.md#what-never-goes-in-telemetry)).
OAuth rejections that carry a cause log it at debug level; clients trigger them.

Rejections tell the client what to fix: name the parameter or rule and its limit.
Every OAuth rejection goes through `OAuthCode::reject` or `reject_with`, which
sends an RFC 6749 `error_description`. Stay vague only where detail would reveal
a secret or whether an account exists; a handle may say so, since handles are
public ([handles](security/handles.md)). Internal failures keep a generic message.
Keep separate variants when they identify different failures; merge indistinguishable ones.

## Vocabulary and persistence

Use `str_enum!` for closed stored or wire strings and serde enums for JSON-only
choices. Give it an `else` variant, as `Browser` and `Platform` have, for labels a
newer release may extend that older ones can read coarsely. Match domain enums exhaustively; use their `ALL` list rather than repeating
variants. Limits and lifetimes are named constants. Preserve existing wire spellings.

Shared authentication vocabulary, JWT/JWK vocabulary and wire types live in
`sourceorigin-common`. Build tokens and protocol documents from its structs, never with
`json!`, so auth and the SDKs share one definition. Use `open_str_enum!` for wire
values a newer peer may extend, such as `amr`. Domain events and `UserAgentFamily` live in
`sourceorigin_common::events`; storage vocabulary (`CeremonyKind`, `OidcRedirectKind`)
lives in the repository.
Record each account or security change with `tx.record(&context, subject, event)`
in the transaction that makes it. Handlers extract `RequestContext`, which
`HttpSecurity::protect` attaches to rate-limited routes, and attribute it with
`context.user(&session)`, `context.client(id)` or `context.actor(actor)`. Record
failed sign-ins with `RequestContext::record_sign_in_failure`, which commits even
though the operation fails. Wrap values that identify a person in `Personal`; never
store challenges, cookies or tokens. Keep digests typed until
their persistence boundary. SQL, rows and connections stay inside the repository.
Write queries with SQLx's checked macros and refresh the cache with
`just db prepare`. `just db test` runs the database integration tests in a scratch
cluster; ordinary tests skip them.

## Lint exceptions

Never `#[allow]`: an exception is `#[expect(lint, reason = "...")]` on the smallest
item it applies to, so it fails once the code no longer needs it, and the reason
says why the lint is wrong there, such as `reason = "One arm per operation, so a
new one cannot skip the decision."`. Clippy enforces both (`allow_attributes`,
`allow_attributes_without_reason`). The standard's Dylint lints run in `just lint`
and CI too; an exception to one is
`#[cfg_attr(dylint_lib = "standard_lints", expect(<lint>, reason = "..."))]`, and
`budget.toml` counts it like any `#[expect]`. After changing the library's pinned
`rev` in `Cargo.toml`, delete `target/dylint`: Dylint would keep using the library
it built there. The workspace warns on `unsafe` (`unsafe_code`), which fails the lint job; a block that must stay is an `#[expect(unsafe_code, reason
= "...")]` on the smallest item, with a `// SAFETY:` comment on every block
(`undocumented_unsafe_blocks`).

## Documentation and tests

Give every item a concise, useful doc comment, private items included, a
component's parameters too: it says what goes in and what comes out or happens
(`missing_docs_in_private_items` enforces it). Explain
security reasoning, protocol quirks, ordering and locking where they are not obvious.
Keep documentation current. Tests should cover meaningful logic and boundaries;
avoid repeated smoke tests. Run checks relevant to changed code while iterating,
then the required workspace checks before handing over an integration change.

A test file that outgrows one read becomes a `tests/` directory: `tests/mod.rs`
holds the shared fixtures, and each flow gets a file.
[Testing](testing.md#write-a-focused-test) says which tests to write, and that
they wait for events, not time.
