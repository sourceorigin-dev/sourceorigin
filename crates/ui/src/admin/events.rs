//! Domain events, as the dashboard shows them: a feed of one line each, and a
//! page per event with everything recorded about it.

use super::{Badge, badge, moment};
use crate::{
    form::{Precision, icon_link, time},
    icons::Icon,
    layout::{Pager, info, page_head, pager},
    named::name_or_id_link,
    settings::device_name,
};
use chrono::{DateTime, Utc};
use sourceorigin_common::{
    AccountRef, AlertId, AuthenticationMethod, ClientRef, Personal, Provider,
    admin::Event,
    alerts::Alert,
    events::{
        AccountEvent, Actor, AdministratorEvent, AlertEvent, AuditEvent, ClientEvent,
        CodeRedemptionFailure, DeliveryEvent, DomainEvent, EmailEvent, EventKind, GrantEvent,
        GrantRevocation, HandleEvent, IdentityEvent, InvitationEvent, JobName, MessagingEvent,
        NotificationPreferenceEvent, PasskeyEvent, ProfileEvent, RecordedOrigin, RecoveryEvent,
        RegistrationTokenEvent, RelatedOriginEvent, ResourceChange, ResourceEvent,
        RevocationReason, SessionEvent, SignInFailure, SigningKeyEvent,
    },
};
use std::fmt::{self, Display};
use topcoat::{
    Result,
    view::{View, class, component, view},
};

/// An event, its own page, and the pages of what it concerns and of who caused
/// it.
#[derive(Clone, Debug)]
pub struct EventRow<'a> {
    /// The event.
    pub event: &'a Event,
    /// The event's own page, which its row in a feed opens.
    pub page: String,
    /// The page of the account it concerns, until the account is purged.
    pub account: Option<String>,
    /// The page of the app it concerns, or that caused it.
    pub client: Option<String>,
    /// The page of the API it concerns, until the API is deleted.
    pub api: Option<String>,
    /// The page of the account, until it is purged, or app that caused it.
    pub actor: Option<String>,
    /// The page of the trace it was recorded in.
    pub trace: Option<String>,
}

/// What a fact reads: text, or a moment, which a page writes as a date.
enum Value {
    /// Text, shown as it is.
    Text(String),
    /// A moment.
    Moment(DateTime<Utc>),
}

/// A run of a [`Phrase`].
enum Part {
    /// The dashboard's own words.
    Words(String),
    /// A name people chose, which reads in its own direction.
    Name(String),
}

/// Words with the names people chose kept apart, which [`phrase`] renders and
/// [`Phrase::to_string`] writes as plain text.
struct Phrase(Vec<Part>);

impl<T: Into<String>> From<T> for Phrase {
    /// The dashboard's own words alone.
    fn from(words: T) -> Self {
        Self(vec![Part::Words(words.into())])
    }
}

impl Display for Phrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        (self.0.iter()).try_for_each(|(Part::Words(text) | Part::Name(text))| f.write_str(text))
    }
}

/// An event in words: what happened, and the facts recorded with it, and whether
/// it is something to look at.
struct Description {
    /// Whether it is something to look at, whoever caused it.
    worrying: bool,
    /// What happened, in one line.
    summary: Phrase,
    /// The facts, each named.
    facts: Vec<(&'static str, Value)>,
    /// Which of the facts tells the event from others like it, if one does: the
    /// only one a feed shows.
    glance: Option<usize>,
}

impl Description {
    /// `summary` alone, of a routine event.
    fn routine(summary: impl Into<Phrase>) -> Self {
        Self::new(false, summary)
    }

    /// `summary` alone, of an event to look at.
    fn worrying(summary: impl Into<Phrase>) -> Self {
        Self::new(true, summary)
    }

    /// `summary` alone, of an event to look at if `worrying`.
    fn new(worrying: bool, summary: impl Into<Phrase>) -> Self {
        Self {
            worrying,
            summary: summary.into(),
            facts: Vec::new(),
            glance: None,
        }
    }

    /// With the fact `name`, read `value`.
    fn with(mut self, name: &'static str, value: impl Display) -> Self {
        self.facts.push((name, Value::Text(value.to_string())));
        self
    }

    /// With the fact `name`, the moment `at`.
    fn at(mut self, name: &'static str, at: DateTime<Utc>) -> Self {
        self.facts.push((name, Value::Moment(at)));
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

    /// With the fact added last as the one a feed shows.
    fn at_a_glance(mut self) -> Self {
        self.glance = self.facts.len().checked_sub(1);
        self
    }

    /// The fact a feed shows beside the summary, if the event has one.
    fn glance(&self) -> Option<&Value> {
        let (_, value) = self.facts.get(self.glance?)?;
        Some(value)
    }
}

/// Who caused an event, as a feed and the event's page name them.
struct Doer {
    /// Who, in a few words. An administrator is named by their handle while
    /// their account exists.
    name: Phrase,
    /// What marks an administrator's or operator's doing, which stands out.
    badge: Option<Badge>,
}

impl Doer {
    /// `name`, who holds no rights over other accounts.
    fn plain(name: impl Into<Phrase>) -> Self {
        Self {
            name: name.into(),
            badge: None,
        }
    }
}

impl EventRow<'_> {
    /// The event's kind, or `unknown`.
    fn kind(&self) -> &str {
        self.event.kind().unwrap_or("unknown")
    }

    /// The event, if this release knows its kind and payload version: one it does
    /// not carries its `version`.
    fn known(&self) -> Option<DomainEvent> {
        match self.event.event.get("version") {
            Some(_) => None,
            None => serde_json::from_value(self.event.event.clone()).ok(),
        }
    }

    /// What happened, in one line: what its page is titled.
    #[must_use]
    pub fn title(&self) -> String {
        self.describe().summary.to_string()
    }

    /// Who caused it.
    fn doer(&self) -> Doer {
        match self.event.actor() {
            Ok(Actor::User { .. }) => {
                Doer::plain(Self::named(self.event.user.as_ref(), "the account"))
            }
            Ok(Actor::Admin { .. }) => Doer {
                name: Self::named(self.event.administrator.as_ref(), "an administrator").into(),
                badge: Some(Badge::new("admin", "Admin")),
            },
            Ok(Actor::Cli { os_user, host }) => Doer {
                name: Phrase(vec![
                    Part::Name(os_user),
                    Part::Words("@".to_owned()),
                    Part::Name(host),
                ]),
                badge: Some(Badge::new("admin", "Operator")),
            },
            Ok(Actor::Client { .. }) => Doer::plain(self.app("the app ", "")),
            Ok(Actor::System { job }) => Doer::plain(format!("the {} job", Self::job(job))),
            Ok(Actor::Catalog) => Doer::plain("the SourceOrigin project catalog"),
            Ok(Actor::Anonymous) => Doer::plain("someone not signed in"),
            Err(_) => Doer::plain("nobody recorded"),
        }
    }

    /// `account` by its handle, or `otherwise` without one.
    fn named(account: Option<&AccountRef>, otherwise: &str) -> String {
        account.map_or_else(|| otherwise.to_owned(), ToString::to_string)
    }

    /// The app the event concerns, or that caused it, between the words `before` and
    /// `after`: by its name in quotes, or its ID once deleted.
    fn app(&self, before: &str, after: &str) -> Phrase {
        match &self.event.client {
            Some(ClientRef {
                name: Some(name), ..
            }) => Phrase(vec![
                Part::Words(format!("{before}“")),
                Part::Name(name.clone()),
                Part::Words(format!("”{after}")),
            ]),
            Some(deleted) => format!("{before}{}{after}", deleted.id).into(),
            None => format!("{before}an app{after}").into(),
        }
    }

    /// A job's name, as its event stores it, in words.
    fn job(job: JobName) -> String {
        serde_json::to_value(job)
            .ok()
            .and_then(|name| name.as_str().map(|name| name.replace('_', " ")))
            .unwrap_or_else(|| format!("{job:?}").to_lowercase())
    }

    /// Its stored JSON, pretty-printed.
    fn raw(&self) -> String {
        serde_json::to_string_pretty(&self.event.event).unwrap_or_default()
    }

    /// What happened, in words, and the facts recorded with it, one of them
    /// marked for a feed where it tells the event from others like it. An event
    /// this release does not know is named by its kind, and worrying. Every kind is
    /// named, so a new one cannot be added without words for the dashboard and
    /// whether it is something to look at.
    #[deny(clippy::wildcard_enum_match_arm)]
    fn describe(&self) -> Description {
        let Some(event) = self.known() else {
            return Description::worrying(self.kind().replace('_', " "));
        };
        let method = |method: AuthenticationMethod| match method {
            AuthenticationMethod::Passkey => "a passkey",
            AuthenticationMethod::Federation => "a social provider",
        };
        match event {
            DomainEvent::Account(AccountEvent::Created {
                method: how,
                invited,
            }) => Description::routine(format!("Account created with {}", method(how)))
                .with("Invited", if invited { "yes" } else { "no" }),
            DomainEvent::Session(SessionEvent::SignedIn {
                session_id,
                method: how,
                inline,
                new_device,
            }) => {
                let summary = match &inline {
                    Some(inline) => {
                        let origin = Self::origin(&inline.origin);
                        self.app(&format!("Signed in with a passkey on {origin}, for "), "")
                    }
                    None if new_device => {
                        format!("Signed in with {} on a new device", method(how)).into()
                    }
                    None => format!("Signed in with {}", method(how)).into(),
                };
                Description::new(new_device, summary)
                    .with("Session", session_id)
                    .with("New device", if new_device { "yes" } else { "no" })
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
                Description::worrying(format!("Sign-in with {} failed: {why}", method(how)))
            }
            DomainEvent::Session(SessionEvent::Revoked { session_id, reason }) => {
                Description::routine(self.revocation(&reason)).with("Session", session_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Confirmed { session_id }) => {
                Description::routine("Passkey confirmed, for a protected change")
                    .with("Session", session_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Added { passkey_id }) => {
                Description::routine("Passkey added").with("Passkey", passkey_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Renamed { passkey_id }) => {
                Description::routine("Passkey renamed").with("Passkey", passkey_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Removed { passkey_id }) => {
                Description::routine("Passkey removed").with("Passkey", passkey_id)
            }
            DomainEvent::Identity(IdentityEvent::Linked { provider, subject }) => {
                Description::routine(format!("{} sign-in linked", provider.name()))
                    .personal("Subject", &subject)
            }
            DomainEvent::Identity(IdentityEvent::Unlinked { provider }) => {
                Description::routine(format!("{} sign-in unlinked", provider.name()))
            }
            DomainEvent::Email(EmailEvent::Added {
                email_id,
                address,
                provider,
            }) => Description::routine("Email address added")
                .personal("Address", &address)
                .at_a_glance()
                .with("Email", email_id)
                .maybe("From", provider.map(Provider::name)),
            DomainEvent::Email(EmailEvent::Verified { email_id }) => {
                Description::routine("Email address confirmed").with("Email", email_id)
            }
            DomainEvent::Email(EmailEvent::PrimaryChanged {
                email_id,
                previous_email_id,
            }) => Description::routine("Primary email address changed")
                .with("Now", email_id)
                .maybe("Before", previous_email_id),
            DomainEvent::Email(EmailEvent::Removed { email_id }) => {
                Description::routine("Email address removed").with("Email", email_id)
            }
            DomainEvent::Grant(GrantEvent::ConsentGranted { scopes, .. }) => {
                Description::routine(self.app("Access approved for ", ""))
                    .with("Scopes", scopes.join(" "))
                    .at_a_glance()
            }
            DomainEvent::Grant(GrantEvent::DeviceAuthorized { session_id, .. }) => {
                Description::routine(self.app("Device signed in to ", " with a code"))
                    .with("Session", session_id)
            }
            DomainEvent::Grant(GrantEvent::ConsentRevoked { .. }) => {
                Description::routine(self.app("Access withdrawn from ", ""))
            }
            DomainEvent::Grant(GrantEvent::Exchanged {
                source,
                source_name,
                target,
                target_name,
                actor,
                scopes,
                ..
            }) => {
                let chain = std::iter::successors(Some(&actor), |a| a.act.as_deref())
                    .map(|a| a.sub.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let (from, to) = (
                    source_name.as_ref().unwrap_or(&source),
                    target_name.as_ref().unwrap_or(&target),
                );
                let summary = Phrase(vec![
                    Part::Name(from.clone()),
                    Part::Words(" used ".to_owned()),
                    Part::Name(to.clone()),
                    Part::Words(" for a user".to_owned()),
                ]);
                Description::routine(summary)
                    .with("From", source)
                    .with("To", target)
                    .with("Actors", chain)
                    .with("Scopes", scopes.join(" "))
            }
            DomainEvent::Grant(GrantEvent::Issued {
                family_id, scopes, ..
            }) => Description::routine(self.app("Tokens issued to ", ""))
                .with("Scopes", scopes.join(" "))
                .at_a_glance()
                .maybe("Refresh family", family_id),
            DomainEvent::Grant(GrantEvent::Revoked {
                family_id, reason, ..
            }) => {
                let (worrying, why) = match reason {
                    GrantRevocation::ClientRevoked => (false, "the app revoked it"),
                    GrantRevocation::RefreshReplay => (true, "a refresh token was used twice"),
                    GrantRevocation::PolicyRejected => {
                        (false, "the app's policy no longer allows it")
                    }
                    GrantRevocation::CodeReplay => (true, "its authorization code was used twice"),
                };
                Description::new(
                    worrying,
                    self.app("Refresh grant of ", &format!(" revoked: {why}")),
                )
                .with("Refresh family", family_id)
            }
            DomainEvent::Grant(GrantEvent::CodeReplayed { .. }) => {
                Description::worrying(self.app("", " redeemed an authorization code twice"))
            }
            DomainEvent::Grant(GrantEvent::CodeRedemptionFailed { reason, .. }) => {
                let why = match reason {
                    CodeRedemptionFailure::WrongClient => "it was issued to another app",
                    CodeRedemptionFailure::RedirectMismatch => "the redirect URI differed",
                    CodeRedemptionFailure::InvalidVerifier => "the PKCE verifier was wrong",
                };
                Description::worrying(self.app(
                    "",
                    &format!(" failed to redeem an authorization code: {why}"),
                ))
            }
            DomainEvent::RegistrationToken(RegistrationTokenEvent::Created { token_id }) => {
                Description::routine("Registration token created").with("Token", token_id)
            }
            DomainEvent::RegistrationToken(RegistrationTokenEvent::Revoked { token_id }) => {
                Description::routine("Registration token revoked").with("Token", token_id)
            }
            DomainEvent::Invitation(InvitationEvent::Created {
                invitation_id,
                expires_at,
            }) => {
                let created = Description::routine("Invitation created");
                match invitation_id {
                    Some(id) => created.with("Invitation", id),
                    None => created,
                }
                .at("Valid until", expires_at)
            }
            DomainEvent::Invitation(InvitationEvent::Mailed {
                invitation_id,
                recipient,
            }) => Description::routine("Invitation mailed")
                .with("Invitation", invitation_id)
                .personal("To", &recipient)
                .at_a_glance(),
            DomainEvent::Invitation(InvitationEvent::Redeemed { invitation_id }) => {
                Description::routine("Invitation redeemed").with("Invitation", invitation_id)
            }
            DomainEvent::Invitation(InvitationEvent::Revoked { invitation_id }) => {
                Description::routine("Invitation revoked").with("Invitation", invitation_id)
            }
            DomainEvent::Account(AccountEvent::Disabled { reason })
                if self.event.reason.is_none() =>
            {
                Description::worrying("Account disabled").personal("Reason", &reason)
            }
            DomainEvent::Account(AccountEvent::Disabled { .. }) => {
                Description::worrying("Account disabled")
            }
            DomainEvent::Account(AccountEvent::Enabled {}) => {
                Description::routine("Account enabled again")
            }
            DomainEvent::Account(AccountEvent::Viewed {}) => {
                Description::routine("Account details viewed")
            }
            DomainEvent::Administrator(AdministratorEvent::Granted {}) => {
                Description::routine("Administrator rights granted")
            }
            DomainEvent::Administrator(AdministratorEvent::Revoked {}) => {
                Description::routine("Administrator rights revoked")
            }
            DomainEvent::Session(SessionEvent::DashboardSignedIn { session_id }) => {
                Description::routine("Signed in to the admin dashboard").with("Session", session_id)
            }
            DomainEvent::Session(SessionEvent::DashboardSignedOut { session_id }) => {
                Description::routine("Signed out of the admin dashboard")
                    .with("Session", session_id)
            }
            DomainEvent::Profile(ProfileEvent::HandleChanged { old, new }) => {
                Description::routine("Handle changed")
                    .personal("From", &old)
                    .personal("To", &new)
                    .at_a_glance()
            }
            DomainEvent::Profile(ProfileEvent::DisplayNameChanged { old, new }) => {
                Description::routine("Display name changed")
                    .personal("From", &old)
                    .personal("To", &new)
                    .at_a_glance()
            }
            DomainEvent::Profile(ProfileEvent::PictureChanged { picture_id }) => {
                Description::routine("Profile picture changed").with("Picture", picture_id)
            }
            DomainEvent::Profile(ProfileEvent::PictureRemoved {}) => {
                Description::routine("Profile picture removed")
            }
            DomainEvent::Handle(HandleEvent::ProjectNameConfirmed { project_id, name }) => {
                Description::routine("Project name confirmed")
                    .with("Project", project_id)
                    .personal("Name", &name)
            }
            DomainEvent::Handle(HandleEvent::Released { handle }) => {
                Description::routine("Handle released for anyone to claim")
                    .personal("Handle", &handle)
                    .at_a_glance()
            }
            DomainEvent::Handle(HandleEvent::Reserved { handle }) => {
                Description::routine(format!("Handle @{handle} reserved"))
            }
            DomainEvent::Handle(HandleEvent::Unreserved { handle }) => {
                Description::routine(format!("Handle @{handle} no longer reserved"))
            }
            DomainEvent::Client(ClientEvent::Registered { kind, .. }) => {
                Description::routine(self.app("Client ", " registered"))
                    .with("Client kind", kind)
                    .at_a_glance()
            }
            DomainEvent::Client(ClientEvent::Updated { changed, .. }) => {
                let changed: Vec<_> = changed.iter().map(ToString::to_string).collect();
                Description::routine(self.app("Client ", " updated"))
                    .with(
                        "Changed",
                        if changed.is_empty() {
                            "not recorded".to_owned()
                        } else {
                            changed.join(", ")
                        },
                    )
                    .at_a_glance()
            }
            DomainEvent::Client(ClientEvent::Enabled { .. }) => {
                Description::routine(self.app("Client ", " enabled"))
            }
            DomainEvent::Client(ClientEvent::Disabled { .. }) => {
                Description::routine(self.app("Client ", " disabled"))
            }
            DomainEvent::Client(ClientEvent::Suspended { .. }) => {
                Description::worrying(self.app("Client ", " suspended by an operator"))
            }
            DomainEvent::Client(ClientEvent::SuspensionLifted { .. }) => {
                Description::routine(self.app("Client ", "'s suspension lifted"))
            }
            DomainEvent::Client(ClientEvent::Deleted { .. }) => {
                Description::routine(self.app("Client ", " deleted"))
            }
            DomainEvent::Client(ClientEvent::SecretRotated {
                previous_expire_at, ..
            }) => Description::routine(self.app("Client ", " got a new secret"))
                .at("Earlier secrets work until", previous_expire_at),
            DomainEvent::Client(ClientEvent::RegistrationAccessRevoked { .. }) => {
                Description::routine(self.app("Client ", "'s registration access token revoked"))
            }
            DomainEvent::Resource(ResourceEvent::Registered { .. }) => {
                Description::routine("Resource registered")
            }
            DomainEvent::Resource(ResourceEvent::Binding { .. }) => {
                Description::routine("API client changed")
            }
            DomainEvent::Resource(ResourceEvent::Sensitivity {
                scope, sensitive, ..
            }) => Description::routine("Scope sensitivity changed")
                .with("Scope", scope)
                .with("Sensitive", sensitive),
            DomainEvent::Resource(ResourceEvent::Delegation {
                mapping, revoked, ..
            }) => Description::routine(if revoked {
                "Delegation revoked"
            } else {
                "Delegation added"
            })
            .with("Source", &mapping.source)
            .with("From", &mapping.from_scope)
            .with("To", &mapping.to_scope),
            DomainEvent::Resource(ResourceEvent::DelegationAnswered {
                offer, accepted, ..
            }) => Description::routine(if accepted {
                "Delegation accepted"
            } else {
                "Delegation declined"
            })
            .with("Target", &offer.target)
            .with("From", &offer.from_scope)
            .with("To", &offer.to_scope),
            DomainEvent::Resource(ResourceEvent::Updated { change, .. }) => {
                let unrecorded = change.is_none().then_some("not recorded");
                let summary = match change {
                    None => "Resource changed".to_owned(),
                    Some(ResourceChange::Renamed) => "Resource renamed".to_owned(),
                    Some(ResourceChange::ScopeAdded { scope }) => {
                        format!("Scope {scope} added to a resource")
                    }
                    Some(ResourceChange::ScopeDescribed { scope }) => {
                        format!("Description of a resource's scope {scope} changed")
                    }
                    Some(ResourceChange::ScopeRemoved { scope }) => {
                        format!("Scope {scope} removed from a resource")
                    }
                };
                Description::routine(summary).maybe("Changed", unrecorded)
            }
            DomainEvent::Resource(ResourceEvent::Deleted { .. }) => {
                Description::routine("Resource deleted")
            }
            DomainEvent::Resource(ResourceEvent::AccessGranted { scopes, .. }) => {
                Description::routine(self.app("Client ", " given access to a resource"))
                    .with("Scopes", scopes.join(" "))
            }
            DomainEvent::Resource(ResourceEvent::AccessRevoked { .. }) => {
                Description::routine(self.app("Client ", " lost access to a resource"))
            }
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
                Description::worrying(summary)
                    .with("Recovery", recovery_id)
                    .at("Link valid until", expires_at)
            }
            DomainEvent::Recovery(RecoveryEvent::Completed {
                recovery_id,
                passkey_id,
            }) => Description::worrying("Recovery link used: a passkey was enrolled")
                .with("Recovery", recovery_id)
                .with("Passkey", passkey_id),
            DomainEvent::Recovery(RecoveryEvent::Undone { recovery_id }) => {
                Description::worrying("Account recovery undone").with("Recovery", recovery_id)
            }
            DomainEvent::Delivery(DeliveryEvent::Retried { delivery_id }) => {
                Description::routine("Delivery made due again").with("Delivery", delivery_id)
            }
            DomainEvent::Delivery(DeliveryEvent::Cancelled { delivery_id }) => {
                Description::routine("Delivery cancelled").with("Delivery", delivery_id)
            }
            DomainEvent::RelatedOrigin(RelatedOriginEvent::Approved { origin, .. }) => {
                let before = format!("Origin {} approved for ", Self::origin(&origin));
                Description::routine(self.app(&before, "'s passkey sign-in"))
            }
            DomainEvent::RelatedOrigin(RelatedOriginEvent::Removed { origin, .. }) => {
                let before = format!("Origin {} removed from ", Self::origin(&origin));
                Description::routine(self.app(&before, ""))
            }
            DomainEvent::Account(AccountEvent::CompromiseReported { event_id }) => {
                Description::worrying("The owner reported an event as not theirs")
                    .with("Reported event", event_id)
            }
            DomainEvent::SigningKey(SigningKeyEvent::Changed { key_id, change }) => {
                Description::routine(format!("Signing key {change}")).with("Key", key_id)
            }
            DomainEvent::Account(AccountEvent::Exported {}) => {
                Description::routine("Account data downloaded")
            }
            DomainEvent::Session(SessionEvent::SignedOutEverywhere { notification_id }) => {
                Description::worrying("Signed out everywhere with a security email's link")
                    .with("Notification", notification_id)
            }
            DomainEvent::Account(AccountEvent::DeletionScheduled { purge_after }) => {
                Description::worrying("Account deletion scheduled").at("Purged after", purge_after)
            }
            DomainEvent::Account(AccountEvent::Restored {}) => {
                Description::routine("Account restored")
            }
            DomainEvent::Account(AccountEvent::Purged {}) => {
                Description::worrying("Account purged")
            }
            DomainEvent::Audit(AuditEvent::HistoryPruned { through, deleted }) => {
                Description::routine(format!(
                    "Audit history pruned through position {through}: {deleted} events deleted"
                ))
            }
            DomainEvent::Audit(AuditEvent::ChainVerified(verification)) => Description::new(
                verification.broken.is_some(),
                match &verification.broken {
                    None => "Audit chain verified: intact".to_owned(),
                    Some(broken) => format!(
                        "Audit chain verified: broken at position {}: {}",
                        broken.position, broken.problem
                    ),
                },
            )
            .with("Events checked", verification.events_checked),
            DomainEvent::Messaging(MessagingEvent::AnnouncementSent {
                announcement_id,
                recipients,
                essential,
            }) => Description::routine(if essential {
                format!("Essential announcement sent to {recipients} accounts")
            } else {
                format!("Announcement sent to {recipients} accounts")
            })
            .with("Announcement", announcement_id),
            DomainEvent::Messaging(MessagingEvent::MessageSent {}) => {
                Description::routine("Message sent to the account")
            }
            DomainEvent::NotificationPreference(NotificationPreferenceEvent::Changed(
                preference,
            )) => Description::routine(preference.change()),
            DomainEvent::Account(AccountEvent::UsageStatisticsChanged { included }) => {
                Description::routine(crate::settings::statistics_change(included))
            }
            DomainEvent::Alert(AlertEvent::Raised { alert_id, alert }) => {
                Self::alert(true, "Alert raised", alert_id, &alert)
            }
            DomainEvent::Alert(AlertEvent::Updated {
                alert_id,
                alert,
                status,
            }) => Self::alert(false, "Alert updated", alert_id, &alert)
                .with("Status", status)
                .at_a_glance(),
            DomainEvent::Alert(AlertEvent::Cleared { alert_id, alert }) => {
                Self::alert(false, "Alert cleared", alert_id, &alert)
            }
        }
    }

    /// What happened to the alert `id`, which says `alert`, something to look at if
    /// `worrying`, with where it found the chain broken, for a broken chain.
    fn alert(worrying: bool, what: &str, id: AlertId, alert: &Alert) -> Description {
        let description =
            Description::new(worrying, format!("{what}: {}", alert.subject())).with("Alert", id);
        match alert {
            Alert::AuditChainBroken(broken) | Alert::CheckpointRefused(broken) => description
                .with("Position", broken.position)
                .with("Problem", broken.problem),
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

    /// That a session was ended, and why.
    fn revocation(&self, reason: &RevocationReason) -> Phrase {
        let why = match reason {
            RevocationReason::Logout => "the user signed out",
            RevocationReason::AccountSwitched => "the browser signed in to another account",
            RevocationReason::RelyingPartyLogout { .. } => {
                return self.app("Session ended: ", " ended the session");
            }
            RevocationReason::CredentialRemoved => "a passkey was removed",
            RevocationReason::IdentityUnlinked => "a social sign-in was unlinked",
            RevocationReason::Admin => "an administrator revoked it",
            RevocationReason::Operator => "an operator revoked it",
            RevocationReason::AccountDisabled => "the account was disabled",
            RevocationReason::AccountDeletion => "the account is being deleted",
            RevocationReason::Expired => "it expired",
            RevocationReason::CompromiseReported => {
                "the owner reported activity that was not theirs"
            }
            RevocationReason::UserRevoked => "the owner signed it out from another device",
            RevocationReason::SignOutLink => "the owner signed out everywhere from an email's link",
        };
        format!("Session ended: {why}").into()
    }
}

/// An account ID, as the events' filter takes it: a UUID, in either case.
const UUID_PATTERN: &str =
    "[0-9a-fA-F]{8}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{4}-[0-9a-fA-F]{12}";

/// What the switch showing administrators' views of accounts says of them.
const VIEWS_TIP: &str =
    "An administrator opening an account’s page is recorded too. Views are left out until shown.";

/// Domain events, newest first: how many match, beside the title; the filter
/// form posting `user` and `kind` back to `action` by `GET`, keeping whether
/// administrators' `views` of accounts are shown; a switch that is a link to the
/// same list with the views shown or hidden the other way, `toggle_views`,
/// offered only when no kind is chosen (a kind decides the views by itself); the
/// events, each opening its own page; and the `pages` through them.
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
    kind: Option<EventKind>,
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
    let pattern = EventKind::all()
        .map(EventKind::as_str)
        .collect::<Vec<_>>()
        .join("|");
    Ok(view! {
        page_head(
            title: "Events",
            mark: view! {
                " " <span class="count" id="event-count">(pages.paging.total)</span>
            },
        )
        <form method="get" action=(action) class="row search">
            <input
                type="search"
                name="user"
                value=(user)
                placeholder="Filter by account ID"
                aria-label="Account ID"
                autocomplete="off"
                pattern=(UUID_PATTERN)
                title="A full account ID"
                data-live="event-count event-toggle event-results"
            >
            <input
                type="search"
                name="kind"
                value=(kind.map(EventKind::as_str))
                placeholder="Filter by kind, e.g. session_revoked"
                aria-label="Event kind"
                autocomplete="off"
                list="event-kinds"
                pattern=(pattern)
                title="An event kind, e.g. session_revoked"
                data-live="event-count event-toggle event-results"
            >
            <datalist id="event-kinds">
                for kind in EventKind::all() {
                    <option value=(kind.as_str())></option>
                }
            </datalist>
            if views {
                <input type="hidden" name="views" value="on">
            }
            <button class="secondary">"Filter"</button>
            <span class="row nowrap" id="event-toggle">
                if kind.is_none() {
                    <span class="muted" aria-hidden="true">"Show views"</span>
                    <a
                        class="tip-end"
                        role="switch"
                        aria-checked=(if views { "true" } else { "false" })
                        aria-label="Show views"
                        data-tip=(VIEWS_TIP)
                        href=(toggle_views)
                    ></a>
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

/// A feed of events, one line each: when, a dot coloured by whether it is
/// something to look at, what happened, the one fact that tells it from others
/// like it, if it has one, and who caused it, an administrator or operator marked
/// and an account linked. The whole row opens the event's page.
#[component]
pub async fn event_rows<'a>(
    /// The events.
    rows: &'a [EventRow<'a>],
) -> Result<impl View> {
    Ok(view! {
        if rows.is_empty() {
            <p class="empty">"No event."</p>
        } else {
            <ul class="events compact">
                for row in rows {
                    let described = row.describe();
                    <li>
                        time(at: row.event.occurred_at, precision: Precision::Recent)
                        state(row: row, worrying: described.worrying)
                        <div class="text">
                            <a href=(row.page.as_str())>phrase(of: &described.summary)</a>
                            match (described.glance(), &row.event.api) {
                                (Some(value), _) => {
                                    " " <span class="fact">fact(value: value)</span>
                                },
                                (None, Some(api)) => {
                                    " " <span class="fact"><bdi>(api.name_or_id())</bdi></span>
                                },
                                (None, None) => {},
                            }
                        </div>
                        <span class="by">doer(row: row)</span>
                    </li>
                }
            </ul>
        }
    })
}

/// The dot saying whether `row`'s event is something to look at: one described as
/// `worrying`, or anything an administrator or operator did.
#[component]
async fn state<'a>(
    /// The event.
    row: &'a EventRow<'a>,
    /// Whether its description is worrying, whoever caused it.
    worrying: bool,
) -> Result<impl View> {
    let worrying = worrying || row.doer().badge.is_some();
    Ok(view! {
        <span
            class=(class!("dot", "warning" if worrying, "ok" if !worrying))
            title=(if worrying { "Worth a look" } else { "Routine" })
        ></span>
    })
}

/// Who caused `row`'s event: marked when an administrator or operator did, and
/// linking their account when an account did.
#[component]
async fn doer<'a>(
    /// The event.
    row: &'a EventRow<'a>,
) -> Result<impl View> {
    let doer = row.doer();
    Ok(view! {
        if let Some(shown) = doer.badge {
            badge(shown: shown) " "
        }
        match &row.actor {
            Some(href) => <a href=(href.as_str())>phrase(of: &doer.name)</a>,
            None => phrase(of: &doer.name),
        }
    })
}

/// A phrase on a line of text, each name in it isolated.
#[component]
async fn phrase<'a>(
    /// The words and names.
    of: &'a Phrase,
) -> Result<impl View> {
    Ok(view! {
        for part in &of.0 {
            match part {
                Part::Words(words) => (words.as_str()),
                Part::Name(name) => <bdi>(name.as_str())</bdi>,
            }
        }
    })
}

/// A fact's `value`: text as it is, a moment to the minute.
#[component]
async fn fact<'a>(
    /// What the fact reads.
    value: &'a Value,
) -> Result<impl View> {
    Ok(view! {
        match value {
            Value::Text(text) => (text.as_str()),
            Value::Moment(at) => moment(at: *at),
        }
    })
}

/// One event's page: an arrow back to the `feed`, what happened, coloured as
/// its row is, and when; then everything recorded about it, each fact named: who
/// caused it and the account, app and API it concerns, each linked, the reason as
/// its administrator or operator wrote it, the facts of its kind, the device and
/// IP address of its request, or that retention or a purge erased them with the
/// reason, its kind and ID, and its trace, linking its page; and its payload as
/// Origin Auth stores it.
#[component]
pub async fn event_page<'a>(
    /// The event.
    row: &'a EventRow<'a>,
    /// The feed of events, which the arrow goes back to.
    feed: &'a str,
) -> Result<impl View> {
    let described = row.describe();
    let trace = row.event.trace_id.map(|trace| trace.to_string());
    Ok(view! {
        <article class="card" aria-labelledby="event-heading">
            <header>
                <div class="row nowrap grow">
                    icon_link(href: feed, kind: Icon::ArrowLeft, name: "Back to events", class: "tip-start")
                    state(row: row, worrying: described.worrying)
                    <h2 id="event-heading"><span>phrase(of: &described.summary)</span></h2>
                </div>
                moment(at: row.event.occurred_at)
            </header>
            <div class="body">
                <dl class="facts baseline">
                    <dt>"By"</dt>
                    <dd>doer(row: row)</dd>
                    if let Some(account) = &row.event.subject {
                        <dt>"Account"</dt>
                        <dd>name_or_id_link(to: account, href: row.account.clone())</dd>
                    }
                    if let Some(client) = &row.event.client {
                        <dt>"Client"</dt>
                        <dd>
                            name_or_id_link(to: client, href: row.client.clone())
                            if let Some(id) = client.id_beside_name().filter(|_| client.name.is_some()) { " " <code>(id.as_str())</code> }
                        </dd>
                    }
                    if let Some(api) = &row.event.api {
                        <dt>"Resource"</dt>
                        <dd>name_or_id_link(to: api, href: row.api.clone())</dd>
                    }
                    if let Some(reason) = &row.event.reason {
                        <dt>"Reason"</dt>
                        <dd>(reason.as_str())</dd>
                    }
                    for (name, value) in &described.facts {
                        <dt>(*name)</dt>
                        match value {
                            Value::Text(text) => <dd class="mono">(text.as_str())</dd>,
                            Value::Moment(at) => <dd>moment(at: *at)</dd>,
                        }
                    }
                    if row.event.erased {
                        <dt>"Device and IP address"</dt>
                        <dd class="muted">"Erased"</dd>
                    }
                    if let Some(device) = row.event.device {
                        <dt>"Device"</dt>
                        <dd>(device_name(device))</dd>
                    }
                    if let Some(ip) = row.event.ip {
                        <dt>"IP address"</dt>
                        <dd class="mono">(ip.to_string())</dd>
                    }
                    <dt>"Kind"</dt>
                    <dd><code>(row.kind())</code></dd>
                    <dt>"Event ID"</dt>
                    <dd><code>(row.event.id.to_string())</code></dd>
                    if let (Some(page), Some(trace)) = (&row.trace, &trace) {
                        <dt>"Trace"</dt>
                        <dd><a class="mono" href=(page.as_str())>(trace.as_str())</a></dd>
                    }
                </dl>
            </div>
        </article>
        <section class="card" aria-labelledby="event-payload">
            <header>
                <h2 id="event-payload">
                    "Stored event"
                </h2>
                info(text: "As Origin Auth stores it. A personal value reads {\"$personal\": …}, or \"$erased\" once deleted.")
            </header>
            <div class="body">
                <pre tabindex="0"><code>(row.raw())</code></pre>
            </div>
        </section>
    })
}

#[cfg(test)]
mod tests;
