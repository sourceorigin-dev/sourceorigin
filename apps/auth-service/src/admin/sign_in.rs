//! Signing administrators in to the admin dashboard, which auth serves on its admin
//! listener, for the dashboard's own origin. It is no OIDC client: auth's handoff page hands
//! an administrator's session over in-process, once a passkey proved the handoff
//! ([`DashboardSignIn::start`], [`DashboardSignIn::hand_off`] and
//! [`DashboardSignIn::finish`]).
//!
//! A dashboard session lasts while its auth session does, ends [`DASHBOARD_IDLE_MINUTES`] after
//! its last request and [`DASHBOARD_LIFETIME_HOURS`] after its sign-in, and checks the
//! administrator's rights on every request ([`DashboardSignIn::signed_in`]). Signing in and out
//! are recorded in the administrator's history.

use super::{AdminError, AdminSession, Operator};
use crate::{
    AuthConfig, KeyEncryptionKeys,
    account::Owner,
    federation::ReturnTo,
    passkey::AdminProof,
    routes,
    security::{BrowserCookie, DASHBOARD_IDLE_MINUTES, DASHBOARD_LIFETIME_HOURS, RequestContext},
};
use axum::http::{HeaderMap, header::InvalidHeaderValue};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use chrono::{DateTime, Duration, Utc};
use sourceorigin_common::{
    Handle, PictureId, SessionId, UserId,
    config::Origin,
    events::{Actor, DomainEvent, SessionEvent},
};
use sourceorigin_crypto::Secret;
use sourceorigin_repository::{Database, InsertHandoff};
use sourceorigin_ui::{Confirming, HandoffQuery, Query};
use std::sync::Arc;
use url::Url;

/// How long a handoff code works: the redirect from auth to the dashboard.
const HANDOFF_LIFETIME: Duration = Duration::seconds(60);

/// Signs administrators in to the admin dashboard, and finds who is signed in.
#[derive(Clone)]
pub(crate) struct DashboardSignIn {
    /// Auth sessions, administrators, handoff codes and dashboard sessions.
    database: Database,
    /// Auth's origin, whose handoff page signs administrators in.
    auth: Origin,
    /// The dashboard's origin, where handoffs go on to.
    dashboard: Origin,
    /// Seals what a handoff's passkey confirms, which the dashboard names and
    /// auth's handoff page says.
    kek: Arc<KeyEncryptionKeys>,
}

/// An administrator signed in to the dashboard, as a request found them.
pub(crate) struct SignedInAdmin {
    /// Who acts.
    pub(crate) operator: Operator,
    /// Their account.
    pub(crate) user_id: UserId,
    /// The auth session the dashboard's session rests on.
    pub(crate) session_id: SessionId,
    /// Their handle, which the dashboard shows.
    pub(crate) handle: Handle,
    /// Their profile picture, which the dashboard shows.
    pub(crate) picture: Option<PictureId>,
}

/// How a step of signing in to the dashboard changes the browser's cookies on the
/// dashboard's origin. Its page applies it to its answer.
#[derive(Debug)]
pub(crate) struct DashboardCookie(Step);

/// The change a [`DashboardCookie`] makes.
#[derive(Debug)]
enum Step {
    /// A sign-in started: the state its handoff must come back to.
    Started(Secret),
    /// Signed in: the session's cookie, and the state is done with.
    SignedIn(Secret),
    /// Signed out: the session's cookie goes.
    SignedOut,
}

impl DashboardCookie {
    /// Adds the `Set-Cookie` headers making the change to `response`, keeping any
    /// other cookies being set.
    pub(crate) fn set_on<B>(
        &self,
        response: &mut axum::http::Response<B>,
    ) -> Result<(), InvalidHeaderValue> {
        match &self.0 {
            Step::Started(state) => BrowserCookie::DashboardState.set_on(response, state),
            Step::SignedIn(session) => {
                BrowserCookie::Dashboard.set_on(response, session)?;
                BrowserCookie::DashboardState.clear_on(response)
            }
            Step::SignedOut => BrowserCookie::Dashboard.clear_on(response),
        }
    }
}

impl DashboardSignIn {
    /// Signs administrators in from the handoff page of auth, as `config` sets
    /// it up, to the dashboard at `dashboard`.
    pub(crate) fn new(database: Database, config: &AuthConfig, dashboard: &Origin) -> Self {
        Self {
            database,
            auth: config.passkey.origin.clone(),
            dashboard: dashboard.clone(),
            kek: Arc::clone(&config.key_encryption_keys),
        }
    }

    /// The dashboard's origin, where handoffs go on to.
    pub(crate) const fn dashboard(&self) -> &Origin {
        &self.dashboard
    }

    /// Starts signing the browser in to the dashboard, or confirming its session,
    /// to go on to the dashboard path `return_to`: the handoff page on auth to
    /// send it to, which asks for a passkey, and the state cookie binding the
    /// handoff to it. The page says the passkey confirms `confirming`, if
    /// anything, sealed for this handoff alone, so the page never says what the
    /// dashboard did not.
    pub(crate) fn start(
        &self,
        return_to: &str,
        confirming: Option<&Confirming>,
    ) -> Result<(Url, DashboardCookie), AdminError> {
        let state = Secret::generate()?;
        let mut query = HandoffQuery {
            state: state.encoded(),
            return_to: return_to.to_owned(),
            confirming: None,
        };
        if let Some(confirming) = confirming {
            let named = serde_urlencoded::to_string(confirming)?;
            let sealed = self.kek.seal(named.as_bytes(), &Self::bound_to(&query))?;
            query.confirming = Some(URL_SAFE_NO_PAD.encode(sealed));
        }
        let page = query.url(self.auth.as_url(), routes::page::ADMIN)?;
        Ok((page, DashboardCookie(Step::Started(state))))
    }

    /// What the passkey of the handoff `query` confirms, as the dashboard named
    /// it for this handoff: `None` when it named nothing, and when what the query
    /// carries was not sealed for its state and path, as in an edited link.
    pub(crate) fn confirming(&self, query: &HandoffQuery) -> Option<Confirming> {
        let sealed = URL_SAFE_NO_PAD.decode(query.confirming.as_ref()?).ok()?;
        let named = self.kek.open(&sealed, &Self::bound_to(query)).ok()?;
        serde_urlencoded::from_bytes(&named).ok()
    }

    /// The associated data binding what a handoff confirms to the state and path
    /// of `query`, apart from every other use of the key.
    fn bound_to(query: &HandoffQuery) -> Vec<u8> {
        format!(
            "sourceorigin dashboard handoff\0{}\0{}",
            query.state, query.return_to
        )
        .into_bytes()
    }

    /// Requires `owner`'s session to be of an account that still holds
    /// administrator rights, however it signed in: what the handoff page checks
    /// before asking for a passkey, whose proof confirms a session that signed
    /// in without one.
    pub(crate) async fn admit(&self, owner: &Owner) -> Result<(), AdminError> {
        Self::handing_off(owner)
            .authorize_proof(&self.database)
            .await
    }

    /// `owner`, as the administrator whose session a handoff hands off: the
    /// dashboard has confirmed nothing yet.
    fn handing_off(owner: &Owner) -> Operator {
        let session = owner.session();
        Operator::Admin(AdminSession {
            user_id: session.user_id,
            session_id: session.id,
            confirmed_at: None,
            context: owner.request(),
        })
    }

    /// Hands `owner`'s session off to the dashboard as `handoff` asks, with
    /// `proof`, a passkey's of this session: where the dashboard is to go on to,
    /// with the code to redeem there. The account must still hold administrator
    /// rights, and its session be signed in with a passkey, as the proof leaves
    /// one that was not. The dashboard session the code starts keeps the proof's
    /// time as its confirmation.
    pub(crate) async fn hand_off(
        &self,
        owner: &Owner,
        handoff: &HandoffQuery,
        proof: &AdminProof,
    ) -> Result<Url, AdminError> {
        let session = owner.session();
        Self::handing_off(owner)
            .authorize_read(&self.database)
            .await?;
        if proof.session_id() != session.id {
            return Err(AdminError::SessionEnded);
        }
        #[expect(
            clippy::map_err_ignore,
            reason = "Secret::parse names a byte of the handoff's state, a secret"
        )]
        let state = Secret::parse(&handoff.state).map_err(|_| AdminError::InvalidHandoff)?;
        let return_to = Self::path(&handoff.return_to)?;
        let code = Secret::generate()?;
        let mut tx = self.database.begin().await?;
        Operator::hold_rights_of(&mut tx, session.user_id).await?;
        tx.dashboard()
            .insert_handoff(&InsertHandoff {
                code_digest: code.digest().as_bytes(),
                session_id: session.id,
                state_digest: state.digest().as_bytes(),
                return_to: return_to.as_str(),
                confirmed_at: proof.at(),
                expires_at: Utc::now() + HANDOFF_LIFETIME,
            })
            .await?;
        tx.commit().await?;
        let mut target = self.dashboard.url(routes::dashboard::SIGN_IN);
        target
            .query_pairs_mut()
            .append_pair("code", &code.encoded());
        Ok(target)
    }

    /// Redeems auth's handoff `code` in the browser whose cookies `headers` carries,
    /// which must hold the state the handoff was bound to, from `context`. Starts
    /// the dashboard session, replacing the browser's previous one, records the
    /// sign-in, and returns the dashboard path to go on to, with the cookies to
    /// set.
    pub(crate) async fn finish(
        &self,
        context: RequestContext,
        headers: &HeaderMap,
        code: &str,
    ) -> Result<(ReturnTo, DashboardCookie), AdminError> {
        let state = BrowserCookie::DashboardState
            .read(headers)
            .ok_or(AdminError::InvalidHandoff)?;
        #[expect(
            clippy::map_err_ignore,
            reason = "Secret::parse names a byte of the handoff's code, a secret"
        )]
        let code = Secret::parse(code).map_err(|_| AdminError::InvalidHandoff)?;
        let mut tx = self.database.begin().await?;
        let user_id = (tx
            .dashboard()
            .handoff_user(code.digest().as_bytes())
            .await?)
            .ok_or(AdminError::InvalidHandoff)?;
        Operator::hold_rights_of(&mut tx, user_id).await?;
        let handoff = tx
            .dashboard()
            .redeem_handoff(code.digest().as_bytes(), state.digest().as_bytes())
            .await?
            .ok_or(AdminError::InvalidHandoff)?;
        if let Some(previous) = BrowserCookie::Dashboard.read(headers) {
            tx.dashboard()
                .delete_session(previous.digest().as_bytes())
                .await?;
        }
        let secret = Secret::generate()?;
        let lifetime = Duration::hours(DASHBOARD_LIFETIME_HOURS.into());
        tx.dashboard()
            .insert_session(
                secret.digest().as_bytes(),
                handoff.session_id,
                handoff.confirmed_at,
                Utc::now() + lifetime,
            )
            .await?;
        let signed_in = DomainEvent::Session(SessionEvent::DashboardSignedIn {
            session_id: handoff.session_id,
        });
        tx.record(
            &Self::by(context, handoff.user_id, handoff.session_id),
            Some(handoff.user_id),
            signed_in,
        )
        .await?;
        tx.commit().await?;
        let return_to = Self::path(&handoff.return_to)?;
        Ok((return_to, DashboardCookie(Step::SignedIn(secret))))
    }

    /// The administrator signed in to the dashboard in the browser whose cookies
    /// `headers` carries, acting from `context`, or `None` when it has no session,
    /// its session timed out, or its auth session ended. This request counts as
    /// the session's latest. Their rights and auth session are checked now, as
    /// every read checks them again.
    pub(crate) async fn signed_in(
        &self,
        context: RequestContext,
        headers: &HeaderMap,
    ) -> Result<Option<SignedInAdmin>, AdminError> {
        let Some(secret) = BrowserCookie::Dashboard.read(headers) else {
            return Ok(None);
        };
        let Some(stored) = self
            .database
            .dashboard()
            .use_session(secret.digest().as_bytes(), Self::idle_since())
            .await?
        else {
            return Ok(None);
        };
        let operator = Operator::Admin(AdminSession {
            user_id: stored.user_id,
            session_id: stored.session_id,
            confirmed_at: stored.confirmed_at,
            context,
        });
        match operator.authorize_read(&self.database).await {
            Ok(()) => Ok(Some(SignedInAdmin {
                operator,
                user_id: stored.user_id,
                session_id: stored.session_id,
                handle: stored.handle,
                picture: stored.picture,
            })),
            Err(AdminError::SessionEnded) => Ok(None),
            Err(error) => Err(error),
        }
    }

    /// Ends the dashboard session of the browser whose cookies `headers` carries,
    /// from `context`, and records it. Its auth session stays signed in.
    pub(crate) async fn sign_out(
        &self,
        context: RequestContext,
        headers: &HeaderMap,
    ) -> Result<DashboardCookie, AdminError> {
        if let Some(secret) = BrowserCookie::Dashboard.read(headers) {
            let mut tx = self.database.begin().await?;
            if let Some(ended) = tx
                .dashboard()
                .delete_session(secret.digest().as_bytes())
                .await?
            {
                let signed_out = DomainEvent::Session(SessionEvent::DashboardSignedOut {
                    session_id: ended.session_id,
                });
                tx.record(
                    &Self::by(context, ended.user_id, ended.session_id),
                    Some(ended.user_id),
                    signed_out,
                )
                .await?;
            }
            tx.commit().await?;
        }
        Ok(DashboardCookie(Step::SignedOut))
    }

    /// The earliest last request of a dashboard session still in use: one unused
    /// since has timed out.
    pub(crate) fn idle_since() -> DateTime<Utc> {
        Utc::now() - Duration::minutes(DASHBOARD_IDLE_MINUTES.into())
    }

    /// Attributes a sign-in or sign-out, from `context`, to the account `user_id`
    /// in its auth session `session_id`: the administrator acts as themselves.
    fn by(
        context: RequestContext,
        user_id: UserId,
        session_id: SessionId,
    ) -> sourceorigin_common::events::EventContext {
        context.actor(Actor::User {
            user_id,
            session_id: Some(session_id),
        })
    }

    /// The dashboard path `value` names, which cannot leave the dashboard's origin.
    fn path(value: &str) -> Result<ReturnTo, AdminError> {
        ReturnTo::parse(Some(value)).map_err(AdminError::InvalidHandoffReturn)
    }
}
