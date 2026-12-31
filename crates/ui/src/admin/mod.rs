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
/// The invitations, and a new one.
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
    InvitationRow, RegistrationTokenRow, invitation_created, invitation_list,
    registration_token_list,
};
pub use overview::{AdminOverview, Measure, Problem, admin_overview};
pub use recoveries::{RecoveryKey, RecoveryRow, recovery_list};
pub use resources::{AdminResourceRow, ResourcePage, resource_list, resource_page};
pub use traces::{Millis, TraceCut, TraceLog, TracePage, TraceReport, TraceSpan, admin_trace};
pub use users::{
    AccountLinks, AccountPages, AccountRows, AccountView, MessageIntent, MessagePreview,
    MessageUser, Rights, SessionRow, UserFilter, UserRow, UserSearch, message_page, user_page,
    user_search,
};

use crate::{
    Query,
    delegations::{ShownDelegation, delegation},
    form::{Precision, time},
    icons::{Icon, icon},
    layout::{
        Crumb, Destination, Health, Label, NavGroup, NavItem, Policies, Preferences, Search,
        SearchPage, Searchable, Shell, Shortcut, Spot, Who, alert_notice, page_head, shell,
    },
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    AccountStatus, TraceId,
    admin::{EventSearch, MAX_BODY_CHARS, MAX_REASON_CHARS, MAX_SUBJECT_CHARS},
};
use topcoat::{
    Result,
    view::{Child, View, ViewExt as _, class, component, view},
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
    /// Accounts, and who among them administers Origin Auth.
    Users,
    /// Signup invitations.
    Invitations,
    /// Reserved handles, and releasing one.
    Handles,
    /// The OIDC clients.
    Clients,
    /// Initial access tokens, with their owners and clients.
    RegistrationTokens,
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
            Self::Invitations => Icon::Invitation,
            Self::Handles => Icon::At,
            Self::Clients => Icon::Client,
            Self::Resources => Icon::Code,
            Self::Events => Icon::Events,
            Self::Deliveries => Icon::Send,
            Self::RegistrationTokens | Self::SigningKeys => Icon::Key,
            Self::Audit => Icon::Audit,
            Self::Announcements => Icon::Megaphone,
            Self::Alerts => Icon::Warning,
        }
    }

    /// The group the sidebar lists it in.
    const fn group(self) -> TabGroup {
        match self {
            Self::Overview | Self::Analytics => TabGroup::Home,
            Self::Users | Self::Invitations | Self::Handles => TabGroup::Accounts,
            Self::Clients | Self::RegistrationTokens | Self::Resources => TabGroup::Apps,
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
            Self::RegistrationTokens => "Registration tokens",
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
            Self::Users => "accounts people members search administrators admins rights roles",
            Self::RegistrationTokens => "initial access dynamic registration clients",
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

/// A change the dashboard's top bar finds, which has one page: it acts on no
/// account or client, or, as granting rights does, starts from the list where
/// its account is found. Auth decides, for every admin operation, whether it
/// finds one, and links it by its route.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SearchAction {
    /// Granting administrator rights, from the account's page, which Users finds.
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
            Self::GrantAdministrator => Tab::Users,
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
            Self::GrantAdministrator => Spot::action(
                Change::GrantAdministrator.title(),
                "add admin promote make administrator",
            ),
            Self::Invite => Change::Invite.spot("create invitation new signup link email send"),
            Self::ReserveHandle => {
                Change::ReserveHandle.spot("block keep protect username trademark")
            }
            Self::RegisterClient => Spot::action(
                "Register a client",
                "new client create oidc oauth app application",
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

/// Declares [`Change`] and the words and flags of each change, one row per
/// change: its doc comment and name, then its `title`, `description`,
/// `button`, the `label` of the button opening it when that is not its
/// button (`label: title` for its title), the `reason` its form asks for, and
/// `danger: true` when it takes something away.
macro_rules! changes {
    (@label $title:literal, $button:literal) => { $button };
    (@label $title:literal, $button:literal, title) => { $title };
    (@label $title:literal, $button:literal, $label:literal) => { $label };
    ($(
        $(#[doc = $doc:literal])+
        $change:ident {
            title: $title:literal,
            description: $description:literal,
            button: $button:literal,
            $(label: $label:tt,)?
            reason: $reason:expr,
            $(danger: $danger:literal,)?
        },
    )+) => {
        /// A change the dashboard makes, after a confirmation unless it changes only an
        /// administrators' draft: what it does, in the words its form and its row's
        /// button use.
        #[derive(Clone, Copy, Debug, PartialEq, Eq)]
        pub enum Change {
            $($(#[doc = $doc])+ $change,)+
        }

        impl Change {
            /// Its title, on its page and its dialog.
            #[must_use]
            pub const fn title(self) -> &'static str {
                match self {
                    $(Self::$change => $title,)+
                }
            }

            /// What it does, below the title.
            pub(crate) const fn description(self) -> &'static str {
                match self {
                    $(Self::$change => $description,)+
                }
            }

            /// Its button, on its form.
            pub(crate) const fn button(self) -> &'static str {
                match self {
                    $(Self::$change => $button,)+
                }
            }

            /// The button opening it, on the row or page it belongs to.
            const fn label(self) -> &'static str {
                match self {
                    $(Self::$change => changes!(@label $title, $button $(, $label)?),)+
                }
            }

            /// Whether it takes something away, which its buttons show.
            const fn danger(self) -> bool {
                match self {
                    $(Self::$change => false $(|| $danger)?,)+
                }
            }

            /// The label of the reason its form asks for: every change's but an
            /// announcement's or a message's, whose text says why, and an alert update's,
            /// whose note is its reason.
            const fn reason(self) -> Option<&'static str> {
                match self {
                    $(Self::$change => $reason,)+
                }
            }
        }
    };
}

changes! {
    /// Disabling an account, with a reason.
    Disable {
        title: "Disable this account",
        description: "The account can no longer sign in, and every session and refresh grant ends now.",
        button: "Disable",
        reason: Some(OWNER_REASON),
        danger: true,
    },
    /// Enabling a disabled account again.
    Enable {
        title: "Enable this account",
        description: "The account can sign in again with its passkeys.",
        button: "Enable",
        reason: Some(OWNER_REASON),
    },
    /// Scheduling an account's deletion, with a reason.
    Delete {
        title: "Delete this account",
        description: "The account can no longer sign in, and every session and refresh grant ends now. It is purged with its apps and personal data after 30 days, unless it is restored first; its owner can restore it by signing in with a passkey. To purge at once, use auth-service user delete --immediately, at the terminal.",
        button: "Schedule the deletion",
        label: "Delete",
        reason: Some(OWNER_REASON),
        danger: true,
    },
    /// Restoring an account scheduled for deletion, with a reason.
    Restore {
        title: "Restore this account",
        description: "The account is no longer scheduled for deletion and can sign in again with its passkeys.",
        button: "Restore",
        reason: Some(OWNER_REASON),
    },
    /// Ending every session of an account.
    RevokeSessions {
        title: "Revoke every session",
        description: "Every browser signed in to this account is signed out, and its applications lose their refresh grants.",
        button: "Revoke all",
        reason: Some(OWNER_REASON),
        danger: true,
    },
    /// Ending one session.
    RevokeSession {
        title: "Revoke this session",
        description: "The browser is signed out, and applications signed in through it lose their refresh grants.",
        button: "Revoke",
        reason: Some(OWNER_REASON),
        danger: true,
    },
    /// Sending an account a message.
    Message {
        title: "Send a message",
        description: "It lands in the account's inbox, and is emailed to its primary verified address whatever the owner's email preferences. The owner cannot reply, so say how to reach support. Nobody can change or take it back once it is sent.",
        button: "Send",
        reason: None,
    },
    /// Revoking an administrator's rights.
    RevokeAdministrator {
        title: "Revoke administrator rights",
        description: "The account keeps its sessions, but can no longer use this dashboard.",
        button: "Revoke",
        label: title,
        reason: Some(OWNER_REASON),
        danger: true,
    },
    /// Granting administrator rights.
    GrantAdministrator {
        title: "Grant administrator rights",
        description: "The account can use this dashboard and every admin operation. The dashboard cannot change it afterwards, until its rights are revoked.",
        button: "Grant",
        label: title,
        reason: Some(OWNER_REASON),
    },
    /// Creating an operator token.
    CreateRegistrationToken {
        title: "Create a registration token",
        description: "Clients registered with this token have no account owner. Keep it private.",
        button: "Create token",
        reason: Some(REASON),
    },
    /// Revoking an initial access token.
    RevokeRegistrationToken {
        title: "Revoke this registration token",
        description: "No new clients can register with this token. Existing clients keep working. If an account owns the token, its history shows the reason.",
        button: "Revoke",
        reason: Some(REASON),
        danger: true,
    },
    /// Revoking an invitation.
    RevokeInvitation {
        title: "Revoke this invitation",
        description: "Its link stops working.",
        button: "Revoke",
        reason: Some(REASON),
        danger: true,
    },
    /// Mailing an invitation's link again.
    ResendInvitation {
        title: "Send this invitation again",
        description: "Mails the same link to the address it invites again. It still expires when it did: to give more time, revoke it and invite again.",
        button: "Resend",
        reason: Some(REASON),
    },
    /// Creating an invitation, mailed or to pass on.
    Invite {
        title: "Invite someone",
        description: "Creates a single-use signup link, whether or not signup needs one. Given an address, Origin Auth mails it the link, and the account created with it starts with that address, verified. Without one, the link is shown once, for you to pass on.",
        button: "Invite",
        label: title,
        reason: Some(REASON),
    },
    /// Starting an account's recovery, with a reason.
    Recover {
        title: "Recover this account",
        description: "For an owner who lost every passkey. Ends every session, removes the account's unverified addresses, and emails its primary verified address a link that enrolls one passkey, once, within a day. For 15 days after, that passkey signs in but confirms no change, and any older passkey can undo the recovery. Follow the evidence policy first. An account that was in someone else's hands needs auth-service user recover --revoke, at the terminal.",
        button: "Send the recovery link",
        label: "Recover",
        reason: Some(RECOVERY_REASON),
        danger: true,
    },
    /// Undoing an account's recovery, with a reason.
    UndoRecovery {
        title: "Undo this account's recovery",
        description: "For an owner support has confirmed, who has no passkey left from before the recovery, or whose account is disabled. In probation, removes the recovery's passkey, even the last, withdraws every consent and ends every session; its link unused, cancels the link.",
        button: "Undo the recovery",
        label: "Undo recovery",
        reason: Some(RECOVERY_REASON),
        danger: true,
    },
    /// Approving an origin for a client's pages to sign users in with passkeys.
    ApproveOrigin {
        title: "Add approved origin",
        description: "Pages of the client on this origin sign users in with their Origin Account passkeys. It must be the origin of one of the client's redirect URIs, and browsers honour approved origins on a few domains only, across every client.",
        button: "Add",
        reason: Some(REASON),
    },
    /// Removing an approved origin.
    RemoveOrigin {
        title: "Remove approved origin",
        description: "Pages of the client on this origin stop signing users in, and send them to Origin Auth's pages instead. Users stay signed in.",
        button: "Remove",
        reason: Some(REASON),
        danger: true,
    },
    /// Changing an account's handle, with a reason.
    ChangeHandle {
        title: "Change this account's handle",
        description: "The account signs in and is shown under the new handle at once. Its old handle stays reserved for it: no other account can take it unless it is released on the Handles page, and the account can take it back.",
        button: "Change handle",
        reason: Some(OWNER_REASON),
    },
    /// Letting a disabled client sign users in again.
    EnableClient {
        title: "Enable this client",
        description: "It can sign users in, exchange codes and refresh tokens again.",
        button: "Enable",
        reason: Some(REASON),
    },
    /// Stopping a client signing users in, until it is enabled again.
    DisableClient {
        title: "Disable this client",
        description: "It stops signing users in, exchanging codes and refreshing tokens at once. Its owner can enable it again.",
        button: "Disable",
        reason: Some(REASON),
        danger: true,
    },
    /// Suspending a client, so that its owner cannot enable it.
    SuspendClient {
        title: "Suspend this client",
        description: "It stops working at once, and its owner cannot enable it again until an administrator lifts the suspension. Its owner sees that it was suspended.",
        button: "Suspend",
        reason: Some(REASON),
        danger: true,
    },
    /// Lifting a client's suspension.
    UnsuspendClient {
        title: "Lift this client's suspension",
        description: "Its owner can enable it again. It stays disabled until someone does.",
        button: "Lift the suspension",
        label: "Lift suspension",
        reason: Some(REASON),
    },
    /// Deleting a client for good.
    DeleteClient {
        title: "Delete this client",
        description: "It stops working at once: its refresh tokens are revoked, its secrets and the consents users gave it are removed, and the devices signed in to it with a code are signed out. Its ID can never be registered again. This cannot be undone.",
        button: "Delete for good",
        label: "Delete",
        reason: Some(REASON),
        danger: true,
    },
    /// Revoking the token a client manages its own registration with.
    RevokeRegistrationAccess {
        title: "Revoke registration access token",
        description: "Whoever holds it can no longer read, change or delete this client's registration, and the client can't get another one. The client keeps signing users in with its current settings, so check its redirect URIs if the token leaked. This cannot be undone.",
        button: "Revoke the token",
        label: title,
        reason: Some(REASON),
        danger: true,
    },
    /// Registering an API as a resource operators manage.
    RegisterResource {
        title: "Register a resource",
        description: "An API that access tokens are issued for. Its identifier is the aud of those tokens: an absolute https URI, written as the API checks it, which cannot change later. Operators manage it; no account owns it.",
        button: "Register",
        reason: Some(REASON),
    },
    /// Giving a resource another name.
    RenameResource {
        title: "Rename this resource",
        description: "Consent screens and connected apps show the new name at once.",
        button: "Rename",
        reason: Some(REASON),
    },
    /// Defining a scope of a resource, or describing it anew.
    DefineScope {
        title: "Define a scope",
        description: "Clients given the scope can request it for this resource, and the consent screen shows its description. Defining a scope the resource already has describes it anew.",
        button: "Define",
        reason: Some(REASON),
    },
    /// Removing a scope from a resource.
    RemoveScope {
        title: "Remove this scope",
        description: "No client can request it any more, and a refresh token that holds it is refused at its next use.",
        button: "Remove",
        reason: Some(REASON),
        danger: true,
    },
    /// Letting a client ask for a resource's tokens.
    GrantAccess {
        title: "Grant a client access",
        description: "The client can ask for this resource's tokens with these scopes, which replace any it could request before. Users still consent, unless the client is trusted.",
        button: "Grant access",
        reason: Some(REASON),
    },
    /// Ending a client's access to a resource.
    RevokeAccess {
        title: "Revoke this client's access",
        description: "The client gets no more tokens for this resource, and its refresh tokens for it are revoked. Access tokens already issued work until they expire, within five minutes.",
        button: "Revoke access",
        reason: Some(REASON),
        danger: true,
    },
    /// Set the API client.
    BindResource {
        title: "Set the API client",
        description: "Use a confidential client of the same owner for introspection and token exchange. Clear the field to remove the binding.",
        button: "Save changes",
        reason: Some(REASON),
    },
    /// Letting another API act for users at this one.
    AddDelegation {
        title: "Add a delegation",
        description: "Let another API act for users here. Its tokens carrying the first scope can be exchanged for ones carrying the second. It counts once that API's owner accepts it, or at once when one owner manages both.",
        button: "Allow delegation",
        reason: Some(REASON),
    },
    /// Ending another API's delegation at this one.
    RevokeDelegation {
        title: "Revoke this delegation",
        description: "That API can't exchange its tokens for this scope any more. Tokens already issued work until they expire, within five minutes.",
        button: "Revoke",
        reason: Some(REASON),
        danger: true,
    },
    /// Accepting a delegation another API offers.
    AcceptDelegation {
        title: "Accept this delegation",
        description: "This API's client can then exchange its tokens for ones at the other API, for the users who gave an app access here, unless the permission is marked sensitive.",
        button: "Accept",
        reason: Some(REASON),
    },
    /// Declining a delegation another API offers, or ending one accepted.
    DeclineDelegation {
        title: "Decline this delegation",
        description: "It is removed, even if it was accepted, and only the other API's owner can offer it again. Tokens already issued work until they expire, within five minutes.",
        button: "Decline",
        reason: Some(REASON),
        danger: true,
    },
    /// Excluding a scope from token exchange.
    MarkSensitive {
        title: "Mark this scope sensitive",
        description: "Token exchange never grants a sensitive scope, even when a delegation maps to it.",
        button: "Mark sensitive",
        reason: Some(REASON),
    },
    /// Letting token exchange grant a scope again.
    ClearSensitivity {
        title: "Clear this scope's sensitivity",
        description: "Token exchange can grant this scope again. Delegations that map to it count at once.",
        button: "Clear sensitivity",
        reason: Some(REASON),
    },
    /// Deleting a resource for good.
    DeleteResource {
        title: "Delete this resource",
        description: "No client gets tokens for it any more: every refresh token and consent for it ends, with its scopes and the access clients had. Its identifier can be registered again. This cannot be undone.",
        button: "Delete for good",
        label: "Delete",
        reason: Some(REASON),
        danger: true,
    },
    /// Changing an account's display name, with a reason.
    ChangeDisplayName {
        title: "Change this account's display name",
        description: "The account is shown under the new name at once. Applications receive it as its name once they refresh its profile.",
        button: "Change",
        reason: Some(OWNER_REASON),
    },
    /// Freeing a released handle for anyone to claim.
    ReleaseHandle {
        title: "Release this handle",
        description: "Anyone can claim the handle again, such as after a trademark dispute. It is no longer kept for the account that held it.",
        button: "Release",
        reason: Some(REASON),
        danger: true,
    },
    /// Reserving a handle, with who or what it is kept for.
    ReserveHandle {
        title: "Reserve a handle",
        description: "Block the handle and its look-alikes at signup, in settings and for new projects. Existing profiles and projects keep their names. To give the handle to one account, use Change handle and “Allow a reserved handle”. The reservation stays in place.",
        button: "Reserve",
        reason: Some("Who or what it is kept for"),
    },
    /// Removing a handle from the reserved list.
    UnreserveHandle {
        title: "Remove this reservation",
        description: "Remove the reservation for this handle and its look-alikes. Existing profiles and projects keep their names.",
        button: "Remove",
        reason: Some(REASON),
        danger: true,
    },
    /// Attempting a failed or cancelled delivery again.
    RetryDelivery {
        title: "Retry this delivery",
        description: "It is attempted again now.",
        button: "Retry",
        reason: Some(REASON),
    },
    /// Cancelling a pending or failed delivery.
    CancelDelivery {
        title: "Cancel this delivery",
        description: "It is not attempted again unless it is retried.",
        button: "Cancel delivery",
        reason: Some(REASON),
        danger: true,
    },
    /// Publishing a new signing key.
    RotateSigningKey {
        title: "Rotate the signing key",
        description: "Publishes a new key, which signs after a day, once verifiers have fetched it; the current key signs until then. A key already waiting is kept, unless it cannot be opened: then the rotation is refused, and you revoke that key first. Every replica picks up the change within a minute.",
        button: "Rotate",
        reason: Some(REASON),
    },
    /// Deleting a signing key at once.
    RevokeSigningKey {
        title: "Revoke this signing key",
        description: "For a compromised key. It leaves the key set at once, and every replica stops accepting its tokens within a minute; apps verifying with the SDKs keep accepting them for up to 90 minutes. Revoking the key that signs also deletes the waiting and retiring keys, whose private keys were stored beside it, and a new key signs at once.",
        button: "Revoke",
        reason: Some(REASON),
        danger: true,
    },
    /// Sealing every signing key again under the current key-encryption key.
    RewrapSigningKeys {
        title: "Rewrap the signing keys",
        description: "Seals every signing key's private key again under this deployment's key-encryption key, so the key it accepts during a change of key-encryption key can be removed. Every replica must open keys under it first: one that has it neither as its key nor as its accepted one can no longer open them. If a key opens under neither, nothing changes: revoke that key first.",
        button: "Rewrap",
        reason: Some(REASON),
    },
    /// Drafting an announcement, which needs no confirmation.
    DraftAnnouncement {
        title: "New announcement",
        description: "Save it as a draft to check its email first, or send it now.",
        button: "Save draft",
        reason: None,
    },
    /// Changing a draft announcement, which needs no confirmation.
    EditAnnouncement {
        title: "Edit the draft",
        description: "Nothing is sent until you send it.",
        button: "Save draft",
        reason: None,
    },
    /// Sending a draft announcement.
    SendAnnouncement {
        title: "Send this announcement",
        description: "Puts it in every recipient's inbox, and emails it to each with a primary verified address who receives announcements by email, or to all of them if it is essential. Nobody can change or take it back once it is sent.",
        button: "Send",
        reason: None,
    },
    /// Deleting a draft announcement, which needs no confirmation.
    DiscardAnnouncement {
        title: "Discard this draft",
        description: "It is deleted, and goes to nobody.",
        button: "Discard",
        reason: None,
        danger: true,
    },
    /// Posting an update on a current alert, saying where its handling stands.
    UpdateAlert {
        title: "Post an update",
        description: "Say who is handling it and how. The first update acknowledges it: it stops counting as a warning, though it stays current while its condition holds. If the condition changes, or clears and comes back, a new alert is raised.",
        button: "Post an update",
        reason: None,
    },
}

impl Change {
    /// What it is, acting on `target` if it names one, as a row's button is
    /// named: "Remove this scope: notes:read".
    pub(crate) fn confirming(self, target: Option<&str>) -> String {
        match target {
            Some(target) => format!("{}: {target}", self.title()),
            None => self.title().to_owned(),
        }
    }

    /// Its page, as the top bar's search finds it, by its title and `terms`.
    const fn spot(self, terms: &'static str) -> Spot {
        Spot::action(self.title(), terms)
    }
}

/// The label of the reason a change that concerns no account asks for.
pub(crate) const REASON: &str = "Reason";
/// The label of the reason a change to an account asks for.
pub(crate) const OWNER_REASON: &str = "Reason, shown to the owner in their history";
/// The label of the reason starting or undoing an account's recovery asks for.
const RECOVERY_REASON: &str =
    "Reason, shown to the owner in their history: what was asked, never the evidence";

/// A change's button on a row, with where it posts: its page, at `href`. A
/// dashboard confirmed with a passkey makes the change `inline`, from a dialog
/// on the row's page; one that is not links the page, which confirms first, on
/// auth's handoff page.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Action {
    /// The change's page, whose `POST` makes it, with a query naming what it
    /// changes when several rows share the page: also the ID of its dialog.
    pub href: String,
    /// Whether the page it is on may show its form in a dialog.
    pub inline: bool,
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
    Ok(view! {
        page_head(title: change.title(), tip: Some(change.description()))
        alert_notice(message: refusal)
        <section class="card">
            <form class="stack" method="post" data-submit-once="">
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

/// The input of why a change is made, under `label`, holding `value`: 1 to
/// [`MAX_REASON_CHARS`] characters, which the service checks again. A change's own
/// form focuses it (`autofocus`); a longer form, which it ends, starts at its first
/// field.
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
            <input name="reason" required="" maxlength=(MAX_REASON_CHARS.to_string()) value=(value) autofocus=(autofocus)>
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
            <input name="subject" required="" maxlength=(MAX_SUBJECT_CHARS.to_string()) value=(subject) autofocus=(autofocus)>
        </label>
        <label>
            "Text"
            <textarea name="body" required="" rows="14" maxlength=(MAX_BODY_CHARS.to_string())>(body)</textarea>
            <small>"The email starts with “Hello,” and ends with “SourceOrigin”. Separate paragraphs with a blank line. Links are written out in full: mail apps make them clickable."</small>
        </label>
    })
}

/// A row's button making `change` through `action`: a dialog on the page, posting
/// to the change's page with the hidden fields of `child`, once the dashboard
/// confirmed a passkey, which the browser opens and closes with no script; a
/// link to the change's page otherwise. When several rows of a page make the
/// same change to different things, each names its `subject`, which its dialog
/// shows and its button is named by. With a `glyph`, the button is that icon
/// alone, at the end of its row, named by its tip.
#[component]
pub(crate) async fn confirm(
    /// The dashboard action the button belongs to.
    action: &Action,
    /// The change the button makes.
    change: Change,
    #[into]
    #[default]
    /// The icon drawn in place of the button's words, if any.
    glyph: Option<Icon>,
    #[into]
    #[default]
    /// What the dialog names as the subject, if any.
    subject: Option<&str>,
    #[into]
    #[default]
    /// The delegation the change acts on, if any, which the dialog shows in place
    /// of the subject.
    about: Option<&ShownDelegation<'_>>,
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
    let dialog = action.href.as_str();
    let tip = glyph.map(|_| change.label());
    let name = subject
        .map(|subject| change.confirming(Some(subject)))
        .or_else(|| tip.map(str::to_owned));
    Ok(view! {
        let label = view! {
            match glyph {
                Some(glyph) => icon(kind: glyph),
                None => (change.label()),
            }
        };
        if action.inline {
            <button type="button" class=(class) popovertarget=(dialog) aria-label=(name.as_deref()) data-tip=(tip)>(label)</button>
            <div class="dialog" id=(dialog) popover="" role="dialog" aria-labelledby=(format!("title-{dialog}"))>
                <h2 id=(format!("title-{dialog}"))>(change.title())</h2>
                if let Some(about) = about {
                    delegation(shown: about)
                } else if let Some(subject) = subject {
                    <p><strong>(subject)</strong></p>
                }
                <p class="help">(change.description())</p>
                <form method="post" action=(action.href.as_str()) data-submit-once="">
                    (child)
                    reason_field(change: change)
                    <div class="row actions">
                        <button class=(class!("danger" if change.danger()))>(change.button())</button>
                        <button type="button" class="secondary" popovertarget=(dialog) popovertargetaction="hide">"Cancel"</button>
                    </div>
                </form>
            </div>
        } else {
            <a class=(class) href=(action.href.as_str()) aria-label=(name.as_deref()) data-tip=(tip)>(label)</a>
        }
    }
    .boxed())
}

/// A page of its own under an account, which an administrator only reads, its
/// security history or its inbox: headed by the `account` it belongs to, if
/// found, and what the page is, its `title`, with the `tip` saying what it shows
/// and the account's ID below, then the page as `child`.
#[component]
pub async fn account_settings<'a>(
    #[into]
    #[default]
    /// The account the page belongs to, if it was found.
    account: Option<Target<'a>>,
    /// What the page is.
    title: &'a str,
    /// What the page shows, if it says.
    #[default]
    tip: Option<&'a str>,
    /// The page's content.
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: account.map_or_else(
                || title.to_owned(),
                |account| format!("{} · {title}", account.name),
            ),
            tip: tip,
            id: account.and_then(|account| account.id),
        )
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
            <div class="table-wrap" tabindex="0">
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
        page_head(title: "Confirmed")
        <p class="notice" role="status">
            "Changes are confirmed for five minutes. Go back to the tab with your change, and submit it again."
        </p>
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
    use super::{Action, Change, HandoffQuery, TabGroup, confirm, handoff_proof};
    use sourceorigin_common::ResourceId;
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

    /// Two rows whose changes differ by one character, even one that is neither a
    /// letter nor a digit, each open their own dialog.
    #[tokio::test]
    async fn each_rows_button_opens_its_own_dialog() {
        let cx = Cx::default();
        let accept = format!("/resources/{}/offers/accept", ResourceId::new());
        let mut dialogs = HashSet::new();
        for scope in ["files-read", "files_read"] {
            let action = Action {
                href: format!(
                    "{accept}?target=https%3A%2F%2Fnotes.example%2Fapi&from_scope={scope}&to_scope=notes"
                ),
                inline: true,
            };
            let row = view! { cx =>
                confirm(action: &action, change: Change::AcceptDelegation, subject: scope)
            }
            .single()
            .await
            .expect("the button")
            .render(&cx);
            let (_, target) = row.split_once(r#"popovertarget=""#).expect("a target");
            let (target, _) = target.split_once('"').expect("its end");
            assert!(row.contains(&format!(r#" id="{target}""#)), "{row}");
            assert!(dialogs.insert(target.to_owned()), "{target}");
        }
    }
}
