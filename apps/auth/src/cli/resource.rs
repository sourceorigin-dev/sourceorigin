//! Registering, inspecting and changing the APIs registered as resources.

use super::{
    CliError, Confirm, Console, Why,
    output::{Cell, Joined, report},
};
use crate::{
    AdminError,
    resources::{ResourceEdit, ResourceRegistryError},
};
use clap::Subcommand;
use sourceorigin_common::{
    ClientId, ClientRef,
    admin::{Resource, ResourceDetail},
    clients::{DisplayName, ScopeDescription},
    protocol::resource::{ResourceIdentifier, ResourceScope},
    resources::Delegation,
};

/// Registering, inspecting and changing the APIs access tokens are issued for.
#[derive(Subcommand)]
pub(super) enum ResourceCommand {
    /// Register an API as a resource operators manage. Clients name it in the
    /// `resource` parameter, and its access tokens carry its identifier as `aud`.
    Create {
        /// The identifier: an absolute https URI, written as the API checks it,
        /// e.g. `https://notes.example/api`. It cannot change later.
        identifier: ResourceIdentifier,
        /// The name consent screens show.
        #[arg(long)]
        name: DisplayName,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// List every resource.
    List,
    /// Show a resource, with the scopes it defines and the clients it admits.
    Show {
        /// The resource's identifier.
        identifier: ResourceIdentifier,
    },
    /// Give a resource another name.
    Rename {
        /// The resource's identifier.
        identifier: ResourceIdentifier,
        /// The new name consent screens show.
        #[arg(long)]
        name: DisplayName,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Delete a resource: no client gets tokens for it any more, and every
    /// refresh token and consent for it ends.
    Delete {
        /// The resource's identifier.
        identifier: ResourceIdentifier,
        /// Why.
        #[command(flatten)]
        why: Why,
        /// Confirmation.
        #[command(flatten)]
        confirm: Confirm,
    },
    /// Define or remove the scopes of a resource.
    #[command(subcommand)]
    Scope(ScopeCommand),
    /// Let a client ask for a resource's tokens, with these scopes of it, which
    /// replace any it could request before.
    Grant {
        /// The client's ID.
        client: ClientId,
        /// The resource's identifier.
        identifier: ResourceIdentifier,
        /// A scope of the resource the client may request; repeat for several.
        /// With none, its tokens for the resource carry only Origin Auth's own
        /// scopes.
        #[arg(long = "scope")]
        scopes: Vec<ResourceScope>,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Set the confidential client that represents this API, or clear it.
    Bind {
        /// The API's identifier.
        identifier: ResourceIdentifier,
        /// A confidential client managed by the same owner.
        #[arg(required_unless_present = "clear")]
        client: Option<ClientId>,
        /// Remove the binding so this API can no longer exchange or introspect tokens.
        #[arg(long, conflicts_with = "client")]
        clear: bool,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Allow a source API to act for users at a target API, or revoke that mapping.
    /// Between APIs of different owners, it waits for `answer`.
    Delegate {
        /// The API receiving the original token.
        from: ResourceIdentifier,
        /// The required scope on that token.
        from_scope: ResourceScope,
        /// The API accepting delegated access.
        to: ResourceIdentifier,
        /// The scope delegated there.
        to_scope: ResourceScope,
        /// Remove this permission.
        #[arg(long)]
        revoke: bool,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Accept, as the source API, a delegation the target API's owner offers it,
    /// or decline it. Declining removes it, accepted or not.
    Answer {
        /// The API receiving the original token, which the offer is for.
        from: ResourceIdentifier,
        /// The required scope on that token.
        from_scope: ResourceScope,
        /// The API offering delegated access.
        to: ResourceIdentifier,
        /// The scope offered there.
        to_scope: ResourceScope,
        /// Decline the offer instead of accepting it.
        #[arg(long)]
        decline: bool,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// End a client's access to a resource, with its refresh tokens for it.
    Revoke {
        /// The client's ID.
        client: ClientId,
        /// The resource's identifier.
        identifier: ResourceIdentifier,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
}

/// The scopes a resource defines, which clients given them may request for it.
#[derive(Subcommand)]
pub(super) enum ScopeCommand {
    /// Define a scope of a resource, or describe it anew.
    Add {
        /// The resource's identifier.
        identifier: ResourceIdentifier,
        /// The scope, as clients request it, e.g. `notes:read`.
        scope: ResourceScope,
        /// What it lets a client do, as the consent screen says it to the user,
        /// e.g. "Read your notes".
        #[arg(long)]
        description: ScopeDescription,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Exclude a sensitive scope from token exchange, or allow mappings to it again.
    Sensitivity {
        /// The resource's identifier.
        identifier: ResourceIdentifier,
        /// The scope, as defined.
        scope: ResourceScope,
        /// Whether exchange must exclude this scope.
        #[arg(action = clap::ArgAction::Set)]
        sensitive: bool,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Remove a scope from a resource, and from what every client may request of
    /// it. A refresh token that holds it is refused at its next use.
    Remove {
        /// The resource's identifier.
        identifier: ResourceIdentifier,
        /// The scope, as defined.
        scope: String,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
}

impl ScopeCommand {
    /// The resource, edit, reason and success message for a scope command.
    fn edit(self) -> (ResourceIdentifier, ResourceEdit, Why, &'static str) {
        match self {
            Self::Add {
                identifier,
                scope,
                description,
                why,
            } => (
                identifier,
                ResourceEdit::PutScope(scope, description),
                why,
                "Defined the scope of",
            ),
            Self::Remove {
                identifier,
                scope,
                why,
            } => (
                identifier,
                ResourceEdit::RemoveScope(scope),
                why,
                "Removed the scope from",
            ),
            Self::Sensitivity {
                identifier,
                scope,
                sensitive,
                why,
            } => (
                identifier,
                ResourceEdit::Sensitivity(scope, sensitive),
                why,
                "Updated scope sensitivity for",
            ),
        }
    }
}

impl ResourceCommand {
    /// Runs this command as the operator at this terminal. Each change commits
    /// with its event before anything is printed.
    pub(super) async fn run(self, console: &Console) -> Result<(), CliError> {
        let (service, operator, out) = (&console.service, &console.operator, &console.out);
        let (identifier, edit, why, done) = match self {
            Self::Create {
                identifier,
                name,
                why,
            } => {
                service
                    .create_resource(operator, &identifier, &name, why.reason)
                    .await?;
                return out.info(format_args!("Registered resource {identifier}."));
            }
            Self::List => return out.emit(&service.list_resources(operator).await?[..]),
            Self::Show { identifier } => {
                let found = service.find_resource(operator, &identifier).await?;
                return out.emit(&service.resource_detail(operator, found.id).await?);
            }
            Self::Delete {
                identifier,
                why,
                confirm,
            } => {
                confirm.ask(
                    out,
                    &format!(
                        "Delete resource {identifier}: every refresh token and consent for it ends"
                    ),
                )?;
                let found = service.find_resource(operator, &identifier).await?;
                service
                    .delete_resource(operator, found.id, why.reason)
                    .await?;
                return out.info(format_args!("Deleted resource {identifier}."));
            }
            Self::Rename {
                identifier,
                name,
                why,
            } => (identifier, ResourceEdit::Rename(name), why, "Renamed"),
            Self::Scope(change) => change.edit(),
            Self::Grant {
                client,
                identifier,
                scopes,
                why,
            } => (
                identifier,
                ResourceEdit::Grant(client, scopes),
                why,
                "Granted the client access to",
            ),
            Self::Bind {
                identifier,
                client,
                why,
                ..
            } => (
                identifier,
                ResourceEdit::Bind(client),
                why,
                "Updated API client for",
            ),
            Self::Delegate {
                from,
                from_scope,
                to,
                to_scope,
                revoke,
                why,
            } => {
                let mapping = Delegation {
                    source: from,
                    from_scope,
                    to_scope,
                };
                let edit = ResourceEdit::Delegate { mapping, revoke };
                (to, edit, why, "Updated delegation for")
            }
            Self::Answer {
                from,
                from_scope,
                to,
                to_scope,
                decline,
                why,
            } => {
                service.find_resource(operator, &from).await?;
                let found = service.find_resource(operator, &to).await;
                let target = found.map_err(|error| match error {
                    AdminError::Resource(ResourceRegistryError::Unknown) => {
                        ResourceRegistryError::UnknownApi(to).into()
                    }
                    error => error,
                })?;
                let edit = ResourceEdit::Answer {
                    target: target.id,
                    from_scope,
                    to_scope,
                    accept: !decline,
                };
                (from, edit, why, "Answered a delegation for")
            }
            Self::Revoke {
                client,
                identifier,
                why,
            } => (
                identifier,
                ResourceEdit::Revoke(client),
                why,
                "Revoked the client's access to",
            ),
        };
        let found = service.find_resource(operator, &identifier).await?;
        service
            .edit_resource(operator, found.id, edit, why.reason)
            .await?;
        out.info(format_args!("{done} resource {identifier}."))
    }
}

report!([Resource], self, out, {
    out.table(
        ["IDENTIFIER", "NAME", "OWNER", "REGISTERED"],
        "No resources.",
        self.iter().map(|resource| {
            [
                Cell::new(&resource.identifier),
                Cell::new(&resource.display_name),
                Cell::owner(resource.owner.as_ref()),
                resource.created_at.into(),
            ]
        }),
    )
});

report!(ResourceDetail, self, out, {
    let resource = &self.resource;
    out.title(format_args!(
        "{} ({})",
        resource.display_name, resource.identifier
    ))?;
    out.fields(&[
        ("ID", Cell::new(resource.id)),
        ("Owner", Cell::owner(resource.owner.as_ref())),
        (
            "API client",
            resource
                .client
                .as_ref()
                .map(ClientRef::name_and_id)
                .map(Cell::new)
                .into(),
        ),
        ("Registered", resource.created_at.into()),
        ("Changed", resource.updated_at.into()),
    ])?;
    out.section("Scopes")?;
    out.table(
        ["SCOPE", "DESCRIPTION", "SENSITIVE"],
        "No scopes.",
        self.scopes.iter().map(|scope| {
            [
                Cell::new(&scope.name),
                Cell::new(&scope.description),
                scope.sensitive.into(),
            ]
        }),
    )?;
    out.section("Incoming delegations")?;
    out.table(
        [
            "SOURCE",
            "NAME",
            "OWNER",
            "FROM SCOPE",
            "TO SCOPE",
            "ACCEPTED",
        ],
        "No delegations.",
        self.delegations.iter().map(|incoming| {
            let mapping = &incoming.mapping;
            [
                Cell::new(&mapping.source),
                Cell::new(&incoming.source),
                Cell::owner(incoming.terms.owner.as_ref()),
                Cell::new(&mapping.from_scope),
                Cell::new(&mapping.to_scope),
                incoming.accepted.into(),
            ]
        }),
    )?;
    out.section("Outgoing delegations")?;
    out.table(
        [
            "TARGET",
            "NAME",
            "OWNER",
            "FROM SCOPE",
            "TO SCOPE",
            "ACCEPTED",
        ],
        "No delegations.",
        self.outgoing.iter().map(|outgoing| {
            let offer = &outgoing.offer;
            [
                Cell::new(&offer.target),
                Cell::new(&outgoing.target),
                Cell::owner(outgoing.terms.owner.as_ref()),
                Cell::new(&offer.from_scope),
                Cell::new(&offer.to_scope),
                outgoing.accepted.into(),
            ]
        }),
    )?;
    out.section("Clients with access")?;
    out.table(
        ["CLIENT", "SCOPES", "SINCE"],
        "No clients.",
        self.access.iter().map(|access| {
            [
                Cell::new(access.client.name_and_id()),
                Cell::new(Joined(&access.scopes, " ")),
                access.granted_at.into(),
            ]
        }),
    )
});
