//! Which events notify their subject, and how a notification is stored.
use super::Notification;
use crate::{
    EmailId, PasskeyId, Personal, SessionId, UserId,
    events::{
        AccountEvent, Actor, DomainEvent, EmailEvent, GrantEvent, IdentityEvent, PasskeyEvent,
        ProfileEvent, RecoveryEvent, SessionEvent,
    },
};

/// The owner, signed in.
fn owner() -> Actor {
    Actor::User {
        user_id: UserId::new(),
        session_id: Some(SessionId::new()),
    }
}

/// An administrator, through the dashboard.
fn admin() -> Actor {
    Actor::Admin {
        user_id: UserId::new(),
        session_id: SessionId::new(),
    }
}

/// An operator, through the CLI.
fn cli() -> Actor {
    Actor::Cli {
        os_user: "root".to_owned(),
        host: "host".to_owned(),
    }
}

/// Support changing an account's handle or display name, renaming one of its
/// passkeys, or removing its picture, tells its owner; the owner doing so does not.
#[test]
fn only_support_renames_notify() {
    for (event, notification) in [
        (
            DomainEvent::Profile(ProfileEvent::HandleChanged {
                old: Personal::Value("ada".to_owned()),
                new: Personal::Value("ada-l".parse().expect("handle")),
            }),
            Notification::HandleChanged,
        ),
        (
            DomainEvent::Profile(ProfileEvent::DisplayNameChanged {
                old: Personal::Value("Ada".to_owned()),
                new: Personal::Value("Ada L.".to_owned()),
            }),
            Notification::DisplayNameChanged,
        ),
        (
            DomainEvent::Passkey(PasskeyEvent::Renamed {
                passkey_id: PasskeyId::new(),
            }),
            Notification::PasskeyRenamed,
        ),
        (
            DomainEvent::Profile(ProfileEvent::PictureRemoved {}),
            Notification::PictureRemoved,
        ),
    ] {
        assert_eq!(event.notification(&owner()), None, "{event:?}");
        let expected = Some(notification);
        for support in [admin(), cli()] {
            assert_eq!(event.notification(&support), expected, "{event:?}");
        }
    }
}

/// Only a primary address that replaced another tells the owner: the first
/// verified address replaced nothing.
#[test]
fn only_a_replaced_primary_notifies() {
    let first = DomainEvent::Email(EmailEvent::PrimaryChanged {
        email_id: EmailId::new(),
        previous_email_id: None,
    });
    assert_eq!(first.notification(&owner()), None);
    let replaced = DomainEvent::Email(EmailEvent::PrimaryChanged {
        email_id: EmailId::new(),
        previous_email_id: Some(EmailId::new()),
    });
    assert_eq!(
        replaced.notification(&owner()),
        Some(Notification::PrimaryEmailChanged)
    );
}

/// A notification is stored under a stable `kind`, with its facts beside it.
#[test]
fn notifications_serialize_by_kind() {
    let stored =
        serde_json::to_value(Notification::AccountSecured { kept: true }).expect("serializes");
    assert_eq!(
        stored,
        serde_json::json!({ "kind": "account_secured", "kept": true })
    );
    let unit = serde_json::to_value(Notification::EmailRemoved).expect("serializes");
    assert_eq!(unit, serde_json::json!({ "kind": "email_removed" }));
}

/// A list of deliveries names the notification an email delivers by the `kind`
/// it reads from the stored payload: each notification's [`Notification::kind`]
/// is that stored spelling, and together they are every kind but `Other`.
#[test]
fn a_notification_s_kind_is_the_one_it_is_stored_under() {
    use crate::{AlertId, AnnouncementId, Provider, admin::NotificationKind};
    let (title, text) = ("Subject".to_owned(), "Text".to_owned());
    let provider = Provider::GitHub;
    let every = [
        Notification::PrimaryEmailChanged,
        Notification::EmailRemoved,
        Notification::AccountSecured { kept: false },
        Notification::Recovered,
        Notification::RecoveryUndone,
        Notification::HandleChanged,
        Notification::DisplayNameChanged,
        Notification::PasskeyRenamed,
        Notification::PictureRemoved,
        Notification::AccountDisabled,
        Notification::AccountEnabled,
        Notification::DeletionScheduled {
            purge_after: chrono::Utc::now(),
        },
        Notification::AccountRestored,
        Notification::NewDeviceSignIn,
        Notification::AppAuthorized,
        Notification::DeviceApproved,
        Notification::PasskeyAdded,
        Notification::PasskeyRemoved,
        Notification::IdentityLinked { provider },
        Notification::IdentityUnlinked { provider },
        Notification::EmailAdded { provider: None },
        Notification::TokenReused,
        Notification::RecoveryStarted,
        Notification::SignedOutBySupport,
        Notification::CompromiseReported,
        Notification::PasskeyCopied,
        Notification::SignInRefused,
        Notification::Announcement {
            announcement_id: AnnouncementId::new(),
            title: title.clone(),
            text: text.clone(),
        },
        Notification::Message {
            title: title.clone(),
            text: text.clone(),
        },
        Notification::AlertRaised {
            alert_id: AlertId::new(),
            title,
            text,
        },
    ];
    for notification in &every {
        let stored = serde_json::to_value(notification).expect("serializes");
        assert_eq!(stored["kind"], notification.kind().as_str());
    }
    let mut kinds: Vec<_> = every.iter().map(Notification::kind).collect();
    kinds.push(NotificationKind::Other);
    assert_eq!(kinds, NotificationKind::ALL);
}

/// Each alerting event, as its actor causes it, with the notification it gives.
#[expect(
    clippy::too_many_lines,
    reason = "One entry per alerting event, so the list reads as the issue's."
)]
fn alerts() -> [(DomainEvent, Actor, Notification); 15] {
    use crate::{
        PasskeyId, Provider, RecoveryId, TokenId,
        events::{GrantRevocation, RevocationReason, SignInFailure},
    };
    use chrono::Utc;
    let passkey_id = PasskeyId::new();
    [
        (
            DomainEvent::Session(SessionEvent::SignedIn {
                session_id: SessionId::new(),
                method: crate::AuthenticationMethod::Passkey,
                inline: None,
                new_device: true,
            }),
            owner(),
            Notification::NewDeviceSignIn,
        ),
        (
            DomainEvent::Grant(GrantEvent::ConsentGranted {
                client_id: "notes".parse().expect("client ID"),
                scopes: vec!["openid".to_owned()],
            }),
            owner(),
            Notification::AppAuthorized,
        ),
        (
            DomainEvent::Grant(GrantEvent::DeviceAuthorized {
                client_id: "notes-cli".parse().expect("client ID"),
                session_id: SessionId::new(),
            }),
            owner(),
            Notification::DeviceApproved,
        ),
        (
            DomainEvent::Passkey(PasskeyEvent::Added { passkey_id }),
            owner(),
            Notification::PasskeyAdded,
        ),
        (
            DomainEvent::Passkey(PasskeyEvent::Removed { passkey_id }),
            admin(),
            Notification::PasskeyRemoved,
        ),
        (
            DomainEvent::Identity(IdentityEvent::Linked {
                provider: Provider::GitHub,
                subject: Personal::Value("1".to_owned()),
            }),
            owner(),
            Notification::IdentityLinked {
                provider: Provider::GitHub,
            },
        ),
        (
            DomainEvent::Identity(IdentityEvent::Unlinked {
                provider: Provider::Google,
            }),
            owner(),
            Notification::IdentityUnlinked {
                provider: Provider::Google,
            },
        ),
        (
            DomainEvent::Email(EmailEvent::Added {
                email_id: EmailId::new(),
                address: Personal::Erased,
                provider: Some(Provider::Google),
            }),
            owner(),
            Notification::EmailAdded {
                provider: Some(Provider::Google),
            },
        ),
        (
            DomainEvent::Grant(GrantEvent::Revoked {
                client_id: "notes".parse().expect("client ID"),
                family_id: TokenId::new(),
                reason: GrantRevocation::RefreshReplay,
            }),
            Actor::Anonymous,
            Notification::TokenReused,
        ),
        (
            DomainEvent::Recovery(RecoveryEvent::Started {
                recovery_id: RecoveryId::new(),
                expires_at: Utc::now(),
                revoke: None,
            }),
            admin(),
            Notification::RecoveryStarted,
        ),
        (
            DomainEvent::Session(SessionEvent::Revoked {
                session_id: SessionId::new(),
                reason: RevocationReason::Admin,
            }),
            admin(),
            Notification::SignedOutBySupport,
        ),
        (
            DomainEvent::Session(SessionEvent::Revoked {
                session_id: SessionId::new(),
                reason: RevocationReason::Operator,
            }),
            cli(),
            Notification::SignedOutBySupport,
        ),
        (
            DomainEvent::Account(AccountEvent::CompromiseReported {
                event_id: crate::EventId::new(),
            }),
            owner(),
            Notification::CompromiseReported,
        ),
        (
            DomainEvent::Session(SessionEvent::SignInFailed {
                method: crate::AuthenticationMethod::Passkey,
                reason: SignInFailure::CounterRegression,
            }),
            Actor::Anonymous,
            Notification::PasskeyCopied,
        ),
        (
            DomainEvent::Session(SessionEvent::SignInFailed {
                method: crate::AuthenticationMethod::Federation,
                reason: SignInFailure::AccountUnavailable,
            }),
            Actor::Anonymous,
            Notification::SignInRefused,
        ),
    ]
}

/// Every alerting event of the owner's or support's is a security notification,
/// emailed to the primary address, or to every verified one for a recovery.
#[test]
fn alerting_events_are_security_notifications() {
    use crate::notifications::Addressees;
    for (event, actor, expected) in alerts() {
        let notification = event.notification(&actor);
        assert_eq!(notification.as_ref(), Some(&expected), "{event:?}");
        assert!(expected.security(), "{expected:?}");
        let addressees = match expected {
            Notification::RecoveryStarted => Addressees::Verified,
            _ => Addressees::Primary,
        };
        assert_eq!(expected.addressees(), addressees, "{expected:?}");
    }
}

/// Signing up and a recovery's link add passkeys, identities and addresses
/// without a session; those steps alert no one, nor does a sign-in from a known
/// browser.
#[test]
fn sessionless_steps_and_known_browsers_alert_no_one() {
    let signing_up = Actor::User {
        user_id: UserId::new(),
        session_id: None,
    };
    let added = DomainEvent::Passkey(PasskeyEvent::Added {
        passkey_id: PasskeyId::new(),
    });
    assert_eq!(added.notification(&signing_up), None);
    assert_eq!(added.notification(&Actor::Anonymous), None);
    let known = DomainEvent::Session(SessionEvent::SignedIn {
        session_id: SessionId::new(),
        method: crate::AuthenticationMethod::Passkey,
        inline: None,
        new_device: false,
    });
    assert_eq!(known.notification(&owner()), None);
}

/// Only announcements, messages and raised alerts are outside the security
/// category: every other notification is about the account itself.
#[test]
fn only_administrators_words_are_outside_security() {
    let outside = [
        Notification::Announcement {
            announcement_id: crate::AnnouncementId::new(),
            title: String::new(),
            text: String::new(),
        },
        Notification::AlertRaised {
            alert_id: crate::AlertId::new(),
            title: String::new(),
            text: String::new(),
        },
        Notification::Message {
            title: String::new(),
            text: String::new(),
        },
    ];
    for notification in outside {
        assert!(!notification.security(), "{notification:?}");
    }
    assert!(Notification::NewDeviceSignIn.security());
}
