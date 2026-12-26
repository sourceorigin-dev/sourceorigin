//! Pushed authorization requests (RFC 9126): storing one an authenticated client
//! pushes, and claiming it from its `request_uri`.

use super::{AuthorizationParameters, AuthorizationStep, RecoveryQuestion};
use crate::{
    oidc::{
        AUTHORIZATION_REQUEST_MINUTES, OAuthCode, OAuthError, OidcApplication, OpaqueToken,
        PUSHED_REQUEST_SECONDS, Reject, TokenPrefix,
        form::{ClientForm, ClientRequest},
    },
    security::{RequestContext, Session},
};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode},
};
use chrono::{Duration, Utc};
use sourceorigin_common::{admin::AuthorizationStepKind, protocol::oauth::PushedAuthorization};
use sourceorigin_database::{OidcRepository, StoredAuthorizationRequest};
use url::Url;

/// Rejection of a `request_uri` that cannot be claimed.
const UNKNOWN_REQUEST_URI: &str =
    "request_uri is unknown, expired, already used or issued to another client";
/// Prefix of a pushed request's `request_uri` (RFC 9126 §2.2), followed by the
/// pushed request's [`OpaqueToken`].
const REQUEST_URI_PREFIX: &str = "urn:ietf:params:oauth:request_uri:";

impl ClientRequest for AuthorizationParameters {
    const NAME: &'static str = "pushed authorization request";

    /// The form's `client_id`. A missing one is refused with `invalid_request`, even
    /// beside HTTP Basic credentials (RFC 6749 §4.1.1).
    fn client_id(&self) -> Result<Option<&str>, OAuthError> {
        match self.client_id.as_deref() {
            Some(client_id) => Ok(Some(client_id)),
            None => Err(OAuthCode::InvalidRequest.reject("client_id is required")),
        }
    }
}

impl OidcApplication {
    /// Stores a request pushed by an authenticated client (RFC 9126 §2), validated
    /// as at the authorization endpoint, and returns the `request_uri` the browser
    /// brings there. Every error is JSON: nothing goes through the browser.
    pub(in crate::oidc) async fn push_authorization(
        State(app): State<Self>,
        ClientForm { form: q, client }: ClientForm<AuthorizationParameters>,
    ) -> Result<(StatusCode, Json<PushedAuthorization>), OAuthError> {
        if q.request_uri.is_some() {
            return Err(OAuthCode::InvalidRequest.reject("request_uri cannot be pushed"));
        }
        q.redirect_uri(&client)?;
        let token = q.validate(&app, &client, true)?.store(&app).await?;
        Ok((
            StatusCode::CREATED,
            Json(PushedAuthorization {
                request_uri: format!("{REQUEST_URI_PREFIX}{token}"),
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
        let token = request_uri
            .strip_prefix(REQUEST_URI_PREFIX)
            .ok_or_else(|| {
                OAuthCode::InvalidRequestUri
                    .reject("request_uri must come from the pushed authorization endpoint")
            })?;
        let pushed =
            OpaqueToken::parse(TokenPrefix::AuthorizationRequest, token).map_err(|error| {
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
