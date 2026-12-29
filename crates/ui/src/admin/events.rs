//! Domain events, as the dashboard shows them: a feed of one line each, and a
//! page per event with everything recorded about it.

use super::{Badge, badge, moment};
use crate::{
    form::{Precision, icon_link, time},
    icons::Icon,
    layout::{Pager, info, page_head, pager},
    settings::device_name,
};
use chrono::{DateTime, Utc};
use sourceorigin_common::{
    AlertId, AuthenticationMethod, Personal, Provider,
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
use std::fmt::Display;
use topcoat::{
    Result,
    view::{View, class, component, view},
};

/// An event, its own page, and the pages of the account it concerns, if any, and
/// of the account that caused it, when a user or administrator did.
#[derive(Clone, Debug)]
pub struct EventRow<'a> {
    /// The event.
    pub event: &'a Event,
    /// The event's own page, which its row in a feed opens.
    pub page: String,
    /// The page of the account it concerns.
    pub account: Option<String>,
    /// The page of the account that caused it.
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

/// An event in words: what happened, and the facts recorded with it.
struct Description {
    /// What happened, in one line.
    summary: String,
    /// The facts, each named.
    facts: Vec<(&'static str, Value)>,
    /// Which of the facts tells the event from others like it, if one does: the
    /// only one a feed shows.
    glance: Option<usize>,
}

impl Description {
    /// `summary` alone.
    fn new(summary: impl Into<String>) -> Self {
        Self {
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
    name: String,
    /// What marks an administrator's or operator's doing, which stands out.
    badge: Option<Badge>,
}

impl Doer {
    /// `name`, who holds no rights over other accounts.
    fn plain(name: impl Into<String>) -> Self {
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

    /// The event, if this release knows its kind and payload.
    fn known(&self) -> Option<DomainEvent> {
        serde_json::from_value(self.event.event.clone()).ok()
    }

    /// What happened, in one line: what its page is titled.
    #[must_use]
    pub fn title(&self) -> String {
        self.describe().summary
    }

    /// Who caused it.
    fn doer(&self) -> Doer {
        match self.event.actor() {
            Ok(Actor::User { .. }) => Doer::plain("the account"),
            Ok(Actor::Admin { .. }) => Doer {
                name: self.event.administrator.as_ref().map_or_else(
                    || "an administrator".to_owned(),
                    |handle| format!("@{handle}"),
                ),
                badge: Some(Badge::new("admin", "Admin")),
            },
            Ok(Actor::Cli { os_user, host }) => Doer {
                name: format!("{os_user}@{host}"),
                badge: Some(Badge::new("admin", "Operator")),
            },
            Ok(Actor::Client { client_id }) => Doer::plain(format!("the app {client_id}")),
            Ok(Actor::System { job }) => Doer::plain(format!("the {} job", Self::job(job))),
            Ok(Actor::Catalog) => Doer::plain("the SourceOrigin project catalog"),
            Ok(Actor::Anonymous) => Doer::plain("someone not signed in"),
            Err(_) => Doer::plain("nobody recorded"),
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

    /// Whether it is something to look at: what an administrator or operator did,
    /// a kind this release does not know, a failure, a replay, a report, a sign-in
    /// on a new device, a disabled account, a suspended client, a recovery, a
    /// deletion, or an alert. Every kind is named, so a new one cannot be added
    /// without deciding.
    #[deny(clippy::wildcard_enum_match_arm)]
    fn worrying(&self) -> bool {
        self.doer().badge.is_some()
            || self.known().is_none_or(|event| match event {
                DomainEvent::Session(SessionEvent::SignedIn { new_device, .. }) => new_device,
                DomainEvent::Audit(AuditEvent::ChainVerified(verification)) => {
                    verification.broken.is_some()
                }
                DomainEvent::Account(
                    AccountEvent::Disabled { .. }
                    | AccountEvent::CompromiseReported { .. }
                    | AccountEvent::DeletionScheduled { .. }
                    | AccountEvent::Purged {},
                )
                | DomainEvent::Session(SessionEvent::SignInFailed { .. })
                | DomainEvent::Grant(
                    GrantEvent::Revoked {
                        reason: GrantRevocation::RefreshReplay | GrantRevocation::CodeReplay,
                        ..
                    }
                    | GrantEvent::CodeReplayed { .. }
                    | GrantEvent::CodeRedemptionFailed { .. },
                )
                | DomainEvent::Client(ClientEvent::Suspended { .. })
                | DomainEvent::Recovery(
                    RecoveryEvent::Started { .. } | RecoveryEvent::Completed { .. },
                )
                | DomainEvent::Alert(AlertEvent::Raised { .. }) => true,
                DomainEvent::Account(
                    AccountEvent::Created { .. }
                    | AccountEvent::Enabled {}
                    | AccountEvent::Viewed {}
                    | AccountEvent::Exported {}
                    | AccountEvent::UsageStatisticsChanged { .. }
                    | AccountEvent::Restored {},
                )
                | DomainEvent::Session(
                    SessionEvent::Revoked { .. }
                    | SessionEvent::DashboardSignedIn { .. }
                    | SessionEvent::DashboardSignedOut { .. }
                    | SessionEvent::SignedOutEverywhere { .. },
                )
                | DomainEvent::Passkey(
                    PasskeyEvent::Confirmed { .. }
                    | PasskeyEvent::Added { .. }
                    | PasskeyEvent::Renamed { .. }
                    | PasskeyEvent::Removed { .. },
                )
                | DomainEvent::Identity(
                    IdentityEvent::Linked { .. } | IdentityEvent::Unlinked { .. },
                )
                | DomainEvent::Email(
                    EmailEvent::Added { .. }
                    | EmailEvent::Verified { .. }
                    | EmailEvent::PrimaryChanged { .. }
                    | EmailEvent::Removed { .. },
                )
                | DomainEvent::Grant(
                    GrantEvent::ConsentGranted { .. }
                    | GrantEvent::DeviceAuthorized { .. }
                    | GrantEvent::ConsentRevoked { .. }
                    | GrantEvent::Issued { .. }
                    | GrantEvent::Exchanged { .. }
                    | GrantEvent::Revoked {
                        reason: GrantRevocation::ClientRevoked | GrantRevocation::PolicyRejected,
                        ..
                    },
                )
                | DomainEvent::RegistrationToken(
                    RegistrationTokenEvent::Created { .. } | RegistrationTokenEvent::Revoked { .. },
                )
                | DomainEvent::Invitation(
                    InvitationEvent::Created { .. }
                    | InvitationEvent::Mailed { .. }
                    | InvitationEvent::Redeemed { .. }
                    | InvitationEvent::Revoked { .. },
                )
                | DomainEvent::Administrator(
                    AdministratorEvent::Granted {} | AdministratorEvent::Revoked {},
                )
                | DomainEvent::Profile(
                    ProfileEvent::HandleChanged { .. }
                    | ProfileEvent::DisplayNameChanged { .. }
                    | ProfileEvent::PictureChanged { .. }
                    | ProfileEvent::PictureRemoved {},
                )
                | DomainEvent::Handle(
                    HandleEvent::ProjectNameConfirmed { .. }
                    | HandleEvent::Released { .. }
                    | HandleEvent::Reserved { .. }
                    | HandleEvent::Unreserved { .. },
                )
                | DomainEvent::Client(
                    ClientEvent::Registered { .. }
                    | ClientEvent::Updated { .. }
                    | ClientEvent::Enabled { .. }
                    | ClientEvent::Disabled { .. }
                    | ClientEvent::SuspensionLifted { .. }
                    | ClientEvent::Deleted { .. }
                    | ClientEvent::SecretRotated { .. }
                    | ClientEvent::RegistrationAccessRevoked { .. },
                )
                | DomainEvent::Resource(
                    ResourceEvent::Registered { .. }
                    | ResourceEvent::Updated { .. }
                    | ResourceEvent::Binding { .. }
                    | ResourceEvent::Sensitivity { .. }
                    | ResourceEvent::Delegation { .. }
                    | ResourceEvent::DelegationAnswered { .. }
                    | ResourceEvent::Deleted { .. }
                    | ResourceEvent::AccessGranted { .. }
                    | ResourceEvent::AccessRevoked { .. },
                )
                | DomainEvent::Recovery(RecoveryEvent::Undone { .. })
                | DomainEvent::Delivery(
                    DeliveryEvent::Retried { .. } | DeliveryEvent::Cancelled { .. },
                )
                | DomainEvent::RelatedOrigin(
                    RelatedOriginEvent::Approved { .. } | RelatedOriginEvent::Removed { .. },
                )
                | DomainEvent::Audit(AuditEvent::HistoryPruned { .. })
                | DomainEvent::Messaging(
                    MessagingEvent::AnnouncementSent { .. } | MessagingEvent::MessageSent {},
                )
                | DomainEvent::Alert(AlertEvent::Updated { .. } | AlertEvent::Cleared { .. })
                | DomainEvent::NotificationPreference(NotificationPreferenceEvent::Changed(_))
                | DomainEvent::SigningKey(SigningKeyEvent::Changed { .. }) => false,
            })
    }

    /// What happened, in words, and the facts recorded with it, one of them
    /// marked for a feed where it tells the event from others like it. An event
    /// this release does not know is named by its kind. Every kind is named, so
    /// a new one cannot be added without words for the dashboard.
    #[deny(clippy::wildcard_enum_match_arm)]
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
                .with("Invited", if invited { "yes" } else { "no" }),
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
                    None if new_device => format!("Signed in with {} on a new device", method(how)),
                    None => format!("Signed in with {}", method(how)),
                };
                Description::new(summary)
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
                Description::new(format!("Sign-in with {} failed: {why}", method(how)))
            }
            DomainEvent::Session(SessionEvent::Revoked { session_id, reason }) => {
                Description::new(format!("Session ended: {}", Self::revocation(&reason)))
                    .with("Session", session_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Confirmed { session_id }) => {
                Description::new("Passkey confirmed, for a protected change")
                    .with("Session", session_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Added { passkey_id }) => {
                Description::new("Passkey added").with("Passkey", passkey_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Renamed { passkey_id }) => {
                Description::new("Passkey renamed").with("Passkey", passkey_id)
            }
            DomainEvent::Passkey(PasskeyEvent::Removed { passkey_id }) => {
                Description::new("Passkey removed").with("Passkey", passkey_id)
            }
            DomainEvent::Identity(IdentityEvent::Linked { provider, subject }) => {
                Description::new(format!("{} sign-in linked", provider.name()))
                    .personal("Subject", &subject)
            }
            DomainEvent::Identity(IdentityEvent::Unlinked { provider }) => {
                Description::new(format!("{} sign-in unlinked", provider.name()))
            }
            DomainEvent::Email(EmailEvent::Added {
                email_id,
                address,
                provider,
            }) => Description::new("Email address added")
                .personal("Address", &address)
                .at_a_glance()
                .with("Email", email_id)
                .maybe("From", provider.map(Provider::name)),
            DomainEvent::Email(EmailEvent::Verified { email_id }) => {
                Description::new("Email address confirmed").with("Email", email_id)
            }
            DomainEvent::Email(EmailEvent::PrimaryChanged {
                email_id,
                previous_email_id,
            }) => Description::new("Primary email address changed")
                .with("Now", email_id)
                .maybe("Before", previous_email_id),
            DomainEvent::Email(EmailEvent::Removed { email_id }) => {
                Description::new("Email address removed").with("Email", email_id)
            }
            DomainEvent::Grant(GrantEvent::ConsentGranted { client_id, scopes }) => {
                Description::new(format!("Access approved for {client_id}"))
                    .with("Scopes", scopes.join(" "))
                    .at_a_glance()
            }
            DomainEvent::Grant(GrantEvent::DeviceAuthorized {
                client_id,
                session_id,
            }) => Description::new(format!("Device signed in to {client_id} with a code"))
                .with("Session", session_id),
            DomainEvent::Grant(GrantEvent::ConsentRevoked { client_id }) => {
                Description::new(format!("Access withdrawn from {client_id}"))
            }
            DomainEvent::Grant(GrantEvent::Exchanged {
                client_id,
                source,
                source_name,
                target,
                target_name,
                actor,
                scopes,
            }) => {
                let chain = std::iter::successors(Some(&actor), |a| a.act.as_deref())
                    .map(|a| a.sub.as_str())
                    .collect::<Vec<_>>()
                    .join(", ");
                let (from, to) = (
                    source_name.as_ref().unwrap_or(&source),
                    target_name.as_ref().unwrap_or(&target),
                );
                Description::new(format!("{from} used {to} for a user"))
                    .with("Client", client_id)
                    .with("From", source)
                    .with("To", target)
                    .with("Actors", chain)
                    .with("Scopes", scopes.join(" "))
            }
            DomainEvent::Grant(GrantEvent::Issued {
                client_id,
                family_id,
                scopes,
            }) => Description::new(format!("Tokens issued to {client_id}"))
                .with("Scopes", scopes.join(" "))
                .at_a_glance()
                .maybe("Refresh family", family_id),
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
                    .with("Refresh family", family_id)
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
            DomainEvent::RegistrationToken(RegistrationTokenEvent::Created { token_id }) => {
                Description::new("Registration token created").with("Token", token_id)
            }
            DomainEvent::RegistrationToken(RegistrationTokenEvent::Revoked { token_id }) => {
                Description::new("Registration token revoked").with("Token", token_id)
            }
            DomainEvent::Invitation(InvitationEvent::Created {
                invitation_id,
                expires_at,
            }) => {
                let created = Description::new("Invitation created");
                match invitation_id {
                    Some(id) => created.with("Invitation", id),
                    None => created,
                }
                .at("Valid until", expires_at)
            }
            DomainEvent::Invitation(InvitationEvent::Mailed {
                invitation_id,
                recipient,
            }) => Description::new("Invitation mailed")
                .with("Invitation", invitation_id)
                .personal("To", &recipient)
                .at_a_glance(),
            DomainEvent::Invitation(InvitationEvent::Redeemed { invitation_id }) => {
                Description::new("Invitation redeemed").with("Invitation", invitation_id)
            }
            DomainEvent::Invitation(InvitationEvent::Revoked { invitation_id }) => {
                Description::new("Invitation revoked").with("Invitation", invitation_id)
            }
            DomainEvent::Account(AccountEvent::Disabled { reason })
                if self.event.reason.is_none() =>
            {
                Description::new("Account disabled").personal("Reason", &reason)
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
                Description::new("Signed in to the admin dashboard").with("Session", session_id)
            }
            DomainEvent::Session(SessionEvent::DashboardSignedOut { session_id }) => {
                Description::new("Signed out of the admin dashboard").with("Session", session_id)
            }
            DomainEvent::Profile(ProfileEvent::HandleChanged { old, new }) => {
                Description::new("Handle changed")
                    .personal("From", &old)
                    .personal("To", &new)
                    .at_a_glance()
            }
            DomainEvent::Profile(ProfileEvent::DisplayNameChanged { old, new }) => {
                Description::new("Display name changed")
                    .personal("From", &old)
                    .personal("To", &new)
                    .at_a_glance()
            }
            DomainEvent::Profile(ProfileEvent::PictureChanged { picture_id }) => {
                Description::new("Profile picture changed").with("Picture", picture_id)
            }
            DomainEvent::Profile(ProfileEvent::PictureRemoved {}) => {
                Description::new("Profile picture removed")
            }
            DomainEvent::Handle(HandleEvent::ProjectNameConfirmed { project_id, name }) => {
                Description::new("Project name confirmed")
                    .with("Project", project_id)
                    .personal("Name", &name)
            }
            DomainEvent::Handle(HandleEvent::Released { handle }) => {
                Description::new("Handle released for anyone to claim")
                    .personal("Handle", &handle)
                    .at_a_glance()
            }
            DomainEvent::Handle(HandleEvent::Reserved { handle }) => {
                Description::new(format!("Handle @{handle} reserved"))
            }
            DomainEvent::Handle(HandleEvent::Unreserved { handle }) => {
                Description::new(format!("Handle @{handle} no longer reserved"))
            }
            DomainEvent::Client(ClientEvent::Registered { client_id, kind }) => {
                Description::new(format!("Client {client_id} registered"))
                    .with("Client kind", kind)
                    .at_a_glance()
            }
            DomainEvent::Client(ClientEvent::Updated { client_id, changed }) => {
                let changed: Vec<_> = changed.iter().map(ToString::to_string).collect();
                Description::new(format!("Client {client_id} updated"))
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
            }) => Description::new(format!("Client {client_id} got a new secret"))
                .at("Earlier secrets work until", previous_expire_at),
            DomainEvent::Client(ClientEvent::RegistrationAccessRevoked { client_id }) => {
                Description::new(format!(
                    "Client {client_id}'s registration access token revoked"
                ))
            }
            DomainEvent::Resource(ResourceEvent::Registered { resource_id }) => {
                Description::new("Resource registered")
                    .with("Resource", resource_id)
                    .at_a_glance()
            }
            DomainEvent::Resource(ResourceEvent::Binding {
                resource_id,
                client_id,
            }) => Description::new("API client changed")
                .with("Resource", resource_id)
                .maybe("Client", client_id),
            DomainEvent::Resource(ResourceEvent::Sensitivity {
                resource_id,
                scope,
                sensitive,
            }) => Description::new("Scope sensitivity changed")
                .with("Resource", resource_id)
                .with("Scope", scope)
                .with("Sensitive", sensitive),
            DomainEvent::Resource(ResourceEvent::Delegation {
                resource_id,
                mapping,
                revoked,
            }) => Description::new(if revoked {
                "Delegation revoked"
            } else {
                "Delegation added"
            })
            .with("Resource", resource_id)
            .with("Source", &mapping.source)
            .with("From", &mapping.from_scope)
            .with("To", &mapping.to_scope),
            DomainEvent::Resource(ResourceEvent::DelegationAnswered {
                resource_id,
                offer,
                accepted,
            }) => Description::new(if accepted {
                "Delegation accepted"
            } else {
                "Delegation declined"
            })
            .with("Resource", resource_id)
            .with("Target", &offer.target)
            .with("From", &offer.from_scope)
            .with("To", &offer.to_scope),
            DomainEvent::Resource(ResourceEvent::Updated {
                resource_id,
                change,
            }) => {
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
                Description::new(summary)
                    .with("Resource", resource_id)
                    .at_a_glance()
                    .maybe("Changed", unrecorded)
            }
            DomainEvent::Resource(ResourceEvent::Deleted { resource_id }) => {
                Description::new("Resource deleted")
                    .with("Resource", resource_id)
                    .at_a_glance()
            }
            DomainEvent::Resource(ResourceEvent::AccessGranted {
                resource_id,
                client_id,
                scopes,
            }) => Description::new(format!("Client {client_id} given access to a resource"))
                .with("Resource", resource_id)
                .at_a_glance()
                .with("Scopes", scopes.join(" ")),
            DomainEvent::Resource(ResourceEvent::AccessRevoked {
                resource_id,
                client_id,
            }) => Description::new(format!("Client {client_id} lost access to a resource"))
                .with("Resource", resource_id)
                .at_a_glance(),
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
                    .with("Recovery", recovery_id)
                    .at("Link valid until", expires_at)
            }
            DomainEvent::Recovery(RecoveryEvent::Completed {
                recovery_id,
                passkey_id,
            }) => Description::new("Recovery link used: a passkey was enrolled")
                .with("Recovery", recovery_id)
                .with("Passkey", passkey_id),
            DomainEvent::Recovery(RecoveryEvent::Undone { recovery_id }) => {
                Description::new("Account recovery undone").with("Recovery", recovery_id)
            }
            DomainEvent::Delivery(DeliveryEvent::Retried { delivery_id }) => {
                Description::new("Delivery made due again").with("Delivery", delivery_id)
            }
            DomainEvent::Delivery(DeliveryEvent::Cancelled { delivery_id }) => {
                Description::new("Delivery cancelled").with("Delivery", delivery_id)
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
                    .with("Reported event", event_id)
            }
            DomainEvent::SigningKey(SigningKeyEvent::Changed { key_id, change }) => {
                Description::new(format!("Signing key {change}")).with("Key", key_id)
            }
            DomainEvent::Account(AccountEvent::Exported {}) => {
                Description::new("Account data downloaded")
            }
            DomainEvent::Session(SessionEvent::SignedOutEverywhere { notification_id }) => {
                Description::new("Signed out everywhere with a security email's link")
                    .with("Notification", notification_id)
            }
            DomainEvent::Account(AccountEvent::DeletionScheduled { purge_after }) => {
                Description::new("Account deletion scheduled").at("Purged after", purge_after)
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
                .with("Events checked", verification.events_checked)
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
            .with("Announcement", announcement_id),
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
            }) => Self::alert("Alert updated", alert_id, &alert)
                .with("Status", status)
                .at_a_glance(),
            DomainEvent::Alert(AlertEvent::Cleared { alert_id, alert }) => {
                Self::alert("Alert cleared", alert_id, &alert)
            }
        }
    }

    /// What happened to the alert `id`, which says `alert`, with where it found the
    /// chain broken, for a broken chain.
    fn alert(what: &str, id: AlertId, alert: &Alert) -> Description {
        let description =
            Description::new(format!("{what}: {}", alert.subject())).with("Alert", id);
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

    /// Why a session was ended, in words.
    fn revocation(reason: &RevocationReason) -> String {
        match reason {
            RevocationReason::Logout => "the user signed out".to_owned(),
            RevocationReason::AccountSwitched => {
                "the browser signed in to another account".to_owned()
            }
            RevocationReason::RelyingPartyLogout { client_id } => {
                format!("{client_id} ended the session")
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
                        state(row: row)
                        <div class="text">
                            <a href=(row.page.as_str())>(described.summary.as_str())</a>
                            if let Some(value) = described.glance() {
                                " " <span class="fact">fact(value: value)</span>
                            }
                        </div>
                        <span class="by">doer(row: row)</span>
                    </li>
                }
            </ul>
        }
    })
}

/// The dot saying whether `row`'s event is something to look at.
#[component]
async fn state<'a>(
    /// The event.
    row: &'a EventRow<'a>,
) -> Result<impl View> {
    let worrying = row.worrying();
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
            Some(href) => <a href=(href.as_str())>(doer.name.as_str())</a>,
            None => (doer.name.as_str()),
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
/// caused it and the account it concerns, each linked, the reason as its
/// administrator or operator wrote it, the facts of its kind, the device and IP
/// address of its request, or that retention or a purge erased them with the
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
                    state(row: row)
                    <h2 id="event-heading">(described.summary.as_str())</h2>
                </div>
                moment(at: row.event.occurred_at)
            </header>
            <div class="body">
                <dl class="facts baseline">
                    <dt>"By"</dt>
                    <dd>doer(row: row)</dd>
                    if let Some(account) = &row.account {
                        <dt>"Account"</dt>
                        <dd>
                            <a class="mono" href=(account.as_str())>
                                (row.event.subject.map(|subject| subject.to_string()))
                            </a>
                        </dd>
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
