//! Clients' SCIM targets: where auth pushes the accounts holding a consent for
//! each client.

use super::{
    CliError, Confirm, Console, Why,
    output::{Cell, Style, report},
};
use crate::{
    KeyEncryptionKeys, ScimSettings, StartupError,
    deliveries::OutboundClient,
    scim::{ScimBaseUrl, ScimError, ScimToken},
};
use clap::Subcommand;
use sourceorigin_common::{
    ClientId,
    admin::{ScimDeprovision, ScimTarget},
};
use std::{io::Read, path::PathBuf};

/// Set, inspect, enable, disable, remove and sync where a client's accounts are
/// pushed over SCIM 2.0.
#[derive(Subcommand)]
pub(super) enum ScimCommand {
    /// Show a client's SCIM target: its base URL, what it does with accounts the
    /// app may no longer have, whether it is enabled, how its last request went,
    /// and how many accounts the app holds a user for. Never its token.
    Show {
        /// The client's ID.
        client: ClientId,
    },
    /// Set where a client's accounts are pushed, replacing any target it had,
    /// once the app answers a lookup by `externalId` with the token. Then run
    /// `scim sync` to push the accounts that already hold a consent.
    Set {
        /// The client's ID.
        client: ClientId,
        /// The app's SCIM base URL, which `/Users` follows, e.g.
        /// `https://grafana.example/api/scim/v2`.
        #[arg(long)]
        url: ScimBaseUrl,
        /// A file holding the bearer token the app takes, or `-` for standard
        /// input. Sealed under the key-encryption key, it is never shown again.
        #[arg(long)]
        token_file: PathBuf,
        /// What becomes of an account the app may no longer have: `deactivate`
        /// keeps its user with `active` false, `delete` deletes it.
        #[arg(long, default_value = "deactivate")]
        deprovision: ScimDeprovision,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Enable a disabled target, or one paused after its app refused its token.
    /// Then run `scim sync` to push what changed meanwhile.
    Enable {
        /// The client's ID.
        client: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Disable a target: nothing is pushed to it until it is enabled again.
    Disable {
        /// The client's ID.
        client: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Remove a target, with what auth knows of the accounts it pushed. The app
    /// keeps its users; setting the target again later adopts them.
    Remove {
        /// The client's ID.
        client: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
        /// Confirmation.
        #[command(flatten)]
        confirm: Confirm,
    },
    /// Push every account holding a consent for the client, or pushed to it
    /// before, again: after setting or enabling the target, or to repair drift.
    Sync {
        /// The client's ID.
        client: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
}

impl ScimCommand {
    /// Runs this command as the operator at this terminal.
    pub(super) async fn run(self, console: &Console) -> Result<(), CliError> {
        let Console {
            service,
            operator,
            out,
            ..
        } = console;
        match self {
            Self::Show { client } => {
                let target = service.scim_target(operator, &client).await?;
                out.emit(&target.ok_or(crate::AdminError::from(ScimError::NoTarget))?)
            }
            Self::Set {
                client,
                url,
                token_file,
                deprovision,
                why,
            } => {
                let settings = ScimSettings {
                    base_url: url,
                    token: Self::token(&token_file)?,
                    deprovision,
                };
                let keys = KeyEncryptionKeys::from_environment()?;
                let outbound = OutboundClient::new().map_err(StartupError::Outbound)?;
                service
                    .set_scim_target(operator, &client, &settings, &keys, &outbound, why.reason)
                    .await?;
                out.info(format_args!(
                    "Client {client}'s accounts are pushed to {}. Run `auth-service scim sync {client}` to push those that already hold a consent.",
                    settings.base_url
                ))
            }
            Self::Enable { client, why } => {
                service
                    .set_scim_enabled(operator, &client, true, why.reason)
                    .await?;
                out.info(format_args!(
                    "Enabled client {client}'s SCIM target. Run `auth-service scim sync {client}` to push what changed meanwhile."
                ))
            }
            Self::Disable { client, why } => {
                service
                    .set_scim_enabled(operator, &client, false, why.reason)
                    .await?;
                out.info(format_args!("Disabled client {client}'s SCIM target."))
            }
            Self::Remove {
                client,
                why,
                confirm,
            } => {
                confirm.ask(
                    out,
                    &format!(
                        "Remove client {client}'s SCIM target: its app keeps its users, which auth stops updating"
                    ),
                )?;
                service
                    .remove_scim_target(operator, &client, why.reason)
                    .await?;
                out.info(format_args!("Removed client {client}'s SCIM target."))
            }
            Self::Sync { client, why } => {
                let queued = service
                    .sync_scim_target(operator, &client, why.reason)
                    .await?;
                out.info(format_args!(
                    "Queued {queued} accounts to push to client {client}'s app."
                ))
            }
        }
    }

    /// The token read from `path`, or standard input for `-`.
    fn token(path: &PathBuf) -> Result<ScimToken, CliError> {
        let mut text = String::new();
        if path.as_os_str() == "-" {
            std::io::stdin()
                .read_to_string(&mut text)
                .map_err(CliError::TokenFile)?;
        } else {
            text = std::fs::read_to_string(path).map_err(CliError::TokenFile)?;
        }
        let token = ScimToken::new(&text).map_err(crate::AdminError::from);
        secrecy::zeroize::Zeroize::zeroize(&mut text);
        Ok(token?)
    }
}

report!(ScimTarget, self, out, {
    out.title(format_args!("SCIM target of client {}", self.client_id))?;
    out.fields(&[
        ("Base URL", Cell::new(&self.base_url)),
        ("Deprovisioning", Cell::new(self.deprovision)),
        (
            "Enabled",
            Cell::new(if self.enabled { "yes" } else { "no" }).style(if self.enabled {
                Style::Good
            } else {
                Style::Bad
            }),
        ),
        ("Provisioned accounts", self.provisioned.into()),
        ("Last success", self.last_success_at.into()),
        (
            "Last error",
            self.last_error
                .as_deref()
                .map(|error| Cell::new(error).style(Style::Bad))
                .into(),
        ),
        ("Failed at", self.last_error_at.into()),
        ("Set", self.created_at.into()),
        ("Changed", self.updated_at.into()),
    ])
});
