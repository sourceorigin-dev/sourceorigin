//! The admin dashboard at admin.sourceorigin.dev, which auth serves on its admin listener:
//! pages over [`AdminService`], and over [`AccountService`] for the settings administrators
//! share with owners, for the administrator [`DashboardSignIn`] finds from the dashboard's own
//! session cookie.
//!
//! The pages declare their own paths, under [`routes::dashboard::PREFIXES`], and the listener
//! mounts them there, so its security layer gives each its request context, rate budget and
//! Content-Security-Policy (`security::content`). A change needs the dashboard's own passkey
//! confirmation, which only a trip through auth's handoff page gives: the dashboard runs no
//! passkey ceremony of its own.

/// The alerts administrators are shown, and the updates they post on them.
mod alerts;
/// What the analytics database counts, as charts.
mod analytics;
/// Announcements to accounts.
mod announcements;
/// The audit chain's state, and the checkpoints it may be pruned through.
mod audit;
/// The OIDC clients, one client, and the changes made to them.
mod clients;
/// The outbound delivery queue.
mod deliveries;
/// The reserved and released handles, and the accounts holding a reserved one.
mod handles;
/// Signup invitations.
mod invitations;
/// Signing keys.
mod keys;
/// Domain events.
mod lists;
/// The origins approved for clients' pages to sign users in with passkeys.
mod origins;
/// What needs attention, and what the service is doing now.
mod overview;
/// Initial access tokens for dynamic registration.
mod registration;
/// The APIs registered as resources, their scopes and the clients they admit.
mod resources;
/// What a change makes and its page shows once, across the change's redirect.
mod reveal;
/// What the top bar's search finds beyond the page's own results.
mod search;
/// An account's settings, which administrators change on its owner's behalf.
mod settings;
#[cfg(test)]
mod tests;
/// One trace's spans and log lines.
mod traces;
/// Account search, one account, and the changes made to it.
mod users;

use crate::{
    AdminError, AdminService, AuthConfig, KeyEncryptionKeys, KeyStore, MAX_DASHBOARD_BODY_BYTES,
    Reason,
    account::{AccountError, AccountService, Viewer},
    admin::{
        AdminAnalytics, AdminOperation, DashboardCookie, DashboardSignIn, Overview, Problem,
        SignedInAdmin,
    },
    assets::EmbeddedAssets,
    config::{DashboardConfig, PolicyLinks},
    federation::ReturnTo,
    invitations::InvitationLinks,
    recovery::RecoveryLinks,
    routes,
    security::{ApiError, BrowserCookie, RequestContext},
};
use chrono::Duration;
use parking_lot::{Mutex, MutexGuard};
use serde::Deserialize;
use sourceorigin_common::{ClientId, ErrorChain, ResourceId, UserId, config::Origin};
use sourceorigin_crypto::NoteVerifier;
use sourceorigin_database::Database;
use sourceorigin_telemetry::HttpTelemetry;
use sourceorigin_ui::{
    Action, Change, Charted, Confirming, Crumb, Dashboard, DashboardTab, Health, Pages,
    PreferenceChange, SearchAction, SearchPage, Shortcut, ShortcutKind, Target, Who,
};
use std::{
    future::Future,
    sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    },
    time::{Duration as StdDuration, Instant},
};
use topcoat::{
    Error, Result,
    context::{Cx, app_context, memoize},
    router::{
        Body, BodyLimit, Method, Next, OriginPolicy, Route, Router, StatusCode,
        content::{Form, Html},
        error::see_other,
        href, layer, parse_query_params,
        request::{extensions, headers, method, uri},
        response::{IntoResponse, Response},
        route,
        tower::TowerService,
    },
    view::{Child, View, ViewExt, view},
};
use url::Url;

/// How long an administrator has to fill in and submit a change's form, once
/// shown: showing it asks for a confirmation this much newer than the service
/// needs.
const FORM_TIME: Duration = Duration::minutes(2);
/// How long every page shows what the overview last found, before a page
/// reads it again: the status bar must not cost each page the overview's queries.
const ATTENTION_FOR: StdDuration = StdDuration::from_secs(60);

/// What the overview last found, as every page shows it: the status bar's
/// count, and the tabs the sidebar marks.
#[derive(Clone, Copy, Default)]
pub(super) struct Attention {
    /// How many things need attention: each open alert, and each other problem.
    count: u32,
    /// How many alerts are open, which mark the Alerts tab and its top bar
    /// shortcut counts.
    alerts: u64,
    /// Whether the overview found another problem, which marks its own tab.
    overview: bool,
}

impl Attention {
    /// What `overview` found.
    fn of(overview: &Overview) -> Self {
        let others = overview
            .problems()
            .iter()
            .filter(|problem| !matches!(problem, Problem::OpenAlerts(_)))
            .count();
        let count = u32::try_from(overview.open_alerts)
            .unwrap_or(u32::MAX)
            .saturating_add(u32::try_from(others).unwrap_or(u32::MAX));
        Self {
            count,
            alerts: overview.open_alerts,
            overview: others > 0,
        }
    }

    /// The status bar's health.
    const fn health(self) -> Health {
        match self.count {
            0 => Health::Normal,
            count => Health::Warnings(count),
        }
    }

    /// The top bar's shortcuts, to the Alerts tab of `tabs`, counting the open
    /// alerts, and to the administrator's `inbox`, counting its `unread`
    /// notifications.
    fn shortcuts<'a>(
        self,
        tabs: &'a [(DashboardTab, &'a str)],
        inbox: &'a str,
        unread: u64,
    ) -> Vec<Shortcut<'a>> {
        let alerts = tabs
            .iter()
            .find(|(tab, _)| *tab == DashboardTab::Alerts)
            .map(|(_, href)| Shortcut {
                kind: ShortcutKind::Alerts,
                href,
                count: self.alerts,
            });
        let inbox = Shortcut {
            kind: ShortcutKind::Inbox,
            href: inbox,
            count: unread,
        };
        alerts.into_iter().chain([inbox]).collect()
    }

    /// The tabs the sidebar marks.
    fn tabs(self) -> Vec<DashboardTab> {
        [
            (self.overview, DashboardTab::Overview),
            (self.alerts > 0, DashboardTab::Alerts),
        ]
        .into_iter()
        .filter_map(|(marked, tab)| marked.then_some(tab))
        .collect()
    }
}

/// What the overview last found, and when, as every page shows it. A read that
/// started before the cache was last forgotten is not kept: it may predate the
/// change that forgot it.
#[derive(Default)]
struct AttentionCache {
    /// Counts the times it was forgotten.
    generation: u64,
    /// What was found, and when.
    found: Option<(Instant, Attention)>,
}

impl AttentionCache {
    /// What was found, if less than [`ATTENTION_FOR`] ago, or else the
    /// generation a fresh read starts in.
    fn fresh(&self) -> Result<Attention, u64> {
        self.found
            .filter(|(read, _)| read.elapsed() < ATTENTION_FOR)
            .map(|(_, attention)| attention)
            .ok_or(self.generation)
    }

    /// Keeps `attention`, read from `generation` on, unless it was forgotten
    /// since.
    fn keep(&mut self, generation: u64, attention: Attention) {
        if generation == self.generation {
            self.found = Some((Instant::now(), attention));
        }
    }

    /// Forgets what was found, and any read already under way.
    fn forget(&mut self) {
        self.generation += 1;
        self.found = None;
    }
}

/// The dashboard's pages, and what every one of them needs.
#[derive(Clone)]
pub(crate) struct AdminApplication {
    /// Every administrative operation.
    service: AdminService,
    /// Reads the analytics database for the Analytics and trace pages, if
    /// configured.
    analytics: Option<AdminAnalytics>,
    /// The settings administrators share with owners.
    account: AccountService,
    /// Who is signed in, and signing in through auth.
    sign_in: DashboardSignIn,
    /// Auth's origin: invitations link its registration page, and the dashboard
    /// links the account's settings and signing out of Origin Auth.
    auth: Origin,
    /// The administrator's inbox, on auth, which the top bar's bell links.
    inbox: String,
    /// Whether signup needs an invitation, which the invitations page says.
    invite_required: bool,
    /// Derives the links recoveries mail.
    links: RecoveryLinks,
    /// Derives the links invitations carry.
    invitation_links: InvitationLinks,
    /// The server's own audit key, which the audit page verifies with when none
    /// is committed for this environment.
    audit_key: NoteVerifier,
    /// Seals what a change shows once, across its redirect.
    kek: Arc<KeyEncryptionKeys>,
    /// The signing keys, which the signing keys page rotates, revokes and rewraps.
    keys: KeyStore,
    /// SourceOrigin's policies on sourceorigin.dev, which every page's footer links.
    policies: PolicyLinks,
    /// What the overview last found, and when, shared by every page.
    attention: Arc<Mutex<AttentionCache>>,
}

/// Sends the browser through auth's handoff page in place of the page. A page
/// fails with it, and [`answers`] redirects the browser `to` the handoff, setting
/// the state `cookie` that binds the handoff to this browser.
#[derive(Debug, thiserror::Error)]
#[error("the dashboard hands the browser off to auth")]
struct HandOff {
    /// Auth's handoff page.
    to: Url,
    /// The state cookie.
    cookie: DashboardCookie,
}

impl HandOff {
    /// The redirect to the handoff page, with its state cookie.
    fn response(&self, cx: &Cx) -> Result<Response> {
        let mut response = see_other(&self.to).into_response(cx)?;
        self.cookie.set_on(&mut response)?;
        Ok(response)
    }
}

/// What the dashboard does about a change the service refused.
enum Refusal {
    /// The change needs a newer confirmation, or the administrator's session
    /// ended: the page shows the form again, as posted, under a notice to
    /// confirm with a passkey in another tab, then submit again.
    Unconfirmed,
    /// The page explains it instead, and logs it: the account administers
    /// nothing.
    Page(AdminError),
    /// The form says why.
    Form(ApiError),
}

impl From<AdminError> for Refusal {
    /// What the dashboard does about `error`, which it logs.
    fn from(error: AdminError) -> Self {
        match error {
            error @ AdminError::NotAdministrator => return Self::Page(error),
            ref error => error.log_refusal(),
        }
        match error {
            AdminError::StepUpRequired(_) | AdminError::SessionEnded => Self::Unconfirmed,
            error => Self::Form(error.into()),
        }
    }
}

impl From<AccountError> for Refusal {
    /// What the dashboard does about a settings change refused for its
    /// administrator, or for the account's own rules.
    fn from(error: AccountError) -> Self {
        match error {
            AccountError::Operator(error) => error.into(),
            error => Self::Form(error.into()),
        }
    }
}

/// The query auth's handoff sends the browser back with.
#[derive(Deserialize)]
struct SignInQuery {
    /// The handoff code.
    code: String,
}

/// The addresses of the dashboard's pages, as a request's context resolves them.
struct Links<'a>(&'a Cx);

impl Pages for Links<'_> {
    fn account(&self, id: UserId) -> String {
        AdminApplication::account(self.0, id)
    }

    fn client(&self, id: &ClientId) -> String {
        href!(clients::detail, clients::Client(id.clone())).resolve(self.0)
    }

    fn api(&self, id: ResourceId) -> String {
        href!(resources::detail, resources::Resource(id)).resolve(self.0)
    }
}

impl AdminApplication {
    /// Builds the dashboard at `dashboard`'s origin over `database`, signing in
    /// and confirming through auth's handoff page, as `config` sets auth up.
    pub(crate) fn new(
        database: Database,
        config: &AuthConfig,
        dashboard: &DashboardConfig,
    ) -> Self {
        let auth = config.passkey.origin.clone();
        Self {
            service: AdminService::new(database.clone(), config.email.smtp.is_some()),
            analytics: config.analytics.clone().map(AdminAnalytics::new),
            account: AccountService::new(database.clone()),
            keys: KeyStore::new(database.clone(), Arc::clone(&config.key_encryption_keys)),
            sign_in: DashboardSignIn::new(database, config, &dashboard.origin),
            inbox: auth.join(routes::page::settings::NOTIFICATIONS),
            auth,
            invite_required: config.passkey.invite_required,
            links: config.email.recovery_links.clone(),
            invitation_links: config.email.invitation_links.clone(),
            audit_key: config.audit.verifier().clone(),
            kek: Arc::clone(&config.key_encryption_keys),
            policies: config.oidc.policies.clone(),
            attention: Arc::default(),
        }
    }

    /// The dashboard's routes: its pages, mounted on each of their prefixes and
    /// every path below, and its stylesheet, typefaces and scripts.
    pub(crate) fn routes(self) -> axum::Router {
        let pages = Router::builder()
            .app_context(self)
            .origin_policy(OriginPolicy::dangerous_disable())
            .layer(BodyLimit::max(MAX_DASHBOARD_BODY_BYTES))
            .layer(answers)
            .route(overview::overview)
            .route(preferences)
            .route(sign_in)
            .route(reconfirm)
            .route(sign_out)
            .route(search::suggest)
            .route(settings::sign_in)
            .route(settings::profile)
            .route(settings::emails)
            .route(settings::apps)
            .route(settings::history)
            .route(settings::notifications)
            .route(lists::detail)
            .route(alerts::previous);
        let mut mounted = Vec::new();
        let pages = AdminOperation::ALL
            .iter()
            .filter_map(|operation| Self::page(*operation))
            .chain(Self::further_changes().map(|(page, _)| page))
            .filter(|&page| {
                let path = page.path().as_str();
                let new = !mounted.contains(&path);
                mounted.push(path);
                new
            })
            .fold(pages, topcoat::router::RouterBuilder::route)
            .build();
        let service = TowerService::new(pages);
        let router =
            routes::dashboard::PREFIXES
                .iter()
                .fold(axum::Router::new(), |router, prefix| {
                    let router = router.route_service(prefix, service.clone());
                    match prefix.trim_end_matches('/') {
                        "" => router,
                        prefix => {
                            router.route_service(&format!("{prefix}/{{*rest}}"), service.clone())
                        }
                    }
                });
        let assets = EmbeddedAssets::SHARED
            .iter()
            .chain(&EmbeddedAssets::DASHBOARD_SCRIPTS);
        assets.fold(router, |router, asset| {
            router.route(
                &asset.path(),
                axum::routing::get(|uri: axum::http::Uri| {
                    std::future::ready(EmbeddedAssets::serve(uri.path()))
                }),
            )
        })
    }

    /// What the page's query searched, which the top bar's search box holds.
    fn searched(cx: &Cx) -> String {
        parse_query_params::<SearchQuery>(cx)
            .ok()
            .and_then(|query| query.q)
            .unwrap_or_default()
    }

    /// The change the top bar's search finds on `operation`'s page, if it finds
    /// one there: one that acts on no account or client, so its page is one, or
    /// granting rights, on the page listing the administrators, Users, where its
    /// account is found. Every other operation runs from the page of what it
    /// acts on, or is a tab's page, which search finds instead.
    const fn search_action(operation: AdminOperation) -> Option<SearchAction> {
        type Op = AdminOperation;
        Some(match operation {
            Op::ListAdministrators => SearchAction::GrantAdministrator,
            Op::CreateInvitation => SearchAction::Invite,
            Op::ReserveHandle => SearchAction::ReserveHandle,
            Op::CreateClient => SearchAction::RegisterClient,
            Op::CreateResource => SearchAction::RegisterResource,
            Op::RotateSigningKey => SearchAction::RotateSigningKey,
            Op::RewrapSigningKeys => SearchAction::RewrapSigningKeys,
            Op::DraftAnnouncement => SearchAction::DraftAnnouncement,
            Op::ViewUser
            | Op::DisableUser
            | Op::EnableUser
            | Op::RecoverAccount
            | Op::UndoRecovery
            | Op::ScheduleDeletion
            | Op::RestoreUser
            | Op::MessageUser
            | Op::RenameHandle
            | Op::GrantAdministrator
            | Op::RevokeAdministrator
            | Op::ViewClient
            | Op::UpdateClient
            | Op::EnableClient
            | Op::DisableClient
            | Op::SuspendClient
            | Op::UnsuspendClient
            | Op::DeleteClient
            | Op::RotateClientSecret
            | Op::RevokeRegistrationAccess
            | Op::ApproveRelatedOrigin
            | Op::RemoveRelatedOrigin
            | Op::ViewResource
            | Op::RenameResource
            | Op::DefineResourceScope
            | Op::RemoveResourceScope
            | Op::GrantResourceAccess
            | Op::RevokeResourceAccess
            | Op::BindResource
            | Op::DelegateResource
            | Op::AnswerDelegation
            | Op::ScopeSensitivity
            | Op::DeleteResource
            | Op::CreateRegistrationToken
            | Op::RevokeRegistrationToken
            | Op::ResendInvitation
            | Op::RevokeInvitation
            | Op::ReleaseHandle
            | Op::UnreserveHandle
            | Op::RetryDelivery
            | Op::CancelDelivery
            | Op::RevokeSigningKey
            | Op::ViewAnnouncement
            | Op::EditAnnouncement
            | Op::DiscardAnnouncement
            | Op::SendAnnouncement
            | Op::UpdateAlert
            | Op::SearchUsers
            | Op::ListRegistrationTokens
            | Op::ListInvitations
            | Op::ListClients
            | Op::ListResources
            | Op::ListEvents
            | Op::CheckHandles
            | Op::ListDeliveries
            | Op::ListSigningKeys
            | Op::VerifyAuditChain
            | Op::ListAnnouncements
            | Op::ListAlerts
            | Op::ViewAnalytics
            | Op::ViewTrace
            | Op::PurgeUser
            | Op::ApplyClient
            | Op::PruneAuditChain
            | Op::QueryAnalytics => return None,
        })
    }

    /// Every change the top bar's search finds, with its page's path.
    fn search_actions() -> Vec<(SearchAction, &'static str)> {
        AdminOperation::ALL
            .iter()
            .filter_map(|&operation| {
                let page = Self::page(operation)?;
                Some((Self::search_action(operation)?, page.path().as_str()))
            })
            .collect()
    }

    /// The page running `operation`, or `None` when only the CLI runs it, for the
    /// reason next to its arm. Users lists the administrators too, under its
    /// filter, so two operations share its page.
    fn page(operation: AdminOperation) -> Option<&'static dyn Route> {
        type Op = AdminOperation;
        Some(match operation {
            Op::SearchUsers | Op::ListAdministrators => &users::search,
            Op::ViewUser => &users::detail,
            Op::DisableUser => &users::disable,
            Op::EnableUser => &users::enable,
            Op::ScheduleDeletion => &users::delete,
            Op::RestoreUser => &users::restore,
            Op::MessageUser => &users::message,
            Op::RenameHandle => &settings::handle,
            Op::RecoverAccount => &users::recover,
            Op::UndoRecovery => &users::undo_recovery,
            Op::ListRegistrationTokens => &registration::list,
            Op::CreateRegistrationToken => &registration::create,
            Op::RevokeRegistrationToken => &registration::revoke,
            Op::ListInvitations => &invitations::list,
            Op::CreateInvitation => &invitations::create,
            Op::ResendInvitation => &invitations::resend,
            Op::RevokeInvitation => &invitations::revoke,
            Op::ListClients => &clients::list,
            Op::ViewClient => &clients::detail,
            Op::CreateClient => &clients::create,
            Op::UpdateClient => &clients::edit,
            Op::EnableClient => &clients::enable,
            Op::DisableClient => &clients::disable,
            Op::SuspendClient => &clients::suspend,
            Op::UnsuspendClient => &clients::unsuspend,
            Op::DeleteClient => &clients::delete,
            Op::RotateClientSecret => &clients::rotate,
            Op::RevokeRegistrationAccess => &clients::revoke_registration_access,
            Op::ListResources => &resources::list,
            Op::ViewResource => &resources::detail,
            Op::CreateResource => &resources::create,
            Op::RenameResource => &resources::rename,
            Op::DefineResourceScope => &resources::define_scope,
            Op::RemoveResourceScope => &resources::remove_scope,
            Op::GrantResourceAccess => &resources::grant,
            Op::RevokeResourceAccess => &resources::revoke,
            Op::BindResource => &resources::bind,
            Op::DelegateResource => &resources::delegate,
            Op::AnswerDelegation => &resources::accept_delegation,
            Op::ScopeSensitivity => &resources::mark_sensitive,
            Op::DeleteResource => &resources::delete,
            Op::ListEvents => &lists::events,
            Op::VerifyAuditChain => &audit::verify,
            Op::GrantAdministrator => &users::grant_rights,
            Op::RevokeAdministrator => &users::revoke_rights,
            Op::ApproveRelatedOrigin => &origins::approve,
            Op::RemoveRelatedOrigin => &origins::remove,
            Op::CheckHandles => &handles::check,
            Op::ReleaseHandle => &handles::release,
            Op::ReserveHandle => &handles::reserve,
            Op::UnreserveHandle => &handles::unreserve,
            Op::ListDeliveries => &deliveries::list,
            Op::RetryDelivery => &deliveries::retry,
            Op::CancelDelivery => &deliveries::cancel,
            Op::ListSigningKeys => &keys::list,
            Op::RotateSigningKey => &keys::rotate,
            Op::RevokeSigningKey => &keys::revoke,
            Op::RewrapSigningKeys => &keys::rewrap,
            Op::ListAnnouncements => &announcements::list,
            Op::ViewAnnouncement => &announcements::show,
            Op::DraftAnnouncement => &announcements::draft,
            Op::EditAnnouncement => &announcements::edit,
            Op::DiscardAnnouncement => &announcements::discard,
            Op::SendAnnouncement => &announcements::send,
            Op::ListAlerts => &alerts::list,
            Op::UpdateAlert => &alerts::update,
            Op::ViewAnalytics => &analytics::analytics,
            Op::ViewTrace => &traces::trace,
            Op::PurgeUser | Op::ApplyClient | Op::PruneAuditChain | Op::QueryAnalytics => {
                return None;
            }
        })
    }

    /// `message` as the dashboard shows it, starting with a capital when it starts
    /// with a plain word: admin refusals are worded to follow `error: ` at the
    /// terminal. One starting with a name, such as `redirect_uris`, keeps it.
    fn sentence(message: &str) -> String {
        let plain = message
            .split_whitespace()
            .next()
            .is_some_and(|word| word.bytes().all(|byte| byte.is_ascii_lowercase()));
        let mut chars = message.chars();
        match chars.next() {
            Some(first) if plain => first.to_ascii_uppercase().to_string() + chars.as_str(),
            _ => message.to_owned(),
        }
    }

    /// The dashboard's application context.
    fn of(cx: &Cx) -> &Self {
        app_context::<Self>(cx)
    }

    /// What a page of analytics shows: what `read` reads through the
    /// dashboard's reader, or why it can't. A database that refuses or doesn't
    /// answer is said on the page, `page`, and logged; any other failure, such
    /// as the administrator's, is the page's.
    async fn charted<T>(
        &self,
        page: &'static str,
        read: impl AsyncFnOnce(&AdminAnalytics) -> Result<T, AdminError>,
    ) -> Result<Charted<T>> {
        let Some(analytics) = &self.analytics else {
            return Ok(Charted::Off);
        };
        match read(analytics).await {
            Ok(read) => Ok(Charted::Shown(read)),
            Err(AdminError::Analytics(error)) => {
                tracing::warn!(error = %ErrorChain(&error), page, "analytics could not be read");
                Ok(Charted::Unavailable)
            }
            Err(error) => Err(error.into()),
        }
    }

    /// The administrator signed in to the dashboard. A browser without a session
    /// goes through auth's handoff page, and comes back to the page.
    async fn admin(cx: &Cx) -> Result<&SignedInAdmin> {
        Self::signed_in(cx).await.map_err(Error::clone)
    }

    /// Finds the administrator once per request, so the frame and the page share
    /// one check of their rights.
    #[memoize(as_ref)]
    async fn signed_in(cx: &Cx) -> Result<SignedInAdmin> {
        let app = Self::of(cx);
        let context = RequestContext::of(extensions(cx))?;
        match app.sign_in.signed_in(context, headers(cx)).await {
            Ok(Some(admin)) => Ok(admin),
            Ok(None) => Err(app.hand_off(cx, None)),
            Err(error) => Err(error.into()),
        }
    }

    /// Requires the dashboard's passkey confirmation recent enough for a change:
    /// still for [`FORM_TIME`] when a page shows its form, and now when it takes
    /// the form posted. Without one, a page showing its form sends the browser to
    /// confirm on auth's handoff page, which says what [`Self::confirming`]
    /// names, and back. A form posted without one makes no change:
    /// [`Self::change`] shows it again, as posted, to submit once confirmed.
    async fn confirm(cx: &Cx, admin: &SignedInAdmin) -> Result<()> {
        if method(cx) == Method::POST {
            let confirmed = admin.operator.is_confirmed(Duration::zero());
            (Self::unconfirmed(cx).await).fetch_or(!confirmed, Ordering::Relaxed);
            return Ok(());
        }
        if admin.operator.is_confirmed(FORM_TIME) {
            return Ok(());
        }
        let confirming = Self::confirming(cx).await;
        Err(Self::of(cx).hand_off(cx, confirming.as_ref()))
    }

    /// Whether the form the request posted needs a passkey confirmation first, so
    /// its change is not made: one cell per request, which [`Self::confirm`] and
    /// [`Self::change`] fill and [`Self::render`] reads.
    #[memoize]
    async fn unconfirmed(cx: &Cx) -> Arc<AtomicBool> {
        let _ = cx;
        Arc::default()
    }

    /// What a passkey confirms when the request's page sends the browser to
    /// auth's handoff page first: the change the page makes, and the account or
    /// client it acts on. `None` for a page naming neither.
    async fn confirming(cx: &Cx) -> Option<Confirming> {
        let change = AdminOperation::ALL
            .iter()
            .filter_map(|&operation| Some((Self::page(operation)?, Self::made_by(operation)?)))
            .chain(Self::further_changes())
            .find(|(page, _)| page.is_current(cx))
            .map(|(_, change)| change);
        Confirming::of(change, Self::target(cx).await)
    }

    /// The pages making a change that is not an operation's main one, which
    /// [`Self::page`] and [`Self::made_by`] give, each with its change.
    fn further_changes() -> impl Iterator<Item = (&'static dyn Route, Change)> {
        let pages: [(&'static dyn Route, Change); 6] = [
            (&users::revoke_sessions, Change::RevokeSessions),
            (&users::revoke_session, Change::RevokeSession),
            (&settings::display_name, Change::ChangeDisplayName),
            (&resources::revoke_delegation, Change::RevokeDelegation),
            (&resources::decline_delegation, Change::DeclineDelegation),
            (&resources::clear_sensitivity, Change::ClearSensitivity),
        ];
        pages.into_iter()
    }

    /// The change `operation`'s page makes, as auth's handoff page names it when
    /// the page confirms first: `None` for a read, for an operation only the CLI
    /// runs, and for a client's registration, settings and secrets, whose pages
    /// name what they act on alone.
    const fn made_by(operation: AdminOperation) -> Option<Change> {
        type Op = AdminOperation;
        Some(match operation {
            Op::DisableUser => Change::Disable,
            Op::EnableUser => Change::Enable,
            Op::ScheduleDeletion => Change::Delete,
            Op::RestoreUser => Change::Restore,
            Op::MessageUser => Change::Message,
            Op::RenameHandle => Change::ChangeHandle,
            Op::RecoverAccount => Change::Recover,
            Op::UndoRecovery => Change::UndoRecovery,
            Op::CreateRegistrationToken => Change::CreateRegistrationToken,
            Op::RevokeRegistrationToken => Change::RevokeRegistrationToken,
            Op::CreateInvitation => Change::Invite,
            Op::ResendInvitation => Change::ResendInvitation,
            Op::RevokeInvitation => Change::RevokeInvitation,
            Op::EnableClient => Change::EnableClient,
            Op::DisableClient => Change::DisableClient,
            Op::SuspendClient => Change::SuspendClient,
            Op::UnsuspendClient => Change::UnsuspendClient,
            Op::DeleteClient => Change::DeleteClient,
            Op::RevokeRegistrationAccess => Change::RevokeRegistrationAccess,
            Op::CreateResource => Change::RegisterResource,
            Op::RenameResource => Change::RenameResource,
            Op::DefineResourceScope => Change::DefineScope,
            Op::RemoveResourceScope => Change::RemoveScope,
            Op::GrantResourceAccess => Change::GrantAccess,
            Op::RevokeResourceAccess => Change::RevokeAccess,
            Op::BindResource => Change::BindResource,
            Op::DelegateResource => Change::AddDelegation,
            Op::AnswerDelegation => Change::AcceptDelegation,
            Op::ScopeSensitivity => Change::MarkSensitive,
            Op::DeleteResource => Change::DeleteResource,
            Op::GrantAdministrator => Change::GrantAdministrator,
            Op::RevokeAdministrator => Change::RevokeAdministrator,
            Op::ApproveRelatedOrigin => Change::ApproveOrigin,
            Op::RemoveRelatedOrigin => Change::RemoveOrigin,
            Op::ReleaseHandle => Change::ReleaseHandle,
            Op::ReserveHandle => Change::ReserveHandle,
            Op::UnreserveHandle => Change::UnreserveHandle,
            Op::RetryDelivery => Change::RetryDelivery,
            Op::CancelDelivery => Change::CancelDelivery,
            Op::RotateSigningKey => Change::RotateSigningKey,
            Op::RevokeSigningKey => Change::RevokeSigningKey,
            Op::RewrapSigningKeys => Change::RewrapSigningKeys,
            Op::DraftAnnouncement => Change::DraftAnnouncement,
            Op::EditAnnouncement => Change::EditAnnouncement,
            Op::DiscardAnnouncement => Change::DiscardAnnouncement,
            Op::SendAnnouncement => Change::SendAnnouncement,
            Op::UpdateAlert => Change::UpdateAlert,
            Op::SearchUsers
            | Op::ViewUser
            | Op::ListRegistrationTokens
            | Op::ListInvitations
            | Op::ListClients
            | Op::ViewClient
            | Op::CreateClient
            | Op::UpdateClient
            | Op::RotateClientSecret
            | Op::ListResources
            | Op::ViewResource
            | Op::ListEvents
            | Op::VerifyAuditChain
            | Op::ListAdministrators
            | Op::CheckHandles
            | Op::ListDeliveries
            | Op::ListSigningKeys
            | Op::ListAnnouncements
            | Op::ViewAnnouncement
            | Op::ListAlerts
            | Op::ViewAnalytics
            | Op::ViewTrace
            | Op::QueryAnalytics
            | Op::PurgeUser
            | Op::ApplyClient
            | Op::PruneAuditChain => return None,
        })
    }

    /// The administrator signed in to the dashboard, once its passkey
    /// confirmation is recent enough for a change (see [`Self::confirm`]): what
    /// every change's page checks first.
    async fn confirmed(cx: &Cx) -> Result<&SignedInAdmin> {
        let admin = Self::admin(cx).await?;
        Self::confirm(cx, admin).await?;
        Ok(admin)
    }

    /// Writes a change's button from the page it posts to: it opens inline while
    /// `admin`'s passkey confirmation has [`FORM_TIME`] left, and links that page
    /// otherwise.
    fn actions(admin: &SignedInAdmin) -> impl Fn(String) -> Action {
        let inline = admin.operator.is_confirmed(FORM_TIME);
        move |href| Action { href, inline }
    }

    /// Sends the browser through auth's handoff page, which signs it in or
    /// confirms its session with a passkey, saying it confirms `confirming`, if
    /// anything, and back to the page.
    fn hand_off(&self, cx: &Cx, confirming: Option<&Confirming>) -> Error {
        let page = uri(cx).path_and_query().map_or("/", |page| page.as_str());
        match self.sign_in.start(page, confirming) {
            Ok((to, cookie)) => HandOff { to, cookie }.into(),
            Err(error) => error.into(),
        }
    }

    /// Makes the change a posted `form` asks for, with `call`. Every change the
    /// dashboard makes comes through here.
    ///
    /// A `GET` only shows the form, so it returns nothing: a link, even with a
    /// query, never changes anything. A refusal comes back with the message the
    /// form shows and the form as posted, so the page keeps what was typed, and
    /// the page answers with the refusal's status. When the change needs a newer
    /// confirmation, or the session ended meanwhile, nothing is changed: the form
    /// comes back the same way, under the frame's notice to confirm with a
    /// passkey in another tab, then submit again. Posting it again is the only
    /// way to make the change: nothing resumes it.
    async fn change<I, T, E, F, Fut>(
        cx: &Cx,
        form: Option<Form<I>>,
        call: F,
    ) -> Result<Option<Result<T, Refused<I>>>>
    where
        I: Clone,
        E: Into<Refusal>,
        F: FnOnce(I) -> Fut,
        Fut: Future<Output = Result<T, E>>,
    {
        let Some(Form(input)) = form.filter(|_| method(cx) == Method::POST) else {
            return Ok(None);
        };
        let unconfirmed = Self::unconfirmed(cx).await;
        let refused = if unconfirmed.load(Ordering::Relaxed) {
            Refusal::Unconfirmed
        } else {
            match call(input.clone()).await {
                Ok(value) => return Ok(Some(Ok(value))),
                Err(refused) => refused.into(),
            }
        };
        match refused {
            Refusal::Unconfirmed => {
                unconfirmed.store(true, Ordering::Relaxed);
                Self::refused_with(cx, StatusCode::FORBIDDEN).await;
                Ok(Some(Err(Refused {
                    message: "Nothing was changed.".to_owned(),
                    form: input,
                })))
            }
            Refusal::Page(error) => Err(error.into()),
            Refusal::Form(refusal) => match refusal.public() {
                (status, _) if status.is_server_error() => {
                    Err(Error::msg("an admin change failed"))
                }
                (status, message) => {
                    Self::refused_with(cx, status).await;
                    Ok(Some(Err(Refused {
                        message: Self::sentence(message),
                        form: input,
                    })))
                }
            },
        }
    }

    /// Records `status` as the refusal's of the change the request posted.
    async fn refused_with(cx: &Cx, status: StatusCode) {
        *Self::refused(cx).await.lock() = Some(status);
    }

    /// The status a page at `status` answers with: the refusal's, for a page at
    /// `200` showing the change the request posted refused.
    async fn status(cx: &Cx, status: StatusCode) -> StatusCode {
        let refused = *Self::refused(cx).await.lock();
        refused
            .filter(|_| status == StatusCode::OK)
            .unwrap_or(status)
    }

    /// The status of the refusal of the change the request posted, if one was
    /// refused, which the page answers with: one cell per request, which
    /// [`Self::change`] fills and [`Self::render`] reads.
    #[memoize]
    async fn refused(cx: &Cx) -> Arc<Mutex<Option<StatusCode>>> {
        let _ = cx;
        Arc::default()
    }

    /// [`Self::submit`] for a change that checks its reason first: parses the
    /// reason, then makes the change with it.
    async fn submit_reason<C, F, Fut, E>(
        cx: &Cx,
        form: Option<Form<Administered<C>>>,
        done: String,
        call: F,
    ) -> Result<Option<Refused<Administered<C>>>>
    where
        C: Clone,
        E: Into<Refusal>,
        F: FnOnce(C, Reason) -> Fut,
        Fut: Future<Output = Result<(), E>>,
    {
        Self::submit(cx, form, done, async |input: Administered<C>| {
            let reason = Reason::parse(input.reason)?;
            call(input.change, reason)
                .await
                .map_err(Into::<Refusal>::into)
        })
        .await
    }

    /// Serves `page`, a change whose form asks only why: a `GET` asks for the
    /// reason, and a `POST` makes the change with `call`, then goes to `done`, or
    /// shows the page again with why it was refused.
    async fn reason_change<F, Fut, E>(
        cx: &Cx,
        form: Option<Form<ReasonForm>>,
        page: ReasonPage<'_>,
        done: String,
        call: F,
    ) -> Result<Response>
    where
        E: Into<Refusal>,
        F: FnOnce(Reason) -> Fut,
        Fut: Future<Output = Result<(), E>>,
    {
        let refused =
            Self::submit_reason(cx, form, done, async move |(), reason| call(reason).await).await?;
        Self::reason_page(cx, page, refused, ()).await
    }

    /// Answers with `page`, its `child` above the reason, and why its change was
    /// `refused`, with the reason as typed, if it was.
    async fn reason_page(
        cx: &Cx,
        page: ReasonPage<'_>,
        refused: Option<Refused<ReasonForm>>,
        child: impl View,
    ) -> Result<Response> {
        let target = match page.target {
            Some(target) => Some(target),
            None => Self::target(cx).await,
        };
        let reason = refused.as_ref().map(Refused::reason);
        let refusal = refused.as_deref();
        let child = Child::new(child);
        let view = view! { cx =>
            sourceorigin_ui::dashboard_change(
                change: page.change,
                target: target,
                back: page.back,
                refusal: refusal,
                reason: reason,
                (child)
            )
        };
        Self::render(cx, StatusCode::OK, page.crumb, view).await
    }

    /// Like [`Self::change`], then goes to `done` once the change is made.
    async fn submit<I, E, F, Fut>(
        cx: &Cx,
        form: Option<Form<I>>,
        done: String,
        call: F,
    ) -> Result<Option<Refused<I>>>
    where
        I: Clone,
        E: Into<Refusal>,
        F: FnOnce(I) -> Fut,
        Fut: Future<Output = Result<(), E>>,
    {
        match Self::change(cx, form, call).await? {
            Some(Ok(())) => Err(see_other(done).into()),
            Some(Err(refused)) => Ok(Some(refused)),
            None => Ok(None),
        }
    }
}

/// The page a change's page is under: the account, client or resource it
/// changes.
#[derive(Clone)]
struct Parent {
    /// Its name, as the crumb shows it: the account's handle, or the client's or
    /// resource's name.
    name: String,
    /// Its page.
    href: String,
    /// Its ID.
    id: String,
}

impl Parent {
    /// Its name and page, as the crumb links it.
    fn crumb(&self) -> (&str, &str) {
        (&self.name, &self.href)
    }

    /// It, as a change's page names it beside its button.
    fn target(&self) -> Target<'_> {
        Target {
            name: &self.name,
            id: Some(&self.id),
        }
    }
}

/// A change the service refused: why, and the form as it was posted, which the
/// page shows again so nothing typed is lost. It reads as its message.
struct Refused<I> {
    /// Why, as the form says it.
    message: String,
    /// The form, as posted.
    form: I,
}

/// The form of a dashboard change: the change, and why, recorded with it, which
/// the owner of an account it changes sees in their history. The reason
/// defaults to empty, so a form posted without one decodes and is refused on its
/// page, as a blank one is, and a `GET`'s query, which the extractor reads as
/// its form, needs none.
///
/// `C`'s fields reach it flattened, as text, past the form's own parsing: each
/// must decode from a string, as strings, IDs, `Checkbox` and text enums do.
/// A number, or an `Option` that reads an empty value as `None`, fails to
/// decode, so a form with one, such as the administrator grant's, keeps its
/// own `reason` field instead.
#[derive(Clone, Deserialize)]
struct Administered<C> {
    /// The change, as its form names it.
    #[serde(flatten)]
    change: C,
    /// Why, as typed.
    #[serde(default)]
    reason: String,
}

/// The form of a change that asks only why.
type ReasonForm = Administered<()>;

/// The page of a change whose form asks only why, which
/// [`AdminApplication::reason_change`] serves.
struct ReasonPage<'a> {
    /// What the change does.
    change: Change,
    /// The page's crumb.
    crumb: &'a str,
    /// What the change acts on, named beside its button: the page's parent when
    /// `None`, read once the change is refused or not posted.
    target: Option<Target<'a>>,
    /// Where Cancel leads.
    back: &'a str,
}

impl<'a> ReasonPage<'a> {
    /// The page of `change`, under its title, naming the page's parent, its
    /// Cancel leading `back`.
    const fn new(change: Change, back: &'a str) -> Self {
        Self {
            change,
            crumb: change.title(),
            target: None,
            back,
        }
    }
}

impl<C> Refused<Administered<C>> {
    /// The reason as it was typed, which the page shows again.
    fn reason(&self) -> &str {
        &self.form.reason
    }
}

impl<I> std::ops::Deref for Refused<I> {
    type Target = str;

    fn deref(&self) -> &str {
        &self.message
    }
}

/// Answers a page that failed with a [`HandOff`] with its redirect, and one the service
/// refused with what the refusal means. A `GET`'s answer deletes what a change
/// sealed for its page to show, which shows once.
#[layer("/")]
async fn answers(cx: &Cx, body: Body, next: Next<'_>) -> Result<Response> {
    let mut response = match next.run(cx, body).await {
        Ok(response) => response,
        Err(error) => AdminApplication::failed(cx, error).await?,
    };
    if method(cx) == Method::GET && BrowserCookie::DashboardReveal.value(headers(cx)).is_some() {
        BrowserCookie::DashboardReveal.clear_on(&mut response)?;
    }
    Ok(response)
}

/// The query any dashboard page may carry: what the top bar's search box holds.
#[derive(Deserialize)]
struct SearchQuery {
    /// What was searched for, on the users page.
    q: Option<String>,
}

impl AdminApplication {
    /// Whether the service needs attention, as the overview last found, read
    /// again once that is [`ATTENTION_FOR`] old. A browser that is not signed in
    /// learns nothing, and neither does a page whose read fails: the status bar
    /// never costs the page, so a failed read is logged and shows as normal.
    async fn attention(cx: &Cx) -> Attention {
        let app = Self::of(cx);
        let Ok(admin) = Self::admin(cx).await else {
            return Attention::default();
        };
        let generation = match Self::attention_cache(cx).fresh() {
            Ok(attention) => return attention,
            Err(generation) => generation,
        };
        match app.service.overview(&admin.operator).await {
            Ok(overview) => Self::remember_attention(cx, generation, &overview),
            Err(error) => {
                tracing::warn!(error = %ErrorChain(&error), "the health check failed");
                Attention::default()
            }
        }
    }

    /// The top bar's shortcuts, among `tabs`, for the signed-in `admin`: none
    /// for a browser that is not signed in. The bell counts their own
    /// unread notifications, read as the owner; like the status bar, it never
    /// costs the page, so a failed read is logged and counts none.
    async fn shortcuts<'a>(
        cx: &'a Cx,
        admin: Option<&SignedInAdmin>,
        tabs: &'a [(DashboardTab, &'a str)],
        attention: Attention,
    ) -> Vec<Shortcut<'a>> {
        let app = Self::of(cx);
        let Some(admin) = admin else {
            return Vec::new();
        };
        let unread = match app.account.unread_notifications(&Viewer::from(admin)).await {
            Ok(unread) => unread,
            Err(error) => {
                tracing::warn!(error = %ErrorChain(&error), "counting the unread notifications failed");
                0
            }
        };
        attention.shortcuts(tabs, &app.inbox, unread)
    }

    /// The cache of what every page shows.
    fn attention_cache(cx: &Cx) -> MutexGuard<'_, AttentionCache> {
        Self::of(cx).attention.lock()
    }

    /// The generation a read of the overview starts in, which
    /// [`Self::remember_attention`] takes once it is done.
    pub(super) fn attention_generation(cx: &Cx) -> u64 {
        Self::attention_cache(cx).generation
    }

    /// Keeps what `overview`, read from `generation` on, found as what every
    /// page shows for the next [`ATTENTION_FOR`], and says what that is.
    pub(super) fn remember_attention(cx: &Cx, generation: u64, overview: &Overview) -> Attention {
        let attention = Attention::of(overview);
        Self::attention_cache(cx).keep(generation, attention);
        attention
    }

    /// Forgets what every page shows, so the next page reads it again: an
    /// administrator's own change, such as an update on an alert, shows at once.
    pub(super) fn forget_attention(cx: &Cx) {
        Self::attention_cache(cx).forget();
    }

    /// Each tab's page, in the sidebar's order.
    fn tabs(cx: &Cx) -> [(DashboardTab, String); 14] {
        [
            (
                DashboardTab::Overview,
                href!(overview::overview).resolve(cx),
            ),
            (
                DashboardTab::Analytics,
                href!(analytics::analytics).resolve(cx),
            ),
            (DashboardTab::Users, href!(users::search).resolve(cx)),
            (
                DashboardTab::Invitations,
                href!(invitations::list).resolve(cx),
            ),
            (DashboardTab::Handles, href!(handles::check).resolve(cx)),
            (DashboardTab::Clients, href!(clients::list).resolve(cx)),
            (
                DashboardTab::RegistrationTokens,
                href!(registration::list).resolve(cx),
            ),
            (DashboardTab::Resources, href!(resources::list).resolve(cx)),
            (DashboardTab::Events, href!(lists::events).resolve(cx)),
            (
                DashboardTab::Deliveries,
                href!(deliveries::list).resolve(cx),
            ),
            (
                DashboardTab::Announcements,
                href!(announcements::list).resolve(cx),
            ),
            (DashboardTab::SigningKeys, href!(keys::list).resolve(cx)),
            (DashboardTab::Alerts, href!(alerts::list).resolve(cx)),
            (DashboardTab::Audit, href!(audit::verify).resolve(cx)),
        ]
    }

    /// The tab the request's page belongs to, among `tabs`: the one whose page
    /// the path starts with, or the overview for its own path alone.
    fn current_tab(cx: &Cx, tabs: &[(DashboardTab, String)]) -> Option<DashboardTab> {
        let path = uri(cx).path();
        tabs.iter()
            .skip(1)
            .find(|(_, link)| path.starts_with(link.as_str()))
            .map(|(tab, _)| *tab)
            .or_else(|| (path == tabs[0].1).then_some(DashboardTab::Overview))
    }

    /// The page the request's page is under, inside its tab, if any, named and
    /// linked in the crumb: the account under Users, the client
    /// under Clients, or the resource under Resources, which a page such as
    /// `/users/{account}/disable` changes, and which that page names beside its
    /// button. The account's, client's or resource's own page, and a tab's other
    /// pages, have none. A parent that cannot be read, such as on the error page
    /// of an account that does not exist, is left out: the page itself says what
    /// went wrong. Read once per request.
    #[memoize]
    async fn parent(cx: &Cx) -> Option<Parent> {
        let admin = Self::admin(cx).await.ok()?;
        let tabs = Self::tabs(cx);
        let current = Self::current_tab(cx, &tabs)?;
        let path = uri(cx).path();
        let (_, tab) = tabs.iter().find(|(tab, _)| *tab == current)?;
        let below = path.strip_prefix(tab.as_str())?.strip_prefix('/')?;
        let (id, _) = below.split_once('/')?;
        let service = &Self::of(cx).service;
        match current {
            DashboardTab::Users => {
                let id: UserId = id.parse().ok()?;
                let handle = service.user_handle(&admin.operator, id).await.ok()?;
                Some(Parent {
                    name: handle.to_string(),
                    href: Self::account(cx, id),
                    id: id.to_string(),
                })
            }
            DashboardTab::Clients => {
                let id: ClientId = id.parse().ok()?;
                let href = href!(clients::detail, clients::Client(id.clone())).resolve(cx);
                if path == href {
                    return None;
                }
                let detail = service.client_detail(&admin.operator, &id).await.ok()?;
                Some(Parent {
                    name: Self::title(&detail).to_owned(),
                    href,
                    id: id.to_string(),
                })
            }
            DashboardTab::Resources => {
                let id: ResourceId = id.parse().ok()?;
                let href = href!(resources::detail, resources::Resource(id)).resolve(cx);
                let detail = service.resource_detail(&admin.operator, id).await.ok()?;
                Some(Parent {
                    name: detail.resource.display_name,
                    href,
                    id: detail.resource.identifier,
                })
            }
            _ => None,
        }
    }

    /// What the request's page acts on, as [`Self::parent`] finds it: the account,
    /// client or resource, which a change's page names beside its button, and an
    /// account's settings page in its heading.
    async fn target(cx: &Cx) -> Option<Target<'_>> {
        Self::parent(cx).await.as_ref().map(Parent::target)
    }

    /// Answers with the page named `title` and `page`, at `status`, or, for a page
    /// at `200`, the status of the refusal of the change the request posted, in
    /// the shell every page shares: the sidebar of tabs, the signed-in
    /// administrator and signing out, the account search, the service's health,
    /// and the trace ID of a server error.
    fn render<'a>(
        cx: &'a Cx,
        status: StatusCode,
        title: impl Into<Crumb<'a>>,
        page: impl View + 'a,
    ) -> impl Future<Output = Result<Response>> {
        Box::pin(Self::framed(cx, status, title.into(), Child::new(page)))
    }

    /// The answer [`Self::render`] boxes.
    async fn framed(
        cx: &Cx,
        status: StatusCode,
        title: Crumb<'_>,
        page: Child<'_>,
    ) -> Result<Response> {
        let status = Self::status(cx, status).await;
        let admin = Self::admin(cx).await.ok();
        let app = Self::of(cx);
        let tabs = Self::tabs(cx);
        let current = Self::current_tab(cx, &tabs);
        let parent = Self::parent(cx).await;
        let links: &Vec<_> = &tabs
            .iter()
            .map(|(tab, link)| (*tab, link.as_str()))
            .collect();
        let (stylesheet, home, leave, search, suggest, prefer) = (
            &EmbeddedAssets::STYLESHEET.path(),
            &tabs[0].1,
            &href!(sign_out).resolve(cx),
            &href!(users::search).resolve(cx),
            &href!(search::suggest).resolve(cx),
            &href!(preferences).resolve(cx),
        );
        let confirm = &href!(reconfirm).resolve(cx);
        let unconfirmed = Self::unconfirmed(cx).await.load(Ordering::Relaxed);
        let here = if method(cx) == Method::POST {
            home.as_str()
        } else {
            uri(cx).path_and_query().map_or("/", |path| path.as_str())
        };
        let searched = Self::searched(cx);
        let picture = admin.and_then(|admin| Self::picture(cx, admin.picture));
        let administrator = admin.map(|admin| Who {
            name: admin.handle.as_str(),
            handle: admin.handle.as_str(),
            picture: picture.as_deref(),
            administrator: true,
        });
        let me = app.auth.join(routes::page::settings::HOME);
        let attention = Self::attention(cx).await;
        let dashboard = Dashboard {
            title,
            home,
            administrator,
            me: &me,
            tabs: links,
            current,
            parent: parent.as_ref().map(Parent::crumb),
            sign_out: leave,
            preferences: BrowserCookie::read_preferences(headers(cx)),
            preferences_action: prefer,
            here,
            health: Some(attention.health()),
            attention: &attention.tabs(),
            environment: app.auth.host(),
            policies: app.policies.links(),
            suggest,
            actions: &Self::search_actions(),
            search: SearchPage {
                href: search,
                label: "Every account matching",
                value: &searched,
            },
            shortcuts: &Self::shortcuts(cx, admin, links, attention).await,
            reference: HttpTelemetry::trace_id(status),
            confirm: unconfirmed.then_some(confirm),
        };
        let scripts = EmbeddedAssets::DASHBOARD_SCRIPTS.map(|script| script.path());
        let scripts = scripts.each_ref().map(String::as_str);
        let html = view! { cx =>
            sourceorigin_ui::document(
                title: title.as_str(),
                stylesheet: stylesheet,
                scripts: &scripts,
                preferences: dashboard.preferences,
                admin: true,
                sourceorigin_ui::dashboard_frame(dashboard: &dashboard, (page))
            )
        }
        .single()
        .await?
        .render(cx);
        (status, Html(html)).into_response(cx)
    }

    /// What a page that failed with `error` answers: the redirect a [`HandOff`] makes,
    /// that an account which does not administer Origin Auth has no access, or why the
    /// admin or account service refused. Other failures answer as Topcoat does,
    /// such as a redirect, except that a server error is logged, since Topcoat logs
    /// none, and its page shows its trace ID.
    async fn failed(cx: &Cx, error: Error) -> Result<Response> {
        if let Some(hand_off) = error.downcast_ref::<HandOff>() {
            return match hand_off.response(cx) {
                Ok(response) => Ok(response),
                Err(failed) => Self::unexplained(cx, failed).await,
            };
        }
        let administrator = error.downcast_ref::<AdminError>().or_else(|| {
            match error.downcast_ref::<AccountError>() {
                Some(AccountError::Operator(refused)) => Some(refused),
                _ => None,
            }
        });
        if let Some(refused) = administrator {
            refused.log_refusal();
            if let AdminError::NotAdministrator = refused {
                let home = &Self::of(cx).auth.join(routes::page::settings::HOME);
                let page = view! { cx => sourceorigin_ui::no_access(home: home.as_str()) };
                return Self::render(cx, StatusCode::FORBIDDEN, "No access", page).await;
            }
        }
        let refused = match error.downcast::<AdminError>() {
            Ok(refused) => ApiError::from(refused),
            Err(failed) => match failed.into_error().downcast::<AccountError>() {
                Ok(refused) => ApiError::from(refused),
                Err(failed) => return Self::unexplained(cx, failed.into_error()).await,
            },
        };
        let (status, detail) = refused.public();
        let page = view! { cx =>
            sourceorigin_ui::dashboard_failure(title: "That did not work", detail: Self::sentence(detail))
        };
        Self::render(cx, status, "Refused", page).await
    }

    /// What a page that failed with `error`, which neither service explains,
    /// answers: Topcoat's answer, unless it is a server error, which is logged and
    /// said on the dashboard's page.
    async fn unexplained(cx: &Cx, error: Error) -> Result<Response> {
        let answered = error.clone().into_response(cx)?;
        let status = answered.status();
        if !status.is_server_error() {
            return Ok(answered);
        }
        ApiError::log_error(&*error);
        let page = view! { cx =>
            sourceorigin_ui::dashboard_failure(
                title: "That did not work",
                detail: "Something went wrong on our side. Please try again.",
            )
        };
        Self::render(cx, status, "Error", page).await
    }
}

/// `/preferences`: keeps the theme or sidebar width a page's form chose, in
/// cookies on the dashboard's origin, and goes back to the page, by `POST`; a
/// `GET` goes to the overview.
#[route([GET, POST] "/preferences")]
async fn preferences(cx: &Cx, form: Option<Form<PreferenceChange>>) -> Result<Response> {
    let home = href!(overview::overview).resolve(cx);
    let Some(Form(change)) = form.filter(|_| method(cx) == Method::POST) else {
        return see_other(home).into_response(cx);
    };
    let back =
        ReturnTo::parse(Some(&change.return_to)).map_or(home, |back| back.as_str().to_owned());
    let mut response = see_other(back).into_response(cx)?;
    BrowserCookie::set_preferences_on(&mut response, &change)?;
    Ok(response)
}

/// `/sign-in`: redeems auth's handoff code, and goes on to the page the sign-in
/// started from. A code that does not work explains itself.
#[route(GET "/sign-in")]
async fn sign_in(cx: &Cx) -> Result<Response> {
    let app = AdminApplication::of(cx);
    let code = parse_query_params::<SignInQuery>(cx).map_or_default(|query| query.code);
    let context = RequestContext::of(extensions(cx))?;
    match app.sign_in.finish(context, headers(cx), &code).await {
        Ok((return_to, cookie)) => {
            let mut response = see_other(return_to.as_str()).into_response(cx)?;
            cookie.set_on(&mut response)?;
            Ok(response)
        }
        Err(refused @ (AdminError::InvalidHandoff | AdminError::InvalidHandoffReturn(_))) => {
            refused.log_refusal();
            let retry = href!(overview::overview).resolve(cx);
            let page = view! { cx =>
                sourceorigin_ui::dashboard_failure(
                    title: "Sign-in did not work",
                    detail: "The sign-in link expired, was used already, or was opened in another browser.",
                    retry: retry,
                )
            };
            AdminApplication::render(cx, StatusCode::BAD_REQUEST, "Sign in", page).await
        }
        Err(error) => Err(error.into()),
    }
}

/// `/confirm`: confirms the dashboard with a passkey, on auth's handoff page,
/// then says so. A form posted without a recent confirmation links it, to open
/// in another tab, so the form keeps what was typed until it is posted again.
#[route(GET "/confirm")]
async fn reconfirm(cx: &Cx) -> Result<Response> {
    AdminApplication::confirmed(cx).await?;
    let page = view! { cx => sourceorigin_ui::dashboard_confirmed() };
    AdminApplication::render(cx, StatusCode::OK, "Confirmed", page).await
}

/// `/sign-out`: ends the dashboard's session, by `POST`, then says so, by `GET`.
/// The administrator stays signed in to Origin Auth, which the page links to sign out
/// of.
#[route([GET, POST] "/sign-out")]
async fn sign_out(cx: &Cx) -> Result<Response> {
    let app = AdminApplication::of(cx);
    if method(cx) == Method::POST {
        let context = RequestContext::of(extensions(cx))?;
        let cookie = app.sign_in.sign_out(context, headers(cx)).await?;
        let mut response = see_other(href!(sign_out).resolve(cx)).into_response(cx)?;
        cookie.set_on(&mut response)?;
        return Ok(response);
    }
    let (again, auth_sign_out) = (
        &href!(overview::overview).resolve(cx),
        &app.auth.join(routes::page::LOGOUT),
    );
    let page = view! { cx =>
        sourceorigin_ui::dashboard_signed_out(sign_in: again, auth_sign_out: auth_sign_out)
    };
    AdminApplication::render(cx, StatusCode::OK, "Signed out", page).await
}
