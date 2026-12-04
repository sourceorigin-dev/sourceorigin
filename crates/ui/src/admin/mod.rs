//! The admin dashboard at admin.sourceorigin.dev: the frame of its pages, each page's
//! view, and auth's page handing an administrator off to it.
//!
//! The pages render the views of `sourceorigin_common::admin`, as the service returns
//! them, with the links their handler resolves. Each change has its own page: a
//! `GET` shows its form, and only that form's `POST` makes the change, so a link,
//! even with a query, never changes anything. A passkey confirmation happens on
//! auth's handoff page, [`handoff_proof`], where a page that needs one sends the
//! browser, and which says what it confirms; then the browser comes back.

/// The alerts administrators are shown.
mod alerts;
/// The Analytics page: charts of what the analytics database counts.
mod analytics;
/// Announcements to accounts.
mod announcements;
/// The audit chain's state and its checkpoints.
mod audit;
/// The OIDC clients, one client, and registering and changing them.
mod clients;
/// The outbound delivery queue.
mod deliveries;
/// Domain events, in words.
mod events;
/// Accounts whose handle is reserved, and releasing a handle.
mod handles;
/// Signing keys.
mod keys;
/// The lists: administrators and invitations.
mod lists;
/// What needs attention, and what the service is doing now.
mod overview;
/// An account's recent recoveries.
mod recoveries;
/// The APIs registered as resources.
mod resources;
/// One trace's spans and log lines.
mod traces;
/// Account search and one account.
mod users;

pub use alerts::{AlertCard, alert_list, alert_update_fields, previous_alerts};
pub use analytics::{
    AnalyticsPage, AnalyticsReport, BrowserError, SlowPage, SlowRoute, StoredTable, admin_analytics,
};
pub use announcements::{
    AdminAnnouncementRow, AnnouncementAudience, DraftActions, DraftAnnouncement, DraftIntent,
    FoundAccount, SendAnnouncement, announcement_form, announcement_list, announcement_page,
};
pub use audit::audit_page;
pub use clients::{
    AdminClientRow, ClientChanges, ClientPage, NewClientForm, OperatorDraft, Registration,
    client_created, client_list, client_page, client_registration, client_secrets,
};
pub use deliveries::{DeliveryRow, delivery_list};
pub use events::{EventRow, event_list, event_page, event_rows};
pub use handles::{
    HandlesPage, ReleasedRow, ReservationRow, ReservedHolder, handle_list, reserved_handle_choice,
};
pub use keys::{SigningKeyRow, signing_key_list, signing_key_rotation};
pub use lists::{
    AdministratorRow, InvitationRow, administrator_list, grant_search, invitation_created,
    invitation_list,
};
pub use overview::{AdminOverview, Measure, Problem, admin_overview};
pub use recoveries::{RecoveryKey, RecoveryRow, recovery_list};
pub use resources::{AdminResourceRow, ResourcePage, resource_list, resource_page};
pub use traces::{Millis, TraceCut, TraceLog, TracePage, TraceReport, TraceSpan, admin_trace};
pub use users::{
    AccountPages, MessageIntent, MessagePreview, MessageUser, SessionRow, UserRow, UserSearch,
    message_page, user_page, user_search,
};

use crate::{
    Query,
    form::{Precision, time},
    icons::{Icon, icon},
    layout::{
        Crumb, Destination, Health, Label, NavGroup, NavItem, Policies, Preferences, Search,
        SearchPage, Searchable, Shell, Shortcut, Spot, Who, alert_notice, page_head, shell,
    },
    settings::{Tab as SettingsTab, settings_tabs},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{AccountStatus, TraceId, admin::EventSearch};
use topcoat::{
    Result,
    view::{Child, View, class, component, view},
};

/// What the dashboard asks auth's handoff page for, which always asks for a
/// passkey: the `state` its cookie binds the handoff to, the dashboard path to
/// go on to, and what the passkey confirms.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct HandoffQuery {
    /// The state, which only the dashboard's cookie in the asking browser holds.
    pub state: String,
    /// The dashboard path to go on to.
    pub return_to: String,
    /// What the passkey confirms, a [`Confirming`] the dashboard sealed for this
    /// state and path: the page says it only once auth has opened it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confirming: Option<String>,
}

impl Query for HandoffQuery {}

/// What the handoff page's form posts once a passkey proved the handoff: the
/// handoff, and the proof, which the passkey script fills in.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct HandoffProof {
    /// The handoff.
    #[serde(flatten)]
    pub handoff: HandoffQuery,
    /// The passkey's assertion, as the passkey script encodes it.
    #[serde(default)]
    pub assertion: String,
}

/// What a handoff's passkey confirms, as the dashboard names it and auth's
/// handoff page says it: the change the page it goes on to makes, and what that
/// acts on.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Confirming {
    /// The change, as its page titles it, such as "Disable this account".
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub change: Option<String>,
    /// What it acts on, as people call it, such as an account's handle.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// The ID of what it acts on.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
}

impl Query for Confirming {}

impl Confirming {
    /// What confirming `change`, made to `target`, confirms, or `None` when the
    /// page names neither.
    #[must_use]
    pub fn of(change: Option<Change>, target: Option<Target<'_>>) -> Option<Self> {
        (change.is_some() || target.is_some()).then(|| Self {
            change: change.map(|change| change.title().to_owned()),
            name: target.map(|target| target.name.to_owned()),
            id: target.and_then(|target| target.id).map(str::to_owned),
        })
    }
}

impl Query for EventSearch {}

/// A page of the dashboard, as the sidebar lists them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tab {
    /// What needs attention, and what the service is doing now.
    Overview,
    /// What the analytics database counts, as charts.
    Analytics,
    /// Accounts.
    Users,
    /// Who administers Origin Auth.
    Administrators,
    /// Signup invitations.
    Invitations,
    /// Reserved handles, and releasing one.
    Handles,
    /// The OIDC clients.
    Clients,
    /// The APIs registered as resources.
    Resources,
    /// Domain events.
    Events,
    /// The outbound delivery queue.
    Deliveries,
    /// The keys signing tokens.
    SigningKeys,
    /// The tamper-evident audit chain.
    Audit,
    /// Announcements to accounts.
    Announcements,
    /// What needs an administrator's attention.
    Alerts,
}

impl Tab {
    /// Its icon in the sidebar.
    const fn icon(self) -> Icon {
        match self {
            Self::Overview => Icon::Home,
            Self::Analytics => Icon::Chart,
            Self::Users => Icon::Users,
            Self::Administrators => Icon::Shield,
            Self::Invitations => Icon::Invitation,
            Self::Handles => Icon::At,
            Self::Clients => Icon::Client,
            Self::Resources => Icon::Code,
            Self::Events => Icon::Events,
            Self::Deliveries => Icon::Send,
            Self::SigningKeys => Icon::Key,
            Self::Audit => Icon::Audit,
            Self::Announcements => Icon::Megaphone,
            Self::Alerts => Icon::Warning,
        }
    }

    /// The group the sidebar lists it in.
    const fn group(self) -> TabGroup {
        match self {
            Self::Overview | Self::Analytics => TabGroup::Home,
            Self::Users | Self::Administrators | Self::Invitations | Self::Handles => {
                TabGroup::Accounts
            }
            Self::Clients | Self::Resources => TabGroup::Apps,
            Self::Events | Self::Deliveries | Self::Announcements => TabGroup::Activity,
            Self::SigningKeys | Self::Alerts | Self::Audit => TabGroup::Security,
        }
    }
}

/// A group of the sidebar's tabs, which its label heads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum TabGroup {
    /// The overview, where the dashboard opens, and the analytics.
    Home,
    /// Who holds an account, and who may make one.
    Accounts,
    /// The clients signing people in, and the APIs they call.
    Apps,
    /// What happened, and what was sent.
    Activity,
    /// The keys, what needs attention, and the proof of the history.
    Security,
}

impl TabGroup {
    /// Every group, in the sidebar's order.
    const ALL: [Self; 5] = [
        Self::Home,
        Self::Accounts,
        Self::Apps,
        Self::Activity,
        Self::Security,
    ];

    /// Its label in the sidebar, which also names its navigation. The overview
    /// has none: the dashboard's own name names its navigation.
    const fn label(self) -> Option<&'static str> {
        match self {
            Self::Home => None,
            Self::Accounts => Some("accounts"),
            Self::Apps => Some("apps"),
            Self::Activity => Some("activity"),
            Self::Security => Some("security"),
        }
    }
}

impl Label for Tab {
    /// Its name.
    fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Analytics => "Analytics",
            Self::Users => "Users",
            Self::Administrators => "Administrators",
            Self::Invitations => "Invitations",
            Self::Handles => "Handles",
            Self::Clients => "Clients",
            Self::Resources => "Resources",
            Self::Events => "Events",
            Self::Deliveries => "Deliveries",
            Self::SigningKeys => "Signing keys",
            Self::Audit => "Audit",
            Self::Announcements => "Announcements",
            Self::Alerts => "Alerts",
        }
    }
}

impl Searchable for Tab {
    fn icon(self) -> Icon {
        Self::icon(self)
    }

    fn terms(self) -> &'static str {
        match self {
            Self::Overview => "home health status attention summary",
            Self::Analytics => {
                "charts statistics traffic requests latency sign-ins funnel passkeys storage clickhouse"
            }
            Self::Users => "accounts people members search",
            Self::Administrators => "admins rights roles operators",
            Self::Invitations => "invites signup links codes",
            Self::Handles => "usernames reserved released trademark",
            Self::Clients => "oidc oauth apps applications relying parties",
            Self::Resources => "apis audiences scopes resource servers access",
            Self::Events => "logs activity feed history domain events",
            Self::Deliveries => "outbound queue emails webhooks backchannel logout retries",
            Self::SigningKeys => "jwks jwt tokens keys rotation",
            Self::Audit => "audit chain tamper integrity checkpoints verify",
            Self::Announcements => "broadcast news emails everyone messages",
            Self::Alerts => "warnings incidents problems attention",
        }
    }
}

/// A change the dashboard's top bar finds, which acts on no account or client
/// and so has one page: auth decides, for every admin operation, whether it is
/// one, and links it by its route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchAction {
    /// Granting administrator rights.
    GrantAdministrator,
    /// Creating an invitation.
    Invite,
    /// Reserving a handle.
    ReserveHandle,
    /// Registering a client operators manage.
    RegisterClient,
    /// Registering a resource operators manage.
    RegisterResource,
    /// Publishing a new signing key.
    RotateSigningKey,
    /// Sealing the signing keys again under the current key-encryption key.
    RewrapSigningKeys,
    /// Drafting an announcement.
    DraftAnnouncement,
}

impl SearchAction {
    /// The tab its page belongs to.
    const fn tab(self) -> Tab {
        match self {
            Self::GrantAdministrator => Tab::Administrators,
            Self::Invite => Tab::Invitations,
            Self::ReserveHandle => Tab::Handles,
            Self::RegisterClient => Tab::Clients,
            Self::RegisterResource => Tab::Resources,
            Self::RotateSigningKey | Self::RewrapSigningKeys => Tab::SigningKeys,
            Self::DraftAnnouncement => Tab::Announcements,
        }
    }

    /// What search finds it by, and whether its page confirms first.
    const fn spot(self) -> Spot {
        match self {
            Self::GrantAdministrator => {
                Change::GrantAdministrator.spot("add admin promote make administrator")
            }
            Self::Invite => Change::Invite.spot("create invitation new signup link email send"),
            Self::ReserveHandle => {
                Change::ReserveHandle.spot("block keep protect username trademark")
            }
            Self::RegisterClient => Spot::action(
                "Register a client",
                "new client create oidc oauth app application",
                true,
            ),
            Self::RegisterResource => {
                Change::RegisterResource.spot("new resource api audience create scopes")
            }
            Self::RotateSigningKey => Change::RotateSigningKey.spot("new key jwks rotate"),
            Self::RewrapSigningKeys => {
                Change::RewrapSigningKeys.spot("reseal kek key-encryption key encryption rewrap")
            }
            Self::DraftAnnouncement => {
                Change::DraftAnnouncement.spot("draft write send broadcast email everyone")
            }
        }
    }

    /// The result linking `href`, its page.
    fn destination(self, href: &str) -> Destination<'static> {
        let tab = self.tab();
        Destination::spot(tab.label(), tab.icon(), href.to_owned(), self.spot())
    }
}

/// What every dashboard page's frame shows.
#[derive(Clone, Copy, Debug)]
pub struct Dashboard<'a> {
    /// The page's name, in the crumb.
    pub title: Crumb<'a>,
    /// Where the brand links: the overview.
    pub home: &'a str,
    /// The signed-in administrator, if the browser is signed in.
    pub administrator: Option<Who<'a>>,
    /// The signed-in administrator's account settings, on auth, which their
    /// avatar links.
    pub me: &'a str,
    /// Each tab's page, in the order the sidebar lists them within a group.
    pub tabs: &'a [(Tab, &'a str)],
    /// The tab the page belongs to, if any.
    pub current: Option<Tab>,
    /// The page the page is under, inside its tab, if any, named and linked in
    /// the crumb: the account under Users, or the client under Clients.
    pub parent: Option<(&'a str, &'a str)>,
    /// Where signing out posts.
    pub sign_out: &'a str,
    /// What the browser chose, which the preference forms reverse.
    pub preferences: Preferences,
    /// Where the preference forms post.
    pub preferences_action: &'a str,
    /// The page's own path and query, which the preference forms come back to.
    pub here: &'a str,
    /// Whether the service needs attention, as the overview finds, if known.
    pub health: Option<Health>,
    /// The tabs whose pages need attention, which the sidebar marks.
    pub attention: &'a [Tab],
    /// The deployment the status bar names.
    pub environment: &'a str,
    /// SourceOrigin's policies, which the status bar links.
    pub policies: Policies<'a>,
    /// Where the top bar's search asks for the accounts and clients the query
    /// finds, which [`crate::search_results`] answers with.
    pub suggest: &'a str,
    /// The changes the top bar's search finds, each with its page.
    pub actions: &'a [(SearchAction, &'a str)],
    /// The account search, where the top bar's search goes when no result is
    /// chosen, and what it searched, if anything.
    pub search: SearchPage<'a>,
    /// The top bar's shortcuts: the open alerts, and the administrator's own
    /// inbox, on auth.
    pub shortcuts: &'a [Shortcut<'a>],
    /// The `reference` of a server error's trace, for the user to quote.
    pub reference: Option<TraceId>,
    /// Where to confirm with a passkey, in another tab, when the change the
    /// request posted needs a confirmation first: the page then shows the form
    /// again, as posted, under a notice linking there.
    pub confirm: Option<&'a str>,
}

impl<'a> Dashboard<'a> {
    /// The sidebar's links: each group that has a tab, in the sidebar's order,
    /// with its tabs.
    fn sidebar(&self) -> Vec<(TabGroup, Vec<NavItem<'a>>)> {
        TabGroup::ALL
            .into_iter()
            .map(|group| {
                let items: Vec<_> = self
                    .tabs
                    .iter()
                    .filter(|(tab, _)| tab.group() == group)
                    .map(|(tab, href)| NavItem {
                        icon: tab.icon(),
                        label: tab.label(),
                        href,
                        current: self.current == Some(*tab),
                        warning: self.attention.contains(tab),
                        count: None,
                    })
                    .collect();
                (group, items)
            })
            .filter(|(_, items)| !items.is_empty())
            .collect()
    }
}

/// The document around every dashboard page, in the shell `dashboard` describes:
/// the sidebar of its tabs, in their groups, the signed-in administrator, the
/// status bar with the service's health; then the page as `child`, under the
/// notice that its change needs a passkey confirmation first, if it does.
#[component]
pub async fn dashboard_frame<'a>(
    /// The dashboard the page belongs to.
    dashboard: &'a Dashboard<'a>,
    /// The page.
    child: Child<'_>,
) -> Result<impl View> {
    let sidebar = dashboard.sidebar();
    let path = dashboard.here.split('?').next().unwrap_or_default();
    let tab = dashboard
        .current
        .and_then(|current| dashboard.tabs.iter().find(|(tab, _)| *tab == current))
        .filter(|(_, href)| *href != path)
        .map(|(tab, href)| (Crumb::Label(tab.label()), *href));
    let parent = dashboard
        .parent
        .map(|(name, href)| (Crumb::Name(name), href));
    let trail: Vec<_> = tab.into_iter().chain(parent).collect();
    Ok(view! {
        let destinations: Vec<_> = Destination::tabs("Dashboard", dashboard.tabs)
            .chain(
                dashboard
                    .actions
                    .iter()
                    .map(|(action, href)| action.destination(href)),
            )
            .collect();
        let search = Search {
            placeholder: "Search pages, accounts and clients",
            destinations: &destinations,
            suggest: Some(dashboard.suggest),
            page: Some(dashboard.search),
        };
        let groups: Vec<_> = sidebar
            .iter()
            .map(|(group, items)| NavGroup {
                label: group.label(),
                items,
            })
            .collect();
        let frame = Shell {
            home: dashboard.home,
            area: "Admin",
            area_home: dashboard.home,
            groups: &groups,
            who: dashboard.administrator,
            signal: None,
            me: dashboard.administrator.map(|_| dashboard.me),
            shortcuts: dashboard.shortcuts,
            trail: &trail,
            page: dashboard.title,
            search: dashboard.administrator.map(|_| search),
            preferences: dashboard.preferences,
            preferences_action: dashboard.preferences_action,
            here: dashboard.here,
            sign_out: dashboard.administrator.map(|_| dashboard.sign_out),
            health: dashboard.health,
            environment: Some(dashboard.environment),
            policies: dashboard.policies,
            reference: dashboard.reference,
        };
        shell(
            frame: &frame,
            if let Some(href) = dashboard.confirm {
                <p class="notice warning" role="alert">
                    icon(kind: Icon::Warning)
                    <span class="text">
                        "This needs your passkey again. "
                        <a href=(href) target="_blank">"Confirm with a passkey"</a>
                        " in a new tab, then submit this again."
                    </span>
                </p>
            }
            (child)
        )
    })
}

/// A change the dashboard makes, after a confirmation unless it changes only an
/// administrators' draft: what it does, in the words its form and its row's
/// button use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    /// Disabling an account, with a reason.
    Disable,
    /// Enabling a disabled account again.
    Enable,
    /// Scheduling an account's deletion, with a reason.
    Delete,
    /// Restoring an account scheduled for deletion, with a reason.
    Restore,
    /// Ending every session of an account.
    RevokeSessions,
    /// Ending one session.
    RevokeSession,
    /// Sending an account a message.
    Message,
    /// Revoking an administrator's rights.
    RevokeAdministrator,
    /// Granting administrator rights.
    GrantAdministrator,
    /// Revoking an invitation.
    RevokeInvitation,
    /// Mailing an invitation's link again.
    ResendInvitation,
    /// Creating an invitation, mailed or to pass on.
    Invite,
    /// Starting an account's recovery, with a reason.
    Recover,
    /// Undoing an account's recovery, with a reason.
    UndoRecovery,
    /// Approving an origin for a client's pages to sign users in with passkeys.
    ApproveOrigin,
    /// Removing an approved origin.
    RemoveOrigin,
    /// Changing an account's handle, with a reason.
    ChangeHandle,
    /// Letting a disabled client sign users in again.
    EnableClient,
    /// Stopping a client signing users in, until it is enabled again.
    DisableClient,
    /// Suspending a client, so that its owner cannot enable it.
    SuspendClient,
    /// Lifting a client's suspension.
    UnsuspendClient,
    /// Deleting a client for good.
    DeleteClient,
    /// Registering an API as a resource operators manage.
    RegisterResource,
    /// Giving a resource another name.
    RenameResource,
    /// Defining a scope of a resource, or describing it anew.
    DefineScope,
    /// Removing a scope from a resource.
    RemoveScope,
    /// Letting a client ask for a resource's tokens.
    GrantAccess,
    /// Ending a client's access to a resource.
    RevokeAccess,
    /// Deleting a resource for good.
    DeleteResource,
    /// Changing an account's display name, with a reason.
    ChangeDisplayName,
    /// Freeing a released handle for anyone to claim.
    ReleaseHandle,
    /// Reserving a handle, with who or what it is kept for.
    ReserveHandle,
    /// Removing a handle from the reserved list.
    UnreserveHandle,
    /// Attempting a failed or cancelled delivery again.
    RetryDelivery,
    /// Cancelling a pending or failed delivery.
    CancelDelivery,
    /// Publishing a new signing key.
    RotateSigningKey,
    /// Deleting a signing key at once.
    RevokeSigningKey,
    /// Sealing every signing key again under the current key-encryption key.
    RewrapSigningKeys,
    /// Drafting an announcement, which needs no confirmation.
    DraftAnnouncement,
    /// Changing a draft announcement, which needs no confirmation.
    EditAnnouncement,
    /// Sending a draft announcement.
    SendAnnouncement,
    /// Deleting a draft announcement, which needs no confirmation.
    DiscardAnnouncement,
    /// Posting an update on a current alert, saying where its handling stands.
    UpdateAlert,
}

impl Change {
    /// Its title, on its page and its dialog.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Disable => "Disable this account",
            Self::Enable => "Enable this account",
            Self::Delete => "Delete this account",
            Self::Restore => "Restore this account",
            Self::RevokeSessions => "Revoke every session",
            Self::RevokeSession => "Revoke this session",
            Self::Message => "Send a message",
            Self::RevokeAdministrator => "Revoke administrator rights",
            Self::GrantAdministrator => "Grant administrator rights",
            Self::RevokeInvitation => "Revoke this invitation",
            Self::ResendInvitation => "Send this invitation again",
            Self::Invite => "Invite someone",
            Self::Recover => "Recover this account",
            Self::UndoRecovery => "Undo this account's recovery",
            Self::ApproveOrigin => "Add approved origin",
            Self::RemoveOrigin => "Remove approved origin",
            Self::ChangeHandle => "Change this account's handle",
            Self::EnableClient => "Enable this client",
            Self::DisableClient => "Disable this client",
            Self::SuspendClient => "Suspend this client",
            Self::UnsuspendClient => "Lift this client's suspension",
            Self::DeleteClient => "Delete this client",
            Self::RegisterResource => "Register a resource",
            Self::RenameResource => "Rename this resource",
            Self::DefineScope => "Define a scope",
            Self::RemoveScope => "Remove this scope",
            Self::GrantAccess => "Grant a client access",
            Self::RevokeAccess => "Revoke this client's access",
            Self::DeleteResource => "Delete this resource",
            Self::ChangeDisplayName => "Change this account's display name",
            Self::ReleaseHandle => "Release this handle",
            Self::ReserveHandle => "Reserve a handle",
            Self::UnreserveHandle => "Remove this reservation",
            Self::RetryDelivery => "Retry this delivery",
            Self::CancelDelivery => "Cancel this delivery",
            Self::RotateSigningKey => "Rotate the signing key",
            Self::RevokeSigningKey => "Revoke this signing key",
            Self::RewrapSigningKeys => "Rewrap the signing keys",
            Self::DraftAnnouncement => "New announcement",
            Self::EditAnnouncement => "Edit the draft",
            Self::SendAnnouncement => "Send this announcement",
            Self::DiscardAnnouncement => "Discard this draft",
            Self::UpdateAlert => "Post an update",
        }
    }

    /// What it does, below the title.
    #[expect(clippy::too_many_lines, reason = "One arm per change.")]
    pub(crate) const fn description(self) -> &'static str {
        match self {
            Self::Disable => {
                "The account can no longer sign in, and every session and refresh grant ends now."
            }
            Self::Enable => "The account can sign in again with its passkeys.",
            Self::Delete => {
                "The account can no longer sign in, and every session and refresh grant ends now. It is purged with its apps and personal data after 30 days, unless it is restored first; its owner can restore it by signing in with a passkey. To purge at once, use auth-service user delete --immediately, at the terminal."
            }
            Self::Restore => {
                "The account is no longer scheduled for deletion and can sign in again with its passkeys."
            }
            Self::RevokeSessions => {
                "Every browser signed in to this account is signed out, and its applications lose their refresh grants."
            }
            Self::RevokeSession => {
                "The browser is signed out, and applications signed in through it lose their refresh grants."
            }
            Self::Message => {
                "It lands in the account's inbox, and is emailed to its primary verified address whatever the owner's email preferences. The owner cannot reply, so say how to reach support. Nobody can change or take it back once it is sent."
            }
            Self::RevokeAdministrator => {
                "The account keeps its sessions, but can no longer use this dashboard."
            }
            Self::GrantAdministrator => {
                "The account can use this dashboard and every admin operation. The dashboard cannot change it afterwards, until its rights are revoked."
            }
            Self::RevokeInvitation => "Its link stops working.",
            Self::ResendInvitation => {
                "Mails the same link to the address it invites again. It still expires when it did: to give more time, revoke it and invite again."
            }
            Self::Invite => {
                "Creates a single-use signup link, whether or not signup needs one. Given an address, Origin Auth mails it the link, and the account created with it starts with that address, verified. Without one, the link is shown once, for you to pass on."
            }
            Self::Recover => {
                "For an owner who lost every passkey. Ends every session, removes the account's unverified addresses, and emails its primary verified address a link that enrolls one passkey, once, within a day. For 15 days after, that passkey signs in but confirms no change, and any older passkey can undo the recovery. Follow the evidence policy first. An account that was in someone else's hands needs auth-service user recover --revoke, at the terminal."
            }
            Self::UndoRecovery => {
                "For an owner support has confirmed, who has no passkey left from before the recovery, or whose account is disabled. In probation, removes the recovery's passkey, even the last, withdraws every consent and ends every session; its link unused, cancels the link."
            }
            Self::ApproveOrigin => {
                "Pages of the client on this origin sign users in with their Origin Account passkeys. It must be the origin of one of the client's redirect URIs, and browsers honour approved origins on a few domains only, across every client."
            }
            Self::RemoveOrigin => {
                "Pages of the client on this origin stop signing users in, and send them to Origin Auth's pages instead. Users stay signed in."
            }
            Self::ChangeHandle => {
                "The account signs in and is shown under the new handle at once. Its old handle stays reserved for it: no other account can take it unless it is released on the Handles page, and the account can take it back."
            }
            Self::ChangeDisplayName => {
                "The account is shown under the new name at once. Applications receive it as its name once they refresh its profile."
            }
            Self::ReleaseHandle => {
                "Anyone can claim the handle again, such as after a trademark dispute. It is no longer kept for the account that held it."
            }
            Self::ReserveHandle => {
                "Nobody can take the handle, or one that looks like it, at signup or in their settings. Give it to the account it is kept for with Change handle and “Allow a reserved handle”. An account that already holds it keeps it."
            }
            Self::UnreserveHandle => {
                "Anyone can claim the handle again, unless an account holds or held it."
            }
            Self::RetryDelivery => "It is attempted again now.",
            Self::CancelDelivery => "It is not attempted again unless it is retried.",
            Self::RotateSigningKey => {
                "Publishes a new key, which signs after a day, once verifiers have fetched it; the current key signs until then. A key already waiting is kept. Every replica picks up the change within a minute."
            }
            Self::RevokeSigningKey => {
                "For a compromised key. It leaves the key set at once, and every replica stops accepting its tokens within a minute; apps verifying with the SDKs keep accepting them for up to 90 minutes. Revoking the key that signs also deletes the waiting and retiring keys, whose private keys were stored beside it, and a new key signs at once."
            }
            Self::RewrapSigningKeys => {
                "Seals every signing key's private key again under this deployment's key-encryption key, so the key it accepts during a change of key-encryption key can be removed. Every replica must open keys under it first: one that has it neither as its key nor as its accepted one can no longer open them. If a key opens under neither, nothing changes: revoke that key first."
            }
            Self::EnableClient => "It can sign users in, exchange codes and refresh tokens again.",
            Self::DisableClient => {
                "It stops signing users in, exchanging codes and refreshing tokens at once. Its owner can enable it again."
            }
            Self::SuspendClient => {
                "It stops working at once, and its owner cannot enable it again until an administrator lifts the suspension. Its owner sees that it was suspended."
            }
            Self::UnsuspendClient => {
                "Its owner can enable it again. It stays disabled until someone does."
            }
            Self::DeleteClient => {
                "It stops working at once: its refresh tokens are revoked, and its secrets and the consents users gave it are removed. Its ID can never be registered again. This cannot be undone."
            }
            Self::RegisterResource => {
                "An API that access tokens are issued for. Its identifier is the aud of those tokens: an absolute https URI, written as the API checks it, which cannot change later. Operators manage it; no account owns it."
            }
            Self::RenameResource => "Consent screens and connected apps show the new name at once.",
            Self::DefineScope => {
                "Clients given the scope can request it for this resource, and the consent screen shows its description. Defining a scope the resource already has describes it anew."
            }
            Self::RemoveScope => {
                "No client can request it any more, and a refresh token that holds it is refused at its next use."
            }
            Self::GrantAccess => {
                "The client can ask for this resource's tokens with these scopes, which replace any it could request before. Users still consent, unless the client is trusted."
            }
            Self::RevokeAccess => {
                "The client gets no more tokens for this resource, and its refresh tokens for it are revoked. Access tokens already issued work until they expire, within five minutes."
            }
            Self::DeleteResource => {
                "No client gets tokens for it any more: every refresh token and consent for it ends, with its scopes and the access clients had. Its identifier can be registered again. This cannot be undone."
            }
            Self::DraftAnnouncement => {
                "Save it as a draft to check its email first, or send it now."
            }
            Self::EditAnnouncement => "Nothing is sent until you send it.",
            Self::SendAnnouncement => {
                "Puts it in every recipient's inbox, and emails it to each with a primary verified address who receives announcements by email, or to all of them if it is essential. Nobody can change or take it back once it is sent."
            }
            Self::DiscardAnnouncement => "It is deleted, and goes to nobody.",
            Self::UpdateAlert => {
                "Say who is handling it and how. The first update acknowledges it: it stops counting as a warning, though it stays current while its condition holds. If the condition changes, or clears and comes back, a new alert is raised."
            }
        }
    }

    /// Its button, on its form.
    pub(crate) const fn button(self) -> &'static str {
        match self {
            Self::Disable | Self::DisableClient => "Disable",
            Self::Enable | Self::EnableClient => "Enable",
            Self::Delete => "Schedule the deletion",
            Self::Restore => "Restore",
            Self::RevokeSessions => "Revoke all",
            Self::RevokeSession
            | Self::RevokeAdministrator
            | Self::RevokeInvitation
            | Self::RevokeSigningKey => "Revoke",
            Self::GrantAdministrator => "Grant",
            Self::Invite => "Invite",
            Self::ResendInvitation => "Resend",
            Self::Recover => "Send the recovery link",
            Self::UndoRecovery => "Undo the recovery",
            Self::ApproveOrigin => "Add",
            Self::RemoveOrigin | Self::UnreserveHandle | Self::RemoveScope => "Remove",
            Self::ChangeHandle => "Change handle",
            Self::SuspendClient => "Suspend",
            Self::UnsuspendClient => "Lift the suspension",
            Self::DeleteClient | Self::DeleteResource => "Delete for good",
            Self::RegisterResource => "Register",
            Self::RenameResource => "Rename",
            Self::DefineScope => "Define",
            Self::GrantAccess => "Grant access",
            Self::RevokeAccess => "Revoke access",
            Self::ChangeDisplayName => "Change",
            Self::ReleaseHandle => "Release",
            Self::ReserveHandle => "Reserve",
            Self::RetryDelivery => "Retry",
            Self::CancelDelivery => "Cancel delivery",
            Self::RotateSigningKey => "Rotate",
            Self::RewrapSigningKeys => "Rewrap",
            Self::DraftAnnouncement | Self::EditAnnouncement => "Save draft",
            Self::SendAnnouncement | Self::Message => "Send",
            Self::DiscardAnnouncement => "Discard",
            Self::UpdateAlert => "Post an update",
        }
    }

    /// The button opening it, on the row or page it belongs to.
    const fn label(self) -> &'static str {
        match self {
            Self::Delete | Self::DeleteClient | Self::DeleteResource => "Delete",
            Self::UnsuspendClient => "Lift suspension",
            Self::Recover => "Recover",
            Self::UndoRecovery => "Undo recovery",
            Self::GrantAdministrator => "Grant rights",
            Self::Invite => "Invite someone",
            Self::Disable
            | Self::Enable
            | Self::Restore
            | Self::RevokeSessions
            | Self::RevokeSession
            | Self::Message
            | Self::RevokeAdministrator
            | Self::RevokeInvitation
            | Self::ResendInvitation
            | Self::ApproveOrigin
            | Self::RemoveOrigin
            | Self::ChangeHandle
            | Self::EnableClient
            | Self::DisableClient
            | Self::SuspendClient
            | Self::RegisterResource
            | Self::RenameResource
            | Self::DefineScope
            | Self::RemoveScope
            | Self::GrantAccess
            | Self::RevokeAccess
            | Self::ChangeDisplayName
            | Self::ReleaseHandle
            | Self::ReserveHandle
            | Self::UnreserveHandle
            | Self::RetryDelivery
            | Self::CancelDelivery
            | Self::RotateSigningKey
            | Self::RevokeSigningKey
            | Self::RewrapSigningKeys
            | Self::DraftAnnouncement
            | Self::EditAnnouncement
            | Self::SendAnnouncement
            | Self::DiscardAnnouncement
            | Self::UpdateAlert => self.button(),
        }
    }

    /// What it is, acting on `target` if it names one, as its link or form
    /// names it in `data-confirming`: "Disable this account: alice (0193…)".
    pub(crate) fn confirming(self, target: Option<&str>) -> String {
        match target {
            Some(target) => format!("{}: {target}", self.title()),
            None => self.title().to_owned(),
        }
    }

    /// Whether it needs the dashboard's recent passkey confirmation, which its
    /// page asks for on auth's handoff page before showing its form. A draft
    /// announcement's own changes don't: a long text never outlasts one.
    const fn confirms(self) -> bool {
        !matches!(
            self,
            Self::DraftAnnouncement | Self::EditAnnouncement | Self::DiscardAnnouncement
        )
    }

    /// Its page, as the top bar's search finds it, by its title and `terms`,
    /// confirming first as its page does.
    const fn spot(self, terms: &'static str) -> Spot {
        Spot::action(self.title(), terms, self.confirms())
    }

    /// Whether it takes something away, which its buttons show.
    const fn danger(self) -> bool {
        matches!(
            self,
            Self::Disable
                | Self::Delete
                | Self::RevokeSessions
                | Self::RevokeSession
                | Self::RevokeAdministrator
                | Self::RevokeInvitation
                | Self::Recover
                | Self::UndoRecovery
                | Self::RemoveOrigin
                | Self::DisableClient
                | Self::SuspendClient
                | Self::DeleteClient
                | Self::RemoveScope
                | Self::RevokeAccess
                | Self::DeleteResource
                | Self::ReleaseHandle
                | Self::UnreserveHandle
                | Self::CancelDelivery
                | Self::RevokeSigningKey
                | Self::DiscardAnnouncement
        )
    }

    /// The label of the reason its form asks for: every change's but an
    /// announcement's or a message's, whose text says why, and an alert update's,
    /// whose note is its reason.
    const fn reason(self) -> Option<&'static str> {
        match self {
            Self::Disable
            | Self::Enable
            | Self::Delete
            | Self::Restore
            | Self::RevokeSessions
            | Self::RevokeSession
            | Self::RevokeAdministrator
            | Self::GrantAdministrator
            | Self::ChangeHandle
            | Self::ChangeDisplayName => Some(OWNER_REASON),
            Self::ReserveHandle => Some("Who or what it is kept for"),
            Self::Recover | Self::UndoRecovery => Some(
                "Reason, shown to the owner in their history: what was asked, never the evidence",
            ),
            Self::RevokeInvitation
            | Self::ResendInvitation
            | Self::Invite
            | Self::ApproveOrigin
            | Self::RemoveOrigin
            | Self::EnableClient
            | Self::DisableClient
            | Self::SuspendClient
            | Self::UnsuspendClient
            | Self::DeleteClient
            | Self::RegisterResource
            | Self::RenameResource
            | Self::DefineScope
            | Self::RemoveScope
            | Self::GrantAccess
            | Self::RevokeAccess
            | Self::DeleteResource
            | Self::ReleaseHandle
            | Self::UnreserveHandle
            | Self::RetryDelivery
            | Self::CancelDelivery
            | Self::RotateSigningKey
            | Self::RevokeSigningKey
            | Self::RewrapSigningKeys => Some(REASON),
            Self::Message
            | Self::DraftAnnouncement
            | Self::EditAnnouncement
            | Self::SendAnnouncement
            | Self::DiscardAnnouncement
            | Self::UpdateAlert => None,
        }
    }
}

/// The label of the reason a change that concerns no account asks for.
pub(crate) const REASON: &str = "Reason";
/// The label of the reason a change to an account asks for.
const OWNER_REASON: &str = "Reason, shown to the owner in their history";

/// A change's button on a row, with where it posts: its page, at `href`. A
/// dashboard confirmed with a passkey makes the change `inline`, from a dialog
/// on the row's page; one that is not links the page, which confirms first, on
/// auth's handoff page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// The change's page, whose `POST` makes it.
    pub href: String,
    /// Whether the page it is on may show its form in a dialog.
    pub inline: bool,
}

impl Action {
    /// The ID of its dialog, from its page and the `subject` it acts on, when
    /// several rows of a page post to the same page.
    fn dialog(&self, subject: Option<&str>) -> String {
        let id = self
            .href
            .chars()
            .chain(subject.unwrap_or_default().chars())
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect::<String>();
        format!("dialog{id}")
    }
}

/// What a change acts on, which its page names beside its button and auth's
/// handoff page names too, so two pages left open cannot be told apart only by
/// their address: its `name`, such as an account's handle, and its `id`, if it
/// has one beside the name.
#[derive(Clone, Copy, Debug)]
pub struct Target<'a> {
    /// What people call it, such as `@alice`.
    pub name: &'a str,
    /// Its ID, which tells apart two of the same name.
    pub id: Option<&'a str>,
}

impl Target<'_> {
    /// Its name, then its ID in brackets.
    fn text(self) -> String {
        match self.id {
            Some(id) => format!("{} ({id})", self.name),
            None => self.name.to_owned(),
        }
    }
}

/// The page of one change: what it does, its inputs as `child`, why the last
/// attempt was refused, if it was, and its button, beside a link back to `back`,
/// and the `target` it acts on above them. A change that asks why shows its
/// reason input, holding the `reason` last typed. The handler confirms a recent
/// passkey before showing it.
#[component]
pub async fn dashboard_change<'a>(
    /// The change the page makes.
    change: Change,
    /// Where the page goes back to.
    back: &'a str,
    #[into]
    #[default]
    /// The account or client the change is made to, if it has one.
    target: Option<Target<'a>>,
    #[into]
    #[default]
    /// Why the last attempt was refused, if it was.
    refusal: Option<&'a str>,
    #[into]
    #[default]
    /// What the reason field holds.
    reason: Option<&'a str>,
    /// The change's inputs.
    #[default]
    child: Child<'_>,
) -> Result<impl View> {
    let named = target.map(Target::text);
    let confirming = change.confirming(named.as_deref());
    Ok(view! {
        page_head(title: change.title(), lead: change.description().to_owned())
        alert_notice(message: refusal)
        <section class="card">
            <form class="stack" method="post" data-submit-once="" data-confirming=(confirming.as_str())>
                (child)
                reason_field(change: change, value: reason)
                if let Some(target) = target {
                    <p class="target">
                        <strong>(target.name)</strong>
                        if let Some(id) = target.id {
                            " " <code>(id)</code>
                        }
                    </p>
                }
                <div class="row actions">
                    <button class=(class!("danger" if change.danger()))>(change.button())</button>
                    <a class="button secondary" href=(back)>"Cancel"</a>
                </div>
            </form>
        </section>
    })
}

/// The reason input of `change`'s form, if it asks why, holding `value`.
#[component]
async fn reason_field<'a>(
    /// The change the form makes.
    change: Change,
    #[into]
    #[default]
    /// What the field holds.
    value: Option<&'a str>,
) -> Result<impl View> {
    Ok(view! {
        if let Some(label) = change.reason() {
            reason_input(label: label, value: value, autofocus: true)
        }
    })
}

/// The input of why a change is made, under `label`, holding `value`: 1 to 500
/// characters, which the service checks again. A change's own form focuses it
/// (`autofocus`); a longer form, which it ends, starts at its first field.
#[component]
pub(crate) async fn reason_input<'a>(
    /// What the input is labelled.
    label: &'a str,
    #[into]
    #[default]
    /// What the input holds.
    value: Option<&'a str>,
    /// Whether the input starts focused.
    #[default]
    autofocus: bool,
) -> Result<impl View> {
    Ok(view! {
        <label>
            (label)
            <input name="reason" required="" maxlength="500" value=(value) autofocus=(autofocus)>
        </label>
    })
}

/// The subject and text inputs of a message mailed to accounts, holding
/// `subject` and `body`, the subject focused when the form starts with it
/// (`autofocus`).
#[component]
async fn message_fields<'a>(
    /// What the subject holds.
    subject: &'a str,
    /// What the text holds.
    body: &'a str,
    /// Whether the subject starts focused.
    #[default]
    autofocus: bool,
) -> Result<impl View> {
    Ok(view! {
        <label>
            "Subject"
            <input name="subject" required="" maxlength="150" value=(subject) autofocus=(autofocus)>
        </label>
        <label>
            "Text"
            <textarea name="body" required="" rows="14" maxlength="20000">(body)</textarea>
            <small>"The email starts with “Hello,” and ends with “SourceOrigin”. Separate paragraphs with a blank line. Links are written out in full: mail apps make them clickable."</small>
        </label>
    })
}

/// A row's button making `change` through `action`: a dialog on the page, posting
/// to the change's page with the hidden fields of `child`, once the dashboard
/// confirmed a passkey, which the browser opens and closes with no script; a
/// link to the change's page otherwise. When several rows of a page make the
/// same change to different things, each names its `subject`, which its dialog
/// shows and its button is named by. Its `data-confirming` names the `subject`,
/// or else the `target` the page acts on, such as its account. With a `glyph`,
/// the button is that icon alone, at the end of its row, named by its tip.
#[component]
pub(crate) async fn confirm<'a>(
    /// The dashboard action the button belongs to.
    action: &'a Action,
    /// The change the button makes.
    change: Change,
    #[into]
    #[default]
    /// The icon drawn in place of the button's words, if any.
    glyph: Option<Icon>,
    #[into]
    #[default]
    /// What the dialog names as the subject, if any.
    subject: Option<&'a str>,
    #[into]
    #[default]
    /// What the dialog names as the target, if any.
    target: Option<&'a str>,
    /// The hidden fields posted with the change.
    #[default]
    child: Child<'_>,
) -> Result<impl View> {
    let class = match (glyph, change.danger()) {
        (Some(_), true) => "button icon-button danger tip-end",
        (Some(_), false) => "button icon-button tip-end",
        (None, true) => "button danger small",
        (None, false) => "button secondary small",
    };
    let dialog = action.dialog(subject);
    let tip = glyph.map(|_| change.label());
    let name = subject
        .map(|subject| change.confirming(Some(subject)))
        .or_else(|| tip.map(str::to_owned));
    let confirming = change.confirming(subject.or(target));
    Ok(view! {
        let label = view! {
            match glyph {
                Some(glyph) => icon(kind: glyph),
                None => (change.label()),
            }
        };
        if action.inline {
            <button type="button" class=(class) popovertarget=(dialog.as_str()) aria-label=(name.as_deref()) data-tip=(tip)>(label)</button>
            <div class="dialog" id=(dialog.as_str()) popover="" role="dialog" aria-labelledby=(format!("title-{dialog}"))>
                <h2 id=(format!("title-{dialog}"))>(change.title())</h2>
                if let Some(subject) = subject {
                    <p><strong>(subject)</strong></p>
                }
                <p class="help">(change.description())</p>
                <form method="post" action=(action.href.as_str()) data-submit-once="" data-confirming=(confirming.as_str())>
                    (child)
                    reason_field(change: change)
                    <div class="row actions">
                        <button class=(class!("danger" if change.danger()))>(change.button())</button>
                        <button type="button" class="secondary" popovertarget=(dialog.as_str()) popovertargetaction="hide">"Cancel"</button>
                    </div>
                </form>
            </div>
        } else {
            <a data-confirm-first=(change.confirms()) data-confirming=(confirming.as_str()) class=(class) href=(action.href.as_str()) aria-label=(name.as_deref()) data-tip=(tip)>(label)</a>
        }
    })
}

/// An account's settings tab, as an administrator changes them: headed by the
/// `account` it belongs to, if found, and the tab, with the account's ID below,
/// then the `tabs`, `current` among them, why the change just posted was
/// refused, if it was, and the tab's section as `child`.
#[component]
pub async fn account_settings<'a>(
    #[into]
    #[default]
    /// The account the tab belongs to, if it was found.
    account: Option<Target<'a>>,
    /// The settings tabs, with where each is.
    tabs: &'a [(SettingsTab, &'a str)],
    /// The tab shown.
    current: SettingsTab,
    #[into]
    #[default]
    /// Why the last attempt was refused, if it was.
    refusal: Option<&'a str>,
    /// The tab's content.
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: account.map_or_else(
                || current.label().to_owned(),
                |account| format!("{} · {}", account.name, current.label()),
            ),
            lead: account.and_then(|account| account.id).map(str::to_owned),
        )
        settings_tabs(tabs: tabs, current: current)
        alert_notice(message: refusal)
        (child)
    })
}

/// A change the service would refuse, shown disabled with the `reason`.
#[component]
pub(crate) async fn refused_action<'a>(
    /// What the disabled button says.
    label: &'a str,
    /// Why the service would refuse it.
    reason: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <span class="refused">
            <button class="secondary small" disabled="" title=(reason)>(label)</button>
            <small>(reason)</small>
        </span>
    })
}

/// An account's status, as a badge.
#[component]
pub(crate) async fn account_status(
    /// The account's status.
    status: AccountStatus,
) -> Result<impl View> {
    let shown = match status {
        AccountStatus::Active => Badge::new("ok", "Active"),
        AccountStatus::Disabled => Badge::new("neutral", "Disabled"),
        AccountStatus::Deleting => Badge::new("warning", "Deleting"),
    };
    Ok(view! { badge(shown: shown) })
}

/// A state as a badge shows it: its tone, the stylesheet's class colouring it,
/// such as `ok` or `danger`, or none for the plain one, and its label.
#[derive(Clone, Copy)]
struct Badge {
    /// The class colouring it.
    tone: &'static str,
    /// What it says.
    label: &'static str,
}

impl Badge {
    /// The badge saying `label` in `tone`.
    const fn new(tone: &'static str, label: &'static str) -> Self {
        Self { tone, label }
    }
}

/// The badge `shown`, as a list or a card shows it.
#[component]
async fn badge(
    /// The badge.
    shown: Badge,
) -> Result<impl View> {
    Ok(view! {
        <span class=(class!("badge", shown.tone))>(shown.label)</span>
    })
}

/// A list's table under its `headings`, its rows the `child`, while it is
/// `filled`; otherwise the `empty` line saying so in its place.
#[component]
async fn data_table<'a>(
    /// The column headings.
    headings: &'a [&'a str],
    /// What shows instead of the rows when there are none.
    empty: &'a str,
    /// Whether there are rows.
    filled: bool,
    /// The rows.
    #[default]
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        if filled {
            <div class="table-wrap">
                <table>
                    <thead>
                        <tr>
                            for heading in headings {
                                <th>(*heading)</th>
                            }
                        </tr>
                    </thead>
                    <tbody>(child)</tbody>
                </table>
            </div>
        } else {
            <p class="empty">(empty)</p>
        }
    })
}

/// A moment, to the minute, in UTC.
#[component]
pub(crate) async fn moment(
    /// The moment.
    at: DateTime<Utc>,
) -> Result<impl View> {
    Ok(view! { time(at: at, precision: Precision::Minute) })
}

/// What an account that does not administer Origin Auth sees, on the dashboard or on
/// auth's handoff page, and where it may go instead.
#[component]
pub async fn no_access<'a>(
    /// Where the person may go instead.
    home: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <h1>"This account has no access"</h1>
        <p class="lead">"Only administrators can use the admin dashboard."</p>
        <a class="button secondary" href=(home)>"Back to your account"</a>
    })
}

/// What a page says when the service refused it, or a sign-in did not work:
/// `title`, the `detail` of why, and a link to `retry`, if there is one.
#[component]
pub async fn dashboard_failure<'a>(
    /// What the page is titled.
    title: &'a str,
    /// Why it failed.
    #[into]
    detail: String,
    #[into]
    #[default]
    /// Where to try again, if there is a way.
    retry: Option<String>,
) -> Result<impl View> {
    Ok(view! {
        <h1>(title)</h1>
        <p class="lead">(detail)</p>
        if let Some(retry) = retry {
            <div class="row"><a class="button" href=(retry)>"Sign in again"</a></div>
        }
    })
}

/// What the dashboard says once signed out: signing in again, at `sign_in`, is
/// quick while the Origin Account session lasts, which signs out at `auth_sign_out`.
#[component]
pub async fn dashboard_signed_out<'a>(
    /// Where to sign in again.
    sign_in: &'a str,
    /// Where the Origin Account session signs out.
    auth_sign_out: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <h1>"Signed out of the dashboard"</h1>
        <p class="lead">"You are still signed in to your Origin Account, so signing in to the dashboard again is quick."</p>
        <div class="row actions">
            <a class="button" href=(sign_in)>"Sign in again"</a>
            <a class="button secondary" href=(auth_sign_out)>"Sign out of your Origin Account"</a>
        </div>
    })
}

/// What the dashboard says once a passkey confirmed it for a change another tab
/// is waiting to post again.
#[component]
pub async fn dashboard_confirmed() -> Result<impl View> {
    Ok(view! {
        page_head(
            title: "Confirmed",
            lead: "Changes are confirmed for five minutes. Go back to the tab with your change, and submit it again.".to_owned(),
        )
    })
}

/// Auth's page asking an administrator to prove a passkey before going on to the
/// dashboard, to sign in or make a change: its form posts to `action` once the
/// passkey script ran the ceremony `proof` starts, for this handoff only. It
/// posts the handoff `query` asked for, says what the passkey confirms, the
/// `confirming` the dashboard named, and why the last proof was refused, as
/// `alert`, if it was. A session that signed in without a passkey is
/// `unconfirmed`: the page says the proof confirms it too.
#[component]
pub async fn handoff_proof<'a>(
    /// Where the form posts once the passkey is proved.
    action: &'a str,
    /// Where the passkey script starts the proof's ceremony.
    proof: &'a str,
    /// What the handoff asked for.
    query: &'a HandoffQuery,
    /// What the passkey confirms, if the dashboard named it.
    #[default]
    confirming: Option<&'a Confirming>,
    /// Whether the proof also confirms the browser's session, one that signed in
    /// without a passkey.
    #[default]
    unconfirmed: bool,
    #[into]
    #[default]
    /// Why the last attempt failed, if it did.
    alert: Option<&'a str>,
) -> Result<impl View> {
    let needs = if confirming.is_some() {
        "The admin dashboard needs your passkey for this change. "
    } else {
        "The admin dashboard needs your passkey to sign you in or make a change. "
    };
    let counts = if unconfirmed {
        "It also confirms your sign-in to Origin Auth."
    } else {
        "It counts for the dashboard only."
    };
    Ok(view! {
        <div class="stack tight">
            <span class="dialog-mark">icon(kind: Icon::Key)</span>
            <h1>"Confirm it's you"</h1>
            <p class="lead">(needs) (counts)</p>
        </div>
        if let Some(confirming) = confirming {
            <p class="confirming">
                if let Some(change) = &confirming.change {
                    <strong>(change.as_str())</strong>
                }
                if let Some(name) = &confirming.name {
                    <span>
                        (name.as_str())
                        if let Some(id) = &confirming.id {
                            " " <code>(id.as_str())</code>
                        }
                    </span>
                }
            </p>
        }
        alert_notice(message: alert)
        <form
            class="stack"
            method="post"
            action=(action)
            data-passkey-assertion=(proof)
        >
            <input type="hidden" name="state" value=(query.state.as_str())>
            <input type="hidden" name="return_to" value=(query.return_to.as_str())>
            if let Some(sealed) = &query.confirming {
                <input type="hidden" name="confirming" value=(sealed.as_str())>
            }
            <input type="hidden" name="assertion" value="">
            alert_notice(passkey: true)
            <p class="help" data-unavailable="">"Confirming needs a browser that supports passkeys, with scripts allowed."</p>
            <button disabled="">"Confirm with a passkey"</button>
        </form>
    })
}

#[cfg(test)]
mod tests {
    use super::{HandoffQuery, TabGroup, handoff_proof};
    use std::collections::HashSet;
    use topcoat::{
        context::Cx,
        view::{ViewExt, view},
    };

    /// No two groups of the sidebar share a label, the one without a label
    /// included, since each label names its navigation.
    #[test]
    fn every_sidebar_group_names_its_own_navigation() {
        let labels: HashSet<_> = TabGroup::ALL.into_iter().map(TabGroup::label).collect();
        assert_eq!(labels.len(), TabGroup::ALL.len());
    }

    /// A refused proof, and the placeholder the passkey script says a failed
    /// ceremony in, are error notices with their warning icon and text.
    #[tokio::test]
    async fn the_handoff_says_errors_with_their_icon() {
        let query = HandoffQuery {
            state: "state".to_owned(),
            return_to: "/".to_owned(),
            confirming: None,
        };
        let cx = Cx::default();
        let page = view! { cx =>
            handoff_proof(action: "/proof", proof: "/ceremony", query: &query, alert: "The passkey was refused.")
        }
        .single()
        .await
        .expect("the handoff")
        .render(&cx);
        let notices = page
            .split(r#"<p class="notice error""#)
            .skip(1)
            .collect::<Vec<_>>();
        assert_eq!(notices.len(), 2, "{page}");
        for notice in notices
            .into_iter()
            .filter_map(|notice| notice.split("</p>").next())
        {
            assert!(notice.contains(r#"<svg class="icon""#), "{page}");
            assert!(notice.contains(r#"<span class="text">"#), "{page}");
        }
        assert!(
            page.contains(r#"<span class="text">The passkey was refused.</span>"#),
            "{page}"
        );
    }
}
