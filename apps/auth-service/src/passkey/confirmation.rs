//! Passkey proofs a signed-in session gives: confirming the session, proving a
//! handoff to the admin dashboard, which confirms a session that signed in
//! without a passkey, and enrolling another passkey.

use super::{
    PasskeyApplication, PasskeyError, PasskeyName,
    ceremonies::{AdminProofCeremony, Ceremony, ConfirmationCeremony, EnrollmentCeremony},
    types::{AuthenticationFinish, EnrollmentStart, RegistrationFinish},
};
use crate::account::Owner;
use crate::recovery::RecoveryError;
use crate::security::{self, ApiError, BrowserCookie, Credential, RequestContext};
use axum::{
    Json,
    extract::State,
    http::{HeaderMap, StatusCode, header::InvalidHeaderValue},
    response::{IntoResponse, Response},
};
use sourceorigin_common::{
    SessionId, UserId,
    events::{Actor, DomainEvent, PasskeyEvent},
};
use sourceorigin_crypto::Secret;
use webauthn_rs::prelude::PasskeyAuthentication;

impl PasskeyApplication {
    /// Starts a passkey proof tied to the current signed-in session.
    pub(super) async fn start_confirmation(
        State(app): State<Self>,
        security::Session(session): security::Session,
        headers: HeaderMap,
    ) -> Result<Response, ApiError> {
        app.start_authentication(&headers, session.user_id, |state| {
            Ceremony::Confirm(ConfirmationCeremony {
                user_id: session.user_id,
                session_id: session.id,
                state,
            })
        })
        .await
    }

    /// Confirms the session after a fresh passkey proof started by that same session,
    /// replacing its cookie like any re-authentication.
    pub(super) async fn finish_confirmation(
        State(app): State<Self>,
        context: RequestContext,
        security::Session(session): security::Session,
        headers: HeaderMap,
        Json(input): Json<AuthenticationFinish>,
    ) -> Result<Response, ApiError> {
        let ConfirmationCeremony {
            user_id,
            session_id,
            state,
        } = app
            .consume_bound(&headers, input.ceremony_id, (session.user_id, session.id))
            .await?;
        let verified = app
            .webauthn
            .finish_passkey_authentication(&input.credential, &state);
        let actor = Actor::User {
            user_id,
            session_id: Some(session_id),
        };
        let (mut tx, credential) = app
            .accept_credential(context, actor, user_id, verified)
            .await?;
        let credential = Self::confirming(credential)?;
        let secret = security::Session::reauthenticate(&mut tx, &session, credential).await?;
        tx.record(
            &context.user(&session),
            Some(user_id),
            DomainEvent::Passkey(PasskeyEvent::Confirmed { session_id }),
        )
        .await?;
        tx.commit().await?;
        let mut response = StatusCode::NO_CONTENT.into_response();
        BrowserCookie::Session
            .set_on(&mut response, &secret)
            .map_err(PasskeyError::CookieHeader)?;
        Ok(response)
    }

    /// Starts the passkey proof of a handoff to the admin dashboard, tied to the
    /// current signed-in session. Its page posts the assertion with the handoff,
    /// which [`Self::verify_admin_proof`] checks.
    pub(super) async fn start_admin_proof(
        State(app): State<Self>,
        security::Session(session): security::Session,
        headers: HeaderMap,
    ) -> Result<Response, ApiError> {
        app.start_authentication(&headers, session.user_id, |state| {
            Ceremony::AdminProof(AdminProofCeremony {
                user_id: session.user_id,
                session_id: session.id,
                state,
            })
        })
        .await
    }

    /// Starts a passkey proof by one of `user_id`'s passkeys, in the ceremony
    /// `ceremony` makes of its challenge state, bound to the browser whose
    /// cookies `headers` carries.
    async fn start_authentication(
        &self,
        headers: &HeaderMap,
        user_id: UserId,
        ceremony: impl FnOnce(PasskeyAuthentication) -> Ceremony,
    ) -> Result<Response, ApiError> {
        let (challenge, state) = self
            .webauthn
            .start_passkey_authentication(&self.keys(user_id).await?)
            .map_err(PasskeyError::from)?;
        Ok(self.start(headers, ceremony(state), challenge).await?)
    }

    /// The `credential` an assertion confirms with. A recovery's passkey during
    /// its probation confirms nothing, and is refused until it settles.
    fn confirming(credential: Credential) -> Result<Credential, RecoveryError> {
        match credential {
            Credential::Probation(probation) => Err(RecoveryError::Probation {
                settles_at: probation.settles_at(),
            }),
            Credential::Passkey(_) | Credential::Federation => Ok(credential),
        }
    }

    /// Verifies the passkey `assertion` a handoff to the admin dashboard posted, as
    /// JSON, for `owner`: the browser's admin proof ceremony, which their session
    /// started, is consumed, and its assertion, signed for auth's own origin,
    /// accepted, and recorded as a confirmation of the session. A session signed
    /// in with a passkey stays as it was. One that was not is confirmed, as
    /// [`Self::finish_confirmation`] does, so the administrator is asked for a
    /// passkey once: the proof holds that session's new cookie. A recovery's
    /// passkey during its probation proves nothing.
    pub(crate) async fn verify_admin_proof(
        &self,
        headers: &HeaderMap,
        owner: &Owner,
        assertion: &str,
    ) -> Result<AdminProof, ApiError> {
        #[expect(
            clippy::map_err_ignore,
            reason = "serde_json's message can quote the passkey assertion, which the response must not"
        )]
        let input: AuthenticationFinish = serde_json::from_str(assertion)
            .map_err(|_| ApiError::bad_request("The passkey proof is malformed. Try again."))?;
        let (session, context) = (owner.session(), owner.request());
        let (user_id, session_id) = (session.user_id, session.id);
        let started: AdminProofCeremony = self
            .consume_bound(headers, input.ceremony_id, (user_id, session_id))
            .await?;
        let actor = Actor::User {
            user_id,
            session_id: Some(session_id),
        };
        let verified = self
            .webauthn
            .finish_passkey_authentication(&input.credential, &started.state);
        let (mut tx, credential) = self
            .accept_credential::<Credential>(context, actor.clone(), user_id, verified)
            .await?;
        let credential = Self::confirming(credential)?;
        let renewed = if session.passkey_confirmed_at.is_none() {
            Some(security::Session::reauthenticate(&mut tx, session, credential).await?)
        } else {
            None
        };
        tx.record(
            &context.actor(actor),
            Some(user_id),
            DomainEvent::Passkey(PasskeyEvent::Confirmed { session_id }),
        )
        .await?;
        tx.commit().await.map_err(PasskeyError::from)?;
        Ok(AdminProof {
            session_id,
            at: chrono::Utc::now(),
            renewed,
        })
    }

    /// Starts another passkey registration, excluding the account's current credentials.
    pub(super) async fn start_enrollment(
        State(app): State<Self>,
        security::Confirmed(session): security::Confirmed,
        headers: HeaderMap,
        input: Option<Json<EnrollmentStart>>,
    ) -> Result<Response, ApiError> {
        let user = app
            .database
            .users()
            .find_by_id(session.user_id)
            .await?
            .ok_or(PasskeyError::AccountInactive)?;
        let exclusions = app.exclusions(user.id).await?;
        let (challenge, state) = app.registration(
            user.id,
            &user.handle,
            &user.display_name,
            Some(exclusions),
            input.map_or_default(|Json(input)| input.passkey_kind),
            &headers,
        )?;
        Ok(app
            .start(
                &headers,
                Ceremony::Enroll(EnrollmentCeremony {
                    user_id: user.id,
                    session_id: session.id,
                    state,
                }),
                challenge,
            )
            .await?)
    }

    /// Finishes the owner's enrollment of another passkey: the ceremony must be
    /// the one this session started, and the authenticator's credential must
    /// verify against it.
    pub(super) async fn finish_enrollment(
        State(app): State<Self>,
        owner: Owner,
        headers: HeaderMap,
        Json(input): Json<RegistrationFinish>,
    ) -> Result<StatusCode, ApiError> {
        let friendly_name = PasskeyName::parse(&input.friendly_name)?;

        let EnrollmentCeremony { state, .. } = app
            .consume_bound(
                &headers,
                input.ceremony_id,
                (owner.user(), owner.session_id()),
            )
            .await?;
        let key = app
            .webauthn
            .finish_passkey_registration(&input.credential, &state)
            .map_err(PasskeyError::from)?;
        app.service()
            .add_passkey(&owner, key, friendly_name)
            .await?;
        Ok(StatusCode::NO_CONTENT)
    }
}

/// A passkey proof for the admin dashboard, from a handoff: its ceremony, which
/// the session the dashboard rests on started, was consumed and its assertion
/// accepted. Only [`PasskeyApplication::verify_admin_proof`] builds one, so a
/// dashboard session counts as confirmed only after a passkey proved it, for it.
pub(crate) struct AdminProof {
    /// The session that started the ceremony.
    session_id: SessionId,
    /// When the passkey proved it.
    at: chrono::DateTime<chrono::Utc>,
    /// The secret of the session's new cookie, when the proof confirmed a session
    /// that had signed in without a passkey: its cookie from before stopped
    /// working.
    renewed: Option<Secret>,
}

impl AdminProof {
    /// The session that started the ceremony.
    pub(crate) const fn session_id(&self) -> SessionId {
        self.session_id
    }

    /// When the passkey proved it.
    pub(crate) const fn at(&self) -> chrono::DateTime<chrono::Utc> {
        self.at
    }

    /// Sets the session's new cookie on `response`, an axum response or a page's,
    /// when the proof confirmed the session; otherwise its cookie stays. Whatever
    /// answers the proof sets it, a refusal included: the browser holds no other
    /// cookie that works.
    pub(crate) fn set_on<B>(
        &self,
        response: &mut axum::http::Response<B>,
    ) -> Result<(), InvalidHeaderValue> {
        match &self.renewed {
            Some(secret) => BrowserCookie::Session.set_on(response, secret),
            None => Ok(()),
        }
    }

    /// A proof of `session_id` at `at`, as if verified, of a session signed in
    /// with a passkey: a fixture for the handoff's own checks.
    #[cfg(test)]
    pub(crate) const fn unverified(
        session_id: SessionId,
        at: chrono::DateTime<chrono::Utc>,
    ) -> Self {
        Self {
            session_id,
            at,
            renewed: None,
        }
    }
}
