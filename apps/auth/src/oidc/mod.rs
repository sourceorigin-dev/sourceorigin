//! Authorization Code + PKCE, signed tokens, and opaque refresh tokens, rotated for
//! public clients.

/// Authorization, login continuation and consent.
mod authorize;
/// The device authorization grant: its endpoint, the user's decision and the
/// device's polls.
mod device;
/// Protocol errors and their HTTP responses.
mod error;
/// Forms posted with the client's credentials.
mod form;
/// The `id_token_hint` authorization and logout read alike.
mod hint;
/// Pushed requests completed by a passkey sign-in on an application's own page.
mod inline;
/// RP-initiated logout and confirmation.
mod logout;
/// The check of a client's current policy every authorization step runs.
mod policy;
/// Dynamic client registration and its management.
mod registration;
/// Code exchanges, refreshes and identity claims.
mod token;

use crate::config::{OidcConfig, TokenDigestKeys};
use crate::keys::SigningKeys;
use crate::routes;
use crate::security::{CacheClass, Cached, PresentedSecret};
pub(crate) use authorize::AuthorizationStep;
pub(crate) use authorize::{
    AuthorizationDecision, AuthorizationView, RecoveryQuestion, TransactionQuery,
};
pub(crate) use device::{DeviceDecision, DeviceLookup, DeviceRequest, UserCode};
use error::Challenge;
pub(crate) use error::OidcConfigError;
pub(crate) use error::{OAuthCode, OAuthError, Reject};
pub(crate) use inline::{InlineClaim, InlineResponse};
pub(crate) use logout::{LogoutQuery, LogoutView};
use sourceorigin_crypto::{ClientSecret, CryptoError, Digest, Secret};
pub(crate) use token::TokensIssued;

use axum::{
    Router,
    body::Bytes,
    extract::State,
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
    routing::{get, post},
};
use serde::Serialize;
use sourceorigin_common::{
    TokenId,
    clients::ClientKind,
    config::Origin,
    protocol::{
        challenge::{AuthScheme, BearerChallenge, BearerCredentials, BearerError},
        claims::{Acr, ProfileClaims},
        jwt::{Algorithm, Claim, TokenType},
        metadata::ServerMetadata,
        oauth::{
            self, ClientAuthMethod, CodeChallengeMethod, GrantType, Interaction, Prompt,
            ResponseMode, ResponseType, Scope, SubjectType,
        },
        resource::ResourceIdentifier,
    },
};
use sourceorigin_database::{Database, StoredOidcClient};
use sourceorigin_ui::Query;
use std::sync::Arc;
use url::Url;

/// Lifetime of signed access and ID tokens; kept short because they cannot be revoked.
pub(crate) const ACCESS_TOKEN_SECONDS: u32 = 300;
/// Maximum byte length of `state` and `nonce`.
const MAX_STATE_BYTES: usize = 512;
/// Maximum length of the base64 part of an HTTP Basic header.
const MAX_BASIC_CREDENTIAL_BYTES: usize = 1024;
/// Maximum length of an opaque token, checked before parsing it.
const MAX_OPAQUE_TOKEN_BYTES: usize = 160;
/// Maximum number of distinct scopes in a request.
const MAX_SCOPES: usize = 16;
/// How long a pending authorization waits for login and consent.
const AUTHORIZATION_REQUEST_MINUTES: i64 = 10;
/// How long a pushed request waits for the browser to bring its `request_uri`.
const PUSHED_REQUEST_SECONDS: u32 = 60;
/// How long an authorization code stays redeemable.
const AUTHORIZATION_CODE_MINUTES: i64 = 2;
/// Developer documentation advertised in the metadata.
const SERVICE_DOCUMENTATION: &str = "https://docs.sourceorigin.dev/user/reference/oidc.html";

/// The OAuth 2.0 and `OpenID` Connect provider.
#[derive(Clone)]
pub struct OidcApplication {
    /// Shared database pool.
    database: Database,
    /// HTTPS issuer origin, without a trailing slash.
    issuer: String,
    /// The same origin, which the `picture` claim's URLs are on.
    origin: Origin,
    /// Keys under which opaque token secrets are stored.
    digest_keys: Arc<TokenDigestKeys>,
    /// Keys that sign and verify tokens, reloaded from the database.
    keys: SigningKeys,
    /// Server metadata, served at both well-known discovery paths.
    metadata: PublicDocument,
    /// Whether clients may register themselves without an initial access token.
    open_registration: bool,
}

sourceorigin_common::str_enum! {
    /// Opaque token prefixes; each binds a token to one purpose so it cannot be used for another.
    enum TokenPrefix {
        /// Pending login and consent transaction, or a pushed request not yet claimed.
        AuthorizationRequest = "par_v1",
        /// One-use authorization code.
        AuthorizationCode = "pac_v1",
        /// Rotating refresh token.
        RefreshToken = "prt_v1",
        /// Device code, which a device polls the token endpoint with.
        DeviceCode = "pdc_v1",
    }
}

impl TokenPrefix {
    /// Request parameter carrying this kind of token, named in error descriptions.
    const fn parameter(self) -> &'static str {
        match self {
            Self::AuthorizationRequest => "transaction",
            Self::AuthorizationCode => "code",
            Self::RefreshToken => "refresh_token",
            Self::DeviceCode => "device_code",
        }
    }
}

/// An opaque token, encoded as `<prefix>_<id>.<secret>`. Only the secret's HMAC is stored.
struct OpaqueToken {
    /// Database record the token points to.
    id: TokenId,
    /// Random secret proving possession of the token.
    secret: Secret,
    /// Purpose of the token.
    prefix: TokenPrefix,
}

impl OpaqueToken {
    /// Creates a token with a fresh ID and random secret.
    fn new(prefix: TokenPrefix) -> Result<Self, OAuthError> {
        Ok(Self {
            id: TokenId::new(),
            secret: Secret::generate()?,
            prefix,
        })
    }

    /// A token for the same record with a fresh secret. Once the record stores the
    /// new secret's digest, the previous token stops matching.
    fn renewed(&self) -> Result<Self, OAuthError> {
        Ok(Self {
            id: self.id,
            secret: Secret::generate()?,
            prefix: self.prefix,
        })
    }

    /// Parses a token sent by a client, rejecting it as `invalid_grant` if malformed
    /// or meant for another purpose.
    fn parse(prefix: TokenPrefix, value: &str) -> Result<Self, OAuthError> {
        let malformed = || format!("{} is malformed", prefix.parameter());
        if value.len() > MAX_OPAQUE_TOKEN_BYTES {
            return Err(OAuthCode::InvalidGrant.reject(format!(
                "{} must be at most {MAX_OPAQUE_TOKEN_BYTES} bytes",
                prefix.parameter()
            )));
        }
        let (id, secret) = value
            .strip_prefix(prefix.as_str())
            .and_then(|rest| rest.strip_prefix('_'))
            .and_then(|rest| rest.split_once('.'))
            .ok_or_else(|| OAuthCode::InvalidGrant.reject(malformed()))?;
        let id = id
            .parse()
            .map_err(|error| OAuthCode::InvalidGrant.reject_with(malformed(), error))?;
        let secret =
            PresentedSecret(secret).secret(|| OAuthCode::InvalidGrant.reject(malformed()))?;
        Ok(Self { id, secret, prefix })
    }

    /// Encodes the token for the client.
    fn encoded(&self) -> String {
        format!("{}_{}.{}", self.prefix, self.id, self.secret.encoded())
    }
}

/// A requested or granted scope set: the shared wire type, plus auth's request limits.
/// Holds plain strings because clients may be granted registered extension scopes
/// besides [`Scope`].
#[derive(Clone, Debug, PartialEq, Eq)]
struct Scopes(oauth::Scopes);

impl Scopes {
    /// Parses a space-separated scope list, which must be non-empty and bounded.
    fn parse(value: &str) -> Result<Self, OAuthError> {
        let scopes: oauth::Scopes = value.parse().map_err(|error| {
            OAuthCode::InvalidScope.reject_with("scope has an invalid scope token", error)
        })?;
        if scopes.is_empty() {
            return Err(OAuthCode::InvalidScope.reject("scope is required"));
        }
        if scopes.len() > MAX_SCOPES {
            return Err(OAuthCode::InvalidScope
                .reject(format!("scope may list at most {MAX_SCOPES} values")));
        }
        Ok(Self(scopes))
    }

    /// Parses what a request asks tokens for: the `resource` it names (RFC 8707),
    /// which `client` must have access to, or `client` itself when it names none,
    /// and the scopes of `scope`, which `client` must be allowed to request for
    /// it. Returns the grant's audience, the resource's identifier or the
    /// client's ID, with the scopes. An unknown resource, or one `client` has no
    /// access to, is `invalid_target`.
    fn requested(
        scope: &str,
        resource: Option<&str>,
        client: &StoredOidcClient,
    ) -> Result<(String, Self), OAuthError> {
        let scopes = Self::parse(scope)?;
        let audience = match resource {
            None => client.id.to_string(),
            Some(resource) => resource
                .parse::<ResourceIdentifier>()
                .map_err(|error| {
                    OAuthCode::InvalidTarget
                        .reject_with(format!("resource is invalid: {error}"), error)
                })?
                .to_string(),
        };
        let allowed = client.scopes_for(&audience).ok_or_else(|| {
            OAuthCode::InvalidTarget.reject("this client has no access to the resource")
        })?;
        if !scopes.0.iter().all(|scope| allowed.contains(&scope)) {
            return Err(OAuthCode::InvalidScope
                .reject("scope includes values this client may not request for this audience"));
        }
        Ok((audience, scopes))
    }

    /// Refuses a token request whose `resource`, if it names one, is not the
    /// `audience` its grant was issued for (RFC 8707 §2.2): a grant has one
    /// audience, so a token request may repeat it, never change it.
    fn same_target(resource: Option<&str>, audience: &str) -> Result<(), OAuthError> {
        match resource {
            Some(resource) if resource != audience => Err(OAuthCode::InvalidTarget
                .reject("resource must be the one this grant was issued for, or left out")),
            Some(_) | None => Ok(()),
        }
    }

    /// Rebuilds a scope set read from the database.
    ///
    /// # Errors
    /// [`InvalidScope`](oauth::InvalidScope) if a stored scope is corrupt.
    fn from_stored(scopes: &[String]) -> Result<Self, oauth::InvalidScope> {
        oauth::Scopes::try_from_iter(scopes.iter().cloned()).map(Self)
    }

    /// Wraps the scopes of a token auth signed, which were limited when it was issued.
    const fn from_wire(scopes: oauth::Scopes) -> Self {
        Self(scopes)
    }

    /// Keeps only the claims these scopes release: profile claims with `profile`, and
    /// email claims with `email`.
    fn release(&self, mut claims: ProfileClaims) -> ProfileClaims {
        let mut released = ProfileClaims::default();
        for scope in Scope::ALL {
            if !self.contains(scope) {
                continue;
            }
            match scope {
                Scope::Profile => {
                    released.preferred_username = claims.preferred_username.take();
                    released.name = claims.name.take();
                    released.picture = claims.picture.take();
                    released.profile_version = claims.profile_version.take();
                }
                Scope::Email => {
                    released.email = claims.email.take();
                    released.email_verified = claims.email_verified.take();
                }
                Scope::OpenId | Scope::OfflineAccess => {}
            }
        }
        released
    }

    /// The scopes `requested` asks for out of these, or all of them when it is
    /// `None`. One that isn't among these is `invalid_scope`, described by `refusal`.
    fn narrowed(self, requested: Option<&str>, refusal: &'static str) -> Result<Self, OAuthError> {
        let Some(requested) = requested else {
            return Ok(self);
        };
        let scopes = Self::parse(requested)?;
        if !scopes.0.is_subset(&self.0) {
            return Err(OAuthCode::InvalidScope.reject(refusal));
        }
        Ok(scopes)
    }

    /// Whether the set contains a standard scope.
    fn contains(&self, scope: Scope) -> bool {
        self.0.contains(scope.as_str())
    }

    /// Converts to the list stored in the database.
    fn into_stored(self) -> Vec<String> {
        self.0.into_iter().collect()
    }

    /// The shared wire type, as sent in responses and the access token's `scope` claim.
    fn wire(&self) -> &oauth::Scopes {
        &self.0
    }
}

/// Claims listed in the metadata, in their published order.
const SUPPORTED_CLAIMS: [Claim; 12] = [
    Claim::Subject,
    Claim::Name,
    Claim::Username,
    Claim::Picture,
    Claim::Email,
    Claim::EmailVerified,
    Claim::ProfileVersion,
    Claim::AuthTime,
    Claim::Methods,
    Claim::AuthenticationClass,
    Claim::Session,
    Claim::Actor,
];

/// A public JSON document, such as the metadata, serialized once at startup, or
/// JWKS, serialized from the current key set. Responses let any cache keep them
/// for an hour.
#[derive(Clone)]
pub(crate) struct PublicDocument(Bytes);

impl PublicDocument {
    /// How long caches may reuse the document, in seconds. Signing key rotation
    /// publishes keys for longer than this before and after they sign.
    pub(crate) const MAX_AGE_SECONDS: i64 = 3600;
    /// The caching [`Self::MAX_AGE_SECONDS`] allows.
    pub(crate) const CACHE: CacheClass = CacheClass::Public {
        max_age: std::time::Duration::from_secs(Self::MAX_AGE_SECONDS.unsigned_abs()),
    };

    /// Serializes `value`.
    fn new(value: &impl Serialize) -> Result<Self, serde_json::Error> {
        Ok(Self(serde_json::to_vec(value)?.into()))
    }
}

impl IntoResponse for PublicDocument {
    /// Sends the stored bytes as cacheable JSON.
    fn into_response(self) -> Response {
        Cached(
            Self::CACHE,
            ([(header::CONTENT_TYPE, "application/json")], self.0),
        )
        .into_response()
    }
}

/// Where an authorization response goes: a verified client redirect URI, the request's
/// `state` and this issuer. Every success and error redirect to the client is built
/// here, so none can miss `state` or the RFC 9207 `iss`. Only this module builds one.
pub(crate) struct ClientRedirect<'a> {
    /// Redirect URI, already matched against the client's registration.
    uri: &'a Url,
    /// Client value returned unchanged, if the request had one.
    state: Option<&'a str>,
    /// Issuer identifier, exactly as in discovery.
    issuer: &'a str,
}

impl ClientRedirect<'_> {
    /// The redirect URI with `parameters`, any `state` and `iss` appended.
    fn url(&self, parameters: &[(&str, &str)]) -> Url {
        let mut url = self.uri.clone();
        let mut query = url.query_pairs_mut();
        query.extend_pairs(parameters);
        if let Some(state) = self.state {
            query.append_pair("state", state);
        }
        query.append_pair("iss", self.issuer);
        drop(query);
        url
    }
}

#[cfg(test)]
mod tests;

/// Lets the shared browser-session extractors reach the database.
impl axum::extract::FromRef<OidcApplication> for Database {
    /// Clones the application's database handle.
    fn from_ref(application: &OidcApplication) -> Self {
        application.database.clone()
    }
}

impl OidcApplication {
    /// Builds the provider from its validated configuration and the shared
    /// signing keys, serializing its metadata once.
    pub(crate) fn new(
        database: Database,
        config: &OidcConfig,
        keys: SigningKeys,
    ) -> Result<Self, OidcConfigError> {
        Ok(Self {
            database,
            issuer: config.origin.serialized(),
            origin: config.origin.clone(),
            digest_keys: config.digest_keys.clone(),
            keys,
            metadata: PublicDocument::new(&Self::metadata(config)?)?,
            open_registration: config.open_registration,
        })
    }

    /// The server metadata. Supported value lists are the `ALL` of the enums the
    /// endpoints parse into, so nothing is advertised that is not handled.
    fn metadata(config: &OidcConfig) -> Result<ServerMetadata, OidcConfigError> {
        let origin = &config.origin;
        Ok(ServerMetadata {
            issuer: origin.serialized(),
            authorization_endpoint: origin.url(routes::oidc::AUTHORIZE),
            token_endpoint: origin.url(routes::oidc::TOKEN),
            revocation_endpoint: origin.url(routes::oidc::REVOKE),
            introspection_endpoint: Some(origin.url(routes::oidc::INTROSPECT)),
            userinfo_endpoint: origin.url(routes::oidc::USERINFO),
            pushed_authorization_request_endpoint: Some(origin.url(routes::oidc::PAR)),
            device_authorization_endpoint: Some(origin.url(routes::oidc::DEVICE_AUTHORIZATION)),
            registration_endpoint: Some(origin.url(routes::oidc::REGISTER)),
            require_pushed_authorization_requests: false,
            end_session_endpoint: origin.url(routes::oidc::LOGOUT),
            jwks_uri: origin.url(routes::oidc::JWKS),
            service_documentation: SERVICE_DOCUMENTATION
                .parse()
                .map_err(OidcConfigError::Documentation)?,
            op_policy_uri: Some(config.policies.privacy.clone()),
            op_tos_uri: Some(config.policies.terms.clone()),
            scopes_supported: Scope::ALL.into(),
            response_types_supported: ResponseType::ALL.into(),
            response_modes_supported: ResponseMode::ALL.into(),
            grant_types_supported: GrantType::ALL.into(),
            token_endpoint_auth_methods_supported: ClientAuthMethod::ALL.into(),
            revocation_endpoint_auth_methods_supported: ClientAuthMethod::ALL.into(),
            code_challenge_methods_supported: CodeChallengeMethod::ALL.into(),
            subject_types_supported: SubjectType::ALL.into(),
            id_token_signing_alg_values_supported: Algorithm::ALL.into(),
            claims_supported: SUPPORTED_CLAIMS.into(),
            acr_values_supported: Acr::ALL.into(),
            claims_parameter_supported: false,
            request_parameter_supported: false,
            request_uri_parameter_supported: false,
            authorization_response_iss_parameter_supported: true,
            backchannel_logout_supported: true,
            backchannel_logout_session_supported: true,
        })
    }

    /// Every discovery, OAuth and OIDC route, with `self` as their state.
    pub(crate) fn routes(self) -> Router {
        Router::new()
            .route(routes::oidc::DISCOVERY, get(Self::discovery))
            .route(routes::oidc::OAUTH_METADATA, get(Self::discovery))
            .route(routes::oidc::JWKS, get(Self::jwks))
            .route(
                routes::oidc::AUTHORIZE,
                get(Self::authorize).post(Self::authorize),
            )
            .route(routes::oidc::PAR, post(Self::push_authorization))
            .route(routes::oidc::AUTHORIZE_RESUME, get(Self::resume))
            .route(
                routes::oidc::DEVICE_AUTHORIZATION,
                post(Self::authorize_device),
            )
            .route(routes::oidc::TOKEN, post(Self::token))
            .route(routes::oidc::INTROSPECT, post(Self::introspect))
            .route(routes::oidc::REVOKE, post(Self::revoke))
            .route(routes::oidc::REGISTER, post(Self::register))
            .route(
                routes::oidc::REGISTRATION,
                get(Self::read_registration)
                    .put(Self::update_registration)
                    .delete(Self::delete_registration),
            )
            .route(
                routes::oidc::USERINFO,
                get(Self::userinfo).post(Self::userinfo),
            )
            .with_state(self)
    }

    /// Serves the server metadata, identical at both well-known paths.
    fn discovery(State(app): State<Self>) -> std::future::Ready<PublicDocument> {
        std::future::ready(app.metadata)
    }

    /// Serves the published signing keys: the active key, the `next` one and
    /// those still retiring.
    fn jwks(State(app): State<Self>) -> std::future::Ready<Result<PublicDocument, OAuthError>> {
        std::future::ready(app.keys.current().map_err(Into::into).and_then(|keys| {
            PublicDocument::new(keys.jwks()).map_err(|error| CryptoError::Json(error).into())
        }))
    }

    /// Requires `client` to be registered for `grant`, the grant its request
    /// uses or starts (`unauthorized_client`, RFC 6749 §5.2).
    fn registered_for(client: &StoredOidcClient, grant: GrantType) -> Result<(), OAuthError> {
        if client.grant_types.contains(&grant) {
            return Ok(());
        }
        Err(OAuthCode::UnauthorizedClient.reject(format!(
            "this client is not registered for the {grant} grant"
        )))
    }

    /// Authenticates the client at the token, revocation, pushed authorization
    /// and device authorization endpoints: public clients by ID alone, confidential clients with HTTP Basic.
    /// A `client_id` form field, when sent, must name the same client. A client
    /// that sent an `Authorization` header is refused with a Basic challenge, at
    /// 401; one that sent none, at 400 (RFC 6749 §5.2).
    async fn authenticate_client(
        &self,
        headers: &HeaderMap,
        supplied_id: Option<&str>,
    ) -> Result<StoredOidcClient, OAuthError> {
        let authorization = headers.get(header::AUTHORIZATION);
        self.authenticate(authorization, supplied_id)
            .await
            .map_err(|error| match authorization {
                Some(_) => error.challenged(Challenge::Basic),
                None => error,
            })
    }

    /// [`Self::authenticate_client`], unchallenged, with the request's
    /// `Authorization` header.
    async fn authenticate(
        &self,
        authorization: Option<&HeaderValue>,
        supplied_id: Option<&str>,
    ) -> Result<StoredOidcClient, OAuthError> {
        let basic = authorization.map(Self::basic_credentials).transpose()?;
        let id = basic
            .as_ref()
            .map(|(id, _)| id.as_str())
            .or(supplied_id)
            .ok_or_else(|| {
                OAuthCode::InvalidClient.reject("send client_id, or HTTP Basic client credentials")
            })?;
        if supplied_id.is_some_and(|supplied| supplied != id) {
            return Err(OAuthCode::InvalidClient
                .reject("client_id does not match the HTTP Basic client credentials"));
        }
        let client = self.enabled_client(id, OAuthCode::InvalidClient).await?;
        let method = match basic {
            Some(_) => ClientAuthMethod::ClientSecretBasic,
            None => ClientAuthMethod::None,
        };
        match method {
            ClientAuthMethod::None if client.kind == ClientKind::Confidential => {
                Err(OAuthCode::InvalidClient
                    .reject("this client must authenticate with HTTP Basic credentials"))
            }
            ClientAuthMethod::None => Ok(client),
            ClientAuthMethod::ClientSecretBasic => {
                let (ClientKind::Confidential, Some((_, secret))) = (client.kind, &basic) else {
                    return Err(OAuthCode::InvalidClient
                        .reject("this public client must not send HTTP Basic credentials"));
                };
                let presented = ClientSecret::digest_presented(secret);
                let matched = self
                    .database
                    .oidc()
                    .active_secret_digests(client.id.as_str())
                    .await?
                    .iter()
                    .fold(false, |matched, digest| {
                        Digest::constant_time_eq(digest, presented.as_bytes()) | matched
                    });
                if matched {
                    Ok(client)
                } else {
                    Err(OAuthCode::InvalidClient
                        .reject("the client secret is incorrect or expired"))
                }
            }
        }
    }

    /// The registered, enabled client `id`, or a rejection with `code` saying it
    /// is none. Client IDs are public, so naming an unknown one reveals nothing
    /// secret.
    async fn enabled_client(
        &self,
        id: &str,
        code: OAuthCode,
    ) -> Result<StoredOidcClient, OAuthError> {
        self.database
            .oidc()
            .find_client(id)
            .await?
            .filter(|client| client.enabled)
            .ok_or_else(|| code.reject("client_id is not a registered, enabled client"))
    }

    /// The bearer token `headers` carry, `what` the endpoint expects (RFC 6750
    /// §2.1). A missing token is challenged without an error code, and a
    /// malformed `Authorization` header with `invalid_request` (RFC 6750 §3.1).
    fn bearer<'h>(headers: &'h HeaderMap, what: &str) -> Result<&'h str, OAuthError> {
        let bearer = || format!("send {what} as {} credentials", AuthScheme::Bearer);
        let values = headers.get_all(header::AUTHORIZATION);
        match BearerCredentials::read(values.iter().map(HeaderValue::as_bytes)) {
            BearerCredentials::Token(token) => Ok(token),
            BearerCredentials::Missing => Err(OAuthCode::InvalidToken
                .reject(bearer())
                .challenged(Challenge::Bearer(BearerChallenge::default()))),
            BearerCredentials::Malformed => Err(OAuthCode::InvalidRequest
                .reject(format!(
                    "the Authorization header is malformed: {}",
                    bearer()
                ))
                .challenged(Challenge::Bearer(BearerChallenge::error(
                    BearerError::InvalidRequest,
                )))),
        }
    }

    /// Decodes HTTP Basic client credentials into an ID and secret.
    fn basic_credentials(value: &HeaderValue) -> Result<(String, String), OAuthError> {
        let value = value.to_str().map_err(|error| {
            OAuthCode::InvalidClient
                .reject_with("the Authorization header is not valid text", error)
        })?;
        let encoded = AuthScheme::Basic.credentials(value).ok_or_else(|| {
            OAuthCode::InvalidClient.reject(format!(
                "the Authorization header must hold {} credentials",
                AuthScheme::Basic
            ))
        })?;
        if encoded.len() > MAX_BASIC_CREDENTIAL_BYTES {
            return Err(OAuthCode::InvalidClient.reject(format!(
                "{} credentials must be at most {MAX_BASIC_CREDENTIAL_BYTES} bytes",
                AuthScheme::Basic
            )));
        }
        let bytes = PresentedSecret(encoded).base64(|| {
            OAuthCode::InvalidClient.reject(format!(
                "{} credentials are not valid base64",
                AuthScheme::Basic
            ))
        })?;
        let decoded = String::from_utf8(bytes).map_err(|error| {
            OAuthCode::InvalidClient.reject_with(
                format!("{} credentials are not UTF-8", AuthScheme::Basic),
                error.utf8_error(),
            )
        })?;
        let (id, secret) = decoded.split_once(':').ok_or_else(|| {
            OAuthCode::InvalidClient.reject(format!(
                "{} credentials must be client_id:client_secret",
                AuthScheme::Basic
            ))
        })?;
        let decode = |value: &str| {
            url::form_urlencoded::parse(format!("v={value}").as_bytes())
                .next()
                .map_or_default(|(_, value)| value.into_owned())
        };
        Ok((decode(id), decode(secret)))
    }

    /// Auth's page at `page`, with `query`, where an OAuth flow sends the browser.
    fn page(&self, page: &str, query: &impl Query) -> Result<Url, OAuthError> {
        Ok(Url::parse(&format!("{}{}", self.issuer, query.on(page)?))?)
    }

    /// Responses to an authorization request with `state`, sent to its verified `uri`.
    fn client_redirect<'a>(&'a self, uri: &'a Url, state: Option<&'a str>) -> ClientRedirect<'a> {
        ClientRedirect {
            uri,
            state,
            issuer: &self.issuer,
        }
    }

    /// HMAC of a new opaque token's secret, the only form in which it is
    /// stored, and the fingerprint of the key that made it.
    fn token_digest(&self, token: &OpaqueToken) -> (Vec<u8>, String) {
        let (digest, key) = self.digest_keys.issue(&token.secret);
        (digest.as_bytes().to_vec(), key.to_owned())
    }

    /// Every form in which a presented opaque token's secret may be stored: one
    /// digest per accepted digest key.
    fn accepted_digests(&self, token: &OpaqueToken) -> Vec<Vec<u8>> {
        self.digest_keys.accepted(&token.secret)
    }
}
