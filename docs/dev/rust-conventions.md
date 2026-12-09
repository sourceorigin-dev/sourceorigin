# Rust conventions

Keep implementations simple. Follow neighbouring modules and share repeated logic.

## Crates

[Crates](architecture/crates.md) describes what each crate holds.

Application code uses `Secret`, `Digest`, `Pkce`, `Rs256Key`, `SigningKeySet`,
`KeyEncryptionKey`, `NoteKey` and `ScramVerifier` instead of calling
`aws-lc-rs` directly. Environment reads go through `Variable`. Don't add another
cryptographic library, such as `ring`, `openssl`, `sha2` or `rand`. `deny.toml`
bans these crates and lists the only dependencies that may bring `sha2`, `rand`,
`openssl` and `aws-lc-rs`, and the only crates that may use `sqlx`; `just audit`
fails on any other path to them, and on `ring` entirely.

Hold a secret in a type that zeroizes it when dropped: the crypto crate's
`Secret` and `ClientSecret`, `SecretBytes` for configured secrets, `secrecy`'s
`SecretString`, or `secrecy::zeroize::Zeroizing` around a buffer such as a
decrypted private key.

## Applications and routes

Validation belongs on the value it produces, such as `ReturnTo::parse` or
`NormalizedEmail::parse`. Use methods on real owning types; reserve free functions
for trivial helpers with no natural owner. Avoid structs used only as namespaces
when an existing type can own the operations.

`apps/auth-service/src/routes.rs` owns HTTP paths used by routers, discovery,
redirects and endpoint policy.

A page never sets or clears a flow cookie: the federation operation it calls
returns the change as a `FlowCookie`, which the page applies to its response.
Pages write only the notice cookie, with `BrowserCookie::set_notice_on`, the
theme and sidebar preferences, with `set_preferences_on` from
`POST /preferences`, and the session cookie only through
`AccountService::sign_out`, whose `SignedOut` clears it on the response.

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

Use `str_enum!` for closed stored or wire strings. Match domain enums
exhaustively; use their `ALL` list rather than repeating variants. Limits and
lifetimes are named constants. Preserve existing wire spellings.

Build tokens and protocol documents from `sourceorigin-common`'s structs, never
with `json!`, so auth and the SDKs share one definition.

Record each account or security change with `tx.record(&context, subject, event)`
in the transaction that makes it. Keep digests typed until their persistence
boundary. SQL, rows and connections stay inside the repository. Write queries
with SQLx's checked macros.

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
