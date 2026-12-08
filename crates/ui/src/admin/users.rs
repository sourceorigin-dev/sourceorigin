//! Account search and one account's page.

use super::{
    Action, Change, EventRow, Target, account_status, confirm, data_table, event_rows,
    message_fields, moment,
};
use crate::{
    Query,
    clients::copy,
    email::{Mail, email_preview},
    form::{Precision, time},
    icons::{Icon, icon},
    layout::{
        AvatarSize, Destination, Group, Label, Pager, Who, alert_notice, avatar, info, navigation,
        page_head, pager, private_address,
    },
    recovery::{Recovery, RecoveryStage},
    settings::{
        Audience, ConnectedAppRow, ConnectedAppsState, EmailRow, EmailsState, ProfilePages,
        ProfileState, ProviderRow, SignInState, addresses, connected_apps, known_devices,
        profile_settings, sign_in_methods,
    },
};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    AccountStatus, AuthenticationMethod,
    admin::{Session, User, UserDetail},
};
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

/// The account search's query.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct UserSearch {
    /// An account ID, or part of a handle, display name or email, ignoring case.
    /// Empty matches every account.
    #[serde(default)]
    pub q: String,
    /// The page wanted, counting from 1; the first when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub page: Option<u32>,
    /// Whether only the accounts that administer Origin Auth match.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub administrators: bool,
}

impl Query for UserSearch {}

/// The form sending an account a message, as typed: the dashboard checks it,
/// so a mistake is explained beside the form.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageUser {
    /// The email's subject: one line, up to 150 characters.
    #[serde(default)]
    pub subject: String,
    /// Its text: up to 20,000 characters, paragraphs separated by blank lines.
    #[serde(default)]
    pub body: String,
    /// What the button pressed asks for.
    #[serde(default)]
    pub intent: MessageIntent,
}

/// What a message form's button asks for.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum MessageIntent {
    /// Show the email as it will be sent, which needs no confirmation.
    #[default]
    Preview,
    /// Change the text again, keeping what was typed.
    Edit,
    /// Send it, which needs the dashboard's recent passkey confirmation.
    Send,
}

/// An account found by a search, and the link to its page.
#[derive(Clone, Debug)]
pub struct UserRow<'a> {
    /// The account.
    pub user: &'a User,
    /// Whether it administers Origin Auth.
    pub administrator: bool,
    /// Its page.
    pub href: String,
    /// Where its profile picture is served, if it has one.
    pub picture: Option<String>,
}

impl UserRow<'_> {
    /// The account, as an avatar shows it.
    pub(crate) fn who(&self) -> Who<'_> {
        Who {
            name: &self.user.display_name,
            handle: self.user.handle.as_str(),
            picture: self.picture.as_deref(),
            administrator: self.administrator,
        }
    }
}

impl<'a> From<&'a UserRow<'a>> for Destination<'a> {
    /// The account as the dashboard's search finds it: by its handle, beside its
    /// display name, and by its ID.
    fn from(row: &'a UserRow<'a>) -> Self {
        Self {
            group: Group::Accounts,
            icon: Icon::Profile,
            title: format!("@{}", row.user.handle).into(),
            trail: row.user.display_name.as_str().into(),
            terms: row.user.id.to_string().into(),
            href: row.href.as_str().into(),
            confirms: false,
        }
    }
}

/// One of an account's sessions, and the change ending it, unless the account is
/// out of the dashboard's reach.
#[derive(Clone, Debug)]
pub struct SessionRow<'a> {
    /// The session.
    pub session: &'a Session,
    /// Ending it.
    pub revoke: Option<Action>,
}

/// Which accounts the Users page lists, as its filter names them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum UserFilter {
    /// Every account.
    All,
    /// Only those that administer Origin Auth.
    Administrators,
}

impl Label for UserFilter {
    fn label(self) -> &'static str {
        match self {
            Self::All => "All",
            Self::Administrators => "Administrators",
        }
    }
}

/// The account search: the accounts `q` found, by handle, and the `pages`
/// through them, with the `filters` listing every account or only the
/// administrators, `filter` the one applied. The top bar holds the search
/// form; `invite` links the page inviting someone.
#[component]
pub async fn user_search<'a>(
    /// What was searched for.
    q: &'a str,
    /// The filter applied.
    filter: UserFilter,
    /// Each filter's page of the same search.
    filters: &'a [(UserFilter, &'a str)],
    /// The accounts found.
    rows: &'a [UserRow<'a>],
    /// The pages through them.
    pages: &'a Pager,
    /// Where someone is invited.
    invite: &'a str,
) -> Result<impl View> {
    let total = pages.paging.total;
    Ok(view! {
        page_head(
            title: "Users",
            mark: view! {
                <span class="count">(total.to_string())</span>
                info(text: "Search by handle, name, email or ID in the bar above.")
            },
            lead: (!q.is_empty()).then(|| format!("Matching “{q}”")),
            actions: view! {
                navigation(label: "Accounts listed", class: "segmented", links: filters, current: filter)
                <a data-confirm-first="" class="button secondary" href=(invite)>"Invite someone"</a>
            },
        )
        <section class="card">
            data_table(
                headings: &["handle", "name", "role", "status", "created"],
                empty: "No account matches.",
                filled: !rows.is_empty(),
                for row in rows {
                    <tr>
                        <td><a class="mono" href=(row.href.as_str())>(format!("@{}", row.user.handle))</a></td>
                        <td>
                            <span class="row nowrap">
                                avatar(who: row.who(), size: AvatarSize::Small)
                                (row.user.display_name.as_str())
                            </span>
                        </td>
                        <td>
                            if row.administrator {
                                <span class="badge admin"><span class="dot"></span>"Admin"</span>
                            } else {
                                <span class="muted">"User"</span>
                            }
                        </td>
                        <td>account_status(status: row.user.status)</td>
                        <td>moment(at: row.user.created_at)</td>
                    </tr>
                }
            )
        </section>
        pager(pages: pages, what: "accounts")
    })
}

/// The changes to an account, which the dashboard has only for an account that
/// does not administer Origin Auth: the short ones confirm on the account's page, the
/// rest have pages of their own.
#[derive(Clone, Copy, Debug)]
pub struct AccountPages<'a> {
    /// Disabling, enabling or restoring it, by its status.
    pub status: &'a Action,
    /// Scheduling its deletion, while it is active.
    pub delete: &'a Action,
    /// Ending every session.
    pub revoke_sessions: &'a Action,
    /// Starting a recovery.
    pub recover: &'a str,
    /// Undoing its recovery.
    pub undo_recovery: &'a str,
    /// Giving it a new handle.
    pub handle: &'a str,
    /// Giving it a new display name.
    pub display_name: &'a str,
}

/// Where an account's page leads without changing anything, and where the rows
/// of its sections open and post their changes.
#[derive(Clone, Copy, Debug)]
pub struct AccountLinks<'a> {
    /// Sending it a message.
    pub message: &'a str,
    /// Its security history, as its owner sees it.
    pub history: &'a str,
    /// Its inbox, as its owner sees it.
    pub notifications: &'a str,
    /// All its events.
    pub all_events: &'a str,
    /// Its profile picture.
    pub profile: &'a str,
    /// Its passkeys and social sign-in.
    pub sign_in: &'a str,
    /// Its email addresses.
    pub emails: &'a str,
    /// The apps that keep access to it.
    pub apps: &'a str,
}

/// One account, as its page shows it.
#[derive(Clone, Copy, Debug)]
pub struct AccountView<'a> {
    /// The account.
    pub detail: &'a UserDetail,
    /// Where its profile picture is, while it shows one.
    pub picture: Option<&'a str>,
    /// Whether it stored a picture, which shows nowhere while it is not active.
    pub stored: bool,
    /// Its recovery, while one can still be undone.
    pub recovery: Option<&'a Recovery>,
    /// Its addresses, primary first.
    pub emails: &'a [EmailRow<'a>],
    /// The apps that keep access to it.
    pub apps: &'a [ConnectedAppRow<'a>],
    /// Its sessions.
    pub sessions: &'a [SessionRow<'a>],
    /// Its latest events.
    pub recent: &'a [EventRow<'a>],
}

impl AccountView<'_> {
    /// The account, as an avatar shows it.
    fn who(&self) -> Who<'_> {
        Who {
            name: &self.detail.user.display_name,
            handle: self.detail.user.handle.as_str(),
            picture: self.picture,
            administrator: self.detail.administrator,
        }
    }

    /// What the passkey dialog calls the account: its handle, then its ID.
    fn named(&self) -> String {
        format!("{} ({})", self.detail.user.handle, self.detail.user.id)
    }

    /// Whether a recovery may start: the account is active, and none is in
    /// probation. A link not yet used is replaced by a new one.
    fn recoverable(&self) -> bool {
        self.detail.user.status == AccountStatus::Active
            && !self
                .recovery
                .is_some_and(|recovery| matches!(recovery.stage, RecoveryStage::Probation { .. }))
    }
}

/// What an account's page offers about administrator rights.
#[derive(Clone, Copy, Debug)]
pub enum Rights<'a> {
    /// Granting them, to an active account that holds none.
    Grant(&'a Action),
    /// Revoking them.
    Revoke(&'a Action),
    /// Revoking them, which the service would refuse, for the reason given.
    Refused(&'a str),
    /// Nothing: an account that cannot sign in, or is being recovered, is
    /// granted none.
    Unavailable,
}

/// Which rows of an account's page are open, as the query of their section's
/// address names them, and the reason typed into the change just refused,
/// which that row's form shows again.
#[derive(Clone, Debug, Default)]
pub struct AccountRows {
    /// The open dialog of its profile.
    pub profile: ProfileState,
    /// The open row of its passkeys and social sign-in.
    pub sign_in: SignInState,
    /// The open row of its addresses.
    pub emails: EmailsState,
    /// The open row of its connected apps.
    pub apps: ConnectedAppsState,
    /// The reason last typed.
    pub reason: String,
}

/// One account's page: who it is, what may be done to it, its profile and its
/// ways in, each changed from its own row, then its sessions, the browsers and
/// apps it knows, and its latest events. The `pages` change it, or say why
/// nothing does: an administrator's account shows the same, to read only. Its
/// `rights` are granted or revoked from its actions. The `rows` say which row
/// is open, and `refusal` why the change just posted was refused, if it was,
/// which the profile's dialog says itself while it is open.
#[component]
pub async fn user_page<'a>(
    /// The account.
    account: AccountView<'a>,
    /// Where the page leads, and where its sections post.
    links: AccountLinks<'a>,
    /// The pages that change it, or why there are none.
    pages: Result<AccountPages<'a>, &'a str>,
    /// What the page offers about administrator rights.
    rights: Rights<'a>,
    /// Which rows are open.
    rows: &'a AccountRows,
    #[into]
    #[default]
    /// Why the last attempt was refused, if it was.
    refusal: Option<&'a str>,
) -> Result<impl View> {
    let detail = account.detail;
    let named = account.named();
    let audience = match pages {
        Ok(_) => Audience::Administrator {
            reason: rows.reason.as_str(),
        },
        Err(_) => Audience::Reader,
    };
    let providers: Vec<_> = detail
        .identities
        .iter()
        .map(|identity| ProviderRow {
            provider: identity.provider,
            identity: Some(identity),
            enabled: true,
        })
        .collect();
    let in_profile = rows.profile.open.is_some();
    Ok(view! {
        part(account_head(account: account))
        alert_notice(message: refusal.filter(|_| !in_profile))
        part(account_actions(account: account, pages: pages, rights: rights, message: links.message, named: named.as_str()))
        columns(
            first: view! {
                part(
                    profile_settings(
                        page: links.profile,
                        who: account.who(),
                        stored: account.stored,
                        changeable_at: None,
                        state: &rows.profile,
                        audience: audience,
                        pages: pages.ok().map(|pages| ProfilePages { display_name: pages.display_name, handle: pages.handle }),
                        alert: refusal.filter(|_| in_profile),
                    )
                )
                part(
                    addresses(
                        page: links.emails,
                        emails: account.emails,
                        state: &rows.emails,
                        audience: audience,
                        sends: false,
                    )
                )
            },
            sign_in_methods(
                page: links.sign_in,
                passkeys: &detail.passkeys,
                providers: &providers,
                state: &rows.sign_in,
                audience: audience,
                android: false,
                recovery: account.recovery,
            )
        )
        part(session_list(sessions: account.sessions, revoke: pages.ok().map(|pages| pages.revoke_sessions), account: named.as_str(), handle: detail.user.handle.as_str()))
        columns(
            first: view! { known_devices(known: &detail.known_devices) },
            connected_apps(page: links.apps, rows: account.apps, state: &rows.apps, audience: audience)
        )
        part(
            <section class="card">
                <header>
                    <h2>"Recent events"</h2>
                    <span class="row">
                        <a href=(links.history)>"Security history"</a>
                        <a href=(links.notifications)>"Notifications"</a>
                        <a href=(links.all_events)>"All events"</a>
                    </span>
                </header>
                event_rows(rows: account.recent)
            </section>
        )
    })
}

/// A part of [`user_page`], as `child`: the page holds each part as a child,
/// which keeps its future small.
#[component]
async fn part(
    /// The part.
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! { (child) })
}

/// Two columns of cards, side by side on a wide window: those of `first`, then
/// those of `child`. Each column holds its cards as a child, which keeps the
/// page's future small.
#[component]
async fn columns(
    /// The first column's cards.
    #[into]
    first: Child<'_>,
    /// The second column's cards.
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <div class="two">
            <div class="stack">(first)</div>
            <div class="stack">(child)</div>
        </div>
    })
}

/// The opening of [`user_page`]: the account's name with its states as
/// badges, then its handle, its ID, which a button copies, and when it was
/// created. A purge that keeps failing says so below.
#[component]
async fn account_head<'a>(
    /// The account.
    account: AccountView<'a>,
) -> Result<impl View> {
    let detail = account.detail;
    let user = &detail.user;
    let unused = match account.recovery.map(|recovery| recovery.stage) {
        Some(RecoveryStage::Open { expires_at }) => format!(
            "Its link was not used yet. It works until {}.",
            Precision::Minute.write(expires_at)
        ),
        Some(RecoveryStage::Probation { .. }) | None => String::new(),
    };
    Ok(view! {
        <div class="page-head account">
            <div>
                <h1>
                    (user.display_name.as_str())
                    " " account_status(status: user.status)
                    if detail.administrator {
                        " " <span class="badge admin"><span class="dot"></span>"Administrator"</span>
                    }
                    match account.recovery.map(|recovery| recovery.stage) {
                        Some(RecoveryStage::Open { .. }) => {
                            " " <span class="badge warning">"Recovery link sent"</span>
                            info(text: unused.as_str())
                        },
                        Some(RecoveryStage::Probation { settles_at, .. }) => {
                            " " <span class="badge warning">"In recovery until " time(at: settles_at, precision: Precision::Day)</span>
                            info(text: "Its link added a passkey, which signs in but confirms no change until then. Until then, the recovery can be undone.")
                        },
                        None => {},
                    }
                    if let Some(deletion) = &detail.deletion {
                        " " <span class="badge warning">"Purged after " time(at: deletion.purge_after, precision: Precision::Day)</span>
                    }
                </h1>
                <p class="lead">
                    <span class="mono">(format!("@{}", user.handle))</span>
                    <span class="row nowrap">
                        <code id="account-id">(user.id.to_string())</code>
                        copy(target: "account-id", label: "account ID")
                    </span>
                    <span>"Created " time(at: user.created_at, precision: Precision::Day)</span>
                </p>
            </div>
        </div>
        if let Some(failure) = detail.deletion.as_ref().and_then(|deletion| deletion.failure.as_ref()) {
            <p class="notice warning">
                icon(kind: Icon::Warning)
                <span class="text">
                    (format!("Its purge failed {} time{}. The next attempt is ", failure.attempts, if failure.attempts == 1 { "" } else { "s" }))
                    moment(at: failure.next_attempt_at)
                    ". Last error: "
                    <code>(failure.last_error.as_str())</code>
                </span>
            </p>
        }
    })
}

/// What may be done to an account, in one row: sending it a message, which
/// even an administrator's account takes, since it changes nothing; starting a
/// recovery, or undoing the one in progress, while each applies; granting or
/// revoking its administrator `rights`; and, at the end, disabling, deleting,
/// enabling or restoring it, by its status. Without `pages`, the row says why
/// nothing changes the account. The passkey dialog names the account as `named`.
#[component]
async fn account_actions<'a>(
    /// The account.
    account: AccountView<'a>,
    /// The pages that change it, or why there are none.
    pages: Result<AccountPages<'a>, &'a str>,
    /// What the row offers about administrator rights.
    rights: Rights<'a>,
    /// Where a message is sent to it.
    message: &'a str,
    /// What the account is called in the dialogs.
    named: &'a str,
) -> Result<impl View> {
    let target = Some(named);
    Ok(view! {
        <section class="card toolbar" aria-label="Actions">
            <a class="button secondary small" href=(message)>icon(kind: Icon::Send) "Send a message"</a>
            if let Ok(pages) = pages {
                if account.recoverable() || account.recovery.is_some() {
                    <span class="divider"></span>
                }
                if account.recoverable() {
                    <a data-confirm-first="" data-confirming=(Change::Recover.confirming(target)) class="button secondary small" href=(pages.recover)>(Change::Recover.label())</a>
                }
                if account.recovery.is_some() {
                    <a data-confirm-first="" data-confirming=(Change::UndoRecovery.confirming(target)) class="button secondary small" href=(pages.undo_recovery)>(Change::UndoRecovery.label())</a>
                }
            }
            match rights {
                Rights::Grant(grant) => {
                    <span class="divider"></span>
                    confirm(action: grant, change: Change::GrantAdministrator, target: target)
                },
                Rights::Revoke(revoke) => {
                    <span class="divider"></span>
                    confirm(action: revoke, change: Change::RevokeAdministrator, target: target)
                },
                Rights::Refused(reason) => {
                    <span class="divider"></span>
                    <button type="button" class="danger small" disabled="" data-tip=(reason)>(Change::RevokeAdministrator.label())</button>
                },
                Rights::Unavailable => {},
            }
            match pages {
                Ok(pages) => {
                    <span class="end">
                        match account.detail.user.status {
                            AccountStatus::Active => {
                                confirm(action: pages.status, change: Change::Disable, target: target)
                                confirm(action: pages.delete, change: Change::Delete, target: target)
                            },
                            AccountStatus::Disabled => {
                                confirm(action: pages.status, change: Change::Enable, target: target)
                            },
                            AccountStatus::Deleting => {
                                confirm(action: pages.status, change: Change::Restore, target: target)
                            },
                        }
                    </span>
                },
                Err(reason) => {
                    <span class="end muted">icon(kind: Icon::Lock) (reason)</span>
                },
            }
        </section>
    })
}

/// An account's `sessions`, each with the change ending it, and the one ending
/// them all, `revoke`, unless nothing changes the account. The passkey dialog
/// names the `account` when ending them all, and each session by the account's
/// `handle`.
#[component]
async fn session_list<'a>(
    /// The account's sessions.
    sessions: &'a [SessionRow<'a>],
    /// Ending them all, if the account can be changed.
    revoke: Option<&'a Action>,
    /// The account's ID, for the passkey dialog.
    account: &'a str,
    /// The account's handle, for the passkey dialog.
    handle: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <section class="card">
            <header>
                <h2>"Sessions " <span class="count">(sessions.len().to_string())</span></h2>
                if let Some(revoke) = revoke.filter(|_| !sessions.is_empty()) {
                    confirm(action: revoke, change: Change::RevokeSessions, target: account)
                }
            </header>
            data_table(
                headings: &["signed in", "methods", "last seen", "expires", ""],
                empty: "No active session.",
                filled: !sessions.is_empty(),
                for row in sessions {
                    <tr>
                        <td>moment(at: row.session.authenticated_at)</td>
                        <td>
                            (row.methods())
                            if let Some(client) = &row.session.client_id {
                                <br><small>"device of " <code>(client.as_str())</code></small>
                            }
                            if let Some(dashboard) = row.session.dashboard.first() {
                                <br><small>"dashboard, used " moment(at: dashboard.last_used_at)</small>
                            }
                        </td>
                        <td>moment(at: row.session.last_seen_at)</td>
                        <td>moment(at: row.session.expires_at)</td>
                        <td class="right">
                            if let Some(revoke) = &row.revoke {
                                let session = format!("{handle}, session ({})", row.session.id);
                                confirm(action: revoke, change: Change::RevokeSession, target: session.as_str())
                            }
                        </td>
                    </tr>
                }
            )
        </section>
    })
}

/// A message's email, as it will be sent.
#[derive(Clone, Copy, Debug)]
pub struct MessagePreview<'a> {
    /// The email.
    pub email: &'a Mail,
    /// The account's primary verified address, which it is emailed to, if the
    /// account has one.
    pub address: Option<&'a str>,
}

/// A message to the account `handle`, `form` as typed, with a link `back` to
/// the account's page and why the last attempt was refused, if it was. Without
/// a `preview`, the form writing it, whose button shows its email; with one,
/// that email, with buttons sending it, which needs the dashboard's passkey
/// confirmation, and changing its text again.
#[component]
pub async fn message_page<'a>(
    /// The handle of the account written to.
    handle: &'a str,
    /// Where the account's page is.
    back: &'a str,
    /// The values the form holds.
    form: &'a MessageUser,
    #[into]
    #[default]
    /// The account, if it was found.
    target: Option<Target<'a>>,
    #[into]
    #[default]
    /// The email as it will be sent, if one is shown.
    preview: Option<MessagePreview<'a>>,
    #[into]
    #[default]
    /// Why the last attempt was refused, if it was.
    refusal: Option<&'a str>,
) -> Result<impl View> {
    let change = Change::Message;
    let named = target.map(Target::text);
    let confirming = change.confirming(named.as_deref());
    Ok(view! {
        page_head(title: change.title(), lead: format!("To @{handle}. {}", change.description()))
        alert_notice(message: refusal)
        <section class="card">
            <form class="stack" method="post" data-submit-once="" data-unconfirmed="" data-confirming=(confirming.as_str())>
                match preview {
                    None => {
                        message_fields(subject: form.subject.as_str(), body: form.body.as_str(), autofocus: true)
                        <div class="row actions">
                            <button name="intent" value="preview">"Preview the email"</button>
                            <a class="button secondary" href=(back)>"Cancel"</a>
                        </div>
                    },
                    Some(preview) => {
                        <input type="hidden" name="subject" value=(form.subject.as_str())>
                        <input type="hidden" name="body" value=(form.body.as_str())>
                        <dl class="facts">
                            <dt>"To"</dt><dd>(format!("@{handle}"))</dd>
                            <dt>"Subject"</dt><dd>(form.subject.as_str())</dd>
                            <dt>"Emailed to"</dt>
                            <dd>
                                match preview.address {
                                    Some(address) => private_address(address: address),
                                    None => "Nobody: the account has no primary verified address. Its owner finds it in their inbox.",
                                }
                            </dd>
                        </dl>
                        email_preview(mail: preview.email)
                        if let Some(target) = target {
                            <p class="target">
                                <strong>(target.name)</strong>
                                if let Some(id) = target.id {
                                    " " <code>(id)</code>
                                }
                            </p>
                        }
                        <div class="row actions">
                            <button name="intent" value="send" data-confirms="">(change.button())</button>
                            <button class="secondary" name="intent" value="edit">"Edit"</button>
                            <a class="button secondary" href=(back)>"Cancel"</a>
                        </div>
                    },
                }
            </form>
        </section>
    })
}

impl SessionRow<'_> {
    /// How the session signed in, in words.
    fn methods(&self) -> String {
        self.session
            .methods
            .iter()
            .map(|method| match method {
                AuthenticationMethod::Passkey => "passkey",
                AuthenticationMethod::Federation => "social",
            })
            .collect::<Vec<_>>()
            .join(", ")
    }
}
