//! An account's own security history: the entries its events show, who caused
//! them as the subject sees it, and what to do after reporting one.

use super::{
    AccountEvent, Actor, AdministratorEvent, AlertEvent, AuditEvent, ClientEvent, DeliveryEvent,
    DomainEvent, EmailEvent, GrantEvent, GrantRevocation, HandleEvent, IdentityEvent,
    InvitationEvent, MessagingEvent, NotificationPreferenceEvent, PasskeyEvent, ProfileEvent,
    RecoveryEvent, RegistrationTokenEvent, RelatedOriginEvent, ResourceEvent, RevocationReason,
    SessionEvent, SigningKeyEvent,
};
use crate::{
    AuthenticationMethod, EmailId, EventId, Handle, PasskeyId, Personal, Provider,
    clients::RelatedOrigin, email::NormalizedEmail, notifications::NotificationPreference,
};
use chrono::{DateTime, Utc};
use serde::Serialize;

impl DomainEvent {
    /// The kinds whose events show in the security history, by the tag each is
    /// stored under, for counting the history by kind: as far as a count by kind
    /// can, it counts what [`Self::history_entry`] shows. A grant's revocation is
    /// left out, since the history shows only a refresh replay's, and every
    /// session's revocation is counted, its expiry included, though the history
    /// hides that one.
    pub const HISTORY_KINDS: [&'static str; 40] = [
        "account_created",
        "signed_in",
        "session_revoked",
        "passkey_added",
        "passkey_renamed",
        "passkey_removed",
        "identity_linked",
        "identity_unlinked",
        "email_added",
        "email_verified",
        "primary_email_changed",
        "email_removed",
        "consent_granted",
        "token_exchanged",
        "device_authorized",
        "consent_revoked",
        "code_replayed",
        "account_disabled",
        "account_enabled",
        "administrator_granted",
        "administrator_revoked",
        "dashboard_signed_in",
        "dashboard_signed_out",
        "handle_changed",
        "project_name_confirmed",
        "display_name_changed",
        "picture_changed",
        "picture_removed",
        "recovery_started",
        "recovery_completed",
        "recovery_undone",
        "registration_token_created",
        "registration_token_revoked",
        "account_exported",
        "signed_out_everywhere",
        "notification_preference_changed",
        "usage_statistics_changed",
        "account_deletion_scheduled",
        "account_restored",
        "compromise_reported",
    ];

    /// The entry this event shows in its subject's own security history, or `None`
    /// for what only auth needs: ceremonies, rejected attempts, token bookkeeping
    /// and invitations. Every variant is named, so a new one cannot be added
    /// without deciding whether its subject sees it.
    #[must_use]
    #[deny(clippy::wildcard_enum_match_arm)]
    pub fn history_entry(&self) -> Option<HistoryEntry> {
        Some(match self {
            Self::Account(AccountEvent::Created { method, .. }) => {
                HistoryEntry::AccountCreated { method: *method }
            }
            Self::Session(SessionEvent::SignedIn {
                method,
                inline,
                new_device,
                ..
            }) => HistoryEntry::SignedIn {
                method: *method,
                new_device: *new_device,
                origin: inline
                    .as_ref()
                    .and_then(|inline| inline.origin.value().cloned()),
            },
            Self::Session(SessionEvent::Revoked { reason, .. }) => match reason {
                RevocationReason::Logout
                | RevocationReason::AccountSwitched
                | RevocationReason::RelyingPartyLogout { .. } => HistoryEntry::SignedOut,
                RevocationReason::CredentialRemoved
                | RevocationReason::IdentityUnlinked
                | RevocationReason::Admin
                | RevocationReason::Operator
                | RevocationReason::AccountDisabled
                | RevocationReason::AccountDeletion
                | RevocationReason::CompromiseReported
                | RevocationReason::UserRevoked
                | RevocationReason::SignOutLink => HistoryEntry::SessionRevoked {
                    reason: reason.clone(),
                },
                RevocationReason::Expired => return None,
            },
            Self::Passkey(PasskeyEvent::Added { passkey_id }) => HistoryEntry::PasskeyAdded {
                passkey_id: *passkey_id,
            },
            Self::Passkey(PasskeyEvent::Renamed { passkey_id }) => HistoryEntry::PasskeyRenamed {
                passkey_id: *passkey_id,
            },
            Self::Passkey(PasskeyEvent::Removed { passkey_id }) => HistoryEntry::PasskeyRemoved {
                passkey_id: *passkey_id,
            },
            Self::Identity(IdentityEvent::Linked { provider, .. }) => {
                HistoryEntry::IdentityLinked {
                    provider: *provider,
                }
            }
            Self::Identity(IdentityEvent::Unlinked { provider }) => {
                HistoryEntry::IdentityUnlinked {
                    provider: *provider,
                }
            }
            Self::Email(EmailEvent::Added {
                email_id,
                address,
                provider,
            }) => HistoryEntry::EmailAdded {
                email_id: *email_id,
                provider: *provider,
                address: match address {
                    Personal::Value(address) => Some(address.clone()),
                    Personal::Erased => None,
                },
            },
            Self::Email(EmailEvent::Verified { email_id }) => HistoryEntry::EmailVerified {
                email_id: *email_id,
            },
            Self::Email(EmailEvent::PrimaryChanged { email_id, .. }) => {
                HistoryEntry::PrimaryEmailChanged {
                    email_id: *email_id,
                }
            }
            Self::Email(EmailEvent::Removed { email_id }) => HistoryEntry::EmailRemoved {
                email_id: *email_id,
            },
            Self::Grant(GrantEvent::Exchanged {
                source,
                source_name,
                target,
                target_name,
                ..
            }) => HistoryEntry::Delegated {
                source: source_name.as_ref().unwrap_or(source).clone(),
                target: target_name.as_ref().unwrap_or(target).clone(),
            },
            Self::Grant(GrantEvent::ConsentGranted { scopes, .. }) => {
                HistoryEntry::ConsentGranted {
                    scopes: scopes.clone(),
                }
            }
            Self::Grant(GrantEvent::DeviceAuthorized { .. }) => HistoryEntry::DeviceAuthorized,
            Self::Grant(GrantEvent::ConsentRevoked { .. }) => HistoryEntry::ConsentRevoked,
            Self::Grant(GrantEvent::Revoked { reason, .. }) => match reason {
                GrantRevocation::RefreshReplay => HistoryEntry::TokenReused,
                GrantRevocation::CodeReplay
                | GrantRevocation::ClientRevoked
                | GrantRevocation::PolicyRejected => return None,
            },
            Self::Grant(GrantEvent::CodeReplayed { .. }) => HistoryEntry::TokenReused,
            Self::Account(AccountEvent::Disabled { .. }) => HistoryEntry::AccountDisabled,
            Self::Account(AccountEvent::Enabled {}) => HistoryEntry::AccountEnabled,
            Self::Administrator(AdministratorEvent::Granted {}) => {
                HistoryEntry::AdministratorGranted
            }
            Self::Administrator(AdministratorEvent::Revoked {}) => {
                HistoryEntry::AdministratorRevoked
            }
            Self::Session(SessionEvent::DashboardSignedIn { .. }) => {
                HistoryEntry::DashboardSignedIn
            }
            Self::Session(SessionEvent::DashboardSignedOut { .. }) => {
                HistoryEntry::DashboardSignedOut
            }
            Self::Handle(HandleEvent::ProjectNameConfirmed { name, .. }) => {
                HistoryEntry::ProjectNameConfirmed {
                    name: match name {
                        Personal::Value(handle) => Some(handle.clone()),
                        Personal::Erased => None,
                    },
                }
            }
            Self::Profile(ProfileEvent::HandleChanged { .. }) => HistoryEntry::HandleChanged,
            Self::Profile(ProfileEvent::DisplayNameChanged { .. }) => {
                HistoryEntry::DisplayNameChanged
            }
            Self::Profile(ProfileEvent::PictureChanged { .. }) => HistoryEntry::PictureChanged,
            Self::Profile(ProfileEvent::PictureRemoved {}) => HistoryEntry::PictureRemoved,
            Self::Recovery(RecoveryEvent::Started { .. }) => HistoryEntry::RecoveryStarted,
            Self::Recovery(RecoveryEvent::Completed { passkey_id, .. }) => {
                HistoryEntry::Recovered {
                    passkey_id: *passkey_id,
                }
            }
            Self::Recovery(RecoveryEvent::Undone { .. }) => HistoryEntry::RecoveryUndone,
            Self::Account(AccountEvent::CompromiseReported { event_id }) => {
                HistoryEntry::CompromiseReported {
                    event_id: *event_id,
                }
            }
            Self::RegistrationToken(RegistrationTokenEvent::Created { .. }) => {
                HistoryEntry::RegistrationTokenCreated
            }
            Self::RegistrationToken(RegistrationTokenEvent::Revoked { .. }) => {
                HistoryEntry::RegistrationTokenRevoked
            }
            Self::Account(AccountEvent::Exported {}) => HistoryEntry::AccountExported,
            Self::Session(SessionEvent::SignedOutEverywhere { .. }) => {
                HistoryEntry::SignedOutEverywhere
            }
            Self::NotificationPreference(NotificationPreferenceEvent::Changed(preference)) => {
                HistoryEntry::NotificationPreferenceChanged(*preference)
            }
            Self::Account(AccountEvent::UsageStatisticsChanged { included }) => {
                HistoryEntry::UsageStatisticsChanged {
                    included: *included,
                }
            }
            Self::Account(AccountEvent::DeletionScheduled { purge_after }) => {
                HistoryEntry::DeletionScheduled {
                    purge_after: *purge_after,
                }
            }
            Self::Account(AccountEvent::Restored {}) => HistoryEntry::AccountRestored,
            Self::Session(SessionEvent::SignInFailed { .. })
            | Self::Passkey(PasskeyEvent::Confirmed { .. })
            | Self::Grant(GrantEvent::Issued { .. } | GrantEvent::CodeRedemptionFailed { .. })
            | Self::Invitation(
                InvitationEvent::Created { .. }
                | InvitationEvent::Mailed { .. }
                | InvitationEvent::Redeemed { .. }
                | InvitationEvent::Revoked { .. },
            )
            | Self::Handle(
                HandleEvent::Released { .. }
                | HandleEvent::Reserved { .. }
                | HandleEvent::Unreserved { .. },
            )
            | Self::Resource(
                ResourceEvent::Registered { .. }
                | ResourceEvent::Updated { .. }
                | ResourceEvent::Deleted { .. }
                | ResourceEvent::Binding { .. }
                | ResourceEvent::Sensitivity { .. }
                | ResourceEvent::Delegation { .. }
                | ResourceEvent::DelegationAnswered { .. }
                | ResourceEvent::AccessGranted { .. }
                | ResourceEvent::AccessRevoked { .. },
            )
            | Self::Client(
                ClientEvent::Registered { .. }
                | ClientEvent::Updated { .. }
                | ClientEvent::Enabled { .. }
                | ClientEvent::Disabled { .. }
                | ClientEvent::Suspended { .. }
                | ClientEvent::SuspensionLifted { .. }
                | ClientEvent::Deleted { .. }
                | ClientEvent::SecretRotated { .. }
                | ClientEvent::RegistrationAccessRevoked { .. },
            )
            | Self::RelatedOrigin(
                RelatedOriginEvent::Approved { .. } | RelatedOriginEvent::Removed { .. },
            )
            | Self::Delivery(DeliveryEvent::Retried { .. } | DeliveryEvent::Cancelled { .. })
            | Self::SigningKey(SigningKeyEvent::Changed { .. })
            | Self::Audit(AuditEvent::HistoryPruned { .. } | AuditEvent::ChainVerified(_))
            | Self::Alert(
                AlertEvent::Raised { .. } | AlertEvent::Updated { .. } | AlertEvent::Cleared { .. },
            )
            | Self::Account(AccountEvent::Viewed {} | AccountEvent::Purged {})
            | Self::Messaging(
                MessagingEvent::AnnouncementSent { .. } | MessagingEvent::MessageSent {},
            ) => return None,
        })
    }
}

tagged_enum! {
/// What an entry of an account's security history says happened, serialized as a
/// stable `kind` with its details beside it, e.g.
/// `{"kind": "passkey.added", "passkey_id": …}`. Built by
/// [`DomainEvent::history_entry`].
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "kind")]
pub enum HistoryEntry {
    /// The account was created.
    #[serde(rename = "account.created")]
    AccountCreated {
        /// How the person proved who they are.
        method: AuthenticationMethod,
    },
    /// A browser signed in.
    #[serde(rename = "session.signed_in")]
    SignedIn {
        /// How it authenticated.
        method: AuthenticationMethod,
        /// The application page's origin, when it signed the user in itself and
        /// the origin was not erased since.
        #[serde(skip_serializing_if = "Option::is_none")]
        origin: Option<RelatedOrigin>,
        /// Whether the browser had never signed in to the account before.
        #[serde(skip_serializing_if = "std::ops::Not::not")]
        new_device: bool,
    },
    /// A browser signed out, at the user's or an application's request, or by
    /// signing in to another account.
    #[serde(rename = "session.signed_out")]
    SignedOut,
    /// A session was ended for the user.
    #[serde(rename = "session.revoked")]
    SessionRevoked {
        /// Why.
        reason: RevocationReason,
    },
    /// A passkey was added.
    #[serde(rename = "passkey.added")]
    PasskeyAdded {
        /// The passkey.
        passkey_id: PasskeyId,
    },
    /// A passkey was renamed.
    #[serde(rename = "passkey.renamed")]
    PasskeyRenamed {
        /// The passkey.
        passkey_id: PasskeyId,
    },
    /// A passkey was removed.
    #[serde(rename = "passkey.removed")]
    PasskeyRemoved {
        /// The passkey.
        passkey_id: PasskeyId,
    },
    /// A provider identity was linked.
    #[serde(rename = "identity.linked")]
    IdentityLinked {
        /// Its provider.
        provider: Provider,
    },
    /// A provider identity was unlinked.
    #[serde(rename = "identity.unlinked")]
    IdentityUnlinked {
        /// Its provider.
        provider: Provider,
    },
    /// An email address was added.
    #[serde(rename = "email.added")]
    EmailAdded {
        /// The address's ID.
        email_id: EmailId,
        /// The address, until retention deletes it.
        address: Option<NormalizedEmail>,
        /// The provider it was imported from, if any.
        provider: Option<Provider>,
    },
    /// An email address was verified.
    #[serde(rename = "email.verified")]
    EmailVerified {
        /// The address's ID.
        email_id: EmailId,
    },
    /// Another address became the primary one.
    #[serde(rename = "email.primary_changed")]
    PrimaryEmailChanged {
        /// The new primary address's ID.
        email_id: EmailId,
    },
    /// An email address was removed.
    #[serde(rename = "email.removed")]
    EmailRemoved {
        /// The address's ID.
        email_id: EmailId,
    },
    /// An API acted for this account at another API.
    #[serde(rename = "token.exchanged")]
    Delegated {
        /// The name of the API that acted, or its identifier if none was recorded.
        source: String,
        /// The name of the API it acted at, or its identifier if none was recorded.
        target: String,
    },
    /// The user approved an application's access.
    #[serde(rename = "consent.granted")]
    ConsentGranted {
        /// The approved scopes.
        scopes: Vec<String>,
    },
    /// The user signed a device in to an application, by approving the code it
    /// showed.
    #[serde(rename = "device.authorized")]
    DeviceAuthorized,
    /// An application's access was withdrawn.
    #[serde(rename = "consent.revoked")]
    ConsentRevoked,
    /// A refresh token or authorization code was used twice, so the access it
    /// granted was revoked.
    #[serde(rename = "token.reused")]
    TokenReused,
    /// The account was disabled.
    #[serde(rename = "account.disabled")]
    AccountDisabled,
    /// The account was reactivated.
    #[serde(rename = "account.enabled")]
    AccountEnabled,
    /// The account became an administrator.
    #[serde(rename = "administrator.granted")]
    AdministratorGranted,
    /// The account's administrator rights were removed.
    #[serde(rename = "administrator.revoked")]
    AdministratorRevoked,
    /// The account signed in to the admin dashboard.
    #[serde(rename = "administrator.dashboard_signed_in")]
    DashboardSignedIn,
    /// The account's dashboard session ended: it signed out, or lost its rights.
    #[serde(rename = "administrator.dashboard_signed_out")]
    DashboardSignedOut,
    /// The project catalog confirmed a name for the account.
    #[serde(rename = "account.project_name_confirmed")]
    ProjectNameConfirmed {
        /// The project name, unless erased.
        name: Option<Handle>,
    },
    /// The account's handle changed.
    #[serde(rename = "account.handle_changed")]
    HandleChanged,
    /// The account's display name changed.
    #[serde(rename = "account.display_name_changed")]
    DisplayNameChanged,
    /// The account got a new profile picture.
    #[serde(rename = "account.picture_changed")]
    PictureChanged,
    /// The account's profile picture was removed.
    #[serde(rename = "account.picture_removed")]
    PictureRemoved,
    /// An administrator or operator started recovering the account.
    #[serde(rename = "account.recovery_started")]
    RecoveryStarted,
    /// A recovery link enrolled a new passkey.
    #[serde(rename = "account.recovered")]
    Recovered {
        /// The passkey it enrolled.
        passkey_id: PasskeyId,
    },
    /// A recovery was undone or cancelled.
    #[serde(rename = "account.recovery_undone")]
    RecoveryUndone,
    /// The user reported an entry as not theirs.
    #[serde(rename = "compromise.reported")]
    CompromiseReported {
        /// The reported entry.
        event_id: EventId,
    },
    /// An initial access token was issued for this account.
    #[serde(rename = "registration_token.created")]
    RegistrationTokenCreated,
    /// An initial access token for this account was revoked.
    #[serde(rename = "registration_token.revoked")]
    RegistrationTokenRevoked,
    /// The user downloaded their data.
    #[serde(rename = "account.exported")]
    AccountExported,
    /// A security email's sign-out link signed every device out.
    #[serde(rename = "session.signed_out_everywhere")]
    SignedOutEverywhere,
    /// The user turned a category of notifications' email on or off.
    #[serde(rename = "notifications.preference_changed")]
    NotificationPreferenceChanged(NotificationPreference),
    /// The user included their account in usage statistics, or left them.
    #[serde(rename = "account.usage_statistics_changed")]
    UsageStatisticsChanged {
        /// Whether it takes part from now on.
        included: bool,
    },
    /// The account was scheduled for deletion.
    #[serde(rename = "account.deletion_scheduled")]
    DeletionScheduled {
        /// When it is purged, unless it is restored first.
        purge_after: DateTime<Utc>,
    },
    /// The account was restored before its deletion.
    #[serde(rename = "account.restored")]
    AccountRestored,
}

/// The entry's stable `kind`, e.g. `passkey.added`, as it serializes.
fn kind;
}

impl HistoryEntry {
    /// Whether the account can report this entry, once its own session caused it,
    /// as not theirs. Not its creation, which made the account; nor a report, or a
    /// sign-out another change caused. Nor a recovery: the answer to a recovery the
    /// owner didn't ask for is undoing it, which takes back more than a report and
    /// needs no session. Nor what only takes access away: a withdrawn consent, or an
    /// undone recovery.
    #[must_use]
    #[deny(clippy::wildcard_enum_match_arm)]
    pub const fn reportable(&self) -> bool {
        match self {
            Self::AccountCreated { .. }
            | Self::SessionRevoked { .. }
            | Self::CompromiseReported { .. }
            | Self::ConsentRevoked
            | Self::Delegated { .. }
            | Self::RecoveryStarted
            | Self::Recovered { .. }
            | Self::RecoveryUndone => false,
            Self::SignedIn { .. }
            | Self::SignedOut
            | Self::PasskeyAdded { .. }
            | Self::PasskeyRenamed { .. }
            | Self::PasskeyRemoved { .. }
            | Self::IdentityLinked { .. }
            | Self::IdentityUnlinked { .. }
            | Self::EmailAdded { .. }
            | Self::EmailVerified { .. }
            | Self::PrimaryEmailChanged { .. }
            | Self::EmailRemoved { .. }
            | Self::ConsentGranted { .. }
            | Self::DeviceAuthorized
            | Self::TokenReused
            | Self::AccountDisabled
            | Self::AccountEnabled
            | Self::AdministratorGranted
            | Self::AdministratorRevoked
            | Self::DashboardSignedIn
            | Self::DashboardSignedOut
            | Self::ProjectNameConfirmed { .. }
            | Self::HandleChanged
            | Self::DisplayNameChanged
            | Self::PictureChanged
            | Self::PictureRemoved
            | Self::RegistrationTokenCreated
            | Self::RegistrationTokenRevoked
            | Self::AccountExported
            | Self::SignedOutEverywhere
            | Self::NotificationPreferenceChanged(_)
            | Self::UsageStatisticsChanged { .. }
            | Self::DeletionScheduled { .. }
            | Self::AccountRestored => true,
        }
    }

    /// What the user should still do after reporting this entry as not theirs:
    /// undo the credential or email address it added. Those actions need a passkey
    /// confirmation, so a stolen cookie that can report an entry still cannot
    /// change credentials.
    #[must_use]
    #[deny(clippy::wildcard_enum_match_arm)]
    pub const fn follow_up(&self) -> Option<FollowUp> {
        match self {
            Self::PasskeyAdded { passkey_id } => Some(FollowUp::RemovePasskey {
                passkey_id: *passkey_id,
            }),
            Self::IdentityLinked { provider } => Some(FollowUp::UnlinkIdentity {
                provider: *provider,
            }),
            Self::EmailAdded { email_id, .. } => Some(FollowUp::RemoveEmail {
                email_id: *email_id,
            }),
            Self::AccountCreated { .. }
            | Self::SignedIn { .. }
            | Self::SignedOut
            | Self::SessionRevoked { .. }
            | Self::PasskeyRenamed { .. }
            | Self::PasskeyRemoved { .. }
            | Self::IdentityUnlinked { .. }
            | Self::EmailVerified { .. }
            | Self::PrimaryEmailChanged { .. }
            | Self::EmailRemoved { .. }
            | Self::ConsentGranted { .. }
            | Self::Delegated { .. }
            | Self::DeviceAuthorized
            | Self::ConsentRevoked
            | Self::TokenReused
            | Self::AccountDisabled
            | Self::AccountEnabled
            | Self::AdministratorGranted
            | Self::AdministratorRevoked
            | Self::DashboardSignedIn
            | Self::DashboardSignedOut
            | Self::ProjectNameConfirmed { .. }
            | Self::HandleChanged
            | Self::DisplayNameChanged
            | Self::PictureChanged
            | Self::PictureRemoved
            | Self::RecoveryStarted
            | Self::Recovered { .. }
            | Self::RecoveryUndone
            | Self::CompromiseReported { .. }
            | Self::RegistrationTokenCreated
            | Self::RegistrationTokenRevoked
            | Self::AccountExported
            | Self::SignedOutEverywhere
            | Self::NotificationPreferenceChanged(_)
            | Self::UsageStatisticsChanged { .. }
            | Self::DeletionScheduled { .. }
            | Self::AccountRestored => None,
        }
    }
}

/// An action that undoes a reported entry, e.g.
/// `{"action": "remove_passkey", "passkey_id": …}`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum FollowUp {
    /// Remove the passkey the entry added.
    RemovePasskey {
        /// The passkey.
        passkey_id: PasskeyId,
    },
    /// Unlink the identity the entry linked.
    UnlinkIdentity {
        /// Its provider.
        provider: Provider,
    },
    /// Remove the email address the entry added.
    RemoveEmail {
        /// The address.
        email_id: EmailId,
    },
}

crate::str_enum! {
    /// Who caused a history entry, as its subject sees it. Operators and
    /// administrators are not named.
    pub enum HistoryActor {
        /// The account's own user.
        Account = "account",
        /// An administrator, through the admin dashboard.
        Admin = "admin",
        /// An operator, through the service's command line.
        Operator = "operator",
        /// An application.
        Client = "client",
        /// A background job.
        System = "system",
        /// An unauthenticated browser.
        Anonymous = "anonymous",
    }
}

impl From<&Actor> for HistoryActor {
    /// Keeps only the kind of actor. Users act only on their own account.
    fn from(actor: &Actor) -> Self {
        match actor {
            Actor::User { .. } => Self::Account,
            Actor::Admin { .. } => Self::Admin,
            Actor::Cli { .. } => Self::Operator,
            Actor::Client { .. } => Self::Client,
            Actor::Catalog | Actor::System { .. } => Self::System,
            Actor::Anonymous => Self::Anonymous,
        }
    }
}
