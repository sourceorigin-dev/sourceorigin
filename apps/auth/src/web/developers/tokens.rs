//! `/developers/tokens`: the tokens the account makes for apps that register
//! themselves.

use crate::{
    account::{AccountError, Owner},
    registration_tokens::NewRegistrationToken,
    routes::page::developers::{self, APP, TOKENS},
    web::{
        Failure, WebApplication,
        account::{AccountPage, Applied, Reader},
    },
};
use chrono::Utc;
use sourceorigin_ui::{Messages, Notice, Revealed, Section, TokenChange, TokenState};
use topcoat::{
    context::Cx,
    router::{StatusCode, response::Response},
    view::{Child, view},
};

/// The account's registration tokens, making one and revoking one.
pub(in crate::web) struct Tokens;

impl AccountPage for Tokens {
    const SECTION: Section = Section::Developers;
    const PATH: &'static str = TOKENS;
    const TITLE: &'static str = "Registration tokens";
    type Change = TokenChange;
    type Row = TokenState;

    fn reopened(change: &TokenChange) -> TokenState {
        TokenState {
            draft: Some(change.clone()),
            ..TokenState::default()
        }
    }

    /// A new token shows in this answer alone.
    async fn apply(
        web: &WebApplication,
        _: &Cx,
        owner: Owner,
        change: TokenChange,
    ) -> Result<Applied<TokenState>, AccountError> {
        match change {
            TokenChange::Create {
                label,
                expires,
                uses,
            } => {
                let new = NewRegistrationToken::form(label, &expires, &uses)?;
                let token = web.account.create_registration_token(&owner, new).await?;
                Ok(Applied::Revealed(TokenState {
                    created: Some(Revealed::new(token.expose().to_owned())),
                    draft: None,
                }))
            }
            TokenChange::Revoke { id } => {
                web.account.revoke_registration_token(&owner, id).await?;
                Ok(Applied::Done(Notice::RegistrationTokenRevoked))
            }
        }
    }

    async fn render(
        web: &WebApplication,
        cx: &Cx,
        reader: &Reader,
        state: TokenState,
        outcome: (StatusCode, Messages<'_>),
    ) -> Result<Response, Failure> {
        let tokens = web.account.registration_tokens(reader.owner()).await?;
        let page = view! { cx =>
            sourceorigin_ui::registration_tokens(
                page: TOKENS,
                tokens: &tokens,
                state: &state,
                confirmed: reader.is_recent(),
                now: Utc::now(),
                client_page: |id| developers::of(APP, id),
            )
        };
        let head = Child::default();
        web.console_page(cx, Self::TITLE, reader, outcome, head, Child::new(page))
            .await
    }
}
