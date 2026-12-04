//! Domain events, as the dashboard lists them: each in words, with the facts
//! that matter beside it, and its stored JSON a click away.

use super::moment;
use crate::layout::{Pager, page_head, pager};
use crate::settings::device_name;
use sourceorigin_common::{
    AlertId, AuthenticationMethod, Personal, Provider,
    admin::Event,
    alerts::Alert,
    events::{
        AccountEvent, Actor, AdministratorEvent, AlertEvent, AuditEvent, ClientEvent,
        CodeRedemptionFailure, DeliveryEvent, DomainEvent, EmailEvent, GrantEvent, GrantRevocation,
        HandleEvent, IdentityEvent, InvitationEvent, JobName, MessagingEvent,
        NotificationPreferenceEvent, PasskeyEvent, ProfileEvent, RecordedOrigin, RecoveryEvent,
        RelatedOriginEvent, ResourceEvent, RevocationReason, SessionEvent, SignInFailure,
        SigningKeyEvent,
    },
};
use std::fmt::Display;
use topcoat::{
    Result,
    view::{View, class, component, view},
};

/// An event, the link to the account it concerns, if any, and to the account that
/// caused it, when a user or administrator did.
#[derive(Clone, Debug)]
pub struct EventRow<'a> {
    /// The event.
    pub event: &'a Event,
    /// The page of the account it concerns.
    pub account: Option<String>,
    /// The page of the account that caused it.
    pub actor: Option<String>,
    /// The page of the trace it was recorded in.
    pub trace: Option<String>,
}

/// An event in words: what happened, and the facts worth a glance.
struct Description {
    /// What happened, in one line.
    summary: String,
    /// The facts, each named.
    facts: Vec<(&'static str, String)>,
}

impl Description {
    /// `summary` alone.
    fn new(summary: impl Into<String>) -> Self {
        Self {
            summary: summary.into(),
            facts: Vec::new(),
        }
    }

    /// With the fact `name`, read `value`.
    fn with(mut self, name: &'static str, value: impl Display) -> Self {
        self.facts.push((name, value.to_string()));
        self
    }

    /// With the fact `name`, if `value` has one.
    fn maybe(self, name: &'static str, value: Option<impl Display>) -> Self {
        match value {
            Some(value) => self.with(name, value),
            None => self,
        }
    }

    /// With the personal `value` under `name`: the value while it is kept, or
    /// that it was erased.
    fn personal(self, name: &'static str, value: &Personal<impl Display>) -> Self {
        match value {
            Personal::Value(value) => self.with(name, value),
            Personal::Erased => self.with(name, "erased"),
        }
    }
}

impl EventRow<'_> {
    /// The event's kind, or `unknown`.
    fn kind(&self) -> &str {
        self.event.kind().unwrap_or("unknown")
    }

    /// The event, if this release knows its kind and payload.
    fn known(&self) -> Option<DomainEvent> {
        serde_json::from_value(self.event.event.clone()).ok()
    }

    /// Who caused it, in a few words, and whether that is an administrator's or
    /// operator's doing. An administrator is named by their handle while their
    /// account exists.
    fn actor(&self) -> (String, bool) {
        match self.event.actor() {
            Ok(Actor::User { .. }) => ("the account".to_owned(), false),
            Ok(Actor::Admin { .. }) => (
                self.event.administrator.as_ref().map_or_else(
                    || "an administrator".to_owned(),
                    |handle| format!("@{handle}"),
                ),
                true,
            ),
            Ok(Actor::Cli { os_user, host }) => (format!("the terminal, {os_user}@{host}"), true),
            Ok(Actor::Client { client_id }) => (format!("the app {client_id}"), false),
            Ok(Actor::System { job }) => (format!("the {} job", Self::job(job)), false),
            Ok(Actor::Anonymous) => ("someone not signed in".to_owned(), false),
            Err(_) => ("nobody recorded".to_owned(), false),
        }
    }

    /// A job's name, as its event stores it.
    fn job(job: JobName) -> String {
        serde_json::to_value(job)
            .ok()
            .and_then(|name| name.as_str().map(ToOwned::to_owned))
            .unwrap_or_else(|| format!("{job:?}").to_lowercase())
    }

    /// Where its request came from, as the owner's history says it, or that
    /// retention or a purge erased it.
    fn request(&self) -> Vec<(&'static str, String)> {
        if self.event.erased {
            return vec![("personal data", "erased".to_owned())];
        }
        let device = self
            .event
            .device
            .map(|device| ("device", device_name(device)));
        let ip = self.event.ip.map(|ip| ("IP", ip.to_string()));
        device.into_iter().chain(ip).collect()
    }

    /// Its stored JSON, pretty-printed.
    fn raw(&self) -> String {
        serde_json::to_string_pretty(&self.event.event).unwrap_or_default()
    }

    /// Whether it is something to look at: a failure, a replay, a revocation,
    /// a report, or a change an administrator or operator made.
    fn worrying(&self) -> bool {
        let kind = self.kind();
        [
            "failed",
            "replayed",
            "revoked",
            "disabled",
            "compromise",
            "suspended",
            "purged",
        ]
        .iter()
        .any(|word| kind.contains(word))
            || self.actor().1
    }

    /// What happened, in words, and the facts beside it. An event this release
    /// does not know is named by its kind. Every kind is named, so a new one
    /// cannot be added without words for the dashboard.
    #[deny(clippy::wildcard_enum_match_arm)]
    #[expect(
        clippy::too_many_lines,
        reason = "One arm per event kind, so a new kind cannot skip its wording."
    )]
    fn describe(&self) -> Description {
        let Some(event) = self.known() else {
            return Description::new(self.kind().replace('_', " "));
        };
        let method = |method: AuthenticationMethod| match method {
            AuthenticationMethod::Passkey => "a passkey",
            AuthenticationMethod::Federation => "a social provider",
        };
        match event {
            DomainEvent::Account(AccountEvent::Created {
                method: how,
                invited,
            }) => Description::new(format!("Account created with {}", method(how)))
                .with("invited", if invited { "yes" } else { "no" }),
            DomainEvent::Session(SessionEvent::SignedIn {
                session_id,
                method: how,
                inline,
                new_device,
            }) => {
                let summary = match &inline {
                    Some(inline) => format!(
                        "Signed in with a passkey on {}, for {}",
                        Self::origin(&inline.origin),
                        inline.client_id
                    ),
                    None => format!("Signed in with {}", method(how)),
                };
                Description::new(summary)
                    .with("session", session_id)
                    .with("new device", if new_device { "yes" } else { "no" })
            }
            DomainEvent::Session(SessionEvent::SignInFailed {
                method: how,
                reason,
            }) => {
                let why = match reason {
                    SignInFailure::InvalidCredential => "the credential did not verify",
                    SignInFailure::CounterRegression => {
                        "the passkey's counter went backwards, so it may have been copied"
                    }
                    SignInFailure::UnknownAccount => "no account matched",
                    SignInFailure::AccountUnavailable => "the account cannot sign in this way",
                };
                Description::new(format!("Sign-in with {} failed: {why}", method(how)))
            }
            DomainEvent::Session(SessionEvent::Revoked { session_id, reason }) => {
                Description::new(format!("Session ended: {}", Self::revocation(&reason)))
                    .with("session", session_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Confirmed { session_id }) => {
                Description::new("Passkey confirmed, for a protected change")
                    .with("session", session_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Added { passkey_id }) => {
                Description::new("Passkey added").with("passkey", passkey_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Renamed { passkey_id }) => {
                Description::new("Passkey renamed").with("passkey", passkey_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Removed { passkey_id }) => {
                Description::new("Passkey removed").with("passkey", passkey_id)
            }
            DomainEvent::Identity(IdentityEvent::Linked { provider, subject }) => {
                Description::new(format!("{} sign-in linked", provider.name()))
                    .personal("subject", &subject)
            }
            DomainEvent::Identity(IdentityEvent::Unlinked { provider }) => {
                Description::new(format!("{} sign-in unlinked", provider.name()))
            }
            DomainEvent::Email(EmailEvent::Added {
                email_id,
                address,
                provider,
            }) => Description::new("Email address added")
                .personal("address", &address)
                .with("email", email_id)
                .maybe("from", provider.map(Provider::name)),
            DomainEvent::Email(EmailEvent::Verified { email_id }) => {
                Description::new("Email address confirmed").with("email", email_id)
            }
            DomainEvent::Email(EmailEvent::PrimaryChanged {
                email_id,
                previous_email_id,
            }) => Description::new("Primary email address changed")
                .with("now", email_id)
                .maybe("before", previous_email_id),
            DomainEvent::Email(EmailEvent::Removed { email_id }) => {
                Description::new("Email address removed").with("email", email_id)
            }
            DomainEvent::Grant(GrantEvent::ConsentGranted { client_id, scopes }) => {
                Description::new(format!("Access approved for {client_id}"))
                    .with("scopes", scopes.join(" "))
            }
            DomainEvent::Grant(GrantEvent::DeviceAuthorized {
                client_id,
                session_id,
            }) => Description::new(format!("Device signed in to {client_id} with a code"))
                .with("session", session_id),
            DomainEvent::Grant(GrantEvent::ConsentRevoked { client_id }) => {
                Description::new(format!("Access withdrawn from {client_id}"))
            }
            DomainEvent::Grant(GrantEvent::Issued {
                client_id,
                family_id,
                scopes,
            }) => Description::new(format!("Tokens issued to {client_id}"))
                .with("scopes", scopes.join(" "))
                .maybe("refresh family", family_id),
            DomainEvent::Grant(GrantEvent::Revoked {
                client_id,
                family_id,
                reason,
            }) => {
                let why = match reason {
                    GrantRevocation::ClientRevoked => "the app revoked it",
                    GrantRevocation::RefreshReplay => "a refresh token was used twice",
                    GrantRevocation::PolicyRejected => "the app's policy no longer allows it",
                    GrantRevocation::CodeReplay => "its authorization code was used twice",
                };
                Description::new(format!("Refresh grant of {client_id} revoked: {why}"))
                    .with("refresh family", family_id)
            }
            DomainEvent::Grant(GrantEvent::CodeReplayed { client_id }) => {
                Description::new(format!("{client_id} redeemed an authorization code twice"))
            }
            DomainEvent::Grant(GrantEvent::CodeRedemptionFailed { client_id, reason }) => {
                let why = match reason {
                    CodeRedemptionFailure::WrongClient => "it was issued to another app",
                    CodeRedemptionFailure::RedirectMismatch => "the redirect URI differed",
                    CodeRedemptionFailure::InvalidVerifier => "the PKCE verifier was wrong",
                };
                Description::new(format!(
                    "{client_id} failed to redeem an authorization code: {why}"
                ))
            }
            DomainEvent::Invitation(InvitationEvent::Created {
                invitation_id,
                expires_at,
            }) => {
                let created = Description::new("Invitation created");
                match invitation_id {
                    Some(id) => created.with("invitation", id),
                    None => created,
                }
                .with("valid until", expires_at.to_rfc3339())
            }
            DomainEvent::Invitation(InvitationEvent::Mailed {
                invitation_id,
                recipient,
            }) => Description::new("Invitation mailed")
                .with("invitation", invitation_id)
                .personal("to", &recipient),
            DomainEvent::Invitation(InvitationEvent::Redeemed { invitation_id }) => {
                Description::new("Invitation redeemed").with("invitation", invitation_id)
            }
            DomainEvent::Invitation(InvitationEvent::Revoked { invitation_id }) => {
                Description::new("Invitation revoked").with("invitation", invitation_id)
            }
            DomainEvent::Account(AccountEvent::Disabled { reason })
                if self.event.reason.is_none() =>
            {
                Description::new("Account disabled").personal("reason", &reason)
            }
            DomainEvent::Account(AccountEvent::Disabled { .. }) => {
                Description::new("Account disabled")
            }
            DomainEvent::Account(AccountEvent::Enabled {}) => {
                Description::new("Account enabled again")
            }
            DomainEvent::Account(AccountEvent::Viewed {}) => {
                Description::new("Account details viewed")
            }
            DomainEvent::Administrator(AdministratorEvent::Granted {}) => {
                Description::new("Administrator rights granted")
            }
            DomainEvent::Administrator(AdministratorEvent::Revoked {}) => {
                Description::new("Administrator rights revoked")
            }
            DomainEvent::Session(SessionEvent::DashboardSignedIn { session_id }) => {
                Description::new("Signed in to the admin dashboard").with("session", session_id)
            }
            DomainEvent::Session(SessionEvent::DashboardSignedOut { session_id }) => {
                Description::new("Signed out of the admin dashboard").with("session", session_id)
            }
            DomainEvent::Profile(ProfileEvent::HandleChanged { old, new }) => {
                Description::new("Handle changed")
                    .personal("from", &old)
                    .personal("to", &new)
            }
            DomainEvent::Profile(ProfileEvent::DisplayNameChanged { old, new }) => {
                Description::new("Display name changed")
                    .personal("from", &old)
                    .personal("to", &new)
            }
            DomainEvent::Profile(ProfileEvent::PictureChanged { picture_id }) => {
                Description::new("Profile picture changed").with("picture", picture_id)
            }
            DomainEvent::Profile(ProfileEvent::PictureRemoved {}) => {
                Description::new("Profile picture removed")
            }
            DomainEvent::Handle(HandleEvent::Released { handle }) => {
                Description::new("Handle released for anyone to claim").personal("handle", &handle)
            }
            DomainEvent::Handle(HandleEvent::Reserved { handle }) => {
                Description::new(format!("Handle @{handle} reserved"))
            }
            DomainEvent::Handle(HandleEvent::Unreserved { handle }) => {
                Description::new(format!("Handle @{handle} no longer reserved"))
            }
            DomainEvent::Client(ClientEvent::Registered { client_id, kind }) => {
                Description::new(format!("Client {client_id} registered")).with("kind", kind)
            }
            DomainEvent::Client(ClientEvent::Updated { client_id, changed }) => {
                let changed: Vec<_> = changed.iter().map(ToString::to_string).collect();
                Description::new(format!("Client {client_id} updated")).with(
                    "changed",
                    if changed.is_empty() {
                        "not recorded".to_owned()
                    } else {
                        changed.join(", ")
                    },
                )
            }
            DomainEvent::Client(ClientEvent::Enabled { client_id }) => {
                Description::new(format!("Client {client_id} enabled"))
            }
            DomainEvent::Client(ClientEvent::Disabled { client_id }) => {
                Description::new(format!("Client {client_id} disabled"))
            }
            DomainEvent::Client(ClientEvent::Suspended { client_id }) => {
                Description::new(format!("Client {client_id} suspended by an operator"))
            }
            DomainEvent::Client(ClientEvent::SuspensionLifted { client_id }) => {
                Description::new(format!("Client {client_id}'s suspension lifted"))
            }
            DomainEvent::Client(ClientEvent::Deleted { client_id }) => {
                Description::new(format!("Client {client_id} deleted"))
            }
            DomainEvent::Client(ClientEvent::SecretRotated {
                client_id,
                previous_expire_at,
            }) => Description::new(format!("Client {client_id} got a new secret")).with(
                "earlier secrets work until",
                previous_expire_at.to_rfc3339(),
            ),
            DomainEvent::Resource(ResourceEvent::Registered { resource_id }) => {
                Description::new("Resource registered").with("resource", resource_id)
            }
            DomainEvent::Resource(ResourceEvent::Updated { resource_id }) => {
                Description::new("Resource changed").with("resource", resource_id)
            }
            DomainEvent::Resource(ResourceEvent::Deleted { resource_id }) => {
                Description::new("Resource deleted").with("resource", resource_id)
            }
            DomainEvent::Resource(ResourceEvent::AccessGranted {
                resource_id,
                client_id,
                scopes,
            }) => Description::new(format!("Client {client_id} given access to a resource"))
                .with("resource", resource_id)
                .with("scopes", scopes.join(" ")),
            DomainEvent::Resource(ResourceEvent::AccessRevoked {
                resource_id,
                client_id,
            }) => Description::new(format!("Client {client_id} lost access to a resource"))
                .with("resource", resource_id),
            DomainEvent::Recovery(RecoveryEvent::Started {
                recovery_id,
                expires_at,
                revoke,
            }) => {
                let summary = match &revoke {
                    Some(revoke) => format!(
                        "Account recovery started, revoking {} passkey{} and keeping {}",
                        revoke.revoked.len(),
                        if revoke.revoked.len() == 1 { "" } else { "s" },
                        revoke.kept.len()
                    ),
                    None => "Account recovery started".to_owned(),
                };
                Description::new(summary)
                    .with("recovery", recovery_id)
                    .with("link valid until", expires_at.to_rfc3339())
            }
            DomainEvent::Recovery(RecoveryEvent::Completed {
                recovery_id,
                passkey_id,
            }) => Description::new("Recovery link used: a passkey was enrolled")
                .with("recovery", recovery_id)
                .with("passkey", passkey_id),
            DomainEvent::Recovery(RecoveryEvent::Undone { recovery_id }) => {
                Description::new("Account recovery undone").with("recovery", recovery_id)
            }
            DomainEvent::Delivery(DeliveryEvent::Retried { delivery_id }) => {
                Description::new("Delivery made due again").with("delivery", delivery_id)
            }
            DomainEvent::Delivery(DeliveryEvent::Cancelled { delivery_id }) => {
                Description::new("Delivery cancelled").with("delivery", delivery_id)
            }
            DomainEvent::RelatedOrigin(RelatedOriginEvent::Approved { client_id, origin }) => {
                Description::new(format!(
                    "Origin {} approved for {client_id}'s passkey sign-in",
                    Self::origin(&origin)
                ))
            }
            DomainEvent::RelatedOrigin(RelatedOriginEvent::Removed { client_id, origin }) => {
                Description::new(format!(
                    "Origin {} removed from {client_id}",
                    Self::origin(&origin)
                ))
            }
            DomainEvent::Account(AccountEvent::CompromiseReported { event_id }) => {
                Description::new("The owner reported an event as not theirs")
                    .with("event", event_id)
            }
            DomainEvent::SigningKey(SigningKeyEvent::Changed { key_id, change }) => {
                Description::new(format!("Signing key {change}")).with("key", key_id)
            }
            DomainEvent::Account(AccountEvent::Exported {}) => {
                Description::new("Account data downloaded")
            }
            DomainEvent::Session(SessionEvent::SignedOutEverywhere { notification_id }) => {
                Description::new("Signed out everywhere with a security email's link")
                    .with("notification", notification_id)
            }
            DomainEvent::Account(AccountEvent::DeletionScheduled { purge_after }) => {
                Description::new("Account deletion scheduled")
                    .with("purged after", purge_after.to_rfc3339())
            }
            DomainEvent::Account(AccountEvent::Restored {}) => Description::new("Account restored"),
            DomainEvent::Account(AccountEvent::Purged {}) => Description::new("Account purged"),
            DomainEvent::Audit(AuditEvent::HistoryPruned { through, deleted }) => {
                Description::new(format!(
                    "Audit history pruned through position {through}: {deleted} events deleted"
                ))
            }
            DomainEvent::Audit(AuditEvent::ChainVerified(verification)) => {
                Description::new(match &verification.broken {
                    None => "Audit chain verified: intact".to_owned(),
                    Some(broken) => format!(
                        "Audit chain verified: broken at position {}: {}",
                        broken.position, broken.problem
                    ),
                })
                .with("events checked", verification.events_checked)
            }
            DomainEvent::Messaging(MessagingEvent::AnnouncementSent {
                announcement_id,
                recipients,
                essential,
            }) => Description::new(if essential {
                format!("Essential announcement sent to {recipients} accounts")
            } else {
                format!("Announcement sent to {recipients} accounts")
            })
            .with("announcement", announcement_id),
            DomainEvent::Messaging(MessagingEvent::MessageSent {}) => {
                Description::new("Message sent to the account")
            }
            DomainEvent::NotificationPreference(NotificationPreferenceEvent::Changed(
                preference,
            )) => Description::new(preference.change()),
            DomainEvent::Account(AccountEvent::UsageStatisticsChanged { included }) => {
                Description::new(crate::settings::statistics_change(included))
            }
            DomainEvent::Alert(AlertEvent::Raised { alert_id, alert }) => {
                Self::alert("Alert raised", alert_id, &alert)
            }
            DomainEvent::Alert(AlertEvent::Updated {
                alert_id,
                alert,
                status,
            }) => Self::alert("Alert updated", alert_id, &alert).with("status", status),
            DomainEvent::Alert(AlertEvent::Cleared { alert_id, alert }) => {
                Self::alert("Alert cleared", alert_id, &alert)
            }
        }
    }

    /// What happened to the alert `id`, which says `alert`, with where it found the
    /// chain broken, for a broken chain.
    fn alert(what: &str, id: AlertId, alert: &Alert) -> Description {
        let description =
            Description::new(format!("{what}: {}", alert.subject())).with("alert", id);
        match alert {
            Alert::AuditChainBroken(broken) | Alert::CheckpointRefused(broken) => description
                .with("position", broken.position)
                .with("problem", broken.problem),
            Alert::PurgesFailing {}
            | Alert::CleanupBehind {}
            | Alert::VerificationFailing {}
            | Alert::CleanupFailing {} => description,
        }
    }

    /// A recorded origin, or that it was erased.
    fn origin(origin: &RecordedOrigin) -> String {
        origin
            .value()
            .map_or_else(|| "an erased origin".to_owned(), ToString::to_string)
    }

    /// Why a session was ended, in words.
    fn revocation(reason: &RevocationReason) -> String {
        match reason {
            RevocationReason::Logout => "the user signed out".to_owned(),
            RevocationReason::AccountSwitched => {
                "the browser signed in to another account".to_owned()
            }
            RevocationReason::RelyingPartyLogout { client_id } => {
                format!("{client_id} asked to sign the user out")
            }
            RevocationReason::CredentialRemoved => "a passkey was removed".to_owned(),
            RevocationReason::IdentityUnlinked => "a social sign-in was unlinked".to_owned(),
            RevocationReason::Admin => "an administrator revoked it".to_owned(),
            RevocationReason::Operator => "an operator revoked it".to_owned(),
            RevocationReason::AccountDisabled => "the account was disabled".to_owned(),
            RevocationReason::AccountDeletion => "the account is being deleted".to_owned(),
            RevocationReason::Expired => "it expired".to_owned(),
            RevocationReason::CompromiseReported => {
                "the owner reported activity that was not theirs".to_owned()
            }
            RevocationReason::UserRevoked => {
                "the owner signed it out from another device".to_owned()
            }
            RevocationReason::SignOutLink => {
                "the owner signed out everywhere from an email's link".to_owned()
            }
        }
    }
}

/// An account ID, as the events' filter takes it: a UUID, in either case.
const UUID_PATTERN: &str =
    "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}";

/// Domain events, newest first: the filter form sending `user` and `kind` back to
/// `action` by `GET`, keeping whether administrators' `views` of accounts are
/// shown, a link to the same list with the views shown or hidden the other way,
/// `toggle_views`, offered only when no kind is chosen (a kind decides the views
/// by itself), the events, and the `pages` through them.
#[component]
pub async fn event_list<'a>(
    /// Where the filter form sends its choice.
    action: &'a str,
    #[into]
    #[default]
    /// The account filtered on, if any.
    user: Option<String>,
    #[into]
    #[default]
    /// The event kind filtered on, if any.
    kind: Option<&'a str>,
    /// Whether administrators' views of accounts are shown.
    #[default]
    views: bool,
    /// Where showing or hiding those views goes.
    toggle_views: &'a str,
    /// The events, newest first.
    rows: &'a [EventRow<'a>],
    /// The pages through the events.
    pages: &'a Pager,
) -> Result<impl View> {
    Ok(view! {
        page_head(
            title: "Events",
            lead: format!("{} recorded, newest first.", pages.paging.total),
        )
        <form method="get" action=(action) class="row search">
            <input
                type="search"
                name="user"
                value=(user)
                placeholder="Account ID"
                aria-label="Account ID"
                autocomplete="off"
                pattern=(UUID_PATTERN)
                title="A full account ID"
                data-live="event-toggle event-results"
            >
            <input
                type="search"
                name="kind"
                value=(kind)
                placeholder="Kind, e.g. session_revoked"
                aria-label="Event kind"
                autocomplete="off"
                data-live="event-toggle event-results"
            >
            if views {
                <input type="hidden" name="views" value="on">
            }
            <button class="secondary">"Filter"</button>
            <span id="event-toggle">
                if kind.is_none() {
                    <a class="button secondary" href=(toggle_views)>
                        (if views { "Hide views" } else { "Show views" })
                    </a>
                }
            </span>
        </form>
        <div class="stack" id="event-results">
            <section class="card">
                event_rows(rows: rows)
            </section>
            pager(pages: pages, what: "events")
        </div>
    })
}

/// A feed of events, each in words, linking the account it concerns and the one
/// that caused it, with its stored JSON behind a disclosure.
#[component]
pub async fn event_rows<'a>(
    /// The events.
    rows: &'a [EventRow<'a>],
) -> Result<impl View> {
    Ok(view! {
        if rows.is_empty() {
            <p class="empty">"No event."</p>
        } else {
            <ul class="events">
                for row in rows {
                    let described = row.describe();
                    let request = row.request();
                    let (actor, _) = row.actor();
                    <li>
                        moment(at: row.event.occurred_at)
                        <span class=(class!("dot", "warning" if row.worrying(), "ok" if !row.worrying()))></span>
                        <div class="text">
                            (described.summary.as_str())
                            <small class="wrap">
                                "by "
                                match &row.actor {
                                    Some(href) => <a href=(href.as_str())>(actor.as_str())</a>,
                                    None => (actor.as_str()),
                                }
                                if let Some(reason) = &row.event.reason {
                                    ": “" <span class="fact">(reason.as_str())</span> "”"
                                }
                                if let Some(account) = row.account.as_ref().filter(|account| row.actor.as_ref() != Some(account)) {
                                    " · " <a href=(account.as_str())>"account"</a>
                                }
                                for (name, value) in described.facts.iter().chain(&request) {
                                    " · " (*name) " " <span class="fact">(value.as_str())</span>
                                }
                                if let Some(trace) = &row.trace {
                                    " · " <a href=(trace.as_str())>"its trace"</a>
                                }
                            </small>
                            <details class="raw">
                                <summary>
                                    <code>(row.kind())</code>
                                    if let Some(trace_id) = row.event.trace_id {
                                        " · trace " (trace_id.to_string())
                                    }
                                </summary>
                                <pre><code>(row.raw())</code></pre>
                            </details>
                        </div>
                    </li>
                }
            </ul>
        }
    })
}
