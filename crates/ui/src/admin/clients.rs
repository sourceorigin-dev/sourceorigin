//! The OIDC clients: their list, one client's page, the form registering or
//! changing one, and rotating its secret. They build on the
//! developer console's pieces: its settings form, with the inputs only
//! operators fill in added, its status badges, and its secrets.

use super::{
    Action, Badge, Change, REASON, badge, confirm, data_table, moment, reason_input, refused_action,
};
use crate::{
    clients::{
        ClientDraft, ClientRow, Revealed, SecretRow, choice, client_form, client_status,
        secret_panel, secrets_list,
    },
    developers::{SecretsState, app_secrets},
    form::Checkbox,
    icons::Icon,
    layout::{Destination, Group, alert_notice, page_head},
};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use sourceorigin_common::{
    UserId,
    admin::{Client, ClientResource, ScimDeprovision, ScimTarget},
    clients::{ClientKind, ClientStatus},
};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// A client in the list, and its page.
#[derive(Clone, Debug)]
pub struct AdminClientRow<'a> {
    /// The client.
    pub client: &'a Client,
    /// Its page.
    pub href: String,
}

impl<'a> From<&'a AdminClientRow<'a>> for Destination<'a> {
    /// The client as the dashboard's search finds it: by its name, beside its
    /// ID, and by its ID.
    fn from(row: &'a AdminClientRow<'a>) -> Self {
        let id = row.client.id.as_str();
        Self {
            group: Group::Clients,
            icon: Icon::Client,
            title: if row.client.display_name.is_empty() {
                id.into()
            } else {
                row.client.display_name.as_str().into()
            },
            trail: id.into(),
            terms: "".into(),
            href: row.href.as_str().into(),
        }
    }
}

/// A client's settings as the dashboard's form sends them: an owner's, then its
/// trust, which only administrators and operators choose, and the reason.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct OperatorDraft {
    /// What an owner chooses too.
    #[serde(flatten)]
    pub draft: ClientDraft,
    /// Whether it skips the consent screen.
    #[serde(default)]
    pub trusted: Checkbox,
    /// Whether an openly registered client's limits are lifted, so it may be
    /// changed as any other client.
    #[serde(default)]
    pub lift_open_limits: Checkbox,
    /// Why it is registered or changed, as typed.
    #[serde(default)]
    pub reason: String,
}

impl OperatorDraft {
    /// `client`'s settings as they are, `trusted` or not: its standard scopes
    /// checked.
    #[must_use]
    pub fn of(client: &ClientRow<'_>, trusted: bool) -> Self {
        Self {
            draft: ClientDraft::from(client),
            trusted: Checkbox(trusted),
            lift_open_limits: Checkbox(false),
            reason: String::new(),
        }
    }
}

/// A client an operator registers: the ID they choose, its kind and settings.
#[derive(Clone, Debug, Default, PartialEq, Eq, Deserialize)]
pub struct NewClientForm {
    /// Its ID, as typed.
    pub id: String,
    /// Its kind, which the form's radio group chooses: confidential when the form
    /// sends none, as the group starts there.
    #[serde(default)]
    pub kind: Option<ClientKind>,
    /// Its settings.
    #[serde(flatten)]
    pub settings: OperatorDraft,
}

impl NewClientForm {
    /// The kind the form's radio group starts at.
    pub const DEFAULT_KIND: ClientKind = ClientKind::Confidential;

    /// Its kind.
    #[must_use]
    pub fn kind(&self) -> ClientKind {
        self.kind.unwrap_or(Self::DEFAULT_KIND)
    }
}

/// What a client form registers or changes.
#[derive(Clone, Copy, Debug)]
pub enum Registration<'a> {
    /// A new client, with the ID typed and the kind chosen.
    New {
        /// The ID typed.
        id: &'a str,
        /// The kind chosen.
        kind: ClientKind,
    },
    /// The settings of the client named so.
    Edit {
        /// Its name.
        name: &'a str,
        /// Whether it registered itself openly, so its limits may be lifted.
        open: bool,
    },
}

impl Registration<'_> {
    /// Its page's title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::New { .. } => "Register a client",
            Self::Edit { .. } => "Client settings",
        }
    }

    /// The page's title, what the form does, if it says, and its button.
    fn words(self) -> (String, Option<&'static str>, &'static str) {
        match self {
            Self::New { .. } => (
                self.title().to_owned(),
                Some("A client operators manage. Its ID can never change or be registered again."),
                "Register",
            ),
            Self::Edit { name, .. } => (format!("{name} · {}", self.title()), None, "Save changes"),
        }
    }
}

/// The page registering or changing a client, posting to `action`: the
/// console's settings form showing `settings`, with the ID and kind of a client
/// not registered yet, and the inputs only operators fill in. `refusal` says why
/// the last attempt was refused.
#[component]
pub async fn client_registration<'a>(
    /// The client being registered or changed.
    registration: Registration<'a>,
    /// The settings the form holds.
    settings: &'a OperatorDraft,
    /// Where the form posts.
    action: &'a str,
    #[into]
    #[default]
    /// Why the last attempt was refused, if it was.
    refusal: Option<&'a str>,
) -> Result<impl View> {
    let (title, tip, label) = registration.words();
    let (id, kind, open) = match registration {
        Registration::New { id, kind } => (Some(id), Some(kind), false),
        Registration::Edit { open, .. } => (None, None, open),
    };
    Ok(view! {
        page_head(title: title, tip: tip)
        alert_notice(message: refusal)
        client_form(
            action: action,
            change: (),
            draft: &settings.draft,
            kind: kind,
            label: label,
            head: view! {
                if let Some(id) = id {
                    <label>
                        "Client ID"
                        <input name="id" value=(id) maxlength="64" required="" autocomplete="off" aria-describedby="client-id-help">
                    </label>
                    <small class="field-help" id="client-id-help">
                        "1 to 64 characters from A–Z, a–z, 0–9, “.”, “_” and “-”. It never changes."
                    </small>
                }
            },
            choice(
                name: "trusted",
                checked: settings.trusted.0,
                label: view! { "Trusted" },
                detail: view! {
                    "Skips the consent screen, and its pages may sign users in with their passkeys on approved origins. Only for SourceOrigin's own apps."
                },
            )
            if open {
                choice(
                    name: "lift_open_limits",
                    checked: settings.lift_open_limits.0,
                    label: view! { "Lift open registration limits" },
                    detail: view! {
                        "It registered itself without a token, so it stays public, untrusted, with the authorization code grant and the openid, profile and email scopes alone, and no API may give it access. Lift the limits to change any setting."
                    },
                )
            }
            reason_input(label: REASON, value: settings.reason.as_str())
        )
    })
}

/// The changes the dashboard makes to a client that is not deleted, each by its
/// page.
#[derive(Clone, Debug)]
pub struct ClientChanges {
    /// Its settings.
    pub settings: String,
    /// Disabling or enabling it, by its status; none while it is suspended.
    pub status: Option<Action>,
    /// Suspending it, or lifting its suspension.
    pub suspension: Action,
    /// Deleting it.
    pub delete: Action,
    /// Rotating a confidential client's secret.
    pub secret: Option<String>,
}

/// One client, as its page shows it.
#[derive(Clone, Debug)]
pub struct ClientPage<'a> {
    /// The client, as the console shows it.
    pub client: ClientRow<'a>,
    /// Whether it skips the consent screen.
    pub trusted: bool,
    /// Whether it registered itself openly, and keeps open registration's limits.
    pub open: bool,
    /// The resources it may request tokens for, beside itself.
    pub resources: &'a [ClientResource],
    /// The account that manages it, and its page; none for operators'.
    pub owner: Option<(UserId, String)>,
    /// When it was registered.
    pub created_at: DateTime<Utc>,
    /// When its registration last changed.
    pub updated_at: DateTime<Utc>,
    /// A confidential client's secrets, oldest first.
    pub secrets: &'a [SecretRow],
    /// Its approved origins, as browsers send them, and the pages removing them.
    pub origins: Vec<(&'a str, String)>,
    /// The page approving an origin, or why it cannot be done.
    pub approve: Result<String, &'a str>,
    /// The changes the dashboard makes to it, unless it is deleted.
    pub changes: Option<ClientChanges>,
    /// Where its accounts are pushed over SCIM.
    pub scim: ScimSection<'a>,
}

/// A client's SCIM target on its page, and the changes the dashboard makes to it.
#[derive(Clone, Debug)]
pub struct ScimSection<'a> {
    /// The target, if the client has one.
    pub target: Option<&'a ScimTarget>,
    /// The changes the dashboard makes to it, while the client and the target
    /// exist.
    pub changes: Option<ScimChanges>,
}

/// The changes the dashboard makes to a client's SCIM target.
#[derive(Clone, Debug)]
pub struct ScimChanges {
    /// Syncing it, while it is enabled.
    pub sync: Action,
    /// Disabling or enabling it, by whether it is enabled.
    pub status: Action,
    /// Removing it.
    pub remove: Action,
}

/// The OIDC clients, each linking its page, with the page registering a client
/// at `new`.
#[component]
pub async fn client_list<'a>(
    /// The clients.
    rows: &'a [AdminClientRow<'a>],
    /// Where a client is registered.
    new: &'a str,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: "Clients",
            tip: Some("Applications that sign users in with Origin Auth."),
            actions: view! {
                <a class="button" href=(new)>"Register a client"</a>
            },
        )
        <section class="card">
            data_table(
                headings: &["name", "ID", "managed by", "status", ""],
                empty: "No client is registered.",
                filled: !rows.is_empty(),
                for row in rows {
                    let client = row.client;
                    <tr>
                        <td>
                            <a href=(row.href.as_str())>
                                (if client.display_name.is_empty() { "Deleted client" } else { client.display_name.as_str() })
                            </a>
                        </td>
                        <td><code>(client.id.as_str())</code></td>
                        <td>(if client.owner_id.is_some() { "An account" } else { "Operators" })</td>
                        <td>listed_status(client: client)</td>
                        <td class="right">
                            if client.trusted { <span class="badge">"Trusted"</span> }
                        </td>
                    </tr>
                }
            )
        </section>
    })
}

/// A listed client's status, as a badge.
#[component]
async fn listed_status<'a>(
    /// The client.
    client: &'a Client,
) -> Result<impl View> {
    let shown = match client.status() {
        ClientStatus::Enabled => Badge::new("ok", "Enabled"),
        ClientStatus::Suspended { .. } => Badge::new("danger", "Suspended"),
        ClientStatus::Deleted { .. } => Badge::new("neutral", "Deleted"),
        ClientStatus::Disabled => Badge::new("warning", "Disabled"),
    };
    Ok(view! { badge(shown: shown) })
}

/// One client's page as of `now`: what it is, why it does not sign users in,
/// if it does not, its changes, a confidential client's secrets, and the
/// origins its pages sign users in on.
#[component]
pub async fn client_page<'a>(
    /// The client.
    page: &'a ClientPage<'a>,
    /// The time the page is as of.
    now: DateTime<Utc>,
) -> Result<impl View> {
    let client = page.client;
    let title = if client.name.is_empty() {
        client.id.as_str()
    } else {
        client.name
    };
    Ok(view! {
        page_head(
            title: title,
            id: Some(client.id.as_str()),
            actions: view! {
                if let ClientStatus::Deleted { .. } = client.status {
                    <span class="badge neutral">"Deleted"</span>
                } else {
                    client_status(client: client)
                }
                if page.trusted { " " <span class="badge">"Trusted"</span> }
            },
        )
        match client.status {
            ClientStatus::Deleted { at } => {
                <p class="notice">"Deleted on " moment(at: at) ". Its ID is never registered again."</p>
            },
            ClientStatus::Suspended { at } => {
                <p class="notice error">
                    "Suspended on " moment(at: at) ": it cannot sign users in, and its owner cannot enable it."
                </p>
            },
            ClientStatus::Disabled => {
                <p class="notice warning">"Disabled: it cannot sign users in until it is enabled."</p>
            },
            ClientStatus::Enabled => {},
        }
        <section class="card" aria-labelledby="registration-heading">
            <header><h2 id="registration-heading">"Registration"</h2></header>
            <div class="body">
                client_facts(page: page)
                if let Some(changes) = &page.changes {
                    client_actions(client: client, changes: changes)
                }
            </div>
        </section>
        if client.kind == ClientKind::Confidential {
            <section class="card" aria-labelledby="secrets-heading">
                <header>
                    <h2 id="secrets-heading">"Client secrets " <span class="count">(page.secrets.len().to_string())</span></h2>
                    if let Some(rotate) = page.changes.as_ref().and_then(|changes| changes.secret.as_deref()) {
                        <a class="button secondary small" href=(rotate)>"Rotate the secret"</a>
                    }
                </header>
                secrets_list(secrets: page.secrets, now: now)
            </section>
        }
        <section class="card" aria-labelledby="origins-heading">
            <header>
                <h2 id="origins-heading">"Passkey sign-in"</h2>
                if let Ok(href) = &page.approve {
                    <a class="button secondary small" href=(href.as_str())>(Change::ApproveOrigin.title())</a>
                }
            </header>
            <div class="body">
                <p class="help">
                    "The origins whose pages sign users in with their Origin Account passkeys, without sending them to Origin Auth's pages."
                    if let Err(reason) = &page.approve { " " (*reason) }
                </p>
            </div>
            if page.origins.is_empty() {
                <p class="empty">"No origin is approved."</p>
            } else {
                <ul class="list">
                    for (origin, remove) in &page.origins {
                        <li>
                            <div class="text"><code>(*origin)</code></div>
                            <a class="button secondary small" href=(remove.as_str()) aria-label=(format!("Remove {origin}"))>"Remove"</a>
                        </li>
                    }
                </ul>
            }
        </section>
        scim_card(section: &page.scim)
    })
}

/// Where a client's accounts are pushed over SCIM: the target `section` shows,
/// how its last request went, and the changes the dashboard makes to it. A
/// client without one says how an operator sets it, as only the CLI takes its
/// token.
#[component]
async fn scim_card<'a>(
    /// The target and its changes.
    section: &'a ScimSection<'a>,
) -> Result<impl View> {
    Ok(view! {
        <section class="card" aria-labelledby="scim-heading">
            <header>
                <h2 id="scim-heading">"SCIM provisioning"</h2>
                if let Some(target) = section.target {
                    if target.enabled {
                        <span class="badge">"Enabled"</span>
                    } else {
                        <span class="badge neutral">"Disabled"</span>
                    }
                }
            </header>
            <div class="body">
                if let Some(target) = section.target {
                    if let Some(error) = &target.last_error {
                        <p class=(if target.enabled { "notice warning" } else { "notice error" })>
                            "The last request failed: " (error.as_str())
                            if !target.enabled { ". Fix the token with the CLI's scim set, or enable provisioning, then sync." }
                        </p>
                    }
                    <dl class="facts">
                        <dt>"Endpoint"</dt><dd><code>(target.base_url.as_str()) "/Users"</code></dd>
                        <dt>"When access ends"</dt>
                        <dd>(match target.deprovision {
                            ScimDeprovision::Deactivate => "The app's user is deactivated",
                            ScimDeprovision::Delete => "The app's user is deleted",
                        })</dd>
                        <dt>"Provisioned accounts"</dt><dd>(target.provisioned.to_string())</dd>
                        <dt>"Last success"</dt>
                        <dd>
                            if let Some(at) = target.last_success_at { moment(at: at) } else { "Never" }
                        </dd>
                        <dt>"Set"</dt><dd>moment(at: target.created_at)</dd>
                        <dt>"Changed"</dt><dd>moment(at: target.updated_at)</dd>
                    </dl>
                    if let Some(changes) = &section.changes {
                        <div class="row actions">
                            if target.enabled {
                                confirm(action: &changes.sync, change: Change::SyncScim)
                                confirm(action: &changes.status, change: Change::DisableScim)
                            } else {
                                refused_action(label: "Sync", reason: "Enable provisioning first.")
                                confirm(action: &changes.status, change: Change::EnableScim)
                            }
                            confirm(action: &changes.remove, change: Change::RemoveScim)
                        </div>
                    }
                } else {
                    <p class="help">
                        "Origin Auth can create, update and deactivate the app's users over SCIM 2.0 for every account that consents to it. An operator sets the app's endpoint and token with "
                        <code>"auth-service scim set"</code> "."
                    </p>
                }
            </div>
        </section>
    })
}

/// A confidential client's secrets on `page`, the client named `name`: the
/// developer console's, the one a rotation just made, once, then the lifetimes
/// of its `secrets` as of `now`, and rotating, with the grace `state` chose and
/// the `reason` typed. `refusal` says why the last rotation was refused.
#[component]
pub async fn client_secrets<'a>(
    /// The page the secrets belong on.
    page: &'a str,
    /// The client's name.
    name: &'a str,
    /// The client's secrets.
    secrets: &'a [SecretRow],
    /// The time lifetimes are counted from.
    now: DateTime<Utc>,
    /// The secret a rotation just made, if any.
    state: &'a SecretsState,
    /// What the reason field holds.
    reason: &'a str,
    #[into]
    #[default]
    /// Why the last attempt was refused, if it was.
    refusal: Option<&'a str>,
) -> Result<impl View> {
    Ok(view! {
        page_head(title: format!("{name} · Client secrets"))
        alert_notice(message: refusal)
        app_secrets(page: page, secrets: secrets, now: now, state: state, confirmed: true, reason: reason)
    })
}

/// A client just registered: its first `secret`, shown once, then its `page`.
#[component]
pub async fn client_created<'a>(
    /// The first secret.
    secret: &'a Revealed,
    /// The client's page.
    page: &'a str,
) -> Result<impl View> {
    Ok(view! {
        secret_panel(secret: secret, page: page, next: page)
    })
}

/// What `page`'s client is: how it signs users in, who manages it, its settings
/// and when it was registered, changed and last used.
#[component]
async fn client_facts<'a>(
    /// The client.
    page: &'a ClientPage<'a>,
) -> Result<impl View> {
    let client = page.client;
    Ok(view! {
        <dl class="facts">
            <dt>"Kind"</dt><dd>(client.kind_name())</dd>
            <dt>"Authentication"</dt><dd><code>(client.kind.auth_method().as_str())</code></dd>
            <dt>"Managed by"</dt>
            <dd>
                if let Some((owner, href)) = &page.owner {
                    <a href=(href.as_str())>"Account " <code>(owner.to_string())</code></a>
                } else {
                    "Operators"
                }
            </dd>
            <dt>"Redirect URIs"</dt>
            <dd>
                for uri in client.redirect_uris {
                    <div><code>(uri.as_str())</code></div>
                }
                if client.redirect_uris.is_empty() { "None" }
            </dd>
            <dt>"After sign-out"</dt>
            <dd>
                for uri in client.post_logout_uris {
                    <div><code>(uri.as_str())</code></div>
                }
                if client.post_logout_uris.is_empty() { "None" }
            </dd>
            <dt>"Back-channel logout"</dt>
            <dd>
                if let Some(uri) = client.backchannel_logout_uri {
                    <code>(uri)</code>
                } else {
                    "Not told"
                }
            </dd>
            <dt>"Scopes"</dt><dd><code>(client.allowed_scopes.join(" "))</code></dd>
            <dt>"Resources"</dt>
            <dd>
                for access in page.resources {
                    <div><code>(access.resource.as_str())</code>": "<code>(access.scopes.join(" "))</code></div>
                }
                if page.resources.is_empty() { "None" }
            </dd>
            <dt>"Grant types"</dt>
            <dd><code>(client.grant_types.iter().map(|grant| grant.as_str()).collect::<Vec<_>>().join(" "))</code></dd>
            <dt>"Pushed requests"</dt><dd>(if client.require_pushed_authorization_requests { "Required" } else { "Optional" })</dd>
            <dt>"Consent screen"</dt><dd>(if page.trusted { "Skipped: trusted" } else { "Shown" })</dd>
            <dt>"Registration limits"</dt><dd>(if page.open { "Open: public, sign-in scopes only, no API access, until lifted" } else { "None" })</dd>
            <dt>"Registered"</dt><dd>moment(at: page.created_at)</dd>
            <dt>"Changed"</dt><dd>moment(at: page.updated_at)</dd>
            <dt>"Last used"</dt>
            <dd>
                if let Some(at) = client.last_used_at {
                    moment(at: at)
                } else {
                    "Never"
                }
            </dd>
        </dl>
    })
}

/// The `changes` the dashboard makes to `client`: its settings, then disabling
/// or enabling it, suspending it or lifting its suspension, and deleting it.
#[component]
async fn client_actions<'a>(
    /// The client.
    client: ClientRow<'a>,
    /// The changes the dashboard makes to it.
    changes: &'a ClientChanges,
) -> Result<impl View> {
    Ok(view! {
        <div class="row actions">
            <a class="button secondary small" href=(changes.settings.as_str())>"Edit settings"</a>
            match &changes.status {
                Some(action) if client.status == ClientStatus::Enabled => confirm(action: action, change: Change::DisableClient),
                Some(action) => confirm(action: action, change: Change::EnableClient),
                None => refused_action(label: "Enable", reason: "Lift the suspension first."),
            }
            if let ClientStatus::Suspended { .. } = client.status {
                confirm(action: &changes.suspension, change: Change::UnsuspendClient)
            } else {
                confirm(action: &changes.suspension, change: Change::SuspendClient)
            }
            confirm(action: &changes.delete, change: Change::DeleteClient)
        </div>
    })
}
