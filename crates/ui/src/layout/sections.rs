//! The account's sections, its settings and the developer console, and their
//! pages in the shell: its sidebar, and what they show a browser that is not
//! signed in.

use super::{
    Crumb, Destination, Group, Label, NavGroup, NavItem, PasskeySignal, Policies, Preferences,
    Search, Searchable, Shell, Shortcut, ShortcutKind, Spot, Who, page_messages, shell,
};
use crate::{AppLink, Messages, icons::Icon, settings::Tab};
use sourceorigin_common::TraceId;
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

/// A section of the account's pages, which the sidebar groups.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Section {
    /// The account's settings.
    Account,
    /// The developer console: the apps the account registers.
    Developers,
}

impl Section {
    /// Its name, in the sidebar and the crumb.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Account => "Account",
            Self::Developers => "Developers",
        }
    }

    /// What its pages ask a browser that is not signed in, and why.
    const fn sign_in(self) -> (&'static str, &'static str) {
        match self {
            Self::Account => (
                "Sign in to see your settings",
                "Use your Origin Account to manage your passkeys, devices and linked providers.",
            ),
            Self::Developers => (
                "Sign in to manage your apps",
                "Use your Origin Account to register and manage the apps that sign users in with it.",
            ),
        }
    }
}

/// A page of the developer console, which the sidebar lists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum ConsolePage {
    /// The apps the account registered.
    Apps,
    /// The APIs the account registered.
    Apis,
    /// The registration tokens the account issued.
    Tokens,
}

impl Label for ConsolePage {
    fn label(self) -> &'static str {
        match self {
            Self::Apps => "Your apps",
            Self::Apis => "Your APIs",
            Self::Tokens => "Registration tokens",
        }
    }
}

impl Searchable for ConsolePage {
    fn icon(self) -> Icon {
        match self {
            Self::Apps => Icon::Client,
            Self::Apis => Icon::Code,
            Self::Tokens => Icon::Key,
        }
    }

    fn terms(self) -> &'static str {
        match self {
            Self::Apps => "developer console oidc oauth clients applications",
            Self::Apis => "resources apis access tokens audience scopes",
            Self::Tokens => "dynamic registration initial access tokens",
        }
    }
}

/// The account's sidebar: each settings tab's page in `tabs`, `current` among
/// them, if a tab is shown, and the developer console's apps at `developers` and
/// APIs at `apis`, one of which is current when `section` is the console. The
/// top bar's search finds those, the settings on them and the account's `apps`.
#[derive(Clone, Copy, Debug)]
pub struct AccountNav<'a> {
    /// The section shown.
    pub section: Section,
    /// Each settings tab's page.
    pub tabs: &'a [(Tab, &'a str)],
    /// The settings tab shown, if the page is one.
    pub current: Option<Tab>,
    /// The developer console's home.
    pub developers: &'a str,
    /// Registering an app, in the developer console.
    pub register: &'a str,
    /// The APIs the account registered, in the developer console.
    pub apis: &'a str,
    /// Where the account issues and revokes registration tokens.
    pub tokens: &'a str,
    /// The account's apps, in the developer console.
    pub apps: &'a [AppLink<'a>],
    /// The admin dashboard, for an account that administers Origin Auth; a section of
    /// its own in the sidebar, which nobody else sees.
    pub dashboard: Option<&'a str>,
    /// How many notifications are unread, which the inbox's tab counts.
    pub unread: u64,
}

impl<'a> AccountNav<'a> {
    /// The developer console's pages, each with where it is, in the order the
    /// sidebar lists them.
    const fn console(&self) -> [(ConsolePage, &'a str); 3] {
        [
            (ConsolePage::Apps, self.developers),
            (ConsolePage::Apis, self.apis),
            (ConsolePage::Tokens, self.tokens),
        ]
    }

    /// The developer console's page holding the URL `here`: [`ConsolePage::Apps`]
    /// unless it is one of the others. `None` outside the console.
    fn console_page(&self, here: &str) -> Option<ConsolePage> {
        (self.section == Section::Developers).then(|| {
            if here == self.tokens {
                ConsolePage::Tokens
            } else if here.starts_with(self.apis) {
                ConsolePage::Apis
            } else {
                ConsolePage::Apps
            }
        })
    }

    /// The top bar's search, finding `destinations`, which the page holds: it
    /// asks the server nothing, and has no page of its own.
    const fn search<'b>(destinations: &'b [Destination<'b>]) -> Search<'b> {
        Search {
            placeholder: "Search settings and apps",
            destinations,
            suggest: None,
            page: None,
        }
    }

    /// What the top bar's search finds: every settings tab and what is on it,
    /// the developer console and each of the account's apps, and the dashboard
    /// for an administrator.
    fn destinations(&self) -> Vec<Destination<'_>> {
        let mut found: Vec<_> = Destination::tabs("Account settings", self.tabs).collect();
        found.extend(Tab::spots(self.tabs));
        found.extend(Destination::tabs(
            Section::Developers.label(),
            &self.console(),
        ));
        found.push(Destination::spot(
            ConsolePage::Apps.label(),
            ConsolePage::Apps.icon(),
            self.register.to_owned(),
            Spot::action(
                "Register an app",
                "new app create client oauth oidc application",
            ),
        ));
        found.extend(self.apps.iter().flat_map(AppLink::destinations));
        found.extend(self.dashboard.map(|href| Destination {
            group: Group::Pages,
            icon: Icon::Shield,
            title: "Admin dashboard".into(),
            trail: "Admin".into(),
            terms: "administrator administration operators".into(),
            href: href.into(),
        }));
        found
    }
}

/// A signed-in page of `section`, in the account's shell: the sidebar of `nav`
/// for `who`, whose passkey script tells the password manager `signal`, signing
/// out by posting to `sign_out`, the preference forms posting to
/// `preferences_action`, reversing `preferences`, and coming back to `here`,
/// the page named `title` in the crumb after `trail`, the pages it is under,
/// and the status bar linking SourceOrigin's `policies`; an administrator's sidebar
/// also links the dashboard. Then what the account's `recovery` that can still
/// be undone asks, if any, such as a [`crate::recovery_banner`]; the page's
/// `head`, such as an app's tabs, its `messages`, and the page as `child`.
#[component]
pub async fn account<'a>(
    /// The sidebar's links.
    nav: AccountNav<'a>,
    /// Who is signed in.
    who: Who<'a>,
    /// What the passkey script tells the password manager.
    signal: PasskeySignal<'a>,
    /// The pages the current one is under.
    #[default]
    trail: &'a [(Crumb<'a>, &'a str)],
    /// The current page, in the crumb.
    title: Crumb<'a>,
    /// Where the home page is.
    home: &'a str,
    /// Where signing out goes.
    sign_out: &'a str,
    /// The theme and sidebar the browser prefers.
    preferences: Preferences,
    /// Where the preferences post.
    preferences_action: &'a str,
    /// The page's own address.
    here: &'a str,
    /// The policies the status bar links.
    policies: Policies<'a>,
    /// The trace of the request, if it has one.
    #[default]
    reference: Option<TraceId>,
    #[into]
    #[default]
    /// What the account's recovery asks, if one can be undone.
    recovery: Child<'_>,
    #[into]
    #[default]
    /// What sits above the page, such as an app's tabs.
    head: Child<'_>,
    /// The failure and the notice to show.
    #[default]
    messages: Messages<'a>,
    /// The page.
    child: Child<'_>,
) -> Result<impl View> {
    let tabs: Vec<_> = nav
        .tabs
        .iter()
        .map(|(tab, href)| NavItem {
            icon: tab.icon(),
            label: tab.label(),
            href,
            current: nav.current == Some(*tab),
            warning: false,
            count: (*tab == Tab::Notifications && nav.unread > 0).then_some(nav.unread),
        })
        .collect();
    let shortcuts: Vec<_> = nav
        .tabs
        .iter()
        .find(|(tab, _)| *tab == Tab::Notifications)
        .map(|(_, href)| Shortcut {
            kind: ShortcutKind::Inbox,
            href,
            count: nav.unread,
        })
        .into_iter()
        .collect();
    let console_page = nav.console_page(here);
    let console = nav.console().map(|(page, href)| NavItem {
        icon: page.icon(),
        label: page.label(),
        href,
        current: console_page == Some(page),
        warning: false,
        count: None,
    });
    let dashboard: Vec<_> = nav
        .dashboard
        .map(|href| NavItem {
            icon: Icon::Shield,
            label: "Admin dashboard",
            href,
            current: false,
            warning: false,
            count: None,
        })
        .into_iter()
        .collect();
    Ok(view! {
        let destinations = nav.destinations();
        let search = AccountNav::search(&destinations);
        let groups: Vec<_> = [
            Some(NavGroup {
                label: Some("account"),
                items: &tabs,
            }),
            Some(NavGroup {
                label: Some("developers"),
                items: &console,
            }),
            (!dashboard.is_empty()).then_some(NavGroup {
                label: Some("admin"),
                items: &dashboard,
            }),
        ]
        .into_iter()
        .flatten()
        .collect();
        let frame = Shell {
            home,
            area: nav.section.label(),
            area_home: match nav.section {
                Section::Account => home,
                Section::Developers => nav.developers,
            },
            groups: &groups,
            who: Some(who),
            signal: Some(signal),
            me: Some(home),
            shortcuts: &shortcuts,
            trail,
            page: title,
            search: Some(search),
            preferences,
            preferences_action,
            here,
            sign_out: Some(sign_out),
            health: None,
            environment: None,
            policies,
            reference,
        };
        shell(
            frame: &frame,
            (recovery)
            (head)
            page_messages(messages: messages)
            (child)
        )
    })
}

/// What `section`'s pages show a browser that is not signed in: a link to sign
/// in, at `sign_in`, which comes back to the page.
#[component]
pub async fn signed_out(
    /// The section the page belongs to.
    section: Section,
    /// Where to sign in.
    sign_in: &str,
) -> Result<impl View> {
    let (title, why) = section.sign_in();
    Ok(view! {
        <h1>(title)</h1>
        <p class="lead">(why)</p>
        <a class="button" href=(sign_in)>"Sign in"</a>
    })
}
