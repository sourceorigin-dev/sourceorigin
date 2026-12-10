//! Pushed authorization requests (RFC 9126): storing one an authenticated client
//! pushes, and claiming it from its `request_uri`.

use super::{AuthorizationParameters, AuthorizationStep, RecoveryQuestion};
use crate::{
    oidc::{
        AUTHORIZATION_REQUEST_MINUTES, OAuthCode, OAuthError, OidcApplication, OpaqueToken,
        PUSHED_REQUEST_SECONDS, Reject, TokenPrefix,
    },
    security::{RequestContext, Session},
};
use axum::{
    Form, Json,
    extract::{State, rejection::FormRejection},
    http::{HeaderMap, StatusCode},
};
use chrono::{Duration, Utc};
use sourceorigin_common::{admin::AuthorizationStepKind, protocol::oauth::PushedAuthorization};
use sourceorigin_repository::{OidcRepository, StoredAuthorizationRequest};
use std::{fmt, str::FromStr};
use url::Url;

/// Rejection of a `request_uri` that cannot be claimed.
const UNKNOWN_REQUEST_URI: &str =
    "request_uri is unknown, expired, already used or issued to another client";
/// A pushed request's `request_uri` (RFC 9126 §2.2): a URN holding the pushed
/// request's [`OpaqueToken`].
struct RequestUri(String);

impl RequestUri {
    /// The URN prefix before the token.
    const PREFIX: &'static str = "urn:ietf:params:oauth:request_uri:";
}

impl fmt::Display for RequestUri {
    /// The URN, with the token after its prefix.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}{}", Self::PREFIX, self.0)
    }
}

impl FromStr for RequestUri {
    type Err = NotPushed;

    /// Reads the token out of a URN that has the pushed requests' prefix.
    fn from_str(uri: &str) -> Result<Self, NotPushed> {
        uri.strip_prefix(Self::PREFIX)
            .map(|token| Self(token.to_owned()))
            .ok_or(NotPushed)
    }
}

/// The `request_uri` does not come from the pushed authorization endpoint.
#[derive(Debug)]
struct NotPushed;

impl OidcApplication {
    /// Stores a request pushed by an authenticated client (RFC 9126 §2), validated
    /// as at the authorization endpoint, and returns the `request_uri` the browser
    /// brings there. Every error is JSON: nothing goes through the browser.
    pub(in crate::oidc) async fn push_authorization(
        State(app): State<Self>,
        headers: HeaderMap,
        form: Result<Form<AuthorizationParameters>, FormRejection>,
    ) -> Result<(StatusCode, Json<PushedAuthorization>), OAuthError> {
        let Form(q) =
            form.map_err(|error| OAuthError::malformed("pushed authorization request", error))?;
        let Some(client_id) = q.client_id.as_deref() else {
            return Err(OAuthCode::InvalidRequest.reject("client_id is required"));
        };
        let client = app.authenticate_client(&headers, Some(client_id)).await?;
        if q.request_uri.is_some() {
            return Err(OAuthCode::InvalidRequest.reject("request_uri cannot be pushed"));
        }
        q.redirect_uri(&client)?;
        let token = q.validate(&app, &client, true)?.store(&app).await?;
        Ok((
            StatusCode::CREATED,
            Json(PushedAuthorization {
                request_uri: RequestUri(token.clone()).to_string(),
                expires_in: Some(PUSHED_REQUEST_SECONDS),
            }),
        ))
    }

    /// Continues a pushed request from its `request_uri` (RFC 9126 §4). The
    /// request's other parameters are ignored, so none can override a pushed one.
    /// From then on, the browser carries a fresh transaction, as for a request it
    /// sent itself.
    pub(super) async fn claim_pushed(
        &self,
        context: RequestContext,
        headers: &HeaderMap,
        client_id: &str,
        request_uri: &str,
    ) -> Result<Url, OAuthError> {
        let (opaque, request) = self
            .claim(self.database.oidc(), client_id, request_uri)
            .await?;
        let user = Session::resolve(&self.database, context, headers)
            .await?
            .map(|session| session.user_id);
        let silent = request.interaction.is_silent();
        let consent = AuthorizationStep::consent(&self.database, &context, user, silent).await;
        AuthorizationStep::count(
            consent,
            &request.client_id,
            AuthorizationStepKind::Requested,
        );
        self.continue_authorization(
            context,
            headers,
            opaque.encoded(),
            RecoveryQuestion::Unanswered,
        )
        .await
    }

    /// Claims the pushed request `request_uri` through `oidc`. Only `client_id` can
    /// claim it, and only once. Returns the request and the transaction token that
    /// now continues it.
    pub(in crate::oidc) async fn claim(
        &self,
        mut oidc: OidcRepository<'_>,
        client_id: &str,
        request_uri: &str,
    ) -> Result<(OpaqueToken, StoredAuthorizationRequest), OAuthError> {
        let unknown = || OAuthCode::InvalidRequestUri.reject(UNKNOWN_REQUEST_URI);
        let RequestUri(token) = request_uri.parse().map_err(|NotPushed| {
            OAuthCode::InvalidRequestUri
                .reject("request_uri must come from the pushed authorization endpoint")
        })?;
        let pushed =
            OpaqueToken::parse(TokenPrefix::AuthorizationRequest, &token).map_err(|error| {
                OAuthCode::InvalidRequestUri.reject_with(UNKNOWN_REQUEST_URI, error)
            })?;
        let opaque = pushed.renewed()?;
        let (new_digest, new_digest_key) = self.token_digest(&opaque);
        let request = oidc
            .claim_pushed_authorization_request(
                pushed.id,
                &self.accepted_digests(&pushed),
                client_id,
                &new_digest,
                &new_digest_key,
                Utc::now() + Duration::minutes(AUTHORIZATION_REQUEST_MINUTES),
            )
            .await?
            .ok_or_else(unknown)?;
        Ok((opaque, request))
    }
}
