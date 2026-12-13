// Generated from sourceorigin_common::protocol by `just sdk-types`. Do not edit.
// The wire types and constants auth and every SDK share; docs/dev/architecture/sdk.md
// describes them.

/**
 * Claims of an access token (RFC 9068), signed with `typ: at+jwt`. `X` holds
 * additional claims, including the grant reference on user tokens for an API.
 */
export type AccessTokenClaims = {
/**
 * Issuer, exactly as in discovery.
 */
iss: string,
/**
 * The user's account ID, or the client ID when no user is involved.
 */
sub: string,
/**
 * The resource the token is for.
 */
aud: Audience,
/**
 * Client that requested the token.
 */
client_id: string,
/**
 * Unique token ID.
 */
jti: string,
/**
 * Granted scopes.
 */
scope: string,
/**
 * Issue time.
 */
iat: number,
/**
 * Expiry time.
 */
exp: number,
/**
 * Time before which the token must not be accepted.
 */
nbf?: number,
/**
 * Delegation chain, for exchanged tokens.
 */
act?: Actor,
/**
 * Proof-of-possession binding, for sender-constrained tokens.
 */
cnf?: Confirmation,
/**
 * Browser session that authorized the grant.
 */
sid?: string,
/**
 * When the session signed in.
 */
auth_time?: number,
/**
 * How the session signed in. Values this version does not know are dropped.
 */
amr?: Array<Amr>,
/**
 * Authentication context class the session reached. A class this version does
 * not know reads as none, so it meets no requirement.
 */
acr?: Acr,
/**
 * Username, with the profile scope.
 */
preferred_username?: string,
/**
 * Display name, with the profile scope.
 */
name?: string,
/**
 * URL of the profile picture, a square JPEG, with the profile scope. Absent
 * when the account has none. A new picture has a new URL, so the image at one
 * never changes and may be cached for good.
 */
picture?: string,
/**
 * Bumped when profile claims change, so clients can tell cached data is stale.
 */
profile_version?: number,
/**
 * Primary email, with the email scope.
 */
email?: string,
/**
 * Always true when present: only verified emails are released.
 */
email_verified?: boolean, };

/**
 * Claims of an ID token (OIDC Core §2), signed with `typ: JWT`.
 *
 * Decoding must stay backward-compatible: auth reads every `id_token_hint` it
 * signed as these claims, even expired or signed by a retired key, so a field
 * made stricter would refuse every older hint at authorization and logout.
 */
export type IdTokenClaims = {
/**
 * Issuer, exactly as in discovery.
 */
iss: string,
/**
 * The user's account ID.
 */
sub: string,
/**
 * The client the token is for.
 */
aud: Audience,
/**
 * The client the token was issued to, when `aud` names several.
 */
azp?: string,
/**
 * Issue time.
 */
iat: number,
/**
 * Expiry time.
 */
exp: number,
/**
 * Time before which the token must not be accepted.
 */
nbf?: number,
/**
 * The client's nonce from the authorization request.
 */
nonce?: string,
/**
 * Browser session that authorized the grant.
 */
sid?: string,
/**
 * When the session signed in.
 */
auth_time?: number,
/**
 * How the session signed in. Values this version does not know are dropped.
 */
amr?: Array<Amr>,
/**
 * Authentication context class the session reached. A class this version does
 * not know reads as none, so it meets no requirement.
 */
acr?: Acr,
/**
 * Username, with the profile scope.
 */
preferred_username?: string,
/**
 * Display name, with the profile scope.
 */
name?: string,
/**
 * URL of the profile picture, a square JPEG, with the profile scope. Absent
 * when the account has none. A new picture has a new URL, so the image at one
 * never changes and may be cached for good.
 */
picture?: string,
/**
 * Bumped when profile claims change, so clients can tell cached data is stale.
 */
profile_version?: number,
/**
 * Primary email, with the email scope.
 */
email?: string,
/**
 * Always true when present: only verified emails are released.
 */
email_verified?: boolean, };

/**
 * Claims of a back-channel logout token (OIDC Back-Channel Logout 1.0 §2.4), signed
 * with `typ: logout+jwt` and posted to a client's back-channel logout URI. It ends
 * one session (`sid`), or with `sub` alone every session of that user at the client.
 * Auth always sends `sub`, and sends `sid` for a session logout.
 */
export type LogoutTokenClaims = {
/**
 * Issuer, exactly as in discovery.
 */
iss: string,
/**
 * The client being told.
 */
aud: Audience,
/**
 * When this attempt to deliver the token was made.
 */
iat: number,
/**
 * Expiry time.
 */
exp: number,
/**
 * The delivery's ID, the same on every attempt, so receivers can drop repeats.
 */
jti: string,
/**
 * The user whose sessions end.
 */
sub?: string,
/**
 * The auth session that ended, as the ID token's `sid` named it.
 */
sid?: string,
/**
 * Marks the token as a back-channel logout.
 */
events: LogoutEvents,
/**
 * Never present.
 */
nonce?: never, };

export type LogoutEvents = { "http://schemas.openid.net/event/backchannel-logout": Record<string, unknown> };

/**
 * The `UserInfo` response (OIDC Core §5.3.2).
 */
export type UserInfo = {
/**
 * The user's account ID.
 */
sub: string,
/**
 * Username, with the profile scope.
 */
preferred_username?: string,
/**
 * Display name, with the profile scope.
 */
name?: string,
/**
 * URL of the profile picture, a square JPEG, with the profile scope. Absent
 * when the account has none. A new picture has a new URL, so the image at one
 * never changes and may be cached for good.
 */
picture?: string,
/**
 * Bumped when profile claims change, so clients can tell cached data is stale.
 */
profile_version?: number,
/**
 * Primary email, with the email scope.
 */
email?: string,
/**
 * Always true when present: only verified emails are released.
 */
email_verified?: boolean, };

/**
 * How and when the browser session behind a token authenticated. Shared by access
 * and ID tokens, and what step-up checks read.
 */
export type AuthenticationClaims = {
/**
 * Browser session that authorized the grant.
 */
sid?: string,
/**
 * When the session signed in.
 */
auth_time?: number,
/**
 * How the session signed in. Values this version does not know are dropped.
 */
amr?: Array<Amr>,
/**
 * Authentication context class the session reached. A class this version does
 * not know reads as none, so it meets no requirement.
 */
acr?: Acr, };

/**
 * Profile and email claims, present only when the matching scope was granted.
 */
export type ProfileClaims = {
/**
 * Username, with the profile scope.
 */
preferred_username?: string,
/**
 * Display name, with the profile scope.
 */
name?: string,
/**
 * URL of the profile picture, a square JPEG, with the profile scope. Absent
 * when the account has none. A new picture has a new URL, so the image at one
 * never changes and may be cached for good.
 */
picture?: string,
/**
 * Bumped when profile claims change, so clients can tell cached data is stale.
 */
profile_version?: number,
/**
 * Primary email, with the email scope.
 */
email?: string,
/**
 * Always true when present: only verified emails are released.
 */
email_verified?: boolean, };

/**
 * `aud`: one string or an array (RFC 7519 §4.1.3). Auth always sends one string.
 */
export type Audience = string | Array<string>;

/**
 * `act` (RFC 8693 §4.1): who is acting for the subject. Nested for delegation chains,
 * the outermost actor being the most recent.
 */
export type Actor = {
/**
 * The acting party.
 */
sub: string,
/**
 * The actor before this one, if the token was exchanged more than once.
 */
act?: Actor, };

/**
 * `cnf` (RFC 7800): the key a sender-constrained token is bound to.
 */
export type Confirmation = {
/**
 * SHA-256 JWK thumbprint of the `DPoP` key (RFC 9449 §6.1).
 */
jkt?: string, };

export type Amr = "pop" | "mfa" | "user" | "fed";

/**
 * Every `Amr` this version knows.
 */
export const AMR: readonly Amr[] = ["pop", "mfa", "user", "fed"];

export type Acr = "phr" | "urn:sourceorigin:acr:social";

/**
 * Every `Acr` this version knows.
 */
export const ACR: readonly Acr[] = ["phr", "urn:sourceorigin:acr:social"];

/**
 * The `events` member every logout token carries (OIDC Back-Channel Logout 1.0 §2.4).
 */
export const BACKCHANNEL_LOGOUT_EVENT = "http://schemas.openid.net/event/backchannel-logout";

/**
 * The metadata Origin Auth publishes. A field without a default is required, so a
 * client parsing it learns of a missing capability at once; the others, such as the
 * PKCE methods, may be absent. Lists keep only the values this version knows, so a
 * newer auth advertising more does not break older clients. Later capabilities add
 * fields here, optional ones skipped when `None`.
 */
export type ServerMetadata = {
/**
 * Issuer, matching the `iss` claim. A string because it is an origin without the
 * trailing slash a `Url` would add.
 */
issuer: string,
/**
 * Where clients send authorization requests.
 */
authorization_endpoint: string,
/**
 * Where clients redeem codes, device codes and refresh tokens, or present their
 * own credentials, for tokens.
 */
token_endpoint: string,
/**
 * Where clients revoke refresh tokens (RFC 7009).
 */
revocation_endpoint: string,
/**
 * Where a resource checks its tokens against live grants (RFC 7662).
 */
introspection_endpoint?: string,
/**
 * Where clients read claims with an access token.
 */
userinfo_endpoint: string,
/**
 * Where clients push authorization requests (RFC 9126 §5). Absent from issuers
 * that predate pushed authorization requests.
 */
pushed_authorization_request_endpoint?: string,
/**
 * Where devices start a device authorization (RFC 8628 §4). Absent from
 * issuers that predate the device grant.
 */
device_authorization_endpoint?: string,
/**
 * Where clients register themselves (RFC 7591 §3). Absent from issuers that
 * predate dynamic registration.
 */
registration_endpoint?: string,
/**
 * Whether every client must push its authorization requests (RFC 9126 §5).
 * Individual clients may still be required to.
 */
require_pushed_authorization_requests: boolean,
/**
 * Where clients send RP-initiated logout.
 */
end_session_endpoint: string,
/**
 * Where clients fetch the public signing keys.
 */
jwks_uri: string,
/**
 * Human-readable documentation for client developers.
 */
service_documentation: string,
/**
 * The provider's privacy policy, for users (OIDC Discovery 1.0 §3). Absent
 * from issuers that predate it.
 */
op_policy_uri?: string,
/**
 * The provider's terms of service, for users (OIDC Discovery 1.0 §3). Absent
 * from issuers that predate them.
 */
op_tos_uri?: string,
/**
 * Standard scopes clients may request.
 */
scopes_supported: Array<Scope>,
/**
 * Accepted `response_type` values.
 */
response_types_supported: Array<ResponseType>,
/**
 * Accepted `response_mode` values.
 */
response_modes_supported: Array<ResponseMode>,
/**
 * Accepted `grant_type` values.
 */
grant_types_supported: Array<GrantType>,
/**
 * Client authentication methods at the token endpoint.
 */
token_endpoint_auth_methods_supported: Array<ClientAuthMethod>,
/**
 * Client authentication methods at the revocation endpoint.
 */
revocation_endpoint_auth_methods_supported: Array<ClientAuthMethod>,
/**
 * Accepted PKCE methods. Defaults to empty when absent, which RFC 8414 §2 says
 * means no PKCE support, so clients can refuse the issuer with a precise reason.
 */
code_challenge_methods_supported: Array<CodeChallengeMethod>,
/**
 * Subject identifier types.
 */
subject_types_supported: Array<SubjectType>,
/**
 * ID token signing algorithms.
 */
id_token_signing_alg_values_supported: Array<Algorithm>,
/**
 * Claims tokens may contain.
 */
claims_supported: Array<Claim>,
/**
 * Authentication context classes `acr_values` may request and `acr` reports.
 */
acr_values_supported: Array<Acr>,
/**
 * Whether the `claims` request parameter is honoured.
 */
claims_parameter_supported: boolean,
/**
 * Whether the `request` parameter is accepted.
 */
request_parameter_supported: boolean,
/**
 * Whether client-hosted request objects (`request_uri`, RFC 9101) are
 * accepted. Pushed `request_uri` values are advertised by
 * `Self::pushed_authorization_request_endpoint` instead.
 */
request_uri_parameter_supported: boolean,
/**
 * Whether authorization responses carry `iss` (RFC 9207).
 */
authorization_response_iss_parameter_supported: boolean,
/**
 * Whether clients may register a back-channel logout URI (OIDC Back-Channel
 * Logout 1.0 §2.1). False when absent.
 */
backchannel_logout_supported: boolean,
/**
 * Whether logout tokens name the ended session with `sid`. False when absent.
 */
backchannel_logout_session_supported: boolean, };

/**
 * Path of the OIDC Discovery document.
 */
export const OPENID_CONFIGURATION_PATH = "/.well-known/openid-configuration";

/**
 * The input and output token type for delegated access (RFC 8693).
 */
export const ACCESS_TOKEN_TYPE = "urn:ietf:params:oauth:token-type:access_token";

/**
 * What a protected operation needs from the user's authentication: an `acr` to
 * meet, a maximum age of `auth_time`, or both. The default needs nothing.
 *
 * It serializes as the parameters that ask for it, `acr_values` and `max_age`, as in
 * a step-up challenge (RFC 9470 §3).
 */
export type StepUpRequirement = {
/**
 * The class the authentication must meet (`Acr::satisfies`).
 */
acr_values?: Acr,
/**
 * The longest time since `auth_time`, in seconds.
 */
max_age?: number, };

export type TokenType = "at+jwt" | "JWT" | "logout+jwt";

/**
 * Every `TokenType` this version knows.
 */
export const TOKEN_TYPES: readonly TokenType[] = ["at+jwt", "JWT", "logout+jwt"];

export type Claim = "iss" | "sub" | "aud" | "iat" | "exp" | "nbf" | "sid" | "auth_time" | "amr" | "acr" | "act" | "cnf" | "azp" | "name" | "preferred_username" | "picture" | "email" | "email_verified" | "profile_version" | "client_id" | "jti" | "scope" | "nonce";

/**
 * Every `Claim` this version knows.
 */
export const CLAIMS: readonly Claim[] = ["iss", "sub", "aud", "iat", "exp", "nbf", "sid", "auth_time", "amr", "acr", "act", "cnf", "azp", "name", "preferred_username", "picture", "email", "email_verified", "profile_version", "client_id", "jti", "scope", "nonce"];

export type Algorithm = "RS256";

/**
 * Every `Algorithm` this version knows.
 */
export const ALGORITHMS: readonly Algorithm[] = ["RS256"];

/**
 * A JSON Web Key Set (RFC 7517 §5). Auth publishes `JwkSet<Jwk>`. Verifiers read the
 * keys as raw JSON and parse each one alone, because RFC 7517 §5 says a key of an
 * unknown `kty` is skipped rather than failing the whole set.
 */
export type JwkSet = {
/**
 * Published keys.
 */
keys: Array<Jwk>, };

/**
 * One public RSA signing key. Fields are in sorted order, so auth's JWKS keeps the
 * byte layout it had when it was built with `json!`.
 */
export type Jwk = {
/**
 * Algorithm the key signs with. Auth always sends it; other issuers may not.
 */
alg?: Algorithm,
/**
 * Base64url RSA public exponent.
 */
e: string,
/**
 * Operations the key is for (RFC 7517 §4.3). Auth never sends it; other issuers
 * may, instead of `use`.
 */
key_ops?: Array<KeyOperation>,
/**
 * Key identifier, matching the token header's `kid`.
 */
kid: string,
/**
 * Key family; any value but `RSA` fails parsing.
 */
kty: KeyType,
/**
 * Base64url RSA modulus.
 */
n: string,
/**
 * Key purpose. Auth always sends it; other issuers may not.
 */
use?: KeyUse, };

export type KeyType = "RSA";

/**
 * Every `KeyType` this version knows.
 */
export const KEY_TYPES: readonly KeyType[] = ["RSA"];

export type KeyUse = "sig";

/**
 * Every `KeyUse` this version knows.
 */
export const KEY_USES: readonly KeyUse[] = ["sig"];

export type KeyOperation = "sign" | "verify" | "encrypt" | "decrypt" | "wrapKey" | "unwrapKey" | "deriveKey" | "deriveBits" | (string & Record<never, never>);

export type GrantType = "authorization_code" | "refresh_token" | "urn:ietf:params:oauth:grant-type:device_code" | "client_credentials" | "urn:ietf:params:oauth:grant-type:token-exchange";

/**
 * Every `GrantType` this version knows.
 */
export const GRANT_TYPES: readonly GrantType[] = ["authorization_code", "refresh_token", "urn:ietf:params:oauth:grant-type:device_code", "client_credentials", "urn:ietf:params:oauth:grant-type:token-exchange"];

export type ExchangeTokenType = "urn:ietf:params:oauth:token-type:access_token" | "urn:ietf:params:oauth:token-type:refresh_token" | "urn:ietf:params:oauth:token-type:id_token";

/**
 * Every `ExchangeTokenType` this version knows.
 */
export const EXCHANGE_TOKEN_TYPES: readonly ExchangeTokenType[] = ["urn:ietf:params:oauth:token-type:access_token", "urn:ietf:params:oauth:token-type:refresh_token", "urn:ietf:params:oauth:token-type:id_token"];

export type ResponseType = "code";

/**
 * Every `ResponseType` this version knows.
 */
export const RESPONSE_TYPES: readonly ResponseType[] = ["code"];

export type ResponseMode = "query";

/**
 * Every `ResponseMode` this version knows.
 */
export const RESPONSE_MODES: readonly ResponseMode[] = ["query"];

export type ClientAuthMethod = "none" | "client_secret_basic";

/**
 * Every `ClientAuthMethod` this version knows.
 */
export const CLIENT_AUTH_METHODS: readonly ClientAuthMethod[] = ["none", "client_secret_basic"];

export type SubjectType = "public";

/**
 * Every `SubjectType` this version knows.
 */
export const SUBJECT_TYPES: readonly SubjectType[] = ["public"];

export type CodeChallengeMethod = "S256";

/**
 * Every `CodeChallengeMethod` this version knows.
 */
export const CODE_CHALLENGE_METHODS: readonly CodeChallengeMethod[] = ["S256"];

export type Prompt = "none" | "login" | "consent" | "select_account";

/**
 * Every `Prompt` this version knows.
 */
export const PROMPTS: readonly Prompt[] = ["none", "login", "consent", "select_account"];

export type Scope = "openid" | "profile" | "email" | "offline_access";

/**
 * Every `Scope` this version knows.
 */
export const SCOPES: readonly Scope[] = ["openid", "profile", "email", "offline_access"];

export type ErrorCode = "invalid_request" | "invalid_client" | "unauthorized_client" | "invalid_grant" | "invalid_scope" | "invalid_target" | "invalid_token" | "insufficient_scope" | "unsupported_response_type" | "unsupported_grant_type" | "login_required" | "consent_required" | "unmet_authentication_requirements" | "request_not_supported" | "invalid_request_uri" | "access_denied" | "authorization_pending" | "slow_down" | "expired_token" | "invalid_redirect_uri" | "invalid_client_metadata" | "server_error" | (string & Record<never, never>);

/**
 * JSON error body of auth's OAuth endpoints (RFC 6749 §5.2).
 */
export type ErrorResponse = {
/**
 * What went wrong.
 */
error: ErrorCode,
/**
 * What the client should fix.
 */
error_description?: string, };

/**
 * The token endpoint's success response (RFC 6749 §5.1), omitting the tokens the
 * grant did not issue.
 */
export type TokenResponse = {
/**
 * Short-lived signed bearer token for the resource audience.
 */
access_token: string,
/**
 * The issued token type on an exchange (RFC 8693 §2.2).
 */
issued_token_type?: ExchangeTokenType,
/**
 * The access token's HTTP authentication scheme: auth sends `Bearer`, which
 * clients compare without regard to case.
 */
token_type: string,
/**
 * Access token lifetime, in seconds.
 */
expires_in: number,
/**
 * Granted scopes.
 */
scope: string,
/**
 * Signed client-bound identity token, with the `openid` scope.
 */
id_token?: string,
/**
 * Opaque refresh token: the first of a grant refresh policy permits, or the
 * replacement of a rotated one. A client that keeps its token gets none.
 */
refresh_token?: string, };

/**
 * The pushed authorization endpoint's success response (RFC 9126 §2.2).
 */
export type PushedAuthorization = {
/**
 * What the browser brings to the authorization endpoint, with `client_id`.
 */
request_uri: string,
/**
 * Seconds until `request_uri` expires. Auth always sends it; clients redirect
 * the browser at once, so they ignore it.
 */
expires_in?: number, };

/**
 * The device authorization endpoint's success response (RFC 8628 §3.2). It
 * holds the device code, a credential, so it has no `Debug`.
 */
export type DeviceAuthorization = {
/**
 * What the device polls the token endpoint with. Only the device holds it.
 */
device_code: string,
/**
 * What the user types at `Self::verification_uri`, such as `BDFG-HJKL`.
 */
user_code: string,
/**
 * The page where the user types the code, short enough to type by hand.
 */
verification_uri: string,
/**
 * The same page with the code filled in, for a QR code or a link. The user
 * still confirms there that the code is the one their device shows.
 */
verification_uri_complete: string,
/**
 * Seconds until both codes expire.
 */
expires_in: number,
/**
 * Seconds the device waits between two polls. A device that polls sooner is
 * answered `slow_down`, and waits five seconds more from then on.
 */
interval: number, };

/**
 * The answer to a lookup: the accounts, among those asked for, that can be
 * named. An account that is disabled, scheduled for deletion or deleted, and an
 * ID no account has, are left out, and nothing tells them apart.
 */
export type AccountLookup = {
/**
 * The accounts found, by ID.
 */
accounts: Array<PublicAccount>, };

/**
 * What is public about one account.
 */
export type PublicAccount = {
/**
 * The account's ID, which never changes: the `sub` of its tokens.
 */
id: string,
/**
 * Its handle now. A rename changes it.
 */
handle: string, };

/**
 * Path of the account lookup, under the issuer: `GET` with one `id` query
 * parameter per account.
 */
export const ACCOUNTS_PATH = "/accounts";

/**
 * The most account IDs one lookup may name.
 */
export const MAX_LOOKUP_IDS: number = 100;

/**
 * One `Bearer` challenge. Without `error` it means no token was sent (RFC 6750 §3.1).
 */
export type BearerChallenge = {
/**
 * What went wrong; `None` when the request carried no token.
 */
error?: BearerError,
/**
 * Human-readable detail.
 */
error_description?: string,
/**
 * Every scope the request needs.
 */
scope?: string,
/**
 * Where the resource's protected resource metadata is served (RFC 9728 §5.1).
 */
resource_metadata?: string,
/**
 * The class the authentication must meet (`Acr::satisfies`).
 */
acr_values?: Acr,
/**
 * The longest time since `auth_time`, in seconds.
 */
max_age?: number, };

export type BearerError = "invalid_request" | "invalid_token" | "insufficient_scope" | "insufficient_user_authentication" | (string & Record<never, never>);

/**
 * The shared code of an SDK error: a category, and for most categories the check
 * that failed. It serializes as the vectors' expected errors do.
 */
export type SdkError = {
/**
 * What kind of operation failed.
 */
code: ErrorCategory,
/**
 * Which check failed, when the category has several.
 */
reason?: ErrorReason, };

export type ErrorCategory = "discovery" | "keys" | "invalid_token" | "insufficient_scope" | "insufficient_user_authentication" | "callback" | "oauth" | "network";

/**
 * Every `ErrorCategory` this version knows.
 */
export const ERROR_CATEGORIES: readonly ErrorCategory[] = ["discovery", "keys", "invalid_token", "insufficient_scope", "insufficient_user_authentication", "callback", "oauth", "network"];

export type ErrorReason = "issuer_mismatch" | "invalid_document" | "pkce_unsupported" | "duplicate_key_id" | "unusable_key" | "malformed" | "unsupported_critical_header" | "wrong_type" | "unsupported_algorithm" | "unknown_key" | "bad_signature" | "wrong_audience" | "expired" | "not_yet_valid" | "issued_in_future" | "lifetime_too_long" | "invalid_claims" | "nonce_mismatch" | "wrong_authorized_party" | "authentication_too_old" | "subject_mismatch" | "authentication_changed" | "state_mismatch" | "missing_issuer" | "missing_code";

/**
 * Every `ErrorReason` this version knows.
 */
export const ERROR_REASONS: readonly ErrorReason[] = ["issuer_mismatch", "invalid_document", "pkce_unsupported", "duplicate_key_id", "unusable_key", "malformed", "unsupported_critical_header", "wrong_type", "unsupported_algorithm", "unknown_key", "bad_signature", "wrong_audience", "expired", "not_yet_valid", "issued_in_future", "lifetime_too_long", "invalid_claims", "nonce_mismatch", "wrong_authorized_party", "authentication_too_old", "subject_mismatch", "authentication_changed", "state_mismatch", "missing_issuer", "missing_code"];

/**
 * Clock skew tolerated on `exp`, `nbf`, `iat` and `auth_time`. Auth tolerates the
 * same on `nbf` and `iat` alone, and none on `exp` or `max_age`
 * (`registered::Expiry`).
 *
 * In milliseconds.
 */
export const LEEWAY: number = 30000;

/**
 * Longest a logout token may be valid: auth signs each delivery attempt for two
 * minutes, so a longer-lived token was not made for one attempt.
 *
 * In milliseconds.
 */
export const MAX_LOGOUT_LIFETIME: number = 600000;

/**
 * Longest compact token read, in bytes: decoding is bounded before it starts.
 */
export const MAX_TOKEN_BYTES: number = 16384;

/**
 * Most bytes read of a back-channel logout request, whose one logout token is at
 * most `MAX_TOKEN_BYTES`. A larger body is refused as an invalid request.
 */
export const MAX_LOGOUT_REQUEST_BYTES: number = 65536;

/**
 * Shortest RSA modulus a key may have, in bits (RFC 7518 §3.3).
 */
export const MIN_MODULUS_BITS: number = 2048;

/**
 * Longest RSA modulus a key may have, in bits, as aws-lc verifies.
 */
export const MAX_MODULUS_BITS: number = 8192;

/**
 * `typ` media types may carry this prefix (RFC 7515 §4.1.9).
 */
export const MEDIA_TYPE_PREFIX = "application/";

/**
 * Shortest time between two key fetches, whatever triggers them. Bounds how often
 * unknown key IDs or an outage can make the cache call the issuer.
 *
 * In milliseconds.
 */
export const MIN_KEY_FETCH_INTERVAL: number = 30000;

/**
 * How long keys keep verifying once they stop being fresh, while every refresh
 * fails. Stale keys may still trust a revoked key, so they get the same bound
 * auth gives its own keys.
 *
 * In milliseconds.
 */
export const KEYS_STALE_AFTER: number = 900000;

/**
 * How long fetched keys stay fresh when the response sets no `max-age`.
 *
 * In milliseconds.
 */
export const DEFAULT_KEYS_LIFETIME: number = 3600000;

/**
 * Longest time fetched keys stay fresh, whatever `max-age` says.
 *
 * In milliseconds.
 */
export const MAX_KEYS_LIFETIME: number = 86400000;

/**
 * Most bytes read from any response. Metadata, key sets and token responses are a
 * few kilobytes.
 */
export const MAX_RESPONSE_BYTES: number = 262144;

/**
 * Longest a request may take, from connecting or sending it to its last body
 * byte, whatever the HTTP client's own timeout.
 *
 * In milliseconds.
 */
export const REQUEST_DEADLINE: number = 10000;

/**
 * Access tokens this close to expiry are refreshed first.
 *
 * In milliseconds.
 */
export const REFRESH_MARGIN: number = 30000;

/**
 * Longest a refresh may take, auth's response and its ID token check included.
 *
 * In milliseconds.
 */
export const REFRESH_DEADLINE: number = 20000;

/**
 * Longest a session's revocation may hold up the sign-in or logout ending it,
 * whatever the HTTP client's own timeout.
 *
 * In milliseconds.
 */
export const REVOCATION_DEADLINE: number = 5000;

/**
 * How long after a step-up sign-in the browser has to follow the redirect back.
 * A refusal within it is that step-up's one retry; a later one is a new action.
 *
 * In milliseconds.
 */
export const STEP_UP_RETRY: number = 60000;

/**
 * How long a login may take at auth.
 *
 * In milliseconds.
 */
export const PENDING_LOGIN_LIFETIME: number = 600000;

/**
 * Default session lifetime.
 *
 * In milliseconds.
 */
export const DEFAULT_SESSION_LIFETIME: number = 43200000;

/**
 * Most bytes in a `return_to` path.
 */
export const MAX_RETURN_TO_BYTES: number = 2048;

/**
 * Longest client ID and scope, in bytes.
 */
export const MAX_IDENTIFIER_BYTES: number = 64;

/**
 * Starts the name of every login cookie, which goes on with the client ID, so
 * apps sharing a host keep their own. `__Host-` makes browsers require `Secure`,
 * `Path=/` and no `Domain`, so no other host can set or read them.
 */
export const COOKIE_PREFIX = "__Host-sourceorigin-";

/**
 * Most bytes in a cookie's name, `=` and value: browsers drop larger cookies.
 */
export const MAX_COOKIE_BYTES: number = 4096;

/**
 * Cookie slots for logins in progress: each login waits in the slot its `state`
 * hashes to, replacing any login there. Responses to logins started at once cannot
 * see each other's cookies, so only fixed slots bound how many a browser keeps.
 */
export const PENDING_LOGIN_SLOTS: number = 3;

/**
 * Most bytes in one pending login cookie's name and value, so all slots together
 * take at most 3000 bytes. Common proxies refuse a `Cookie` header over 8 KiB, which
 * they share with the session, up to 4 KiB, and the app's own cookies. A login
 * whose `return_to` would outgrow it returns to the home page instead.
 */
export const MAX_PENDING_COOKIE_BYTES: number = 1000;

/**
 * Bytes in a cookie key, and in the AES-256 keys derived from it.
 */
export const COOKIE_KEY_BYTES: number = 32;

/**
 * The HKDF `info` of the key sealing sessions. Each names the format version: a new
 * format gets a new `info`, so cookies of the old one no longer open, and every SDK
 * uses the same, so their cookies interoperate.
 */
export const SESSION_SEAL_INFO = "sourceorigin-auth session v1";

/**
 * The HKDF `info` of the key sealing pending logins, versioned as
 * `SESSION_SEAL_INFO` is.
 */
export const PENDING_LOGIN_SEAL_INFO = "sourceorigin-auth pending login v1";
