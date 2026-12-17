//! Dynamic client registration (RFC 7591) and its management (RFC 7592). A
//! client registers itself with JSON metadata, which becomes the same
//! [`ClientSettings`] the developer console validates, so a self-registered
//! client keeps the rules an account's do: auth chooses its ID, it is never
//! trusted, its scopes are auth's standard ones and its name carries no reserved
//! brand. Its registration access token then reads, replaces and deletes it, and
//! every answer carries a new one, which replaces the one before.
//!
//! A client registers itself only in open mode
//! ([`OidcConfig::open_registration`](crate::config::OidcConfig::open_registration)),
//! under [`RegistrationPolicy::Open`]: no initial access token is accepted.

use super::{Challenge, OAuthCode, OAuthError, OidcApplication, Reject};
use crate::{
    ClientRegistry, ClientRegistryError,
    clients::{ClientSettings, InvalidSetting},
    routes,
    security::RequestContext,
};
use axum::{
    Json,
    extract::{Path, State, rejection::JsonRejection},
    http::{HeaderMap, StatusCode},
};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    ClientId,
    clients::{ClientField, ClientKind, ClientOwner, RegistrationPolicy},
    protocol::{
        challenge::{BearerChallenge, BearerError},
        oauth::{ClientAuthMethod, GrantType, ResponseType, Scope},
    },
};
use sourceorigin_crypto::{ClientSecret, Digest, RegistrationAccessToken, Secret};
use sourceorigin_database::{DatabaseError, DatabaseTransaction, StoredOidcClient};
use url::Url;

/// The client metadata a registration or an update sends (RFC 7591 §2) that
/// auth reads. Other metadata, `software_statement` among it (RFC 7591
/// §3.1.1), is ignored.
#[derive(Debug, Deserialize)]
pub(crate) struct RegistrationRequest {
    /// The client's ID, which an update must repeat (RFC 7592 §2.2).
    client_id: Option<String>,
    /// Authorization callbacks, matched exactly.
    #[serde(default)]
    redirect_uris: Vec<String>,
    /// `none` for a public client, or `client_secret_basic`, the default, for a
    /// confidential one.
    token_endpoint_auth_method: Option<ClientAuthMethod>,
    /// The grants it uses: the authorization code's by default.
    grant_types: Option<Vec<GrantType>>,
    /// `["code"]` with the authorization code grant, `[]` without it; what the
    /// grants imply when absent.
    response_types: Option<Vec<ResponseType>>,
    /// The name consent screens show: its client ID by default.
    client_name: Option<String>,
    /// Space-separated scopes it may request: its kind's defaults by default.
    scope: Option<String>,
    /// Pages the browser may return to after logout.
    #[serde(default)]
    post_logout_redirect_uris: Vec<String>,
    /// Where auth posts its logout tokens.
    backchannel_logout_uri: Option<String>,
    /// Whether it must push its authorization requests (RFC 9126 §6).
    #[serde(default)]
    require_pushed_authorization_requests: bool,
}

/// A client's configuration as the registration endpoint and its management
/// answer it (RFC 7591 §3.2.1, RFC 7592 §3), with a new registration access
/// token.
#[derive(Debug, Serialize)]
pub(crate) struct RegisteredClient {
    /// Its ID.
    client_id: ClientId,
    /// When it was registered, in seconds since the epoch.
    client_id_issued_at: i64,
    /// A confidential client's secret, only when it registers: auth keeps its
    /// digest alone.
    #[serde(skip_serializing_if = "Option::is_none")]
    client_secret: Option<String>,
    /// `0`, meaning the secret never expires, alongside `client_secret`.
    #[serde(skip_serializing_if = "Option::is_none")]
    client_secret_expires_at: Option<u8>,
    /// What manages the registration from now on, until the next answer.
    registration_access_token: String,
    /// Where it is managed.
    registration_client_uri: Url,
    /// The name consent screens show.
    client_name: String,
    /// Authorization callbacks.
    redirect_uris: Vec<String>,
    /// Pages the browser may return to after logout.
    post_logout_redirect_uris: Vec<String>,
    /// How it authenticates at the token endpoint.
    token_endpoint_auth_method: ClientAuthMethod,
    /// The grants it uses.
    grant_types: Vec<GrantType>,
    /// `code` with the authorization code grant, else none.
    response_types: Vec<ResponseType>,
    /// The scopes it may request, space-separated.
    scope: String,
    /// Where logout tokens are posted.
    #[serde(skip_serializing_if = "Option::is_none")]
    backchannel_logout_uri: Option<String>,
    /// Whether it must push its authorization requests.
    require_pushed_authorization_requests: bool,
}

impl RegistrationRequest {
    /// The settings of client `id` this request asks for, and its kind (RFC 7591
    /// §2.1).
    ///
    /// # Errors
    /// Fails with `invalid_client_metadata` if `response_types` isn't `["code"]`
    /// with the authorization code grant and empty without it, or `scope` names a
    /// scope auth doesn't define.
    fn settings(self, id: &ClientId) -> Result<(ClientKind, ClientSettings), OAuthError> {
        let kind = match self.token_endpoint_auth_method {
            Some(ClientAuthMethod::None) => ClientKind::Public,
            Some(ClientAuthMethod::ClientSecretBasic) | None => ClientKind::Confidential,
        };
        let grant_types = self
            .grant_types
            .unwrap_or_else(|| vec![GrantType::AuthorizationCode]);
        let codes = grant_types.contains(&GrantType::AuthorizationCode);
        if self
            .response_types
            .is_some_and(|types| types.is_empty() == codes)
        {
            return Err(OAuthCode::InvalidClientMetadata.reject(
                "response_types must be [\"code\"] with the authorization_code grant, and empty \
                 without it",
            ));
        }
        let allowed_scopes = match self.scope {
            None => kind.default_scopes().to_vec(),
            Some(scope) => scope
                .split_whitespace()
                .map(str::parse)
                .collect::<Result<_, _>>()
                .map_err(|error| {
                    OAuthCode::InvalidClientMetadata.reject_with(
                        format!(
                            "scope may list only {}",
                            Scope::ALL.map(Scope::as_str).join(", ")
                        ),
                        error,
                    )
                })?,
        };
        let settings = ClientSettings {
            display_name: self.client_name.unwrap_or_else(|| id.to_string()),
            redirect_uris: self.redirect_uris,
            post_logout_uris: self.post_logout_redirect_uris,
            allowed_scopes,
            grant_types,
            require_pushed_authorization_requests: self.require_pushed_authorization_requests,
            backchannel_logout_uri: self.backchannel_logout_uri,
        };
        Ok((kind, settings))
    }

    /// Reads a request's JSON body, refusing what is not client metadata as
    /// `invalid_client_metadata`.
    fn read(body: Result<Json<Self>, JsonRejection>) -> Result<Self, OAuthError> {
        body.map(|Json(request)| request).map_err(|error| {
            OAuthCode::InvalidClientMetadata
                .reject_with(format!("the client metadata is invalid: {error}"), error)
        })
    }
}

impl RegisteredClient {
    /// `client`'s configuration, managed with `token` at `uri` from now on, with
    /// a confidential client's first `secret`.
    fn new(
        client: StoredOidcClient,
        token: &RegistrationAccessToken,
        uri: Url,
        secret: Option<&ClientSecret>,
    ) -> Self {
        let codes = client.grant_types.contains(&GrantType::AuthorizationCode);
        Self {
            client_id_issued_at: client.created_at.timestamp(),
            client_secret: secret.map(|secret| secret.expose().to_owned()),
            client_secret_expires_at: secret.map(|_| 0),
            registration_access_token: token.expose().to_owned(),
            registration_client_uri: uri,
            client_name: client.display_name,
            redirect_uris: client.redirect_uris,
            post_logout_redirect_uris: client.post_logout_uris,
            token_endpoint_auth_method: client.kind.auth_method(),
            response_types: if codes {
                vec![ResponseType::Code]
            } else {
                vec![]
            },
            grant_types: client.grant_types,
            scope: client.allowed_scopes.join(" "),
            backchannel_logout_uri: client.backchannel_logout_uri,
            require_pushed_authorization_requests: client.require_pushed_authorization_requests,
            client_id: client.id,
        }
    }
}

impl From<InvalidSetting> for OAuthError {
    /// A redirect or post-logout URI is `invalid_redirect_uri`; any other setting
    /// `invalid_client_metadata`, under its RFC 7591 name.
    fn from(invalid: InvalidSetting) -> Self {
        let (code, field) = match invalid.field() {
            ClientField::RedirectUris => (OAuthCode::InvalidRedirectUri, "redirect_uris"),
            ClientField::PostLogoutUris => {
                (OAuthCode::InvalidRedirectUri, "post_logout_redirect_uris")
            }
            ClientField::DisplayName => (OAuthCode::InvalidClientMetadata, "client_name"),
            ClientField::AllowedScopes => (OAuthCode::InvalidClientMetadata, "scope"),
            field => (OAuthCode::InvalidClientMetadata, field.as_str()),
        };
        code.reject(format!("{field}: {}", invalid.reason()))
    }
}

impl From<ClientRegistryError> for OAuthError {
    /// A broken limit of open registration is `invalid_client_metadata`, an
    /// unknown or deleted client `invalid_token` with a Bearer challenge, and any
    /// other failure `server_error`.
    fn from(error: ClientRegistryError) -> Self {
        match error {
            ClientRegistryError::Policy { limit, .. } => {
                OAuthCode::InvalidClientMetadata.reject(limit.to_string())
            }
            ClientRegistryError::Unknown(_) | ClientRegistryError::Deleted(_) => {
                OidcApplication::refused_token(error)
            }
            ClientRegistryError::Database(error) => error.into(),
            ClientRegistryError::Crypto(error) => error.into(),
            error => OAuthCode::ServerError.reject_with("the registration failed", error),
        }
    }
}

impl OidcApplication {
    /// Registers a public client under [`RegistrationPolicy::Open`] (RFC 7591 §3)
    /// and answers `201 Created` with its configuration and registration access
    /// token. Without open registration, every request is refused with a Bearer
    /// challenge.
    pub(super) async fn register(
        State(app): State<Self>,
        context: RequestContext,
        headers: HeaderMap,
        body: Result<Json<RegistrationRequest>, JsonRejection>,
    ) -> Result<(StatusCode, Json<RegisteredClient>), OAuthError> {
        if !app.open_registration {
            Self::bearer(&headers, "an initial access token")?;
            return Err(Self::refused_token("initial access tokens are not issued"));
        }
        let request = RegistrationRequest::read(body)?;
        let random = Secret::generate()?;
        let id = ClientId::generated(random.as_bytes());
        let (kind, settings) = request.settings(&id)?;
        let registration = settings.registration(id, kind, RegistrationPolicy::Open)?;
        let mut tx = app.database.begin().await?;
        let mut clients = ClientRegistry::new(&mut tx, context.client(&registration.id));
        let secret = (clients.create(ClientOwner::Registration, &registration, None)).await?;
        let token = clients.issue_registration_token(&registration.id).await?;
        let answer = app
            .answer(&mut tx, &registration.id, &token, secret.as_ref())
            .await?;
        tx.commit().await?;
        Ok((StatusCode::CREATED, Json(answer)))
    }

    /// Answers client `id`'s configuration (RFC 7592 §2.1).
    pub(super) async fn read_registration(
        State(app): State<Self>,
        context: RequestContext,
        headers: HeaderMap,
        Path(id): Path<String>,
    ) -> Result<Json<RegisteredClient>, OAuthError> {
        let (mut tx, id) = app.managing(&headers, &id).await?;
        let mut clients = ClientRegistry::new(&mut tx, context.client(&id));
        let token = clients.issue_registration_token(&id).await?;
        let answer = app.answer(&mut tx, &id, &token, None).await?;
        tx.commit().await?;
        Ok(Json(answer))
    }

    /// Replaces client `id`'s configuration with the request's (RFC 7592 §2.2):
    /// what it leaves out takes its default. Its kind never changes, and an
    /// openly registered client keeps its limits.
    pub(super) async fn update_registration(
        State(app): State<Self>,
        context: RequestContext,
        headers: HeaderMap,
        Path(id): Path<String>,
        body: Result<Json<RegistrationRequest>, JsonRejection>,
    ) -> Result<Json<RegisteredClient>, OAuthError> {
        let (mut tx, id) = app.managing(&headers, &id).await?;
        let mut request = RegistrationRequest::read(body)?;
        if request.client_id.take().as_deref() != Some(id.as_str()) {
            return Err(OAuthCode::InvalidRequest.reject("client_id must be the client's own"));
        }
        let (kind, settings) = request.settings(&id)?;
        let mut clients = ClientRegistry::new(&mut tx, context.client(&id));
        (clients.update(&id, |current| {
            if kind != current.kind {
                return Err(OAuthCode::InvalidClientMetadata
                    .reject("token_endpoint_auth_method cannot change; register a new client"));
            }
            Ok(settings.registration(id.clone(), kind, current.registration_policy)?)
        }))
        .await?;
        let token = clients.issue_registration_token(&id).await?;
        let answer = app.answer(&mut tx, &id, &token, None).await?;
        tx.commit().await?;
        Ok(Json(answer))
    }

    /// Deletes client `id` (RFC 7592 §2.3) as the developer console does: it stops
    /// working at once, and its ID is never registered again. Once the token is
    /// checked, it locks client deletions, then the accounts of the client's
    /// devices, then the client.
    pub(super) async fn delete_registration(
        State(app): State<Self>,
        context: RequestContext,
        headers: HeaderMap,
        Path(id): Path<String>,
    ) -> Result<StatusCode, OAuthError> {
        let (id, presented) = Self::presented(&headers, &id)?;
        Self::matches(
            app.database.oidc().registration_token(id.as_str()).await?,
            &presented,
        )?;
        let mut tx = app.database.begin().await?;
        tx.oidc().lock_client_deletions().await?;
        tx.sessions()
            .lock_device_accounts(std::slice::from_ref(&id))
            .await?;
        Self::verify(&mut tx, &id, &presented).await?;
        (ClientRegistry::new(&mut tx, context.client(&id)).delete(&id)).await?;
        tx.commit().await?;
        Ok(StatusCode::NO_CONTENT)
    }

    /// Opens a transaction in which client `id` is locked, once the request's
    /// registration access token is the one it has.
    async fn managing(
        &self,
        headers: &HeaderMap,
        id: &str,
    ) -> Result<(DatabaseTransaction<'_>, ClientId), OAuthError> {
        let (id, presented) = Self::presented(headers, id)?;
        let mut tx = self.database.begin().await?;
        Self::verify(&mut tx, &id, &presented).await?;
        Ok((tx, id))
    }

    /// The client `id` names, and the digest of the registration access token
    /// `headers` carry.
    fn presented(headers: &HeaderMap, id: &str) -> Result<(ClientId, Digest), OAuthError> {
        let presented = Self::bearer(headers, "the registration access token")?;
        let id = id.parse().map_err(Self::refused_token)?;
        Ok((id, RegistrationAccessToken::digest_presented(presented)))
    }

    /// Locks client `id` in `tx`, then checks that `presented` is its registration
    /// access token's digest.
    async fn verify(
        tx: &mut DatabaseTransaction<'_>,
        id: &ClientId,
        presented: &Digest,
    ) -> Result<(), OAuthError> {
        let stored = match tx.oidc().lock_client(id).await {
            Ok(()) => tx.oidc().registration_token(id.as_str()).await?,
            Err(DatabaseError::NotFound) => None,
            Err(error) => return Err(error.into()),
        };
        Self::matches(stored, presented)
    }

    /// Accepts `presented` if it is the `stored` digest. An unknown or deleted
    /// client, one that did not register itself and a wrong token are refused
    /// alike, with `invalid_token` (RFC 7592 §3).
    fn matches(stored: Option<Vec<u8>>, presented: &Digest) -> Result<(), OAuthError> {
        match stored {
            Some(stored) if Digest::constant_time_eq(&stored, presented.as_bytes()) => Ok(()),
            Some(_) | None => Err(Self::refused_token("the token does not manage this client")),
        }
    }

    /// Refuses a registration access token, or an initial access token, for
    /// `reason`, with a Bearer challenge (RFC 6750 §3.1).
    fn refused_token(reason: impl std::fmt::Display) -> OAuthError {
        OAuthCode::InvalidToken
            .reject(format!("the token is invalid: {reason}"))
            .challenged(Challenge::Bearer(BearerChallenge::error(
                BearerError::InvalidToken,
            )))
    }

    /// Client `id`'s configuration as `tx` changed it, managed with `token`, with a
    /// confidential client's first `secret`. Fails with `invalid_token` if the
    /// client was deleted.
    async fn answer(
        &self,
        tx: &mut DatabaseTransaction<'_>,
        id: &ClientId,
        token: &RegistrationAccessToken,
        secret: Option<&ClientSecret>,
    ) -> Result<RegisteredClient, OAuthError> {
        let client = tx
            .oidc()
            .find_client(id.as_str())
            .await?
            .ok_or_else(|| Self::refused_token("the client was deleted"))?;
        let uri = self.origin.url(&routes::oidc::registration(id));
        Ok(RegisteredClient::new(client, token, uri, secret))
    }
}
