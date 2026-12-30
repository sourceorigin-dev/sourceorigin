//! The developer console: the apps an account registers as `OpenID` Connect
//! clients, registering one, and each app's overview, insights, settings and
//! secrets.
//!
//! A secret shows only in the response to the change that made it, a registration
//! or a rotation: the change's query holds it in a field no link or form
//! serializes, and the panel showing it asks the passkey script to put back the
//! page's own address, so reloading gets the page without it.

use crate::{
    charts::{Bar, Charted, Figure, Hue, Series, bar_chart, compact, figures, line_chart},
    clients::{
        ClientDraft, ClientRow, Connection, FieldError, Grace, Revealed, SecretRow, client_facts,
        client_form, client_status, copy, registration_token_status, secret_panel, secrets_list,
        step_bar, undefined_scopes_notice,
    },
    form::{Checkbox, Precision, Query, change_form, icon_link, open, time},
    icons::Icon,
    layout::{Destination, Group, Label, Spot, info, navigation, page_head, refused_button},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    ClientId, MAX_NAME_CHARS,
    admin::AuthorizationStepKind,
    clients::{ClientKind, ClientStatus},
    protocol::oauth::Scope,
};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// The Rust SDK, `sourceorigin-auth`, on docs.rs.
const RUST_SDK: &str = "https://docs.rs/sourceorigin-auth";
/// The TypeScript SDK, `@sourceorigin/auth`, on npm. Its `@sourceorigin/auth/browser`
/// signs users in from the browser.
const TYPESCRIPT_SDK: &str = "https://www.npmjs.com/package/@sourceorigin/auth";
/// The Rust SDK's version the example depends on: this crate's, since every
/// crate shares the workspace version and the SDK is published at it.
const RUST_SDK_VERSION: &str = env!("CARGO_PKG_VERSION");
/// The guide to asking for a passkey before sensitive actions.
const STEP_UP_GUIDE: &str = "https://docs.sourceorigin.dev/user/apps/step-up.html";

/// What the page of one app, API or notification, as `what` names it, says when
/// the account has no such thing.
#[must_use]
pub fn missing(what: &str) -> String {
    format!("This {what} does not exist, or it is not yours.")
}

/// What the new-app page posts, named by its `action` field.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum NewAppChange {
    /// Registers an app with what was typed, once confirmed with a passkey.
    Register {
        /// Its kind, which the form's radio group chooses: confidential when the
        /// form sends none, as the group starts there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        kind: Option<ClientKind>,
        /// Its settings.
        #[serde(flatten)]
        draft: ClientDraft,
    },
}

impl NewAppChange {
    /// The kind the form's radio group starts at.
    pub const DEFAULT_KIND: ClientKind = ClientKind::Confidential;
}

/// The new-app page's query, which only holds what a registration's answer shows.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct NewAppState {
    /// The kind a registration that failed chose.
    #[serde(skip)]
    pub kind: Option<ClientKind>,
    /// What a registration that failed was given, to ask for it again.
    #[serde(skip)]
    pub draft: Option<ClientDraft>,
    /// The confidential app just registered, whose secret shows only in this
    /// response.
    #[serde(skip)]
    pub registered: Option<Registered>,
}

impl Query for NewAppState {}

/// A confidential app just registered.
#[derive(Debug)]
pub struct Registered {
    /// Its overview page.
    pub overview: String,
    /// Its secret.
    pub secret: Revealed,
}

/// What an app's settings page posts, named by its `action` field.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum AppChange {
    /// Saves what was typed, once confirmed with a passkey.
    Save {
        /// The settings.
        #[serde(flatten)]
        draft: ClientDraft,
    },
    /// Stops the app signing users in until it is enabled again, once confirmed
    /// with a passkey.
    Disable {},
    /// Lets the app sign users in again, refresh tokens included, once confirmed
    /// with a passkey.
    Enable {},
    /// Revokes the token the app manages its own registration with, once confirmed
    /// with a passkey.
    RevokeRegistrationAccess {},
    /// Deletes the app for good, once confirmed with a passkey.
    Delete {},
}

/// Which row of an app's settings is open, as the page's query names it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AppSettingsState {
    /// The deletion awaits confirmation.
    #[serde(rename = "delete", default, skip_serializing_if = "Checkbox::is_off")]
    pub deleting: Checkbox,
    /// What a save that failed was given, to ask for it again.
    #[serde(skip)]
    pub draft: Option<ClientDraft>,
}

impl Query for AppSettingsState {}

/// What an app's secrets page posts, named by its `action` field.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SecretsChange {
    /// Gives the app a new secret, once confirmed with a passkey.
    Rotate {
        /// How long the earlier ones keep working, which the form's select
        /// chooses: a day when the form sends none, as the select starts there.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        grace: Option<Grace>,
    },
}

/// An app's secrets page's query, which only holds what a rotation's answer shows.
#[derive(Debug, Default, Serialize, Deserialize)]
pub struct SecretsState {
    /// The grace a rotation that failed chose.
    #[serde(skip)]
    pub grace: Option<Grace>,
    /// The secret just made, shown only in this response.
    #[serde(skip)]
    pub rotated: Option<Revealed>,
}

impl Query for SecretsState {}

/// One of the account's apps, and its pages.
#[derive(Clone, Debug)]
pub struct AppLink<'a> {
    /// The app.
    pub client: ClientRow<'a>,
    /// Its overview page.
    pub page: String,
    /// Its insights page.
    pub insights: String,
    /// Its settings page.
    pub settings: String,
    /// Its secrets page, for a confidential app.
    pub secrets: Option<String>,
}

/// The pages of one app, in the order its tabs list them. A public app has no
/// secrets.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AppTab {
    /// What its `OpenID` Connect library needs.
    Overview,
    /// How it is used: how far its sign-ins get, and its tokens.
    Insights,
    /// Its settings, disabling and deleting it.
    Settings,
    /// A confidential app's secrets.
    Secrets,
}

impl AppTab {
    /// The tab's label, also its page's title in the browser.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Overview => "Overview",
            Self::Insights => "Insights",
            Self::Settings => "Settings",
            Self::Secrets => "Secrets",
        }
    }
}

impl Label for AppTab {
    /// [`AppTab::label`].
    fn label(self) -> &'static str {
        self.label()
    }
}

impl AppLink<'_> {
    /// What search finds of it: its overview, by its name or ID, then its
    /// insights, its settings and, for a confidential app, its secrets.
    pub(crate) fn destinations(&self) -> impl Iterator<Item = Destination<'_>> {
        let name = self.client.name;
        let app = Destination {
            group: Group::Apps,
            icon: Icon::Code,
            title: name.into(),
            trail: self.client.id.as_str().into(),
            terms: "app client overview".into(),
            href: self.page.as_str().into(),
        };
        let insights = Spot::setting(
            AppTab::Insights.label(),
            "analytics statistics sign-ins funnel conversion tokens usage",
        );
        let settings = Spot::setting(
            AppTab::Settings.label(),
            "redirect uris callback scopes logout refresh disable enable delete rename revoke registration access token",
        );
        let secrets = Spot::setting(AppTab::Secrets.label(), "client secret rotate credentials");
        let tabs = [
            Some((&self.insights, insights)),
            Some((&self.settings, settings)),
            self.secrets.as_ref().map(|page| (page, secrets)),
        ];
        std::iter::once(app).chain(
            tabs.into_iter()
                .flatten()
                .map(move |(page, spot)| Destination::spot(name, Icon::Code, page.clone(), spot)),
        )
    }
}

impl ClientRow<'_> {
    /// A Rust program signing users in through this confidential app at `issuer`,
    /// with the Rust SDK's axum routes. It never holds the secret or the cookie key:
    /// it reads them from the environment.
    fn rust_example(&self, issuer: &str) -> String {
        let id = self.id;
        let redirect = self
            .redirect_uris
            .first()
            .map_or("https://app.example/auth/callback", String::as_str);
        let scopes = self
            .allowed_scopes
            .iter()
            .map(String::as_str)
            .filter(|scope| *scope != Scope::OpenId.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        format!(
            r#"// Cargo.toml, with axum at the SDK's version, so its router and layer fit yours:
// [dependencies]
// sourceorigin-auth = {{ version = "{RUST_SDK_VERSION}", features = ["axum"] }}
// axum = "0.8"
// tokio = {{ version = "1", features = ["macros", "rt-multi-thread", "net"] }}
use axum::{{Router, routing::get}};
use sourceorigin_auth::axum::{{CookieKey, LoginRoutes, SignedIn}};
use sourceorigin_auth::{{ClientConfig, Credentials, Issuer}};

async fn home(user: SignedIn) -> String {{
    format!("Hello {{}}", user.name())
}}

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {{
    let issuer = Issuer::discover("{issuer}").await?;
    let config = ClientConfig {{
        client_id: "{id}".parse()?,
        credentials: Credentials::Secret(std::env::var("SOURCEORIGIN_CLIENT_SECRET")?.into()),
        // The login routes' callback, nested at /auth below: register it as a redirect URI.
        redirect_uri: "{redirect}".parse()?,
    }};
    // Seals the session cookie, which holds the user's tokens: the same key on every
    // server, generated once with `openssl rand -base64 32`.
    let key = CookieKey::parse(&std::env::var("SOURCEORIGIN_COOKIE_KEY")?)?;
    let auth = LoginRoutes::new(issuer.client(config), key)?.scopes("{scopes}".parse()?);
    let app = Router::new()
        .route("/", get(home))
        .nest("/auth", auth.router())
        .layer(auth.layer());
    let listener = tokio::net::TcpListener::bind("127.0.0.1:3000").await?;
    axum::serve(listener, app).await?;
    Ok(())
}}"#
        )
    }
}

/// The console's home: the account's apps, each with its page in `links`, of the
/// `limit` it may have, the plus in the card's header registering one at `new`
/// while it may, and where to learn more.
#[component]
pub async fn apps<'a>(
    /// The apps, each with its page.
    links: &'a [AppLink<'a>],
    /// The most apps the account may have.
    limit: u32,
    /// Where an app is registered.
    new: &'a str,
) -> Result<impl View> {
    let count = links.len();
    let room = u32::try_from(count).is_ok_and(|count| count < limit);
    Ok(view! {
        page_head(title: "Your apps")
        <section class="card" aria-labelledby="apps-heading">
            <header>
                <h2 id="apps-heading">"Apps " <span class="count">(format!("{count} / {limit}"))</span></h2>
                if room {
                    icon_link(href: new, kind: Icon::Plus, name: "Register an app", class: "tip-end")
                } else {
                    refused_button(
                        name: "Register an app",
                        reason: "Delete an app to register another",
                        class: "icon-button tip-end",
                        glyph: Icon::Plus,
                    )
                }
            </header>
            <ul class="list">
                for app in links {
                    <li>
                        <div class="text">
                            <a href=(app.page.as_str())><strong>(app.client.name)</strong></a>
                            " " client_status(client: app.client)
                            <small>
                                <code>(app.client.id.as_str())</code>
                                (format!(" · {} · ", app.client.kind_name()))
                                if let Some(at) = app.client.last_used_at {
                                    "last used " time(at: at, precision: Precision::Day)
                                } else {
                                    "never used"
                                }
                            </small>
                        </div>
                    </li>
                }
            </ul>
            if links.is_empty() {
                <p class="empty">"You have no apps yet. Register one to get its client ID."</p>
            }
        </section>
        <section class="card" aria-labelledby="docs-heading">
            <header><h2 id="docs-heading">"How it works"</h2></header>
            <div class="body">
                <p>
                    "Origin Auth is a standard OpenID Connect provider. Each app gets a client ID, and apps with a backend a secret. Use the Rust or TypeScript SDK, or any OpenID Connect library with the settings on your app's page."
                </p>
                <ul>
                    <li><a href=(RUST_SDK)>"Rust SDK (" <code>"sourceorigin-auth"</code> ")"</a></li>
                    <li><a href=(TYPESCRIPT_SDK)>"TypeScript SDK (" <code>"@sourceorigin/auth"</code> ")"</a></li>
                    <li><a href=(STEP_UP_GUIDE)>"Asking for a passkey before sensitive actions (step-up)"</a></li>
                </ul>
            </div>
        </section>
    })
}

/// Registering an app on `page`: the form showing
/// `draft` and the kind `state` chose, which needs a passkey confirmation unless
/// `confirmed`, with the service's `error` beside its input. Once a confidential
/// app is registered, its secret instead, once.
#[component]
pub async fn new_app<'a>(
    /// The page the form is on.
    page: &'a str,
    /// The kind chosen, and what the last attempt said.
    state: &'a NewAppState,
    /// The values the form holds.
    draft: &'a ClientDraft,
    /// Whether a passkey confirmed the change.
    confirmed: bool,
    /// Why the service refused a setting, if it did.
    #[default]
    error: Option<FieldError<'a>>,
) -> Result<impl View> {
    Ok(view! {
        if let Some(registered) = &state.registered {
            secret_panel(secret: &registered.secret, page: page, next: registered.overview.as_str())
        } else {
            page_head(
                title: "Register an app",
                tip: Some("Its client ID is ready as soon as it is registered."),
            )
            client_form(
                action: page,
                change: NewAppChange::Register { kind: None, draft: ClientDraft::default() },
                draft: draft,
                kind: Some(state.kind.unwrap_or(NewAppChange::DEFAULT_KIND)),
                label: "Register app",
                error: error,
                confirm: !confirmed,
            )
        }
    })
}

/// An app's page's opening: the app's name and status, and its `tabs`,
/// `current` among them.
#[component]
pub async fn app_header<'a>(
    /// The app.
    client: ClientRow<'a>,
    /// The app's tabs, each with its page.
    tabs: &'a [(AppTab, String)],
    /// The tab shown.
    current: AppTab,
) -> Result<impl View> {
    let tabs: Vec<_> = tabs
        .iter()
        .map(|(tab, href)| (*tab, href.as_str()))
        .collect();
    Ok(view! {
        page_head(
            title: client.name,
            id: Some(client.id.as_str()),
            actions: view! { client_status(client: client) },
        )
        navigation(label: "App", class: "tabs", links: &tabs, current: current)
    })
}

/// An app's overview: why it does not sign users in, if it does not, what its
/// `OpenID` Connect library needs, found through `connection`, a Rust example and
/// how to ask for a passkey. `secrets`, given for a confidential app, links its
/// secrets page.
#[component]
pub async fn overview<'a>(
    /// The app.
    client: ClientRow<'a>,
    /// Where a client library finds the service.
    connection: Connection<'a>,
    /// Where the secrets are, if the app is confidential.
    #[default]
    secrets: Option<&'a str>,
) -> Result<impl View> {
    let confidential = client.kind == ClientKind::Confidential;
    let example = confidential.then(|| client.rust_example(connection.issuer));
    Ok(view! {
        if let ClientStatus::Suspended { at } = client.status {
            <p class="notice error">
                "An administrator suspended this app on " time(at: at, precision: Precision::Day)
                ": it cannot sign users in. Contact them to restore it."
            </p>
        } else if client.status == ClientStatus::Disabled {
            <p class="notice warning">
                "This app is disabled: it cannot sign users in until you enable it in its settings."
            </p>
        }
        <section class="card" aria-labelledby="oidc-heading">
            <header>
                <h2 id="oidc-heading">"OpenID Connect settings"</h2>
                info(text: if confidential {
                    "For any OpenID Connect library. Use the authorization code flow with PKCE (S256), and send the client secret with HTTP Basic authentication."
                } else {
                    "For any OpenID Connect library. Use the authorization code flow with PKCE (S256)."
                })
            </header>
            <div class="body">
                client_facts(client: client, connection: connection)
                if let Some(secrets) = secrets {
                    <p class="help">
                        "Keep the client secret on your server, for example in a " <code>"SOURCEORIGIN_CLIENT_SECRET"</code>
                        " environment variable. Lost it? Rotate it on the " <a href=(secrets)>"Secrets"</a> " tab."
                    </p>
                }
            </div>
        </section>
        if let Some(example) = example {
            <section class="card" aria-labelledby="rust-heading">
                <header>
                    <h2 id="rust-heading">"Rust with axum"</h2>
                    copy(target: "rust-example", label: "Rust example")
                </header>
                <div class="body">
                    <p class="help">
                        "The " <a href=(RUST_SDK)>"Rust SDK"</a> " signs users in on your server. Their tokens stay in a cookie sealed with your key, which the browser cannot read. In Node, Bun or Workers, the "
                        <a href=(TYPESCRIPT_SDK)>"TypeScript SDK"</a> "'s " <code>"@sourceorigin/auth/server"</code> " does the same."
                    </p>
                    <pre><code id="rust-example">(example)</code></pre>
                </div>
            </section>
        } else {
            <section class="card" aria-labelledby="browser-heading">
                <header><h2 id="browser-heading">"Signing in from the browser"</h2></header>
                <p class="help">
                    "A public app has no secret, so it signs users in from the browser, with the "
                    <a href=(TYPESCRIPT_SDK)>"TypeScript SDK"</a> "'s " <code>"@sourceorigin/auth/browser"</code>
                    ". To sign users in on a server, register a confidential app."
                </p>
            </section>
        }
        <section class="card" aria-labelledby="step-up-heading">
            <header><h2 id="step-up-heading">"Sensitive actions"</h2></header>
            <p class="help">
                "Before an action that needs a fresh passkey, such as deleting data, your app can ask users to sign in again with one. "
                <a href=(STEP_UP_GUIDE)>"The step-up guide"</a> " explains how."
            </p>
        </section>
    })
}

/// What an app's Insights tab can show.
pub type InsightsPage = Charted<InsightsReport>;

/// An app's insights over its last 30 whole days, in plain rows.
#[derive(Clone, Debug, PartialEq)]
pub struct InsightsReport {
    /// About how often each step of signing in to it was reached, in order: a
    /// sum of days each rounded to a multiple of the floor, or none when every
    /// day rounded down to none.
    pub steps: Vec<(AuthorizationStepKind, Option<f64>)>,
    /// The days, labelled `Nov 24`.
    pub days: Vec<String>,
    /// Tokens issued for a sign-in, a browser's code exchanged or a device's
    /// redeemed, per day.
    pub signed_in: Vec<f64>,
    /// Tokens issued refreshing a sign-in, per day.
    pub refreshed: Vec<f64>,
    /// Tokens the app got for itself, per day, when it is registered to get
    /// them or got some in these days.
    pub own: Option<Vec<f64>>,
}

/// An app's Insights: how far sign-ins to it got, and the tokens it was issued,
/// over its last 30 whole days. Each day's counts of steps round to a multiple
/// of `floor`.
#[component]
pub async fn app_insights(
    /// What the tab shows: its charts, or why there are none.
    page: InsightsPage,
    /// What counts of steps round to multiples of.
    floor: u32,
) -> Result<impl View> {
    Ok(view! {
        match page {
            Charted::Off => {
                <p class="notice">"Insights aren't available on this server."</p>
            }
            Charted::Unavailable => {
                <p class="notice error">"Insights couldn't be read just now. Try again in a minute."</p>
            }
            Charted::Shown(report) => {
                insights_report(report: report, floor: floor)
            }
        }
    })
}

/// The charts of `report`: how far sign-ins get, each step with its share of
/// those requested, then the tokens issued, opening with their totals, with
/// the app's own below them when it has any.
#[component]
async fn insights_report(
    /// The app's insights.
    report: InsightsReport,
    /// What counts of steps round to multiples of.
    floor: u32,
) -> Result<impl View> {
    let count = |kind| {
        report
            .steps
            .iter()
            .find_map(|(step, count)| (*step == kind).then_some(*count).flatten())
    };
    let requested = count(AuthorizationStepKind::Requested);
    let about = |count: Option<f64>| {
        count.map_or_else(
            || "Too few to show".to_owned(),
            |count| format!("About {}", compact(count)),
        )
    };
    let steps: Vec<Bar> = report
        .steps
        .iter()
        .map(|(step, count)| Bar {
            shown: about(*count),
            ..step_bar(*step, count.unwrap_or(0.0), count.and(requested))
        })
        .collect();
    let total = |values: &[f64]| values.iter().sum::<f64>();
    let mut token_figures = vec![
        Figure {
            name: "Sign-ins",
            hue: Hue::First,
            column: false,
            value: compact(total(&report.signed_in)),
            detail: None,
        },
        Figure {
            name: "Refreshes",
            hue: Hue::Second,
            column: false,
            value: compact(total(&report.refreshed)),
            detail: None,
        },
    ];
    if let Some(own) = &report.own {
        token_figures.push(Figure {
            name: "For your app itself",
            hue: Hue::Third,
            column: true,
            value: compact(total(own)),
            detail: None,
        });
    }
    let counted = format!(
        "Each step of signing in to your app over its last 30 whole days, in UTC, a day showing by 02:00 UTC the next. A device counts each code it asks for, then the consent page each time its person looks the code up, never the sign-in page. Counts are of steps, not people, and approximate: each day's is moved by a small secret amount, then rounded down to a multiple of {floor}. Browsers that send Global Privacy Control aren't counted, beyond a device's request for a code. People who left usage statistics count only until they sign in, so some sign-ins that seem to stop at the sign-in page, or a device's at its request, went on."
    );
    let issued = if report.own.is_some() {
        "Exact counts of the token responses your app received: a sign-in is a code exchanged or a device's code redeemed, a refresh a refresh token used, and For your app itself the tokens it got with its own credentials."
    } else {
        "Exact counts of the token responses your app received: a sign-in is a code exchanged or a device's code redeemed, a refresh a refresh token used."
    };
    Ok(view! {
        <section class="card" aria-labelledby="funnel-heading">
            <header>
                <h2 id="funnel-heading">"How far sign-ins get"</h2>
                info(text: &counted)
            </header>
            <div class="body">
                if report.steps.iter().all(|(_, count)| count.is_none()) {
                    <p class="empty">(format!("Nothing to show yet: counts appear from about {floor}."))</p>
                }
                bar_chart(caption: "Sign-ins to this app, by step", points: &steps)
            </div>
        </section>
        <section class="card" aria-labelledby="tokens-heading">
            <header>
                <h2 id="tokens-heading">"Tokens issued"</h2>
                info(text: issued)
            </header>
            <div class="body">
                figures(totals: token_figures)
                line_chart(
                    caption: "Tokens issued per day",
                    labels: &report.days,
                    series: vec![
                        Series { name: "Sign-ins", values: report.signed_in.clone() },
                        Series { name: "Refreshes", values: report.refreshed.clone() },
                    ],
                    strip: report.own.clone().map(|values| Series { name: "For your app itself", values }),
                    keyed: true,
                    every: 7,
                )
            </div>
        </section>
    })
}

/// An app's settings on `page`: its form, showing what a save that failed was
/// given or the app as it is, with the service's `error` beside its input; then
/// disabling or enabling it, whether it has a registration access token and
/// revoking it, and deleting the app, whose confirmation `state` opens.
/// Each change needs a passkey confirmation unless `confirmed`.
#[component]
pub async fn app_settings<'a>(
    /// The page the form is on.
    page: &'a str,
    /// The app.
    client: ClientRow<'a>,
    /// Whether the app has a registration access token.
    registration_access: bool,
    /// What the failed save was given, and whether the deletion awaits
    /// confirmation.
    state: &'a AppSettingsState,
    /// Whether a passkey confirmed the change.
    confirmed: bool,
    /// Why the service refused a setting, if it did.
    #[default]
    error: Option<FieldError<'a>>,
) -> Result<impl View> {
    let shown = state
        .draft
        .clone()
        .unwrap_or_else(|| ClientDraft::from(&client));
    let (title, help, toggle) = match client.status {
        ClientStatus::Suspended { .. } => (
            "Suspended",
            "An administrator suspended this app. Contact them to restore it.",
            None,
        ),
        ClientStatus::Enabled => (
            "Disable this app",
            "It stops signing users in, exchanging codes and refreshing tokens until you enable it again.",
            Some((AppChange::Disable {}, "Disable")),
        ),
        ClientStatus::Disabled => (
            "Enable this app",
            "It can sign users in again.",
            Some((AppChange::Enable {}, "Enable")),
        ),
        ClientStatus::Deleted { .. } => ("Deleted", "This app was deleted.", None),
    };
    Ok(view! {
        undefined_scopes_notice(client: &client)
        client_form(
            action: page,
            change: AppChange::Save { draft: ClientDraft::default() },
            draft: &shown,
            label: "Save changes",
            error: error,
            confirm: !confirmed,
        )
        <section class="card" aria-labelledby="danger-heading">
            <header><h2 id="danger-heading">"Danger zone"</h2></header>
            <ul class="list">
                <li>
                    <div class="text">
                        <strong>(title)</strong>
                        <small>(help)</small>
                    </div>
                    if let Some((change, label)) = toggle {
                        change_form(
                            action: page,
                            change: change,
                            label: label,
                            class: "secondary small",
                            confirm: !confirmed,
                        )
                    }
                </li>
                <li>
                    <div class="text">
                        <strong>"Registration access token"</strong>
                        <small>
                            if registration_access {
                                "Whoever holds it can change this app's settings, redirect URIs included, or delete it. If it leaked, revoke it: the app keeps signing users in, but can't get another one."
                            } else {
                                "None: this app can't change its own settings."
                            }
                        </small>
                    </div>
                    if registration_access {
                        change_form(
                            action: page,
                            change: AppChange::RevokeRegistrationAccess {},
                            label: "Revoke",
                            class: "danger small",
                            aria_label: Some("Revoke the registration access token".to_owned()),
                            confirm: !confirmed,
                        )
                    }
                </li>
                if state.deleting.0 {
                    <li class="open">
                        <strong tabindex="-1" autofocus="">(format!("Delete “{}”?", client.name))</strong>
                        <p class="help">
                            "It stops working at once: its refresh tokens are revoked, its secrets and the consents users gave it are removed, and the devices signed in to it with a code are signed out. This cannot be undone."
                        </p>
                        change_form(
                            action: page,
                            change: AppChange::Delete {},
                            label: "Delete for good",
                            class: "danger",
                            confirm: !confirmed,
                            cancel: page.to_owned(),
                        )
                    </li>
                } else {
                    <li>
                        <div class="text">
                            <strong>"Delete this app"</strong>
                            <small>"Its client ID is never used again."</small>
                        </div>
                        open(
                            page: page,
                            opens: AppSettingsState { deleting: Checkbox(true), draft: None },
                            label: "Delete",
                            danger: true,
                        )
                    </li>
                }
            </ul>
        </section>
    })
}

/// A confidential app's secrets on `page`: the one a rotation just made, once,
/// then the lifetimes of its `secrets` as of `now`, and rotating, with the grace
/// `state` chose, which needs a passkey confirmation unless `confirmed`. An
/// administrator's rotation asks why, holding the `reason` typed; an owner's
/// asks nothing.
#[component]
pub async fn app_secrets<'a>(
    /// The page the secrets are on.
    page: &'a str,
    /// The app's secrets.
    secrets: &'a [SecretRow],
    /// The time lifetimes are counted from.
    now: DateTime<Utc>,
    /// The secret a rotation just made, if any.
    state: &'a SecretsState,
    /// Whether a passkey confirmed the change.
    confirmed: bool,
    #[into]
    #[default]
    /// What the reason field holds, if the rotation asks why.
    reason: Option<&'a str>,
) -> Result<impl View> {
    let chosen = state.grace.unwrap_or_default();
    Ok(view! {
        if let Some(secret) = &state.rotated {
            secret_panel(secret: secret, page: page, next: page)
        }
        <section class="card" aria-labelledby="secrets-heading">
            <header><h2 id="secrets-heading">"Client secrets " <span class="count">(secrets.len().to_string())</span></h2></header>
            secrets_list(secrets: secrets, now: now)
            <p class="help">
                "Your server sends one with HTTP Basic authentication. Origin Auth shows a secret only when it creates it."
            </p>
        </section>
        <section class="card" aria-labelledby="rotate-heading">
            <header><h2 id="rotate-heading">"Rotate the secret"</h2></header>
            <div class="body">
                <p class="help">
                    "Get a new secret, and give your app time to switch to it: the earlier ones keep working for the period you choose."
                </p>
                change_form(
                    action: page,
                    change: SecretsChange::Rotate { grace: None },
                    label: "Rotate secret",
                    confirm: !confirmed,
                    <label>
                        "Earlier secrets keep working"
                        <select name="grace">
                            for grace in Grace::ALL {
                                <option value=(grace.as_str()) selected=(grace == chosen)>(grace.label())</option>
                            }
                        </select>
                    </label>
                    if let Some(reason) = reason {
                        crate::admin::reason_input(label: crate::admin::REASON, value: reason)
                    }
                )
            </div>
        </section>
    })
}

/// What the account posts to its registration tokens page.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum TokenChange {
    /// Issues one token.
    Create {
        /// How the issuer recognizes this token.
        #[serde(skip_serializing)]
        label: String,
        /// How long it works.
        #[serde(skip_serializing)]
        expires: String,
        /// Maximum registrations, blank for unlimited.
        #[serde(skip_serializing)]
        uses: String,
    },
    /// Prevents any new registrations with the token.
    Revoke {
        /// The token to revoke.
        id: sourceorigin_common::TokenId,
    },
}

/// Values held only while rendering a response to a token change.
#[derive(Default, Debug, Serialize, Deserialize)]
pub struct TokenState {
    /// The new token, shown once.
    #[serde(skip)]
    pub created: Option<Revealed>,
    /// What a failed creation asked for.
    #[serde(skip)]
    pub draft: Option<TokenChange>,
}

impl Query for TokenState {}

/// The inputs for issuing an initial access token.
#[component]
pub async fn token_fields<'a>(
    /// The initial or resubmitted label.
    label: &'a str,
    /// The initial or resubmitted lifetime.
    expires: &'a str,
    /// The initial or resubmitted registration limit.
    uses: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <label>"Label"
            <input name="label" required="" maxlength=(MAX_NAME_CHARS.to_string()) autocomplete="off" placeholder="Notes installer" value=(label)>
        </label>
        <label>"Valid for"
            <input name="expires" required="" pattern="[0-9]+[mhd]" value=(expires)>
            <small>"Use minutes, hours or days, up to 90 days. For example, 30m, 24h or 7d."</small>
        </label>
        <label>"Maximum registrations"
            <input name="uses" type="number" min="1" max="2147483647" value=(uses)>
            <small>"Leave blank for unlimited registrations until expiry."</small>
        </label>
    })
}

/// The only response that shows a newly issued token.
#[component]
pub async fn token_created<'a>(
    /// The token issued by this change.
    token: &'a Revealed,
    /// Where to return after copying the token.
    back: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <section class="card" aria-labelledby="token-heading" data-replace-url=(back)>
            <header><h2 id="token-heading" tabindex="-1" autofocus="">"Your registration token"</h2></header>
            <div class="body">
                <p class="notice warning" role="alert">"Copy this token now. You won’t see it again. Anyone with it can register apps."</p>
                crate::clients::copyable(id: "registration-token", label: "registration token", value: token.expose())
                <div class="row"><a class="button" href=(back)>"I saved it"</a></div>
            </div>
        </section>
    })
}

/// An account's registration tokens and the apps registered with each one.
#[component]
pub async fn registration_tokens<'a>(
    /// The page receiving the forms.
    page: &'a str,
    /// Whether the account recently confirmed with a passkey.
    confirmed: bool,
    /// When to check each token's expiry.
    now: DateTime<Utc>,
    /// The account's tokens.
    tokens: &'a [sourceorigin_common::admin::RegistrationToken],
    /// The app overview for a registered client.
    client_page: fn(&'a ClientId) -> String,
    /// What a creation returned or the refused form held.
    state: &'a TokenState,
) -> Result<impl View> {
    let (label, expires, uses) = match &state.draft {
        Some(TokenChange::Create {
            label,
            expires,
            uses,
        }) => (label.as_str(), expires.as_str(), uses.as_str()),
        _ => ("", "7d", "1"),
    };
    Ok(view! {
        page_head(title: "Registration tokens")
        if let Some(token) = &state.created {
            token_created(token: token, back: page)
        } else {
            <section class="card" aria-labelledby="create-token">
                <header>
                    <h2 id="create-token">"Create a token"</h2>
                    info(text: "Let an app register itself under your account. Each registration counts toward your app limits.")
                </header>
                <div class="body">
                    change_form(
                        action: page,
                        change: TokenChange::Create { label: String::new(), expires: String::new(), uses: String::new() },
                        label: "Create token",
                        confirm: !confirmed,
                        token_fields(label: label, expires: expires, uses: uses)
                    )
                </div>
            </section>
        }
        <section class="card" aria-labelledby="tokens">
            <header><h2 id="tokens">"Your tokens"</h2></header>
            <ul class="list">
                if tokens.is_empty() {
                    <li>"No registration tokens yet."</li>
                }
                for token in tokens {
                    <li>
                        <div class="text">
                            <strong>(token.label.as_str())</strong>
                            <small>
                                registration_token_status(token: token, now: now)
                                " · Expires " time(at: token.expires_at, precision: Precision::Minute)
                            </small>
                            if !token.clients.is_empty() {
                                <small>
                                    "Registered apps "
                                    for (index, client) in token.clients.iter().enumerate() {
                                        if index > 0 { ", " }
                                        if client.name.is_empty() {
                                            "Deleted app"
                                        } else {
                                            <a href=(client_page(&client.id))><bdi>(client.name.as_str())</bdi></a>
                                        }
                                    }
                                </small>
                            }
                        </div>
                        if token.active(now) {
                            change_form(
                                action: page,
                                change: TokenChange::Revoke { id: token.id },
                                label: (Icon::Trash, "Revoke"),
                                class: "icon-button danger tip-end",
                                aria_label: Some(format!("Revoke {}", token.label)),
                                confirm: !confirmed,
                            )
                        }
                    </li>
                }
            </ul>
            <p class="help">"Revoking a token stops new registrations. Apps already registered keep working."</p>
        </section>
    })
}
