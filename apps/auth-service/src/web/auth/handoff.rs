//! `/admin`: hands an administrator's session off to the admin dashboard, which
//! sent the browser here (see [`DashboardSignIn`]), to sign in or to confirm a
//! change.
//!
//! Its `GET` asks for a passkey, in a ceremony started for this handoff only,
//! and says what the dashboard asks it to confirm; its `POST` goes on to the
//! dashboard. The proof also confirms a session that signed in with a provider,
//! so an administrator is asked once. A signed-out browser signs in with a
//! passkey first. An account that administers nothing is told so, and proves
//! nothing.

use crate::web::{Failure, Reach, WebApplication};
use crate::{
    AdminError,
    account::Owner,
    admin::DashboardSignIn,
    oidc::{OAuthCode, Reject},
    passkey::AdminProof,
    routes,
    security::ApiError,
};
use sourceorigin_common::protocol::claims::Acr;
use sourceorigin_ui::{HandoffProof, HandoffQuery, LoginQuery, Query, Title};
use topcoat::{
    Error,
    context::{Cx, app_context},
    router::{
        Body, StatusCode,
        error::see_other,
        request::{headers, uri},
        response::{IntoResponse, Response},
    },
    view::view,
};

/// Why the handoff page cannot go on to the dashboard.
enum Refusal {
    /// The browser must sign in with a passkey first: it is signed out, or its
    /// session ended.
    SignIn,
    /// The account does not administer Origin Auth.
    NoAccess,
    /// The handoff, or its proof, was refused, saying why.
    Alert(ApiError),
}

impl From<AdminError> for Refusal {
    /// What the handoff page does about `error`, which is logged.
    fn from(error: AdminError) -> Self {
        error.log_refusal();
        match error {
            AdminError::SessionEnded | AdminError::StepUpRequired(_) => Self::SignIn,
            AdminError::NotAdministrator => Self::NoAccess,
            error => Self::Alert(error.into()),
        }
    }
}

impl From<ApiError> for Refusal {
    /// The page says why.
    fn from(error: ApiError) -> Self {
        Self::Alert(error)
    }
}

impl WebApplication {
    /// `GET /admin`: asks for the passkey proof of the handoff, once the browser's
    /// session may hand off.
    pub(in crate::web) async fn admin(cx: &Cx) -> Result<Response, Failure> {
        let web = app_context::<Self>(cx);
        let sign_in = web.dashboard_sign_in()?;
        let query: HandoffQuery = Self::query(cx)?;
        let Some(owner) = web.owner(cx).await? else {
            return web
                .answer_handoff(cx, sign_in, &query, false, Refusal::SignIn)
                .await;
        };
        let unconfirmed = Self::unconfirmed(&owner);
        match sign_in.admit(&owner).await {
            Ok(()) => {
                web.handoff_page(cx, sign_in, &query, unconfirmed, None)
                    .await
            }
            Err(error) => {
                web.answer_handoff(cx, sign_in, &query, unconfirmed, error.into())
                    .await
            }
        }
    }

    /// Whether `owner`'s session signed in without a passkey, so the handoff's
    /// proof confirms it too, as its page says.
    fn unconfirmed(owner: &Owner) -> bool {
        owner.session().passkey_confirmed_at.is_none()
    }

    /// `POST /admin`: verifies the passkey proof its form posted, for the browser's
    /// session only, then goes on to the dashboard, signed in and confirmed now.
    /// Its answer, a refusal included, carries the session's new cookie when the
    /// proof confirmed the session.
    pub(in crate::web) async fn admin_proof(cx: &Cx, body: Body) -> Result<Response, Failure> {
        let web = app_context::<Self>(cx);
        let sign_in = web.dashboard_sign_in()?;
        let posted: HandoffProof = Self::form(cx, body).await?;
        let query = posted.handoff;
        let Some(owner) = web.owner(cx).await? else {
            return web
                .answer_handoff(cx, sign_in, &query, false, Refusal::SignIn)
                .await;
        };
        let proof = match web.prove(cx, sign_in, &owner, &posted.assertion).await {
            Ok(proof) => proof,
            Err(refusal) => {
                let unconfirmed = Self::unconfirmed(&owner);
                return web
                    .answer_handoff(cx, sign_in, &query, unconfirmed, refusal)
                    .await;
            }
        };
        let mut response = match sign_in.hand_off(&owner, &query, &proof).await {
            Ok(target) => see_other(target).into_response(cx)?,
            Err(error) => {
                web.answer_handoff(cx, sign_in, &query, false, error.into())
                    .await?
            }
        };
        proof.set_on(&mut response).map_err(Error::from)?;
        Ok(response)
    }

    /// Verifies `owner`'s passkey `assertion` as the proof of a handoff, once
    /// their account may be handed off: no other account's session is confirmed
    /// here.
    async fn prove(
        &self,
        cx: &Cx,
        sign_in: &DashboardSignIn,
        owner: &Owner,
        assertion: &str,
    ) -> Result<AdminProof, Refusal> {
        sign_in.admit(owner).await?;
        Ok(self
            .passkeys
            .verify_admin_proof(headers(cx), owner, assertion)
            .await?)
    }

    /// Answers the handoff `query` that `refusal` stopped: a passkey sign-in that
    /// comes back to it, for a browser that is signed out, the account's lack of
    /// access, or the page again, saying why, and that its proof confirms the
    /// session too when it is `unconfirmed`.
    async fn answer_handoff(
        &self,
        cx: &Cx,
        sign_in: &DashboardSignIn,
        query: &HandoffQuery,
        unconfirmed: bool,
        refusal: Refusal,
    ) -> Result<Response, Failure> {
        match refusal {
            Refusal::SignIn => {
                let here = query.on(routes::page::ADMIN)?;
                let login = LoginQuery {
                    return_to: Some(here),
                    acr: Some(Acr::PhishingResistant),
                    ..LoginQuery::default()
                }
                .on(routes::page::LOGIN)?;
                Ok(see_other(login).into_response(cx)?)
            }
            Refusal::NoAccess => {
                let page =
                    view! { cx => sourceorigin_ui::no_access(home: routes::page::settings::HOME) };
                Ok(self
                    .render_as(
                        cx,
                        StatusCode::FORBIDDEN,
                        Title::Dashboard.as_str(),
                        &[],
                        Reach::Admin,
                        page,
                    )
                    .await?)
            }
            Refusal::Alert(error) => {
                self.handoff_page(cx, sign_in, query, unconfirmed, Some(error))
                    .await
            }
        }
    }

    /// The page asking for the passkey proof of the handoff `query`, at the status
    /// and saying why of `refused`, if anything was. It says what the passkey
    /// confirms, as the dashboard named it for this handoff. Its form may go on to
    /// the dashboard. It says the proof confirms the browser's session too when that
    /// is `unconfirmed`: it signed in without a passkey.
    async fn handoff_page(
        &self,
        cx: &Cx,
        sign_in: &DashboardSignIn,
        query: &HandoffQuery,
        unconfirmed: bool,
        refused: Option<ApiError>,
    ) -> Result<Response, Failure> {
        let (status, alert) = refused.as_ref().map_or((StatusCode::OK, None), |error| {
            let (status, message) = error.public();
            (status, Some(message))
        });
        let action = uri(cx).path();
        let confirming = sign_in.confirming(query);
        let page = view! { cx =>
            sourceorigin_ui::handoff_proof(
                action: action,
                proof: routes::passkey::ADMIN_PROOF,
                query: query,
                confirming: confirming.as_ref(),
                unconfirmed: unconfirmed,
                alert: alert,
            )
        };
        let dashboard = sign_in.dashboard().as_url().clone();
        Ok(self
            .render_as(
                cx,
                status,
                Title::Dashboard.as_str(),
                &[dashboard],
                Reach::Admin,
                page,
            )
            .await?)
    }

    /// Signing in to the dashboard, which a deployment without one cannot do.
    fn dashboard_sign_in(&self) -> Result<&DashboardSignIn, Failure> {
        self.dashboard.as_ref().ok_or_else(|| {
            OAuthCode::InvalidRequest
                .reject("this deployment serves no admin dashboard")
                .into()
        })
    }
}
