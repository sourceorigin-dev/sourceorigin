//! Initial access tokens for dynamic client registration.

use super::{
    CliError, Console, Why,
    output::{Cell, Joined, report},
};
use crate::{
    AdminError, UserRef, admin::RegistrationExpiry, registration_tokens::NewRegistrationToken,
};
use clap::Subcommand;
use sourceorigin_common::{TokenId, admin::RegistrationToken};

/// Issuing and revoking permission to register clients.
#[derive(Subcommand)]
pub(super) enum RegistrationTokenCommand {
    /// List tokens and the client IDs registered with each, without secrets.
    List {
        /// Only tokens for this account, by ID, handle or verified email.
        #[arg(long)]
        owner: Option<UserRef>,
    },
    /// Print a new initial access token once.
    Create {
        /// A name for the token.
        #[arg(long)]
        label: String,
        /// How long it works, e.g. 24h or 7d, up to 90 days.
        #[arg(long)]
        expires: RegistrationExpiry,
        /// Maximum registrations. Leave out for unlimited use.
        #[arg(long, value_parser = clap::value_parser!(i32).range(1..))]
        uses: Option<i32>,
        /// The account that will manage the token and its clients and see the
        /// reason in its history. Omit for an operator token.
        #[arg(long)]
        owner: Option<UserRef>,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Stop new registrations without changing existing clients. If an account
    /// owns the token, its history shows the reason.
    Revoke {
        /// The ID from `registration-token list`.
        id: TokenId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
}

impl RegistrationTokenCommand {
    /// Runs this command as the operator at the terminal.
    pub(super) async fn run(self, console: &Console) -> Result<(), CliError> {
        let Console {
            service,
            operator,
            out,
            ..
        } = console;
        match self {
            Self::List { owner } => {
                let owner = match owner {
                    Some(user) => Some(console.user(&user).await?),
                    None => None,
                };
                out.emit(&service.list_registration_tokens(operator, owner).await?[..])?;
            }
            Self::Create {
                label,
                expires,
                uses,
                owner,
                why,
            } => {
                let new =
                    NewRegistrationToken::new(label, expires, uses).map_err(AdminError::from)?;
                let token = match owner {
                    Some(user) => {
                        let owner = console.user(&user).await?;
                        service
                            .create_account_registration_token(operator, owner, new, why.reason)
                            .await?
                    }
                    None => {
                        service
                            .create_registration_token(operator, new, why.reason)
                            .await?
                    }
                };
                out.single("token", token.expose())?;
            }
            Self::Revoke { id, why } => {
                service
                    .revoke_registration_token(operator, id, why.reason)
                    .await?;
                out.info(format_args!("Revoked registration token {id}."))?;
            }
        }
        Ok(())
    }
}

report!([RegistrationToken], self, out, {
    out.table(
        [
            "ID",
            "LABEL",
            "OWNER",
            "USES LEFT",
            "EXPIRES",
            "REVOKED",
            "CLIENTS",
        ],
        "No registration tokens.",
        self.iter().map(|t| {
            let clients: Vec<_> = t.clients.iter().map(|client| &client.id).collect();
            [
                Cell::new(t.id),
                Cell::new(&t.label),
                (t.owner.as_ref())
                    .map_or_else(|| Cell::new("Operator"), |owner| Cell::new(owner.id)),
                t.remaining_uses
                    .map_or_else(|| Cell::new("Unlimited"), Cell::new),
                t.expires_at.into(),
                t.revoked_at.into(),
                Cell::new(Joined(&clients, ", ")),
            ]
        }),
    )
});
