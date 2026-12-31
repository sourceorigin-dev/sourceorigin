//! Typed domain events: what changed in an account or its grants, who changed it,
//! and where the request came from.
//!
//! These are vocabulary only. The database crate records them in the transaction
//! that made the change, keeping every [`Personal`] value and the
//! [`RequestOrigin`](crate::events::RequestOrigin) apart from the event so both can be deleted on their own.

/// Declares an enum with each variant's serde tag written once, in its rename, and a
/// `kind` method returning that tag, so `kind` always says what a value serializes as.
macro_rules! tagged_enum {
    (
        $(#[$meta:meta])*
        pub enum $name:ident {
            $(
                $(#[doc = $doc:literal])*
                #[serde(rename = $kind:literal)]
                $variant:ident $({ $($fields:tt)* })? $(( $($tuple:tt)* ))?
            ),* $(,)?
        }
        $(#[doc = $kind_doc:literal])+
        fn kind;
    ) => {
        $(#[$meta])*
        pub enum $name {
            $(
                $(#[doc = $doc])*
                #[serde(rename = $kind)]
                $variant $({ $($fields)* })? $(( $($tuple)* ))?
            ),*
        }

        impl $name {
            $(#[doc = $kind_doc])+
            #[must_use]
            pub const fn kind(&self) -> &'static str {
                match self {
                    $(Self::$variant { .. } => $kind,)*
                }
            }
        }
    };
}

/// Declares [`DomainEvent`] with one variant per group of events, each group an enum
/// declared by [`tagged_enum!`], so each event's serde tag is written once, in its
/// rename. `DomainEvent` serializes as its group's event alone, and reads back through
/// the group whose tag the stored `kind` is; `kind` returns that tag, and `columns`
/// the IDs the group's event is filtered by.
macro_rules! domain_events {
    (
        $(#[doc = $doc:literal])*
        pub enum DomainEvent {
            $(
                $(#[doc = $group_doc:literal])*
                $group:ident($group_enum:ident {
                    $(
                        $(#[doc = $variant_doc:literal])*
                        #[serde(rename = $kind:literal)]
                        $variant:ident $({ $($fields:tt)* })? $(( $($tuple:tt)* ))?
                    ),* $(,)?
                }),
            )*
        }
    ) => {
        $(
            tagged_enum! {
                $(#[doc = $group_doc])*
                #[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
                #[serde(tag = "kind", content = "data")]
                pub enum $group_enum {
                    $(
                        $(#[doc = $variant_doc])*
                        #[serde(rename = $kind)]
                        $variant $({ $($fields)* })? $(( $($tuple)* ))?
                    ),*
                }

                /// The event's serde tag, e.g. `signed_in`: the `kind` it is stored under.
                fn kind;
            }

            impl $group_enum {
                /// Every event's serde tag.
                const KINDS: &'static [&'static str] = &[$($kind),*];
            }
        )*

        $(#[doc = $doc])*
        #[derive(Clone, Debug, PartialEq, Eq, Serialize)]
        #[serde(untagged)]
        pub enum DomainEvent {
            $(
                $(#[doc = $group_doc])*
                $group($group_enum),
            )*
        }

        impl DomainEvent {
            /// Every event's serde tag, which reading an unknown one names and
            /// [`EventKind`] parses from.
            const KINDS: &'static [&'static str] = &[$($($kind,)*)*];

            /// The event's serde tag, e.g. `signed_in`: the `kind` it is stored under.
            #[must_use]
            pub const fn kind(&self) -> &'static str {
                match self {
                    $(Self::$group(event) => event.kind(),)*
                }
            }

            /// The IDs the event is filtered by, each stored in a column of its own, as
            /// its group decides them for each of its events.
            const fn columns(&self) -> Columns<'_> {
                match self {
                    $(Self::$group(event) => event.columns(),)*
                }
            }
        }

        impl<'de> Deserialize<'de> for DomainEvent {
            /// Reads a stored `{"kind": …, "data": …}` as the event of the group whose
            /// tag `kind` is. An unknown `kind` fails as an unknown variant naming it,
            /// and a bad field with the error its group's event gives.
            fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
                use serde::de::Error as _;
                let tagged = serde_json::Value::deserialize(deserializer)?;
                let Some(kind) = tagged.get("kind").and_then(serde_json::Value::as_str) else {
                    return Err(D::Error::missing_field("kind"));
                };
                $(
                    if $group_enum::KINDS.contains(&kind) {
                        return $group_enum::deserialize(tagged)
                            .map(Self::$group)
                            .map_err(D::Error::custom);
                    }
                )*
                Err(D::Error::unknown_variant(kind, Self::KINDS))
            }
        }
    };
}

/// Who caused an event, where the request came from, and why.
mod context;
/// Projection of events into an account's own security history.
mod history;
/// The kinds events are stored under, to search by.
mod kind;
/// The values event payloads carry beside IDs.
mod payload;
/// User agent classification on real browser headers, and stored job names.
#[cfg(test)]
mod tests;

pub use crate::user_agent::{Browser, Platform, UserAgentFamily};
pub use context::{Actor, EventContext, JobName, RequestOrigin};
pub use history::{FollowUp, HistoryActor, HistoryEntry};
pub use kind::EventKind;
pub use payload::{
    CodeRedemptionFailure, GrantRevocation, InlineSignIn, RecordedOrigin, RecoveryRevocation,
    ResourceChange, RevocationReason, SignInFailure, SigningKeyChange,
};

use crate::{
    AlertId, AnnouncementId, AuthenticationMethod, ClientId, DeliveryId, EmailId, EventId, Handle,
    NotificationId, PasskeyId, Personal, PictureId, Provider, RecoveryId, ResourceId, SessionId,
    TokenId,
    admin::{AuditVerification, ChainBreak, ChainProblem, VerificationKeys},
    alerts::{Alert, AlertStatus},
    clients::{ClientField, ClientKind},
    email::NormalizedEmail,
    notifications::NotificationPreference,
    project_names::ProjectId,
    protocol::jwt::KeyId,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

domain_events! {
/// Something that happened to an account or its grants, recorded in the
/// transaction that made the change, by the group of events it belongs to. Adding
/// a group or an event makes every `match` on it handle it.
///
/// Outside [`Personal`], an event holds only typed auth IDs, enums, scopes,
/// timestamps and counts, so a secret, token or raw header cannot end up in one.
///
/// It is stored as its group's event, adjacently tagged
/// (`{"kind": "signed_in", "data": {…}}`), as if the groups were not there.
pub enum DomainEvent {
    /// An account's lifecycle as a whole: its creation, standing, data and deletion.
    Account(AccountEvent {
        /// An account was created. Its first session follows as [`SessionEvent::SignedIn`].
        #[serde(rename = "account_created")]
        Created {
            /// How the person proved who they are: a passkey, or a provider for social signup.
            method: AuthenticationMethod,
            /// Whether an invitation was redeemed.
            invited: bool,
        },
        /// The account was disabled. Its sessions follow as [`SessionEvent::Revoked`].
        #[serde(rename = "account_disabled")]
        Disabled {
            /// Why, as the administrator or operator wrote it: the same as its
            /// context's reason, which the owner's history shows. Free text may name
            /// people.
            reason: Personal<String>,
        },
        /// A disabled account was reactivated.
        #[serde(rename = "account_enabled")]
        Enabled {},
        /// An administrator viewed the account's details, which hold personal data.
        /// Kept for the audit only: the owner's history shows changes, not reads.
        #[serde(rename = "account_viewed")]
        Viewed {},
        /// The user reported an event of their history as not theirs. Their other
        /// sessions follow as [`SessionEvent::Revoked`], and every refresh family of the
        /// account is revoked with them.
        #[serde(rename = "compromise_reported")]
        CompromiseReported {
            /// The reported event.
            event_id: EventId,
        },
        /// The user downloaded a copy of their account's data.
        #[serde(rename = "account_exported")]
        Exported {},
        /// The owner included their account in usage statistics, or left them, in
        /// their settings.
        #[serde(rename = "usage_statistics_changed")]
        UsageStatisticsChanged {
            /// Whether it takes part from now on.
            included: bool,
        },
        /// The account was scheduled for deletion. Its sessions follow as
        /// [`SessionEvent::Revoked`], and every refresh family is revoked with them.
        #[serde(rename = "account_deletion_scheduled")]
        DeletionScheduled {
            /// When the account is purged, unless it is restored first.
            purge_after: DateTime<Utc>,
        },
        /// An account scheduled for deletion was restored.
        #[serde(rename = "account_restored")]
        Restored {},
        /// The account was deleted with everything auth knew about the person: the
        /// personal data of every event it was the subject or actor of went with it.
        #[serde(rename = "account_purged")]
        Purged {},
    }),
    /// A browser's or an application page's sign-ins and sign-outs, and the dashboard's
    /// sessions resting on them.
    Session(SessionEvent {
        /// A browser signed in: it got a new session, or re-authenticated its current one.
        #[serde(rename = "signed_in")]
        SignedIn {
            /// The new or re-authenticated session.
            session_id: SessionId,
            /// How the browser authenticated.
            method: AuthenticationMethod,
            /// Set when an application's own page signed the user in, rather than
            /// auth's pages. The session then has no browser cookie.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            inline: Option<InlineSignIn>,
            /// Set when the browser had never signed in to the account, as far as
            /// its device cookie tells: its owner is alerted. Signing up and a
            /// recovery's link register the browser without it, and a sign-in on an
            /// application's page, which sets no cookie, never has it.
            #[serde(default, skip_serializing_if = "std::ops::Not::not")]
            new_device: bool,
        },
        /// A passkey or provider authentication was rejected, whether signing in or
        /// confirming a session. Only the rejected attempt is recorded; nothing changed.
        #[serde(rename = "sign_in_failed")]
        SignInFailed {
            /// The method that was attempted.
            method: AuthenticationMethod,
            /// Why it was rejected.
            reason: SignInFailure,
        },
        /// A session ended early. Revoking several sessions records one event each.
        #[serde(rename = "session_revoked")]
        Revoked {
            /// The revoked session.
            session_id: SessionId,
            /// Why it was revoked; the actor says who revoked it.
            reason: RevocationReason,
        },
        /// An administrator signed in to the admin dashboard, with a passkey, from
        /// the auth session `session_id`.
        #[serde(rename = "dashboard_signed_in")]
        DashboardSignedIn {
            /// The auth session the dashboard's session rests on.
            session_id: SessionId,
        },
        /// A dashboard session of the auth session `session_id` ended early: its
        /// administrator signed out, or their rights were revoked, as the actor says.
        /// One that timed out records nothing.
        #[serde(rename = "dashboard_signed_out")]
        DashboardSignedOut {
            /// The auth session the dashboard's session rested on.
            session_id: SessionId,
        },
        /// A security notification's "sign me out everywhere" link was used, which
        /// works without signing in: every session and refresh grant of the account
        /// ended, its sessions following as [`SessionEvent::Revoked`]. Recorded even
        /// when none was left, so the owner's history shows every use.
        #[serde(rename = "signed_out_everywhere")]
        SignedOutEverywhere {
            /// The notification whose email carried the link.
            notification_id: NotificationId,
        },
    }),
    /// An account's passkeys, and a session's proof of holding one.
    Passkey(PasskeyEvent {
        /// A session proved possession of a passkey for protected actions.
        #[serde(rename = "passkey_confirmed")]
        Confirmed {
            /// The confirmed session.
            session_id: SessionId,
        },
        /// A passkey was added to the account.
        #[serde(rename = "passkey_added")]
        Added {
            /// The new passkey.
            passkey_id: PasskeyId,
        },
        /// A passkey's label changed.
        #[serde(rename = "passkey_renamed")]
        Renamed {
            /// The renamed passkey.
            passkey_id: PasskeyId,
        },
        /// A passkey was removed from the account.
        #[serde(rename = "passkey_removed")]
        Removed {
            /// The removed passkey.
            passkey_id: PasskeyId,
        },
    }),
    /// An account's provider identities.
    Identity(IdentityEvent {
        /// A provider identity was linked to the account.
        #[serde(rename = "identity_linked")]
        Linked {
            /// The identity's provider.
            provider: Provider,
            /// The provider's subject identifier, which identifies the person there.
            subject: Personal<String>,
        },
        /// A provider identity was unlinked from the account.
        #[serde(rename = "identity_unlinked")]
        Unlinked {
            /// The identity's provider.
            provider: Provider,
        },
    }),
    /// An account's email addresses.
    Email(EmailEvent {
        /// An unverified email address was added to the account. Its verification
        /// email is queued with it, unless a provider imported it verified, which
        /// [`EmailEvent::Verified`] then records.
        #[serde(rename = "email_added")]
        Added {
            /// The new address.
            email_id: EmailId,
            /// The address itself.
            address: Personal<NormalizedEmail>,
            /// The provider it was imported from, when signing up or linking with one.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            provider: Option<Provider>,
        },
        /// Someone holding the address's verification link confirmed it, or the
        /// provider it was imported from is authoritative for it.
        #[serde(rename = "email_verified")]
        Verified {
            /// The verified address.
            email_id: EmailId,
        },
        /// Another verified address became the account's primary one, which the
        /// OIDC `email` claim reports. The previous primary address is told.
        #[serde(rename = "primary_email_changed")]
        PrimaryChanged {
            /// The new primary address.
            email_id: EmailId,
            /// The previous one; `None` when the account had no verified address.
            #[serde(default)]
            previous_email_id: Option<EmailId>,
        },
        /// An email address was removed from the account.
        #[serde(rename = "email_removed")]
        Removed {
            /// The removed address.
            email_id: EmailId,
        },
    }),
    /// A client's access to an account: consents, device authorizations, authorization codes
    /// and refresh grants.
    Grant(GrantEvent {
        /// The user approved a client's access, adding to any earlier consent.
        #[serde(rename = "consent_granted")]
        ConsentGranted {
            /// The approved client.
            client_id: ClientId,
            /// The approved scopes, drawn from the client's registered allowlist.
            scopes: Vec<String>,
        },
        /// The user approved a device authorization on auth's device page (RFC 8628):
        /// the device that showed them its code is signed in, in a session of its own.
        /// The consent it saves is recorded as [`GrantEvent::ConsentGranted`].
        #[serde(rename = "device_authorized")]
        DeviceAuthorized {
            /// The client whose device asked.
            client_id: ClientId,
            /// The session created for the device.
            session_id: SessionId,
        },
        /// A client's access to the account was withdrawn: its consent, refresh grants
        /// and unused codes. An untrusted client asks for consent again at its next
        /// sign-in; a trusted one is let back in. Undoing a recovery withdraws every
        /// client's access.
        #[serde(rename = "consent_revoked")]
        ConsentRevoked {
            /// The client.
            client_id: ClientId,
        },
        /// A client exchanged an authorization code, or a device code its user
        /// approved, for tokens.
        #[serde(rename = "grant_issued")]
        Issued {
            /// The client the tokens were issued to.
            client_id: ClientId,
            /// The refresh family created, when the grant includes refresh tokens.
            family_id: Option<TokenId>,
            /// The granted scopes.
            scopes: Vec<String>,
        },
        /// An API exchanged a user's token for access to another API.
        #[serde(rename = "token_exchanged")]
        Exchanged {
            /// The authenticated API client.
            client_id: ClientId,
            /// The source audience.
            source: String,
            /// The source API's name at the time; `None` in events stored without it.
            source_name: Option<String>,
            /// The downstream audience.
            target: String,
            /// The downstream API's name at the time; `None` in events stored without
            /// it.
            target_name: Option<String>,
            /// The actors, most recent first.
            actor: crate::protocol::claims::Actor,
            /// The scopes issued at the target.
            scopes: Vec<String>,
        },
        /// A refresh family was revoked. Rotations are not events: each is a
        /// `tokens_issued` analytics row.
        #[serde(rename = "grant_revoked")]
        Revoked {
            /// The client the family was issued to.
            client_id: ClientId,
            /// The revoked family.
            family_id: TokenId,
            /// Why it was revoked.
            reason: GrantRevocation,
        },
        /// A client redeemed an authorization code a second time. Every refresh family
        /// issued from the code is revoked, each with its own [`GrantEvent::Revoked`].
        #[serde(rename = "code_replayed")]
        CodeReplayed {
            /// The client that redeemed the code.
            client_id: ClientId,
        },
        /// A client's redemption of an authorization code failed, which expired the
        /// code: it cannot be redeemed again.
        #[serde(rename = "code_redemption_failed")]
        CodeRedemptionFailed {
            /// The client that redeemed the code.
            client_id: ClientId,
            /// Why it failed.
            reason: CodeRedemptionFailure,
        },
    }),
    /// Initial access tokens for dynamic registration.
    RegistrationToken(RegistrationTokenEvent {
        /// A token was issued.
        #[serde(rename = "registration_token_created")]
        Created {
            /// The token's public ID.
            token_id: TokenId,
        },
        /// A token was revoked. Its clients remain registered.
        #[serde(rename = "registration_token_revoked")]
        Revoked {
            /// The token's public ID.
            token_id: TokenId,
        },
    }),
    /// Signup invitations.
    Invitation(InvitationEvent {
        /// A signup invitation was created. A mailed one is then
        /// [`InvitationEvent::Mailed`].
        #[serde(rename = "invitation_created")]
        Created {
            /// The new invitation. Events recorded before invitations could be
            /// mailed have none.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            invitation_id: Option<TokenId>,
            /// When the invitation stops being accepted.
            expires_at: DateTime<Utc>,
        },
        /// An open invitation's link was mailed to the address it invites, when it
        /// was created or sent again. Its email is queued with it.
        #[serde(rename = "invitation_mailed")]
        Mailed {
            /// The mailed invitation.
            invitation_id: TokenId,
            /// The address it went to.
            recipient: Personal<NormalizedEmail>,
        },
        /// An invitation was redeemed by creating the account the event concerns.
        #[serde(rename = "invitation_redeemed")]
        Redeemed {
            /// The redeemed invitation.
            invitation_id: TokenId,
        },
        /// An unredeemed signup invitation was revoked.
        #[serde(rename = "invitation_revoked")]
        Revoked {
            /// The revoked invitation.
            invitation_id: TokenId,
        },
    }),
    /// An account's administrator rights.
    Administrator(AdministratorEvent {
        /// The account became an administrator.
        #[serde(rename = "administrator_granted")]
        Granted {},
        /// The account's administrator rights were removed. Its dashboard sessions
        /// end with them, each as [`SessionEvent::DashboardSignedOut`].
        #[serde(rename = "administrator_revoked")]
        Revoked {},
    }),
    /// An account's profile: its handle, display name and picture.
    Profile(ProfileEvent {
        /// The account's handle changed. Relying parties see it as a new
        /// `preferred_username` once they refresh the profile.
        #[serde(rename = "handle_changed")]
        HandleChanged {
            /// The previous handle. A username from before the handle rules may break
            /// them, so it stays text.
            old: Personal<String>,
            /// The new handle.
            new: Personal<Handle>,
        },
        /// The account's display name changed. Relying parties see it as a new
        /// `name` once they refresh the profile.
        #[serde(rename = "display_name_changed")]
        DisplayNameChanged {
            /// The previous name.
            old: Personal<String>,
            /// The new name.
            new: Personal<String>,
        },
        /// The account got a new profile picture, replacing any other. Relying
        /// parties see its new URL as `picture` once they refresh the profile.
        #[serde(rename = "picture_changed")]
        PictureChanged {
            /// The new picture.
            picture_id: PictureId,
        },
        /// The account's profile picture was removed.
        #[serde(rename = "picture_removed")]
        PictureRemoved {},
    }),
    /// Handles apart from any profile: released and reserved ones.
    Handle(HandleEvent {
        /// The project catalog confirmed a name for the account.
        #[serde(rename = "project_name_confirmed")]
        ProjectNameConfirmed {
            /// The project using the name.
            project_id: ProjectId,
            /// The name in its URL.
            name: Personal<Handle>,
        },
        /// An administrator or operator deleted a released handle, so anyone may
        /// claim it again. Its former owner, if not purged, is the subject.
        #[serde(rename = "handle_released")]
        Released {
            /// The released handle.
            handle: Personal<Handle>,
        },
        /// An administrator or operator reserved a handle: nobody takes it, or a
        /// look-alike, until one gives it to an account or removes it. The event's reason
        /// says who or what it is kept for.
        #[serde(rename = "handle_reserved")]
        Reserved {
            /// The reserved handle.
            handle: Handle,
        },
        /// An administrator or operator removed a handle from the reserved list.
        #[serde(rename = "handle_unreserved")]
        Unreserved {
            /// The handle.
            handle: Handle,
        },
    }),
    /// An OIDC client's registration and settings.
    Client(ClientEvent {
        /// An OIDC client was registered, enabled. A confidential client got its first secret.
        #[serde(rename = "client_registered")]
        Registered {
            /// The new client.
            client_id: ClientId,
            /// Whether it is public or confidential.
            kind: ClientKind,
        },
        /// A client's settings changed, such as its name, redirect URIs, scopes, grants
        /// or consent policy.
        #[serde(rename = "client_updated")]
        Updated {
            /// The changed client.
            client_id: ClientId,
            /// The settings that changed; empty in events recorded before they were.
            #[serde(default)]
            changed: Vec<ClientField>,
        },
        /// A disabled client was enabled again.
        #[serde(rename = "client_enabled")]
        Enabled {
            /// The enabled client.
            client_id: ClientId,
        },
        /// A client was disabled: it can no longer authorize, exchange or refresh.
        #[serde(rename = "client_disabled")]
        Disabled {
            /// The disabled client.
            client_id: ClientId,
        },
        /// An administrator or operator suspended a client: it is disabled, and its
        /// owner cannot enable it until one lifts the suspension.
        #[serde(rename = "client_suspended")]
        Suspended {
            /// The suspended client.
            client_id: ClientId,
        },
        /// An administrator or operator lifted a client's suspension. It stays
        /// disabled until enabled.
        #[serde(rename = "client_suspension_lifted")]
        SuspensionLifted {
            /// The client.
            client_id: ClientId,
        },
        /// A client was deleted. Its ID stays reserved, it is disabled, its refresh
        /// families are revoked, and its secrets and consents are removed.
        #[serde(rename = "client_deleted")]
        Deleted {
            /// The deleted client.
            client_id: ClientId,
        },
        /// A confidential client got a new secret. Its earlier secrets keep working until
        /// `previous_expire_at` at the latest, so the client can redeploy in between.
        #[serde(rename = "client_secret_rotated")]
        SecretRotated {
            /// The client.
            client_id: ClientId,
            /// When its earlier secrets stop working; now, for an immediate revocation.
            previous_expire_at: DateTime<Utc>,
        },
        /// A client's registration access token was revoked: it no longer reads,
        /// changes or deletes the registration.
        #[serde(rename = "client_registration_access_revoked")]
        RegistrationAccessRevoked {
            /// The client.
            client_id: ClientId,
        },
    }),
    /// APIs registered as resources, and clients' access to them.
    Resource(ResourceEvent {
        /// An API was registered as a resource, which access tokens can be issued for.
        #[serde(rename = "resource_registered")]
        Registered {
            /// The new resource.
            resource_id: ResourceId,
        },
        /// A resource's name changed, or a scope it defines was added, described
        /// anew or removed.
        #[serde(rename = "resource_updated")]
        Updated {
            /// The changed resource.
            resource_id: ResourceId,
            /// What changed; `None` in events recorded before it was.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            change: Option<ResourceChange>,
        },
        /// An API's authenticating client changed.
        #[serde(rename = "resource_binding")]
        Binding {
            /// The API.
            resource_id: ResourceId,
            /// The new client, if any.
            client_id: Option<ClientId>,
        },
        /// The owner changed whether a scope is excluded from exchange.
        #[serde(rename = "scope_sensitivity")]
        Sensitivity {
            /// The API.
            resource_id: ResourceId,
            /// The affected scope.
            scope: crate::protocol::resource::ResourceScope,
            /// Whether exchange excludes this scope.
            sensitive: bool,
        },
        /// The owner changed an incoming delegation.
        #[serde(rename = "resource_delegation")]
        Delegation {
            /// The downstream API.
            resource_id: ResourceId,
            /// The source and scope pair.
            mapping: crate::resources::Delegation,
            /// Whether the mapping was removed.
            revoked: bool,
        },
        /// The source API accepted or declined a delegation another API offered
        /// it. A declined one is removed.
        #[serde(rename = "resource_delegation_answered")]
        DelegationAnswered {
            /// The source API.
            resource_id: ResourceId,
            /// The target and scope pair.
            offer: crate::resources::Offer,
            /// Whether it was accepted.
            accepted: bool,
        },
        /// A resource was deleted: the refresh grants and consents for it ended.
        #[serde(rename = "resource_deleted")]
        Deleted {
            /// The deleted resource.
            resource_id: ResourceId,
        },
        /// A client was let to ask for tokens for a resource, with these scopes of
        /// it, which replace any it could request before.
        #[serde(rename = "resource_access_granted")]
        AccessGranted {
            /// The resource.
            resource_id: ResourceId,
            /// The client.
            client_id: ClientId,
            /// The scopes of the resource the client may request.
            scopes: Vec<String>,
        },
        /// A client's access to a resource ended, with its refresh grants for it.
        #[serde(rename = "resource_access_revoked")]
        AccessRevoked {
            /// The resource.
            resource_id: ResourceId,
            /// The client.
            client_id: ClientId,
        },
    }),
    /// An account's recovery by an administrator or operator.
    Recovery(RecoveryEvent {
        /// An administrator or operator started recovering the account: its sessions
        /// and refresh grants end, its unverified addresses go, and a link that enrolls
        /// one new passkey is sent to its owner, or only printed when `revoke` is set.
        /// Its sessions follow as [`SessionEvent::Revoked`].
        #[serde(rename = "recovery_started")]
        Started {
            /// The recovery.
            recovery_id: RecoveryId,
            /// When its link stops working.
            expires_at: DateTime<Utc>,
            /// Set when the account was in someone else's hands (`--revoke`): every
            /// passkey but the kept ones was revoked, every identity unlinked and
            /// every consent withdrawn, each recorded before this event.
            #[serde(default, skip_serializing_if = "Option::is_none")]
            revoke: Option<RecoveryRevocation>,
        },
        /// A recovery's link enrolled a new passkey, which also signed its browser in.
        #[serde(rename = "recovery_completed")]
        Completed {
            /// The recovery.
            recovery_id: RecoveryId,
            /// The passkey it enrolled.
            passkey_id: PasskeyId,
        },
        /// A recovery in probation was undone, by its owner with a passkey from
        /// before it or by support: its passkey, every consent and every refresh grant
        /// were taken back, recorded before it as [`PasskeyEvent::Removed`] and
        /// [`GrantEvent::ConsentRevoked`]. Every session ends after it
        /// ([`SessionEvent::Revoked`]). An unused link is cancelled instead, which
        /// records only this event.
        #[serde(rename = "recovery_undone")]
        Undone {
            /// The recovery.
            recovery_id: RecoveryId,
        },
    }),
    /// An administrator's or operator's handling of an outbound delivery.
    Delivery(DeliveryEvent {
        /// An administrator or operator made a failed or cancelled delivery due again.
        #[serde(rename = "delivery_retried")]
        Retried {
            /// The delivery.
            delivery_id: DeliveryId,
        },
        /// An administrator or operator cancelled a pending or failed delivery, such as
        /// a notice to a user.
        #[serde(rename = "delivery_cancelled")]
        Cancelled {
            /// The delivery.
            delivery_id: DeliveryId,
        },
    }),
    /// A client's origins approved for inline passkey sign-in.
    RelatedOrigin(RelatedOriginEvent {
        /// An origin of a client's was approved for inline passkey sign-in, so
        /// `/.well-known/webauthn` lists it.
        #[serde(rename = "related_origin_approved")]
        Approved {
            /// The client whose pages are on the origin.
            client_id: ClientId,
            /// The approved origin.
            origin: RecordedOrigin,
        },
        /// An approved origin was removed: its pages can no longer sign users in.
        #[serde(rename = "related_origin_removed")]
        Removed {
            /// The client whose pages were on the origin.
            client_id: ClientId,
            /// The removed origin.
            origin: RecordedOrigin,
        },
    }),
    /// The audit chain's pruning and verification.
    Audit(AuditEvent {
        /// The audit history was pruned: every event through the checkpoint at
        /// `through` was deleted, and that checkpoint became the chain's anchor. It
        /// concerns no account.
        #[serde(rename = "audit_history_pruned")]
        HistoryPruned {
            /// The position of the checkpoint pruned through.
            through: u64,
            /// How many events were deleted.
            deleted: u64,
        },
        /// The audit chain was verified, by `auth-service audit verify`, from the
        /// dashboard or by auth's own verifier job, with what that found. It concerns
        /// no account.
        #[serde(rename = "audit_chain_verified")]
        ChainVerified(AuditVerification),
    }),
    /// What administrators and operators send accounts: announcements and messages.
    Messaging(MessagingEvent {
        /// An administrator or operator sent an announcement, such as a security
        /// incident or a change to the privacy policy, to every account or to chosen
        /// ones. Each recipient with a primary verified address is emailed it, and
        /// every recipient gets it as a notification in their inbox. It concerns no
        /// one account.
        #[serde(rename = "announcement_sent")]
        AnnouncementSent {
            /// The announcement.
            announcement_id: AnnouncementId,
            /// How many accounts it went to.
            recipients: u64,
            /// Whether it was emailed to every recipient with a primary verified
            /// address, whatever their preference, as a security incident or a change
            /// to the privacy policy or terms must be. Its sender chose so.
            #[serde(default)]
            essential: bool,
        },
        /// An administrator or operator sent the account a message, which its owner
        /// finds in their inbox and at their primary verified address. Its text,
        /// which may be personal, is not recorded: the account's notification and its
        /// queued email hold the only copies, deleted with the account.
        #[serde(rename = "message_sent")]
        MessageSent {},
    }),
    /// Alerts that need an administrator's attention.
    Alert(AlertEvent {
        /// A condition that needs an administrator's attention began to hold, so the
        /// alert `alert_id` was raised. It concerns no account.
        #[serde(rename = "alert_raised")]
        Raised {
            /// The alert.
            alert_id: AlertId,
            /// What it says.
            alert: Alert,
        },
        /// An administrator or operator posted an update on the current alert
        /// `alert_id`, saying where its handling stands, with their note as the reason. The
        /// first acknowledges it: it stops counting as a warning, though it stays
        /// current while its condition holds. It concerns no account.
        #[serde(rename = "alert_updated")]
        Updated {
            /// The alert.
            alert_id: AlertId,
            /// What it says.
            alert: Alert,
            /// Where its handling stands.
            status: AlertStatus,
        },
        /// The condition of the alert `alert_id` no longer holds, or holds
        /// differently, as another alert, so it cleared. It concerns no account.
        #[serde(rename = "alert_cleared")]
        Cleared {
            /// The alert.
            alert_id: AlertId,
            /// What it said.
            alert: Alert,
        },
    }),
    /// An account's notification preferences.
    NotificationPreference(NotificationPreferenceEvent {
        /// The owner turned a category of notifications' email on or off, in their
        /// settings or with an email's unsubscribe link.
        #[serde(rename = "notification_preference_changed")]
        Changed(NotificationPreference),
    }),
    /// auth's signing keys.
    SigningKey(SigningKeyEvent {
        /// A signing key moved through its lifecycle (see [`SigningKeyChange`]). It
        /// concerns no account.
        #[serde(rename = "signing_key_changed")]
        Changed {
            /// The key's `kid`.
            key_id: KeyId,
            /// What happened to it.
            change: SigningKeyChange,
        },
    }),
}
}

impl DomainEvent {
    /// The payload version every kind starts at.
    pub const FIRST_VERSION: i16 = 1;

    /// The payload version stored with the event. A change an older release could
    /// not decode, such as a new variant of an enum inside a payload, gets the next
    /// version of that kind, written only by the events that use it, so older
    /// releases still read the others. See `docs/dev/architecture/database.md`.
    #[must_use]
    pub const fn version(&self) -> i16 {
        match self {
            Self::Session(event) => event.version(),
            Self::RelatedOrigin(event) => event.version(),
            Self::Audit(event) => event.version(),
            Self::SigningKey(event) => event.version(),
            Self::Alert(event) => event.version(),
            Self::Account(_)
            | Self::Passkey(_)
            | Self::Identity(_)
            | Self::Email(_)
            | Self::Grant(_)
            | Self::RegistrationToken(_)
            | Self::Invitation(_)
            | Self::Administrator(_)
            | Self::Profile(_)
            | Self::Handle(_)
            | Self::Client(_)
            | Self::Resource(_)
            | Self::Recovery(_)
            | Self::Delivery(_)
            | Self::Messaging(_)
            | Self::NotificationPreference(_) => Self::FIRST_VERSION,
        }
    }

    /// The client the event concerns, stored in its own column for filtering.
    #[must_use]
    pub fn client_id(&self) -> Option<&ClientId> {
        self.columns().client_id
    }

    /// The session the event concerns, stored in its own column for filtering.
    #[must_use]
    pub const fn session_id(&self) -> Option<SessionId> {
        self.columns().session_id
    }

    /// The API the event concerns.
    #[must_use]
    pub const fn resource_id(&self) -> Option<ResourceId> {
        match self {
            Self::Resource(event) => Some(event.resource_id()),
            _ => None,
        }
    }
}

impl SessionEvent {
    /// Its payload version as a recorded event; see [`DomainEvent::version`].
    const fn version(&self) -> i16 {
        match self {
            Self::Revoked {
                reason: RevocationReason::UserRevoked,
                ..
            } => 2,
            Self::Revoked {
                reason: RevocationReason::SignOutLink,
                ..
            } => 3,
            Self::Revoked {
                reason: RevocationReason::Operator,
                ..
            } => 4,
            Self::SignedIn {
                inline: Some(InlineSignIn { origin, .. }),
                ..
            } => origin.version(),
            Self::SignedIn { .. }
            | Self::SignInFailed { .. }
            | Self::Revoked { .. }
            | Self::DashboardSignedIn { .. }
            | Self::DashboardSignedOut { .. }
            | Self::SignedOutEverywhere { .. } => DomainEvent::FIRST_VERSION,
        }
    }

    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::SignedIn {
                session_id,
                inline: Some(InlineSignIn { client_id, .. }),
                ..
            }
            | Self::Revoked {
                session_id,
                reason: RevocationReason::RelyingPartyLogout { client_id },
            } => Columns {
                client_id: Some(client_id),
                session_id: Some(*session_id),
            },
            Self::SignedIn { session_id, .. }
            | Self::Revoked { session_id, .. }
            | Self::DashboardSignedIn { session_id }
            | Self::DashboardSignedOut { session_id } => Columns::session(*session_id),
            Self::SignInFailed { .. } | Self::SignedOutEverywhere { .. } => Columns::NONE,
        }
    }
}

impl RelatedOriginEvent {
    /// Its payload version as a recorded event: its origin's.
    const fn version(&self) -> i16 {
        match self {
            Self::Approved { origin, .. } | Self::Removed { origin, .. } => origin.version(),
        }
    }

    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Approved { client_id, .. } | Self::Removed { client_id, .. } => {
                Columns::client(client_id)
            }
        }
    }
}

impl AuditEvent {
    /// Its payload version as a recorded event: a verification's own.
    const fn version(&self) -> i16 {
        match self {
            Self::ChainVerified(verification) => verification.version(),
            Self::HistoryPruned { .. } => DomainEvent::FIRST_VERSION,
        }
    }

    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::HistoryPruned { .. } | Self::ChainVerified { .. } => Columns::NONE,
        }
    }
}

impl SigningKeyEvent {
    /// Its payload version as a recorded event: its change's.
    const fn version(&self) -> i16 {
        match self {
            Self::Changed { change, .. } => change.version(),
        }
    }

    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Changed { .. } => Columns::NONE,
        }
    }
}

impl AlertEvent {
    /// Its payload version as a recorded event: its alert's.
    const fn version(&self) -> i16 {
        match self {
            Self::Raised { alert, .. }
            | Self::Updated { alert, .. }
            | Self::Cleared { alert, .. } => alert.version(),
        }
    }

    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Raised { .. } | Self::Updated { .. } | Self::Cleared { .. } => Columns::NONE,
        }
    }
}

impl AccountEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Created { .. }
            | Self::Disabled { .. }
            | Self::Enabled { .. }
            | Self::Viewed { .. }
            | Self::CompromiseReported { .. }
            | Self::Exported { .. }
            | Self::UsageStatisticsChanged { .. }
            | Self::DeletionScheduled { .. }
            | Self::Restored { .. }
            | Self::Purged { .. } => Columns::NONE,
        }
    }
}

impl PasskeyEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Confirmed { session_id } => Columns::session(*session_id),
            Self::Added { .. } | Self::Renamed { .. } | Self::Removed { .. } => Columns::NONE,
        }
    }
}

impl IdentityEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Linked { .. } | Self::Unlinked { .. } => Columns::NONE,
        }
    }
}

impl EmailEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Added { .. }
            | Self::Verified { .. }
            | Self::PrimaryChanged { .. }
            | Self::Removed { .. } => Columns::NONE,
        }
    }
}

impl GrantEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::DeviceAuthorized {
                client_id,
                session_id,
            } => Columns {
                client_id: Some(client_id),
                session_id: Some(*session_id),
            },
            Self::ConsentGranted { client_id, .. }
            | Self::ConsentRevoked { client_id }
            | Self::Issued { client_id, .. }
            | Self::Exchanged { client_id, .. }
            | Self::Revoked { client_id, .. }
            | Self::CodeReplayed { client_id }
            | Self::CodeRedemptionFailed { client_id, .. } => Columns::client(client_id),
        }
    }
}

impl RegistrationTokenEvent {
    /// Token operations concern neither a client nor a session.
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Created { .. } | Self::Revoked { .. } => Columns::NONE,
        }
    }
}

impl InvitationEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Created { .. }
            | Self::Mailed { .. }
            | Self::Redeemed { .. }
            | Self::Revoked { .. } => Columns::NONE,
        }
    }
}

impl AdministratorEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Granted { .. } | Self::Revoked { .. } => Columns::NONE,
        }
    }
}

impl ProfileEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::HandleChanged { .. }
            | Self::DisplayNameChanged { .. }
            | Self::PictureChanged { .. }
            | Self::PictureRemoved { .. } => Columns::NONE,
        }
    }
}

impl HandleEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::ProjectNameConfirmed { .. }
            | Self::Released { .. }
            | Self::Reserved { .. }
            | Self::Unreserved { .. } => Columns::NONE,
        }
    }
}

impl ClientEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Registered { client_id, .. }
            | Self::Updated { client_id, .. }
            | Self::Enabled { client_id, .. }
            | Self::Disabled { client_id, .. }
            | Self::Suspended { client_id, .. }
            | Self::SuspensionLifted { client_id, .. }
            | Self::Deleted { client_id, .. }
            | Self::SecretRotated { client_id, .. }
            | Self::RegistrationAccessRevoked { client_id, .. } => Columns::client(client_id),
        }
    }
}

impl ResourceEvent {
    /// The API it concerns.
    const fn resource_id(&self) -> ResourceId {
        match self {
            Self::Registered { resource_id }
            | Self::Updated { resource_id, .. }
            | Self::Binding { resource_id, .. }
            | Self::Sensitivity { resource_id, .. }
            | Self::Delegation { resource_id, .. }
            | Self::DelegationAnswered { resource_id, .. }
            | Self::Deleted { resource_id }
            | Self::AccessGranted { resource_id, .. }
            | Self::AccessRevoked { resource_id, .. } => *resource_id,
        }
    }

    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::AccessGranted { client_id, .. } | Self::AccessRevoked { client_id, .. } => {
                Columns::client(client_id)
            }
            Self::Binding {
                client_id: Some(client_id),
                ..
            } => Columns::client(client_id),
            Self::Binding {
                client_id: None, ..
            }
            | Self::Sensitivity { .. }
            | Self::Delegation { .. }
            | Self::DelegationAnswered { .. }
            | Self::Registered { .. }
            | Self::Updated { .. }
            | Self::Deleted { .. } => Columns::NONE,
        }
    }
}

impl RecoveryEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Started { .. } | Self::Completed { .. } | Self::Undone { .. } => Columns::NONE,
        }
    }
}

impl DeliveryEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Retried { .. } | Self::Cancelled { .. } => Columns::NONE,
        }
    }
}

impl MessagingEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::AnnouncementSent { .. } | Self::MessageSent { .. } => Columns::NONE,
        }
    }
}

impl NotificationPreferenceEvent {
    /// The IDs the event is filtered by; see [`DomainEvent::client_id`] and
    /// [`DomainEvent::session_id`].
    const fn columns(&self) -> Columns<'_> {
        match self {
            Self::Changed { .. } => Columns::NONE,
        }
    }
}

/// The client and the session an event concerns, stored in columns of their own
/// so the history and the audit can filter by them.
#[derive(Clone, Copy)]
struct Columns<'a> {
    /// The client the event concerns.
    client_id: Option<&'a ClientId>,
    /// The session the event concerns.
    session_id: Option<SessionId>,
}

impl<'a> Columns<'a> {
    /// An event that concerns neither.
    const NONE: Self = Self {
        client_id: None,
        session_id: None,
    };

    /// An event that concerns `client_id` alone.
    const fn client(client_id: &'a ClientId) -> Self {
        Self {
            client_id: Some(client_id),
            session_id: None,
        }
    }

    /// An event that concerns `session_id` alone.
    const fn session(session_id: SessionId) -> Self {
        Self {
            client_id: None,
            session_id: Some(session_id),
        }
    }
}

impl SigningKeyChange {
    /// Its payload version as a recorded event. A new change is one older
    /// releases cannot decode, so it fails to compile here until it is given the
    /// next version.
    #[must_use]
    pub const fn version(self) -> i16 {
        match self {
            Self::Generated
            | Self::Activated
            | Self::Retiring
            | Self::Retired
            | Self::Deleted
            | Self::Revoked => DomainEvent::FIRST_VERSION,
            Self::Rewrapped => 2,
        }
    }
}

impl AuditVerification {
    /// Its payload version as a recorded event. A new [`ChainProblem`] or
    /// [`VerificationKeys`] is one older releases cannot decode, so it fails to
    /// compile here until it is given the next version.
    #[must_use]
    pub const fn version(&self) -> i16 {
        if let Some(ChainBreak { problem, .. }) = &self.broken {
            match problem {
                ChainProblem::MissingEvent
                | ChainProblem::EventBeforeAnchor
                | ChainProblem::EventChanged
                | ChainProblem::CheckpointMismatch
                | ChainProblem::CheckpointSignature
                | ChainProblem::CheckpointMalformed
                | ChainProblem::CheckpointBeyondChain => {}
                ChainProblem::OutOfOrder => return 2,
            }
        }
        match self.keys {
            VerificationKeys::Committed
            | VerificationKeys::Given
            | VerificationKeys::Uncommitted => DomainEvent::FIRST_VERSION,
        }
    }
}
