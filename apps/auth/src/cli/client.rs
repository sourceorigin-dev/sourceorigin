//! Registering, inspecting and changing OIDC clients.

use super::{
    CliError, Confirm, Console, Why,
    output::{Cell, Joined, report},
};
use crate::{
    Applied, GracePeriod, PUBLIC_BASE_URL, Reason,
    clients::{ClientSettings, InvalidSetting, OperatorSettings},
};
use clap::{Args, Subcommand};
use sourceorigin_common::{
    ClientId,
    admin::{ApprovedOrigin, Client, ClientDetail},
    clients::{
        BackchannelLogoutUri, ClientField, ClientKind, ClientRegistration, DisplayName,
        RedirectUri, RegistrationPolicy, RelatedOrigin,
    },
    config::{Origin, SecretReference},
    protocol::oauth::{GrantType, Scope},
};
use sourceorigin_crypto::ClientSecret;
use sourceorigin_database::StoredOidcClient;

/// Registering, inspecting and changing OIDC clients.
#[derive(Subcommand)]
pub(super) enum ClientCommand {
    /// Register a client. A confidential client's secret is printed once.
    Create(CreateClient),
    /// Register a client, or update it to match, with the secret its deployment
    /// generated: for clients a deployment manages, from its deployment job.
    /// Records nothing when the client already matches.
    Apply(ApplyClient),
    /// List every client, deleted ones included.
    List,
    /// Show a client's registration, its secrets' lifetimes and whether it has a
    /// registration access token.
    Show {
        /// The client's ID.
        id: ClientId,
    },
    /// Change a client's registration; what is not given keeps its value.
    Update(UpdateClient),
    /// Stop a client from authorizing and from getting tokens with any grant.
    Disable {
        /// The client's ID.
        id: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
        /// Confirmation.
        #[command(flatten)]
        confirm: Confirm,
    },
    /// Delete a client: it stops working at once, its refresh tokens, secrets and
    /// consents go, the devices signed in to it are signed out, and its ID can never
    /// be registered again.
    Delete {
        /// The client's ID.
        id: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
        /// Confirmation.
        #[command(flatten)]
        confirm: Confirm,
    },
    /// Let a disabled client work again.
    Enable {
        /// The client's ID.
        id: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Block a client: it is disabled, and its owner cannot enable it again
    /// until `unsuspend`.
    Suspend {
        /// The client's ID.
        id: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
        /// Confirmation.
        #[command(flatten)]
        confirm: Confirm,
    },
    /// Lift a client's suspension. It stays disabled until enabled.
    Unsuspend {
        /// The client's ID.
        id: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Print a new secret for a confidential client. Earlier secrets keep working
    /// during the grace period, while the client switches to the new one.
    RotateSecret {
        /// The client's ID.
        id: ClientId,
        /// How long earlier secrets keep working, e.g. 30m, 24h or 7d; 0 revokes them
        /// now, which asks first.
        #[arg(long, default_value = "24h")]
        grace: GracePeriod,
        /// Why.
        #[command(flatten)]
        why: Why,
        /// Confirmation, which `--grace 0` needs.
        #[command(flatten)]
        confirm: Confirm,
    },
    /// Revoke the registration access token of a client that registered itself:
    /// whoever holds it can no longer read, change or delete the registration, and
    /// the client can't get another one. The client keeps working.
    RevokeRegistrationAccess {
        /// The client's ID.
        id: ClientId,
        /// Why.
        #[command(flatten)]
        why: Why,
        /// Confirmation.
        #[command(flatten)]
        confirm: Confirm,
    },
    /// Approve, remove or list the origins whose pages may sign users in with
    /// their passkeys, without sending them to auth's pages.
    #[command(subcommand)]
    Origin(OriginCommand),
}

/// The origins approved for a client's pages to sign users in with passkeys,
/// which `/.well-known/webauthn` lists as `WebAuthn` related origins.
#[derive(Subcommand)]
pub(super) enum OriginCommand {
    /// Approve an origin. The client must be trusted and have a redirect URI on it,
    /// and approved origins may span at most 5 domains, as browsers honour.
    Add {
        /// The client's ID.
        id: ClientId,
        /// The origin, as browsers send it, e.g. `https://notes.example`.
        origin: RelatedOrigin,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Remove an origin: its pages stop signing users in.
    Remove {
        /// The client's ID.
        id: ClientId,
        /// The origin, as approved.
        origin: RelatedOrigin,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// List every approved origin.
    List,
}

impl OriginCommand {
    /// Runs this command as the operator at this terminal.
    async fn run(self, console: &Console) -> Result<(), CliError> {
        let Console {
            service,
            operator,
            out,
            ..
        } = console;
        match self {
            Self::Add { id, origin, why } => {
                let auth: Origin = PUBLIC_BASE_URL.parse()?;
                service
                    .approve_related_origin(operator, &id, &origin, auth.host(), why.reason)
                    .await?;
                out.info(format_args!("Approved {origin} for client {id}."))
            }
            Self::Remove { id, origin, why } => {
                service
                    .remove_related_origin(operator, &id, &origin, why.reason)
                    .await?;
                out.info(format_args!("Removed {origin} from client {id}."))
            }
            Self::List => out.emit(&service.list_related_origins(operator).await?[..]),
        }
    }
}

impl ClientCommand {
    /// Runs this command as the operator at this terminal. Each change commits
    /// with its event before anything is printed, so a script never captures a
    /// secret that was not stored.
    pub(super) async fn run(self, console: &Console) -> Result<(), CliError> {
        let Console {
            service,
            operator,
            out,
            ..
        } = console;
        match self {
            Self::Create(create) => {
                let (id, reason) = (create.id.clone(), create.why.reason.clone());
                let secret = service
                    .create_client(operator, &create.registration()?, reason)
                    .await?;
                match secret {
                    Some(secret) => Self::secret(console, &secret),
                    None => out.info(format_args!("Registered client {id}.")),
                }
            }
            Self::Apply(apply) => apply.run(console).await,
            Self::List => out.emit(&service.list_clients(operator).await?[..]),
            Self::Show { id } => out.emit(&service.client_detail(operator, &id).await?),
            Self::Update(update) => {
                let (id, reason) = (update.id.clone(), update.why.reason.clone());
                service
                    .update_client(operator, &id, reason, |client| update.apply(client))
                    .await?;
                out.info(format_args!("Updated client {id}."))
            }
            Self::Disable { id, why, confirm } => {
                confirm.ask(
                    out,
                    &format!("Disable client {id}: it stops working at once"),
                )?;
                service
                    .set_client_enabled(operator, &id, false, why.reason)
                    .await?;
                out.info(format_args!("Disabled client {id}."))
            }
            Self::Enable { id, why } => {
                service
                    .set_client_enabled(operator, &id, true, why.reason)
                    .await?;
                out.info(format_args!("Enabled client {id}."))
            }
            Self::Suspend { id, why, confirm } => {
                confirm.ask(
                    out,
                    &format!(
                        "Suspend client {id}: it stops working, and its owner cannot enable it"
                    ),
                )?;
                service
                    .set_client_suspended(operator, &id, true, why.reason)
                    .await?;
                out.info(format_args!("Suspended client {id}."))
            }
            Self::Unsuspend { id, why } => {
                service
                    .set_client_suspended(operator, &id, false, why.reason)
                    .await?;
                out.info(format_args!(
                    "Lifted the suspension of client {id}: it stays disabled until enabled."
                ))
            }
            Self::Delete { id, why, confirm } => {
                confirm.ask(
                    out,
                    &format!(
                        "Delete client {id}: it stops working at once, and its ID can never be reused"
                    ),
                )?;
                service.delete_client(operator, &id, why.reason).await?;
                out.info(format_args!("Deleted client {id}."))
            }
            Self::RotateSecret {
                id,
                grace,
                why,
                confirm,
            } => Self::rotate_secret(console, &id, grace, why.reason, &confirm).await,
            Self::RevokeRegistrationAccess { id, why, confirm } => {
                confirm.ask(
                    out,
                    &format!(
                        "Revoke client {id}'s registration access token: the client can no longer manage its registration, and can't get another token"
                    ),
                )?;
                service
                    .revoke_registration_access(operator, &id, why.reason)
                    .await?;
                out.info(format_args!(
                    "Revoked the registration access token of client {id}."
                ))
            }
            Self::Origin(command) => command.run(console).await,
        }
    }

    /// Gives client `id` a new secret for `reason`, earlier ones working for
    /// `grace`, once confirmed when `grace` revokes them at once.
    async fn rotate_secret(
        console: &Console,
        id: &ClientId,
        grace: GracePeriod,
        reason: Reason,
        confirm: &Confirm,
    ) -> Result<(), CliError> {
        if grace.duration().is_zero() {
            confirm.ask(
                &console.out,
                &format!(
                    "Rotate client {id}'s secret and revoke every earlier one now: the client stops signing users in until it uses the new one"
                ),
            )?;
        }
        let secret = console
            .service
            .rotate_client_secret(&console.operator, id, grace, reason)
            .await?;
        Self::secret(console, &secret)
    }

    /// Who manages `client`: its owner's account ID, a muted `operator` for
    /// operators' own, or a muted dash for any other client no account owns.
    fn owner(client: &Client) -> Cell {
        if client.owner_id.is_some() || client.created_via.by_operators() {
            Cell::owner(client.owner_id)
        } else {
            Cell::none()
        }
    }

    /// Prints a new secret alone on standard output, so scripts can capture it,
    /// and that it is shown only this once.
    fn secret(console: &Console, secret: &ClientSecret) -> Result<(), CliError> {
        console.out.single("secret", secret.expose())?;
        console
            .out
            .warning("Store this client secret now: it cannot be shown again.")
    }
}

report!([Client], self, out, {
    out.table(
        [
            "ID",
            "AUTH",
            "STATUS",
            "GRANTS",
            "TRUSTED",
            "PAR",
            "OWNER",
            "REGISTERED BY",
            "NAME",
        ],
        "No clients.",
        self.iter().map(|client| {
            [
                Cell::new(&client.id),
                Cell::new(client.token_endpoint_auth_method),
                client.status().into(),
                Cell::new(Joined(&client.grant_types, ",")),
                client.trusted.into(),
                client.require_pushed_authorization_requests.into(),
                ClientCommand::owner(client),
                Cell::new(client.created_via.registrant()),
                Cell::new(&client.display_name),
            ]
        }),
    )
});

report!(ClientDetail, self, out, {
    let client = &self.client;
    out.title(format_args!("{} ({})", client.display_name, client.id))?;
    let list = |items: &[String]| {
        if items.is_empty() {
            Cell::none()
        } else {
            Cell::new(Joined(items, ", "))
        }
    };
    out.fields(&[
        ("Kind", Cell::new(self.kind)),
        ("Status", client.status().into()),
        ("Owner", ClientCommand::owner(client)),
        ("Registered by", Cell::new(client.created_via.registrant())),
        (
            "Registration token",
            client.registration_token_id.map(Cell::new).into(),
        ),
        ("Redirect URIs", list(&client.redirect_uris)),
        ("Post-logout URIs", list(&client.post_logout_uris)),
        ("Scopes", list(&client.allowed_scopes)),
        ("Grant types", Cell::new(Joined(&client.grant_types, ", "))),
        ("Trusted", client.trusted.into()),
        ("Registration policy", Cell::new(client.registration_policy)),
        ("Registration access token", self.registration_access.into()),
        (
            "Requires PAR",
            client.require_pushed_authorization_requests.into(),
        ),
        (
            "Back-channel logout",
            client.backchannel_logout_uri.as_deref().into(),
        ),
        ("Created", self.created_at.into()),
        ("Updated", self.updated_at.into()),
        ("Last used", client.last_used_at.into()),
        ("Suspended", client.suspended_at.into()),
        ("Deleted", client.deleted_at.into()),
    ])?;
    out.section("Secrets")?;
    out.table(
        ["ID", "CREATED", "EXPIRES"],
        "No secrets.",
        self.secrets.iter().map(|secret| {
            [
                Cell::new(secret.id),
                secret.created_at.into(),
                secret.expires_at.into(),
            ]
        }),
    )
});

report!([ApprovedOrigin], self, out, {
    out.table(
        ["ORIGIN", "CLIENT", "APPROVED"],
        "No approved origins.",
        self.iter().map(|approved| {
            [
                Cell::new(&approved.origin),
                Cell::new(&approved.client_id),
                approved.approved_at.into(),
            ]
        }),
    )
});

/// The registration of a new client.
#[derive(Args)]
pub(super) struct CreateClient {
    /// The client's ID: 1 to 64 characters from A-Z, a-z, 0-9, '.', '_' and '-'.
    id: ClientId,
    /// The name consent screens show.
    #[arg(long)]
    name: DisplayName,
    /// An authorization callback, matched exactly, but for the port of a public
    /// client's `http://127.0.0.1/…` or `http://[::1]/…`; repeat for several. A
    /// public client may use a private-use scheme, such as
    /// `com.example.app:/callback`. A client with the authorization code grant
    /// needs at least one.
    #[arg(long = "redirect-uri")]
    redirect_uris: Vec<RedirectUri>,
    /// A page the browser may return to after logout; repeat for several.
    #[arg(long = "post-logout-uri")]
    post_logout_uris: Vec<RedirectUri>,
    /// A scope of Origin Auth's own the client may request, such as `openid`;
    /// repeat for several. Defaults to `openid`, `profile` and `email`, and
    /// `offline_access` for a confidential client. An API's scopes are granted
    /// with `resource grant`.
    #[arg(long = "scope")]
    scopes: Vec<Scope>,
    /// The client runs on a server and authenticates with a secret.
    #[arg(long)]
    confidential: bool,
    /// A grant the client may use at the token endpoint; repeat for several:
    /// `authorization_code`, `refresh_token`, which lets it receive refresh tokens
    /// when it requests `offline_access`,
    /// `urn:ietf:params:oauth:grant-type:device_code`, which signs devices
    /// without a browser in, and `client_credentials`, which gives a confidential
    /// client tokens for itself, with no user, for the resources it was granted.
    /// `urn:ietf:params:oauth:grant-type:token-exchange` lets a confidential
    /// API client exchange user tokens under another resource's delegation policy.
    /// Defaults to `authorization_code`, and `refresh_token` for a confidential
    /// client.
    #[arg(long = "grant-type")]
    grant_types: Vec<GrantType>,
    /// The client skips the consent screen. Only for first-party clients.
    #[arg(long)]
    trusted: bool,
    /// The client must push its authorization requests (RFC 9126), so none of
    /// their parameters travel through the browser.
    #[arg(long)]
    require_par: bool,
    /// Where auth posts a logout token when a session the client holds tokens from
    /// ends (OIDC Back-Channel Logout); HTTPS with a public address.
    #[arg(long)]
    backchannel_logout_uri: Option<BackchannelLogoutUri>,
    /// Why.
    #[command(flatten)]
    why: Why,
}

/// A client a deployment manages, as `client apply` makes it.
#[derive(Args)]
pub(super) struct ApplyClient {
    /// The registration, as `client create` takes it.
    #[command(flatten)]
    client: CreateClient,
    /// A confidential client's secret, at `file://PATH` or `env://NAME`: 32 random
    /// bytes in unpadded base64url, generated by its deployment. Never printed.
    #[arg(long, value_name = "REFERENCE")]
    secret: Option<SecretReference>,
    /// How long earlier secrets keep working once the secret changes, so the
    /// running deployment keeps signing in until it rolls out.
    #[arg(long, default_value = "1h")]
    grace: GracePeriod,
}

impl ApplyClient {
    /// Registers the client, or updates it to match, as the operator at this
    /// terminal, and says which it did.
    async fn run(self, console: &Console) -> Result<(), CliError> {
        let secret = self.secret()?;
        let id = self.client.id.clone();
        let reason = self.client.why.reason.clone();
        let registration = self.client.registration()?;
        let applied = console
            .service
            .apply_client(&console.operator, registration, secret, self.grace, reason)
            .await?;
        let applied = match applied {
            Applied::Registered => "registered",
            Applied::Updated => "updated",
            Applied::Unchanged => "unchanged",
        };
        console.out.info(format_args!("Client {id}: {applied}."))
    }

    /// Reads the given secret, if any.
    fn secret(&self) -> Result<Option<ClientSecret>, CliError> {
        self.secret
            .as_ref()
            .map(|reference| {
                ClientSecret::parse(reference.resolve()?.text()?).map_err(CliError::WeakSecret)
            })
            .transpose()
    }
}

impl CreateClient {
    /// The registration these options describe, or the first setting that is
    /// invalid.
    fn registration(self) -> Result<ClientRegistration, InvalidSetting> {
        let kind = if self.confidential {
            ClientKind::Confidential
        } else {
            ClientKind::Public
        };
        let settings = ClientSettings {
            display_name: self.name.as_str().to_owned(),
            redirect_uris: self.redirect_uris.iter().map(ToString::to_string).collect(),
            post_logout_uris: (self.post_logout_uris.iter())
                .map(ToString::to_string)
                .collect(),
            allowed_scopes: if self.scopes.is_empty() {
                kind.default_scopes().to_vec()
            } else {
                self.scopes
            },
            grant_types: if self.grant_types.is_empty() {
                kind.default_grant_types().to_vec()
            } else {
                self.grant_types
            },
            require_pushed_authorization_requests: self.require_par,
            backchannel_logout_uri: self.backchannel_logout_uri.map(|uri| uri.to_string()),
        };
        OperatorSettings {
            settings,
            trusted: self.trusted,
        }
        .registration(self.id, kind, RegistrationPolicy::Standard)
    }
}

/// Changes to a client's registration.
#[derive(Args)]
#[expect(
    clippy::struct_excessive_bools,
    reason = "Clap reads each `--x`/`--no-x` option pair into two flags."
)]
pub(super) struct UpdateClient {
    /// The client's ID.
    id: ClientId,
    /// A new name for consent screens.
    #[arg(long)]
    name: Option<DisplayName>,
    /// An authorization callback to add; repeat for several.
    #[arg(long = "add-redirect-uri")]
    add_redirect_uris: Vec<RedirectUri>,
    /// An authorization callback to remove, exactly as registered; repeat for several.
    #[arg(long = "remove-redirect-uri")]
    remove_redirect_uris: Vec<String>,
    /// A post-logout page to add; repeat for several.
    #[arg(long = "add-post-logout-uri")]
    add_post_logout_uris: Vec<RedirectUri>,
    /// A post-logout page to remove, exactly as registered; repeat for several.
    #[arg(long = "remove-post-logout-uri")]
    remove_post_logout_uris: Vec<String>,
    /// Replaces the scopes of Origin Auth's own the client may request; repeat
    /// for several.
    #[arg(long = "scope")]
    scopes: Vec<Scope>,
    /// Replaces the grants the client may use at the token endpoint; repeat for
    /// several. Without `refresh_token`, its refresh tokens stop working.
    #[arg(long = "grant-type")]
    grant_types: Vec<GrantType>,
    /// Skip the consent screen.
    #[arg(long, conflicts_with = "untrusted")]
    trusted: bool,
    /// Show the consent screen again.
    #[arg(long)]
    untrusted: bool,
    /// Require pushed authorization requests.
    #[arg(long, conflicts_with = "no_require_par")]
    require_par: bool,
    /// Accept authorization requests sent through the browser again.
    #[arg(long)]
    no_require_par: bool,
    /// Post logout tokens to this URI instead.
    #[arg(long, conflicts_with = "no_backchannel_logout_uri")]
    backchannel_logout_uri: Option<BackchannelLogoutUri>,
    /// Stop posting logout tokens to the client.
    #[arg(long)]
    no_backchannel_logout_uri: bool,
    /// `standard` lifts the limits of a client that registered itself without a
    /// token, so any setting may change, but trusting it also needs its
    /// registration access revoked; `open` sets them.
    #[arg(long)]
    registration_policy: Option<RegistrationPolicy>,
    /// Why.
    #[command(flatten)]
    why: Why,
}

impl UpdateClient {
    /// Applies the changes to `client`'s stored registration, which must still be
    /// valid where it is kept. Fails on the first setting that is not, or on a URI
    /// to remove that is not registered.
    fn apply(self, client: &StoredOidcClient) -> Result<ClientRegistration, CliError> {
        let settings = ClientSettings {
            display_name: (self.name.as_ref())
                .map_or(client.display_name.as_str(), DisplayName::as_str)
                .to_owned(),
            redirect_uris: Self::edit(
                &client.redirect_uris,
                &self.remove_redirect_uris,
                &self.add_redirect_uris,
            )?,
            post_logout_uris: Self::edit(
                &client.post_logout_uris,
                &self.remove_post_logout_uris,
                &self.add_post_logout_uris,
            )?,
            allowed_scopes: if self.scopes.is_empty() {
                Self::stored_scopes(client)?
            } else {
                self.scopes
            },
            grant_types: if self.grant_types.is_empty() {
                client.grant_types.clone()
            } else {
                self.grant_types
            },
            require_pushed_authorization_requests: self.require_par
                || (client.require_pushed_authorization_requests && !self.no_require_par),
            backchannel_logout_uri: match self.backchannel_logout_uri {
                Some(uri) => Some(uri.to_string()),
                None if self.no_backchannel_logout_uri => None,
                None => client.backchannel_logout_uri.clone(),
            },
        };
        let operator = OperatorSettings {
            settings,
            trusted: self.trusted || (client.trusted && !self.untrusted),
        };
        let policy = self
            .registration_policy
            .unwrap_or(client.registration_policy);
        Ok(operator.registration(client.id.clone(), client.kind, policy)?)
    }

    /// The scopes `client` is stored with, or the first that auth does not define.
    fn stored_scopes(client: &StoredOidcClient) -> Result<Vec<Scope>, InvalidSetting> {
        (client.allowed_scopes.iter())
            .map(|scope| {
                scope.parse().map_err(|error| {
                    InvalidSetting::new(
                        ClientField::AllowedScopes,
                        format!("stored scope {scope:?}: {error}"),
                    )
                })
            })
            .collect()
    }

    /// Removes `remove` from the `stored` URIs as written, so one registered under
    /// older rules can still be removed, then adds `add`.
    fn edit(
        stored: &[String],
        remove: &[String],
        add: &[RedirectUri],
    ) -> Result<Vec<String>, CliError> {
        if let Some(missing) = remove.iter().find(|uri| !stored.contains(uri)) {
            return Err(CliError::NotRegistered(missing.clone()));
        }
        let kept = stored.iter().filter(|uri| !remove.contains(uri)).cloned();
        Ok(kept.chain(add.iter().map(ToString::to_string)).collect())
    }
}
