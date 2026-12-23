//! The consent page's decision on a pending authorization, whether it may be
//! skipped, and the code an approved authorization issues.

use super::AuthorizationStep;
use super::UNKNOWN_TRANSACTION;
use crate::{
    oidc::{
        AUTHORIZATION_CODE_MINUTES, OAuthCode, OAuthError, OidcApplication, OpaqueToken, Reject,
        TokenPrefix, policy::ClientPolicy,
    },
    security::{RequestContext, Session, SessionError},
};
use axum::http::HeaderMap;
use chrono::{Duration, Utc};
use serde::Deserialize;
use sourceorigin_common::{
    Handle, UserId,
    admin::{AuthorizationStepKind, GrantedResource},
    clients::RegistrationPolicy,
    events::{DomainEvent, GrantEvent},
};
use sourceorigin_database::{
    DatabaseTransaction, InsertAuthorizationCode, SessionAuthentication,
    StoredAuthorizationRequest, StoredSession,
};
use url::Url;

/// The consent page's answer for a pending authorization, as its form posts it.
#[derive(Deserialize)]
pub(crate) struct AuthorizationDecision {
    /// Opaque pending authorization token.
    pub(super) transaction: String,
    /// Whether the user approved.
    pub(super) decision: ConsentDecision,
}

impl AuthorizationDecision {
    /// The pending authorization decided on.
    pub(crate) fn transaction(&self) -> &str {
        &self.transaction
    }
}

/// A pending authorization as the consent page shows it: who asks, and who would
/// answer.
pub(crate) struct ConsentRequest {
    /// The request.
    pub(crate) request: StoredAuthorizationRequest,
    /// Whether the app is subject to open registration limits.
    pub(crate) registration_policy: RegistrationPolicy,
    /// The handle of the account that registered the client, if any.
    pub(crate) registered_by: Option<Handle>,
    /// The handle of the account the browser is signed in to, which would approve.
    pub(crate) account: Handle,
    /// The API the request asks tokens for, if not the client itself, with the
    /// scopes of it asked for.
    pub(crate) resource: Option<GrantedResource>,
}

/// Consent choice posted by the consent page.
#[derive(Debug, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum ConsentDecision {
    /// Save consent and issue a one-use code.
    Approve,
    /// Return `access_denied` without saving consent.
    Deny,
    /// Any other value. Caught here so it is answered with `invalid_request` rather
    /// than the form extractor's 422.
    #[serde(other)]
    Unsupported,
}

impl OidcApplication {
    /// The pending authorization the consent page shows, once the browser's session
    /// meets its requirements, with who registered its client and who is signed in.
    pub(crate) async fn consent(
        &self,
        headers: &HeaderMap,
        transaction: &str,
    ) -> Result<ConsentRequest, OAuthError> {
        let session = Session::required(&self.database, headers).await?;
        let request = self.find_authorization_request(transaction).await?;
        Self::require_authorization_session(&request, &session)?;
        let client = ClientPolicy::read(&self.database, &request.client_id).await?;
        let registered_by = match client.client().owner_id {
            Some(owner) => Some(self.handle(owner).await?.ok_or_else(Self::unregistered)?),
            None => None,
        };
        let account = self
            .handle(session.user_id)
            .await?
            .ok_or(SessionError::Missing)?;
        let resource = self.granted(&request.audience, &request.scopes).await?;
        Ok(ConsentRequest {
            request,
            registration_policy: client.client().registration_policy,
            registered_by,
            account,
            resource,
        })
    }

    /// The resource `audience` names, with those of `scopes` it defines, as the
    /// consent page and the device page describe them, or `None` when the tokens
    /// are for the client itself.
    pub(in crate::oidc) async fn granted(
        &self,
        audience: &str,
        scopes: &[String],
    ) -> Result<Option<GrantedResource>, OAuthError> {
        Ok(self.database.resources().granted(audience, scopes).await?)
    }

    /// The current handle of account `user`, or `None` once it is purged.
    pub(in crate::oidc) async fn handle(&self, user: UserId) -> Result<Option<Handle>, OAuthError> {
        let user = self.database.users().find_by_id(user).await?;
        Ok(user.map(|user| user.handle))
    }

    /// Refuses a request whose client's owner is gone since it was found.
    pub(in crate::oidc) fn unregistered() -> OAuthError {
        OAuthCode::InvalidRequest.reject("the client is no longer registered")
    }

    /// Consumes the pending authorization of `context` and returns the client
    /// redirect: an error for a denial, or a new authorization code. Explicit
    /// decisions come from the consent page and save and record consent the user
    /// hadn't given yet; implicit ones must already be allowed by the client's
    /// registration, locked in the transaction. Whether to count the steps is
    /// read before the transaction, which would hold its locks while waiting.
    pub(crate) async fn decide(
        &self,
        context: RequestContext,
        headers: &HeaderMap,
        input: AuthorizationDecision,
        explicit: bool,
    ) -> Result<Url, OAuthError> {
        let session = Session::required(&self.database, headers).await?;
        let pending = self.find_authorization_request(&input.transaction).await?;
        let opaque = OpaqueToken::parse(TokenPrefix::AuthorizationRequest, &input.transaction)?;
        let digests = self.accepted_digests(&opaque);
        let silent = pending.interaction.is_silent();
        let user = Some(session.user_id);
        let consent = AuthorizationStep::consent(&self.database, &context, user, silent).await;
        let mut transaction = self.database.begin().await?;
        let step = match input.decision {
            ConsentDecision::Approve => AuthorizationStepKind::Authorized,
            ConsentDecision::Deny | ConsentDecision::Unsupported => AuthorizationStepKind::Denied,
        };
        let client = pending.client_id.clone();
        transaction.after_commit(move || AuthorizationStep::count(consent, &client, step));
        if input.decision == ConsentDecision::Approve {
            Session::lock(&mut transaction, &session).await?;
        }
        let policy = ClientPolicy::share(&mut transaction, &pending.client_id).await?;
        let request = transaction
            .oidc()
            .consume_authorization_request(opaque.id, &digests)
            .await
            .map_err(|error| {
                OAuthError::database(error, OAuthCode::InvalidRequest, UNKNOWN_TRANSACTION)
            })?;
        policy
            .allows(&request)
            .map_err(|refusal| refusal.reject(OAuthCode::InvalidRequest))?;
        if !explicit
            && !policy
                .skips_consent(transaction.oidc(), session.user_id, &request)
                .await?
        {
            return Err(
                OAuthCode::InvalidRequest.reject("this authorization needs the user's consent")
            );
        }
        Self::require_authorization_session(&request, &session)?;
        let redirect = Url::parse(&request.redirect_uri)?;
        let client_redirect = self.client_redirect(&redirect, request.client_state.as_deref());
        let redirect = match input.decision {
            ConsentDecision::Unsupported => {
                return Err(OAuthCode::InvalidRequest.reject("decision must be approve or deny"));
            }
            ConsentDecision::Deny => OAuthCode::AccessDenied
                .redirect_url(&client_redirect, "the user denied the request"),
            ConsentDecision::Approve => {
                let granted = explicit
                    && !transaction
                        .oidc()
                        .consented(
                            session.user_id,
                            &request.client_id,
                            &request.audience,
                            &request.scopes,
                        )
                        .await?;
                if granted {
                    transaction
                        .oidc()
                        .save_consent(
                            session.user_id,
                            &request.client_id,
                            &request.audience,
                            &request.scopes,
                        )
                        .await?;
                    transaction
                        .record(
                            &context.user(&session),
                            Some(session.user_id),
                            DomainEvent::Grant(GrantEvent::ConsentGranted {
                                client_id: request.client_id.clone(),
                                scopes: request.scopes.clone(),
                            }),
                        )
                        .await?;
                }
                let code = self
                    .issue_code(&mut transaction, &request, &session)
                    .await?;
                client_redirect.url(&[("code", &code.encoded())])
            }
        };
        transaction.commit().await?;
        Ok(redirect)
    }

    /// Issues a code for the consumed `request` to `session` inside `transaction`.
    pub(in crate::oidc) async fn issue_code(
        &self,
        transaction: &mut DatabaseTransaction<'_>,
        request: &StoredAuthorizationRequest,
        session: &StoredSession,
    ) -> Result<OpaqueToken, OAuthError> {
        let code = OpaqueToken::new(TokenPrefix::AuthorizationCode)?;
        let (secret_digest, digest_key) = self.token_digest(&code);
        transaction
            .oidc()
            .insert_code(&InsertAuthorizationCode {
                id: code.id,
                secret_digest,
                digest_key,
                client_id: request.client_id.clone(),
                user_id: session.user_id,
                session_id: session.id,
                redirect_uri: request.redirect_uri.clone(),
                pkce_challenge: request.pkce_challenge.clone(),
                nonce: request.nonce.clone(),
                scopes: request.scopes.clone(),
                audience: request.audience.clone(),
                authentication: SessionAuthentication::from(session),
                expires_at: Utc::now() + Duration::minutes(AUTHORIZATION_CODE_MINUTES),
            })
            .await?;
        Ok(code)
    }

    /// Whether the authorization may skip the consent page, as
    /// [`ClientPolicy::skips_consent`] says.
    pub(super) async fn can_authorize(
        &self,
        request: &StoredAuthorizationRequest,
        session: &StoredSession,
    ) -> Result<bool, OAuthError> {
        let client = ClientPolicy::read(&self.database, &request.client_id).await?;
        Ok(client
            .skips_consent(self.database.oidc(), session.user_id, request)
            .await?)
    }
}
