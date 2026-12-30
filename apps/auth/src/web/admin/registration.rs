//! Initial access tokens, including those issued by accounts.

use super::{
    AdminApplication as App, Administered, ReasonForm, ReasonPage, Refused,
    clients::{self, Client},
};
use crate::{AdminError, Reason, registration_tokens::NewRegistrationToken};
use chrono::Utc;
use serde::Deserialize;
use sourceorigin_common::{ClientId, TokenId};
use sourceorigin_ui::{Change, RegistrationTokenRow, Revealed, Target};
use topcoat::{
    Result,
    context::Cx,
    router::{StatusCode, content::Form, href, path_param, response::Response, route},
    view::view,
};

path_param!(pub token: TokenId, error = not_found);

/// The form issuing an operator token.
#[derive(Clone, Deserialize)]
struct Create {
    /// A name for the token.
    label: String,
    /// How long it works.
    expires: String,
    /// How many clients it may register, blank for unlimited.
    uses: String,
}

/// Lists every registration token with its owner and clients.
#[route(GET "/registration-tokens")]
pub(super) async fn list(cx: &Cx) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let tokens = App::of(cx)
        .service
        .list_registration_tokens(&admin.operator, None)
        .await?;
    let (action, now) = (App::actions(admin), Utc::now());
    let rows: Vec<_> = tokens
        .iter()
        .map(|token| RegistrationTokenRow {
            token,
            owner: token.owner_id.map(|id| App::account(cx, id)),
            revoke: token
                .active(now)
                .then(|| action(href!(revoke, Token(token.id)).resolve(cx))),
        })
        .collect();
    let creating = href!(create).resolve(cx);
    let client_page = |id: &ClientId| href!(clients::detail, Client(id.clone())).resolve(cx);
    let page = view! {cx =>
        sourceorigin_ui::registration_token_list(rows: &rows, create: creating.as_str(), client_page: &client_page, now: now)
    };
    App::render(cx, StatusCode::OK, "Registration tokens", page).await
}

/// Creates an operator token and shows it once, after confirmation.
#[route([GET,POST] "/registration-tokens/new")]
pub(super) async fn create(cx: &Cx, form: Option<Form<Administered<Create>>>) -> Result<Response> {
    let admin = App::admin(cx).await?;
    let back = href!(list).resolve(cx);
    let revealed = App::revealed(cx, admin).map(Revealed::new);
    if revealed.is_none() {
        App::confirm(cx, admin).await?;
    }
    let result = App::change(cx, form, async |form| {
        let Create {
            label,
            expires,
            uses,
        } = form.change;
        let new = NewRegistrationToken::form(label, &expires, &uses).map_err(AdminError::from)?;
        App::of(cx)
            .service
            .create_registration_token(&admin.operator, new, Reason::parse(form.reason)?)
            .await
    })
    .await?;
    let refused = match result {
        Some(Ok(token)) => {
            return App::reveal(cx, admin, href!(create).resolve(cx), token.expose());
        }
        Some(Err(refused)) => Some(refused),
        None => None,
    };
    let (label, expires, uses) = refused.as_ref().map_or(("", "7d", "1"), |r| {
        let typed = &r.form.change;
        (&typed.label, &typed.expires, &typed.uses)
    });
    let reason = refused.as_ref().map(Refused::reason);
    let (refusal, created) = (refused.as_deref(), &revealed);
    let page = view! {cx =>
        match created {
            Some(token) => sourceorigin_ui::token_created(token: token, back: back.as_str()),
            None => sourceorigin_ui::dashboard_change(
                change: Change::CreateRegistrationToken,
                back: back.as_str(), refusal: refusal, reason: reason,
                sourceorigin_ui::token_fields(label: label, expires: expires, uses: uses)
            ),
        }
    };
    App::render(cx, StatusCode::OK, "Create a registration token", page).await
}

/// Revokes the named token with a reason.
#[route([GET,POST] "/registration-tokens/{token}/revoke")]
pub(super) async fn revoke(cx: &Cx, form: Option<Form<ReasonForm>>) -> Result<Response> {
    let admin = App::confirmed(cx).await?;
    let service = &App::of(cx).service;
    let id = *path_param::<Token>(cx)?;
    let back = href!(list).resolve(cx);
    let shown = id.to_string();
    let page = ReasonPage {
        target: Some(Target {
            name: "Registration token",
            id: Some(&shown),
        }),
        ..ReasonPage::new(Change::RevokeRegistrationToken, &back)
    };
    App::reason_change(cx, form, page, back.clone(), async |reason| {
        service
            .revoke_registration_token(&admin.operator, id, reason)
            .await
    })
    .await
}
