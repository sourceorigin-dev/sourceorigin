//! Focused tests for exported vocabulary expansion and identifier syntax.

use super::*;

str_enum! {
    /// Test vocabulary proving downstream macro expansion.
    enum Example {
        /// First value.
        First = "first",
        /// Second value.
        Second = "second",
    }
}

/// Closed vocabularies round-trip every spelling and reject unknown values.
#[test]
fn vocabulary_round_trips() {
    for value in Example::ALL {
        assert_eq!(value.as_str().parse::<Example>(), Ok(value));
        assert_eq!(value.to_string(), value.as_str());
        let json = serde_json::to_string(&value).expect("serialize");
        assert_eq!(
            serde_json::from_str::<Example>(&json).expect("deserialize"),
            value
        );
    }
    assert_eq!(
        "unknown"
            .parse::<Example>()
            .expect_err("unknown")
            .vocabulary,
        "Example"
    );
    serde_json::from_str::<Example>("\"unknown\"").expect_err("should be rejected");
}

str_enum! {
    /// Test vocabulary proving the `else` fallback.
    enum Shade {
        /// Light.
        Light = "light",
        /// Anything else.
        Other = "other",
    } else Other
}

/// A closed vocabulary with an `else` variant reads unknown spellings as it.
#[test]
fn vocabulary_falls_back_to_its_else_variant() {
    assert_eq!("light".parse(), Ok(Shade::Light));
    assert_eq!("teal".parse(), Ok(Shade::Other));
    assert_eq!(Shade::ALL, [Shade::Light, Shade::Other]);
}

open_str_enum! {
    /// Test vocabulary proving open-vocabulary expansion.
    enum OpenExample {
        /// Known value.
        Known = "known",
    }
}

/// Open vocabularies parse known spellings to variants and keep others verbatim.
#[test]
fn open_vocabulary_keeps_unknown_values() {
    assert_eq!(OpenExample::from("known"), OpenExample::Known);
    let other: OpenExample = serde_json::from_str("\"later\"").expect("deserialize");
    assert_eq!(other, OpenExample::Other("later".into()));
    assert_eq!(
        serde_json::to_string(&other).expect("serialize"),
        "\"later\""
    );
    assert_eq!(OpenExample::KNOWN, [OpenExample::Known]);
}

/// IDs accept only canonical `UUIDv7`, preserving syntax diagnostics on malformed text.
#[test]
fn ids_are_canonical_uuid_v7() {
    let id = UserId::new();
    assert_eq!(id.to_string().parse::<UserId>(), Ok(id));
    "00000000-0000-4000-8000-000000000000"
        .parse::<UserId>()
        .expect_err("should be rejected");
    id.to_string()
        .to_uppercase()
        .parse::<UserId>()
        .expect_err("should be rejected");
    let error = "not-a-uuid".parse::<UserId>().expect_err("UUID syntax");
    assert!(std::error::Error::source(&error).is_some());
}

/// Trace IDs read and write exactly 32 lower-case hex digits, never all zero.
#[cfg(feature = "server")]
#[test]
fn trace_ids_are_lower_case_hex() {
    let text = "4bf92f3577b34da6a3ce929d0e0e4736";
    let id: TraceId = text.parse().expect("trace ID");
    assert_eq!(id.to_string(), text);
    assert_eq!(TraceId::from_bytes([0; 16]), None);
    for invalid in [
        "00000000000000000000000000000000",
        "4BF92F3577B34DA6A3CE929D0E0E4736",
        "4bf92f3577b34da6a3ce929d0e0e473",
        "4bf92f3577b34da6a3ce929d0e0e473g",
    ] {
        assert!(invalid.parse::<TraceId>().is_err(), "{invalid}");
    }
}

/// One event of every kind, which [`one_event_per_kind_covers_every_variant`]
/// proves covers every variant of `DomainEvent`.
#[cfg(feature = "events")]
fn one_event_per_kind() -> Vec<events::DomainEvent> {
    use email::NormalizedEmail;
    use events::{
        AccountEvent, AdministratorEvent, AlertEvent, AuditEvent, ClientEvent,
        CodeRedemptionFailure, DeliveryEvent, DomainEvent, EmailEvent, GrantEvent, GrantRevocation,
        HandleEvent, IdentityEvent, InvitationEvent, MessagingEvent, NotificationPreferenceEvent,
        PasskeyEvent, ProfileEvent, RecoveryEvent, RelatedOriginEvent, ResourceEvent,
        RevocationReason, SessionEvent, SignInFailure, SigningKeyChange, SigningKeyEvent,
    };

    let session_id = SessionId::new();
    let passkey_id = PasskeyId::new();
    let client_id: ClientId = "client".parse().expect("client ID");
    let origin: clients::RelatedOrigin = "https://app.example".parse().expect("origin");
    let alert = alerts::Alert::AuditChainBroken(admin::ChainBreak {
        position: 1,
        problem: admin::ChainProblem::EventChanged,
    });
    vec![
        DomainEvent::Account(AccountEvent::Created {
            method: AuthenticationMethod::Passkey,
            invited: false,
        }),
        DomainEvent::Session(SessionEvent::SignedIn {
            session_id,
            method: AuthenticationMethod::Federation,
            inline: None,
            new_device: true,
        }),
        DomainEvent::Session(SessionEvent::SignInFailed {
            method: AuthenticationMethod::Passkey,
            reason: SignInFailure::UnknownAccount,
        }),
        DomainEvent::Session(SessionEvent::Revoked {
            session_id,
            reason: RevocationReason::Logout,
        }),
        DomainEvent::Passkey(PasskeyEvent::Confirmed { session_id }),
        DomainEvent::Passkey(PasskeyEvent::Added { passkey_id }),
        DomainEvent::Passkey(PasskeyEvent::Renamed { passkey_id }),
        DomainEvent::Passkey(PasskeyEvent::Removed { passkey_id }),
        DomainEvent::Identity(IdentityEvent::Linked {
            provider: Provider::GitHub,
            subject: Personal::Value("1".into()),
        }),
        DomainEvent::Identity(IdentityEvent::Unlinked {
            provider: Provider::Google,
        }),
        DomainEvent::Grant(GrantEvent::ConsentGranted {
            client_id: client_id.clone(),
            scopes: vec![],
        }),
        DomainEvent::Resource(ResourceEvent::Registered {
            resource_id: ResourceId::new(),
        }),
        DomainEvent::Resource(ResourceEvent::Updated {
            resource_id: ResourceId::new(),
            change: Some(events::ResourceChange::Renamed),
        }),
        DomainEvent::Resource(ResourceEvent::Binding {
            resource_id: ResourceId::new(),
            client_id: Some(client_id.clone()),
        }),
        DomainEvent::Resource(ResourceEvent::Sensitivity {
            resource_id: ResourceId::new(),
            scope: "files:read".parse().expect("scope"),
            sensitive: true,
        }),
        DomainEvent::Resource(ResourceEvent::Delegation {
            resource_id: ResourceId::new(),
            mapping: resources::Delegation {
                source: "https://notes.example/api".parse().expect("identifier"),
                from_scope: "notes:read".parse().expect("source"),
                to_scope: "files:read".parse().expect("target"),
            },
            revoked: false,
        }),
        DomainEvent::Resource(ResourceEvent::DelegationAnswered {
            resource_id: ResourceId::new(),
            offer: resources::Offer {
                target: "https://files.example/api".parse().expect("identifier"),
                from_scope: "notes:read".parse().expect("source"),
                to_scope: "files:read".parse().expect("target"),
            },
            accepted: true,
        }),
        DomainEvent::Grant(GrantEvent::Exchanged {
            client_id: client_id.clone(),
            source: "https://notes.example/api".into(),
            source_name: Some("Notes API".into()),
            target: "https://files.example/api".into(),
            target_name: Some("Files API".into()),
            actor: protocol::claims::Actor {
                sub: client_id.to_string(),
                act: None,
            },
            scopes: vec!["files:read".into()],
        }),
        DomainEvent::Resource(ResourceEvent::Deleted {
            resource_id: ResourceId::new(),
        }),
        DomainEvent::Resource(ResourceEvent::AccessGranted {
            resource_id: ResourceId::new(),
            client_id: client_id.clone(),
            scopes: vec![],
        }),
        DomainEvent::Resource(ResourceEvent::AccessRevoked {
            resource_id: ResourceId::new(),
            client_id: client_id.clone(),
        }),
        DomainEvent::Grant(GrantEvent::DeviceAuthorized {
            client_id: client_id.clone(),
            session_id: SessionId::new(),
        }),
        DomainEvent::Grant(GrantEvent::ConsentRevoked {
            client_id: client_id.clone(),
        }),
        DomainEvent::Grant(GrantEvent::Issued {
            client_id: client_id.clone(),
            family_id: None,
            scopes: vec![],
        }),
        DomainEvent::Grant(GrantEvent::Revoked {
            client_id: client_id.clone(),
            family_id: TokenId::new(),
            reason: GrantRevocation::RefreshReplay,
        }),
        DomainEvent::Grant(GrantEvent::CodeReplayed {
            client_id: client_id.clone(),
        }),
        DomainEvent::Grant(GrantEvent::CodeRedemptionFailed {
            client_id: client_id.clone(),
            reason: CodeRedemptionFailure::InvalidVerifier,
        }),
        DomainEvent::RegistrationToken(events::RegistrationTokenEvent::Created {
            token_id: TokenId::new(),
        }),
        DomainEvent::RegistrationToken(events::RegistrationTokenEvent::Revoked {
            token_id: TokenId::new(),
        }),
        DomainEvent::Invitation(InvitationEvent::Created {
            invitation_id: Some(TokenId::new()),
            expires_at: chrono::Utc::now(),
        }),
        DomainEvent::Invitation(InvitationEvent::Mailed {
            invitation_id: TokenId::new(),
            recipient: Personal::Value(
                NormalizedEmail::parse("jane@example.com").expect("address"),
            ),
        }),
        DomainEvent::Invitation(InvitationEvent::Redeemed {
            invitation_id: TokenId::new(),
        }),
        DomainEvent::Invitation(InvitationEvent::Revoked {
            invitation_id: TokenId::new(),
        }),
        DomainEvent::Account(AccountEvent::Disabled {
            reason: Personal::Erased,
        }),
        DomainEvent::Account(AccountEvent::Enabled {}),
        DomainEvent::Account(AccountEvent::Viewed {}),
        DomainEvent::Administrator(AdministratorEvent::Granted {}),
        DomainEvent::Administrator(AdministratorEvent::Revoked {}),
        DomainEvent::Session(SessionEvent::DashboardSignedIn { session_id }),
        DomainEvent::Session(SessionEvent::DashboardSignedOut { session_id }),
        DomainEvent::Profile(ProfileEvent::HandleChanged {
            old: Personal::Value("a_b".into()),
            new: Personal::Value(Handle::parse("a-b").expect("handle")),
        }),
        DomainEvent::Profile(ProfileEvent::DisplayNameChanged {
            old: Personal::Value("A B".into()),
            new: Personal::Value("A. B.".into()),
        }),
        DomainEvent::Handle(HandleEvent::ProjectNameConfirmed {
            project_id: project_names::ProjectId::new(),
            name: Personal::Value(Handle::parse("a-b").expect("handle")),
        }),
        DomainEvent::Handle(HandleEvent::Released {
            handle: Personal::Value(Handle::parse("a-b").expect("handle")),
        }),
        DomainEvent::Handle(HandleEvent::Reserved {
            handle: Handle::parse("a-b").expect("handle"),
        }),
        DomainEvent::Handle(HandleEvent::Unreserved {
            handle: Handle::parse("a-b").expect("handle"),
        }),
        DomainEvent::Client(ClientEvent::Registered {
            client_id: client_id.clone(),
            kind: clients::ClientKind::Public,
        }),
        DomainEvent::Client(ClientEvent::Updated {
            client_id: client_id.clone(),
            changed: vec![clients::ClientField::DisplayName],
        }),
        DomainEvent::Client(ClientEvent::Enabled {
            client_id: client_id.clone(),
        }),
        DomainEvent::Client(ClientEvent::Disabled {
            client_id: client_id.clone(),
        }),
        DomainEvent::Client(ClientEvent::Suspended {
            client_id: client_id.clone(),
        }),
        DomainEvent::Client(ClientEvent::SuspensionLifted {
            client_id: client_id.clone(),
        }),
        DomainEvent::Client(ClientEvent::Deleted {
            client_id: client_id.clone(),
        }),
        DomainEvent::Client(ClientEvent::SecretRotated {
            client_id: client_id.clone(),
            previous_expire_at: chrono::Utc::now(),
        }),
        DomainEvent::Client(ClientEvent::RegistrationAccessRevoked {
            client_id: client_id.clone(),
        }),
        DomainEvent::RelatedOrigin(RelatedOriginEvent::Approved {
            client_id: client_id.clone(),
            origin: origin.clone().into(),
        }),
        DomainEvent::RelatedOrigin(RelatedOriginEvent::Removed {
            client_id,
            origin: origin.into(),
        }),
        DomainEvent::Account(AccountEvent::CompromiseReported {
            event_id: EventId::new(),
        }),
        DomainEvent::Recovery(RecoveryEvent::Started {
            recovery_id: RecoveryId::new(),
            expires_at: chrono::Utc::now(),
            revoke: None,
        }),
        DomainEvent::Recovery(RecoveryEvent::Completed {
            recovery_id: RecoveryId::new(),
            passkey_id,
        }),
        DomainEvent::Recovery(RecoveryEvent::Undone {
            recovery_id: RecoveryId::new(),
        }),
        DomainEvent::Email(EmailEvent::Added {
            email_id: EmailId::new(),
            address: Personal::Value(NormalizedEmail::parse("a@example.com").expect("email")),
            provider: None,
        }),
        DomainEvent::Email(EmailEvent::Verified {
            email_id: EmailId::new(),
        }),
        DomainEvent::Email(EmailEvent::PrimaryChanged {
            email_id: EmailId::new(),
            previous_email_id: None,
        }),
        DomainEvent::Email(EmailEvent::Removed {
            email_id: EmailId::new(),
        }),
        DomainEvent::Profile(ProfileEvent::PictureChanged {
            picture_id: PictureId::new(),
        }),
        DomainEvent::Profile(ProfileEvent::PictureRemoved {}),
        DomainEvent::Delivery(DeliveryEvent::Retried {
            delivery_id: DeliveryId::new(),
        }),
        DomainEvent::Delivery(DeliveryEvent::Cancelled {
            delivery_id: DeliveryId::new(),
        }),
        DomainEvent::SigningKey(SigningKeyEvent::Changed {
            key_id: "key".parse().expect("key ID"),
            change: SigningKeyChange::Generated,
        }),
        DomainEvent::Account(AccountEvent::Exported {}),
        DomainEvent::Session(SessionEvent::SignedOutEverywhere {
            notification_id: NotificationId::new(),
        }),
        DomainEvent::Account(AccountEvent::DeletionScheduled {
            purge_after: chrono::Utc::now(),
        }),
        DomainEvent::Account(AccountEvent::Restored {}),
        DomainEvent::Account(AccountEvent::Purged {}),
        DomainEvent::Audit(AuditEvent::HistoryPruned {
            through: 1,
            deleted: 1,
        }),
        DomainEvent::Audit(AuditEvent::ChainVerified(admin::AuditVerification {
            broken: None,
            events_checked: 0,
            checkpoints_checked: 0,
            unsealed: 0,
            anchor: None,
            newest: None,
            latest_checkpoint: None,
            keys: admin::VerificationKeys::Committed,
        })),
        DomainEvent::Messaging(MessagingEvent::AnnouncementSent {
            announcement_id: AnnouncementId::new(),
            recipients: 2,
            essential: true,
        }),
        DomainEvent::Messaging(MessagingEvent::MessageSent {}),
        DomainEvent::Alert(AlertEvent::Raised {
            alert_id: AlertId::new(),
            alert: alert.clone(),
        }),
        DomainEvent::Alert(AlertEvent::Updated {
            alert_id: AlertId::new(),
            alert: alert.clone(),
            status: alerts::AlertStatus::Fixing,
        }),
        DomainEvent::Alert(AlertEvent::Cleared {
            alert_id: AlertId::new(),
            alert,
        }),
        DomainEvent::NotificationPreference(NotificationPreferenceEvent::Changed(
            notifications::NotificationPreference {
                category: notifications::EmailCategory::Announcements,
                email: false,
            },
        )),
        DomainEvent::Account(AccountEvent::UsageStatisticsChanged { included: false }),
    ]
}

/// [`one_event_per_kind`] builds one event of every variant serde knows, each
/// under the kind it is stored as, so the tests that read it cover every event.
#[cfg(feature = "events")]
#[test]
fn one_event_per_kind_covers_every_variant() {
    use events::DomainEvent;
    use serde::Deserialize;

    /// Captures the variant names serde expects when it reads an unknown tag.
    #[derive(Debug)]
    struct Tags(&'static [&'static str]);
    impl fmt::Display for Tags {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            write!(formatter, "{:?}", self.0)
        }
    }
    impl std::error::Error for Tags {}
    impl serde::de::Error for Tags {
        fn custom<T: fmt::Display>(message: T) -> Self {
            panic!("expected an unknown variant, not: {message}")
        }
        fn unknown_variant(_: &str, expected: &'static [&'static str]) -> Self {
            Self(expected)
        }
    }

    let events = one_event_per_kind();
    let mut kinds: Vec<&str> = events.iter().map(DomainEvent::kind).collect();
    for event in events {
        let tagged = serde_json::to_value(&event).expect("serialize");
        assert_eq!(tagged["kind"], event.kind(), "{event:?}");
    }
    let unknown = serde::de::value::MapDeserializer::<_, Tags>::new([("kind", "")].into_iter());
    let Tags(tags) = DomainEvent::deserialize(unknown).expect_err("no variant is tagged \"\"");
    let mut tags = tags.to_vec();
    kinds.sort_unstable();
    tags.sort_unstable();
    assert_eq!(kinds, tags, "one event per variant");
}

/// `DomainEvent::HISTORY_KINDS` lists the kind of every event the security
/// history shows, with the exceptions its documentation names.
#[cfg(feature = "events")]
#[test]
fn history_kinds_are_the_kinds_the_history_shows() {
    let mut shown: Vec<&str> = one_event_per_kind()
        .iter()
        .filter(|event| event.history_entry().is_some())
        .map(events::DomainEvent::kind)
        .filter(|kind| *kind != "grant_revoked")
        .collect();
    let mut listed = events::DomainEvent::HISTORY_KINDS.to_vec();
    shown.sort_unstable();
    listed.sort_unstable();
    assert_eq!(listed, shown);
}

/// An invitation created before invitations could be mailed, stored without its
/// ID, still reads as known.
#[cfg(feature = "events")]
#[test]
fn invitations_created_before_their_id_still_decode() {
    let stored = serde_json::json!({
        "kind": "invitation_created",
        "data": {"expires_at": "2026-11-01T00:00:00Z"},
    });
    let event: events::DomainEvent = serde_json::from_value(stored).expect("decode");
    assert!(matches!(
        event,
        events::DomainEvent::Invitation(events::InvitationEvent::Created {
            invitation_id: None,
            ..
        })
    ));
}

/// A change to an API stored before events said what changed still reads as known.
#[cfg(feature = "events")]
#[test]
fn api_changes_recorded_before_what_changed_still_decode() {
    let resource_id = ResourceId::new();
    let stored = serde_json::json!({
        "kind": "resource_updated",
        "data": {"resource_id": resource_id},
    });
    let event: events::DomainEvent = serde_json::from_value(stored).expect("decode");
    assert_eq!(
        event,
        events::DomainEvent::Resource(events::ResourceEvent::Updated {
            resource_id,
            change: None,
        })
    );
}

/// An announcement's text splits into paragraphs at blank lines, even ones of
/// spaces, and keeps each paragraph's lines, without their trailing spaces.
#[cfg(feature = "admin")]
#[test]
fn announcements_split_into_paragraphs_of_lines() {
    assert_eq!(
        admin::Announcement::paragraphs("\nFirst,  \nstill first.\n \n\n\tSecond.\n"),
        [vec!["First,", "still first."], vec!["\tSecond."]]
    );
    assert_eq!(
        admin::Announcement::paragraphs(" \n"),
        Vec::<Vec<&str>>::new()
    );
}

/// A page and a page size are never zero: `Paging::new` reads a zero page size
/// as one item a page, and decoding refuses a zero page or page size, so neither
/// divides by zero nor underflows. Valid paging keeps its JSON.
#[cfg(feature = "admin")]
#[test]
fn paging_has_no_zero_page_or_page_size() {
    let one_each = admin::Paging::new(None, 5, 0);
    assert_eq!((one_each.pages, one_each.per_page), (5, 1));
    for json in [
        r#"{"page":0,"pages":1,"total":0,"per_page":10}"#,
        r#"{"page":1,"pages":1,"total":0,"per_page":0}"#,
    ] {
        assert!(
            serde_json::from_str::<admin::Paging>(json).is_err(),
            "{json}"
        );
    }
    let paging = admin::Paging::new(Some(2), 120, 50);
    let json = serde_json::to_string(&paging).expect("serialize");
    assert_eq!(json, r#"{"page":2,"pages":3,"total":120,"per_page":50}"#);
    assert_eq!(
        serde_json::from_str::<admin::Paging>(&json).expect("deserialize"),
        paging
    );
}

/// A client's detail, which `client show --json` prints, is the client as the
/// list prints it, with its kind, dates and secrets beside it.
#[cfg(feature = "admin")]
#[test]
fn a_client_detail_extends_the_listed_client() {
    let at = chrono::DateTime::<chrono::Utc>::UNIX_EPOCH;
    let client = admin::Client {
        id: "notes".parse().expect("client ID"),
        display_name: "Notes".to_owned(),
        redirect_uris: vec!["https://notes.example/callback".to_owned()],
        post_logout_uris: Vec::new(),
        allowed_scopes: vec!["openid".to_owned()],
        resources: Vec::new(),
        grant_types: vec![protocol::oauth::GrantType::AuthorizationCode],
        enabled: true,
        trusted: false,
        require_pushed_authorization_requests: false,
        token_endpoint_auth_method: protocol::oauth::ClientAuthMethod::None,
        backchannel_logout_uri: None,
        registration_policy: clients::RegistrationPolicy::Standard,
        owner_id: None,
        created_via: clients::CreatedVia::Cli,
        registration_token_id: None,
        last_used_at: None,
        suspended_at: None,
        deleted_at: None,
    };
    let detail = admin::ClientDetail {
        client: client.clone(),
        kind: clients::ClientKind::Public,
        created_at: at,
        updated_at: at,
        registration_access: false,
        secrets: Vec::new(),
    };
    let listed = serde_json::to_value(&client).expect("serialize");
    let mut shown = serde_json::to_value(&detail).expect("serialize");
    let shown = shown.as_object_mut().expect("an object");
    for extra in [
        "kind",
        "created_at",
        "updated_at",
        "registration_access",
        "secrets",
    ] {
        assert!(shown.remove(extra).is_some(), "{extra}");
    }
    assert_eq!(serde_json::Value::Object(shown.clone()), listed);
    let json = serde_json::to_string(&detail).expect("serialize");
    assert_eq!(
        serde_json::from_str::<admin::ClientDetail>(&json).expect("deserialize"),
        detail
    );
}

/// An invitation is redeemed, revoked, expired or open: the first that applies,
/// so a revoked one, which revoking also expires, reads as revoked.
#[cfg(feature = "admin")]
#[test]
fn an_invitation_state_takes_the_first_that_applies() {
    use admin::InvitationState::{Expired, Open, Redeemed, Revoked};
    let now = chrono::DateTime::<chrono::Utc>::UNIX_EPOCH;
    let (past, future) = (
        now - chrono::Duration::hours(1),
        now + chrono::Duration::hours(1),
    );
    for (expires_at, redeemed_at, revoked_at, state) in [
        (future, Some(past), Some(past), Redeemed),
        (past, None, Some(past), Revoked),
        (now, None, None, Expired),
        (future, None, None, Open),
    ] {
        let invitation = admin::Invitation {
            id: TokenId::new(),
            email: None,
            created_at: past,
            expires_at,
            redeemed_at,
            revoked_at,
        };
        assert_eq!(invitation.state(now), state, "{invitation:?}");
    }
}

/// An ended recovery's standing says why it ended: undone outranks cancelled,
/// and one neither undone nor cancelled expired.
#[cfg(feature = "admin")]
#[test]
fn an_ended_recovery_says_why() {
    use admin::{RecoveryStanding, RecoveryState};
    let (undone, cancelled) = (
        chrono::DateTime::<chrono::Utc>::UNIX_EPOCH,
        chrono::DateTime::<chrono::Utc>::UNIX_EPOCH + chrono::Duration::days(1),
    );
    let recovery = |state, undone_at, cancelled_at| admin::Recovery {
        id: RecoveryId::new(),
        started_at: undone,
        expires_at: undone,
        completed_at: None,
        cancelled_at,
        undone_at,
        state,
        passkey: None,
    };
    for (undone_at, cancelled_at, standing) in [
        (
            Some(undone),
            Some(cancelled),
            RecoveryStanding::Undone(undone),
        ),
        (
            None,
            Some(cancelled),
            RecoveryStanding::Cancelled(cancelled),
        ),
        (None, None, RecoveryStanding::Expired),
    ] {
        assert_eq!(
            recovery(RecoveryState::Ended, undone_at, cancelled_at).standing(),
            standing
        );
    }
    assert_eq!(
        recovery(RecoveryState::Open, None, None).standing(),
        RecoveryStanding::Unused
    );
}

/// Only public addresses pass the shared check, however they are written: an
/// embedded IPv4 address (mapped, NAT64, 6to4) is checked too. A back-channel
/// logout URI on a literal address registers exactly when deliveries could reach
/// it.
#[cfg(feature = "server")]
#[test]
fn only_public_addresses_are_public() {
    use net::PublicAddress;
    let check = |address: &str, public: bool| {
        let ip: std::net::IpAddr = address.parse().expect("address");
        assert_eq!(ip.is_public(), public, "{address}");
        let host: url::Host = match ip {
            std::net::IpAddr::V4(v4) => url::Host::Ipv4(v4),
            std::net::IpAddr::V6(v6) => url::Host::Ipv6(v6),
        };
        let uri = format!("https://{host}/logout");
        match uri.parse::<clients::BackchannelLogoutUri>() {
            Ok(_) => assert!(public, "{uri}"),
            Err(error) => assert!(
                !public && matches!(error, clients::InvalidRedirectUri::Unreachable { .. }),
                "{uri}: {error}"
            ),
        }
    };
    for public in [
        "93.184.215.14",
        "100.63.255.255",
        "100.128.0.0",
        "2606:2800:21f:cb07:6820:80da:af6b:8b2c",
        "64:ff9b::5db8:d70e",
        "2002:5db8:d70e::1",
        "192.0.3.0",
        "192.88.99.3",
        "198.51.101.0",
        "203.0.112.255",
        "100:0:0:2::",
        "2001:200::",
        "2001:db9::",
        "3fff:1000::",
        "5f01::",
    ] {
        check(public, true);
    }
    for refused in [
        "127.0.0.1",
        "10.1.2.3",
        "172.16.0.1",
        "192.168.1.1",
        "169.254.169.254",
        "100.64.0.0",
        "100.127.255.255",
        "0.0.0.0",
        "255.255.255.255",
        "224.0.0.1",
        "::1",
        "::",
        "fd00::1",
        "fe80::1",
        "fec0::1",
        "ff02::1",
        "::ffff:127.0.0.1",
        "::ffff:10.0.0.1",
        "::7f00:1",
        "64:ff9b::a00:1",
        "64:ff9b:1::a00:1",
        "2002:a00:1::1",
        "198.18.0.1",
        "240.0.0.1",
        "192.0.2.1",
        "192.88.99.2",
        "198.51.100.1",
        "203.0.113.1",
        "100:0:0:1::1",
        "2001::1",
        "2001:2::1",
        "2001:1ff:ffff::1",
        "2001:db8::1",
        "3fff:fff:ffff::1",
        "5f00::1",
    ] {
        check(refused, false);
    }
}

/// The default provider lists the hybrid post-quantum key exchange first, so a
/// fresh TLS 1.3 `ClientHello` prefers it and sends its key share first.
#[cfg(feature = "client-spans")]
#[test]
fn tls_clients_offer_the_hybrid_key_exchange_first() {
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    assert_eq!(
        provider.kx_groups.first().map(|group| group.name()),
        Some(rustls::NamedGroup::X25519MLKEM768)
    );
}

/// One event of each group of `DomainEvent`, as `main` stored it before events
/// were grouped.
#[cfg(feature = "events")]
const STORED_EVENTS: [&str; 20] = [
    r#"{"kind":"account_disabled","data":{"reason":{"$personal":"spam"}}}"#,
    r#"{"kind":"signed_in","data":{"session_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f","method":"passkey","inline":{"client_id":"client","origin":{"$personal":"https://app.example"}},"new_device":true}}"#,
    r#"{"kind":"passkey_added","data":{"passkey_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f"}}"#,
    r#"{"kind":"identity_linked","data":{"provider":"github","subject":{"$personal":"1"}}}"#,
    r#"{"kind":"email_added","data":{"email_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f","address":{"$personal":"a@example.com"}}}"#,
    r#"{"kind":"grant_issued","data":{"client_id":"client","family_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f","scopes":["openid"]}}"#,
    r#"{"kind":"invitation_created","data":{"expires_at":"2026-11-01T00:00:00Z"}}"#,
    r#"{"kind":"administrator_granted","data":{}}"#,
    r#"{"kind":"handle_changed","data":{"old":{"$personal":"a_b"},"new":{"$personal":"a-b"}}}"#,
    r#"{"kind":"handle_reserved","data":{"handle":"a-b"}}"#,
    r#"{"kind":"client_updated","data":{"client_id":"client","changed":["display_name"]}}"#,
    r#"{"kind":"resource_access_granted","data":{"resource_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f","client_id":"client","scopes":["read"]}}"#,
    r#"{"kind":"recovery_started","data":{"recovery_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f","expires_at":"2026-11-01T00:00:00Z"}}"#,
    r#"{"kind":"delivery_retried","data":{"delivery_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f"}}"#,
    r#"{"kind":"related_origin_approved","data":{"client_id":"client","origin":{"$personal":"https://app.example"}}}"#,
    r#"{"kind":"audit_chain_verified","data":{"broken":null,"events_checked":3,"checkpoints_checked":1,"unsealed":0,"anchor":null,"newest":null,"latest_checkpoint":null,"keys":"committed"}}"#,
    r#"{"kind":"announcement_sent","data":{"announcement_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f","recipients":2,"essential":true}}"#,
    r#"{"kind":"alert_raised","data":{"alert_id":"0198f7a2-6a4b-7c3d-8e9f-0a1b2c3d4e5f","alert":{"kind":"audit_chain_broken","position":1,"problem":"event_changed"}}}"#,
    r#"{"kind":"notification_preference_changed","data":{"category":"announcements","email":false}}"#,
    r#"{"kind":"signing_key_changed","data":{"key_id":"key","change":"rewrapped"}}"#,
];

/// Each group's event reads the JSON stored before events were grouped and
/// writes it back byte for byte, so stored payloads and the audit chain's hashes
/// still match.
#[cfg(feature = "events")]
#[test]
fn grouped_events_keep_their_stored_json() {
    for json in STORED_EVENTS {
        let event: events::DomainEvent = serde_json::from_str(json).expect(json);
        assert_eq!(serde_json::to_string(&event).expect("serialize"), json);
    }
}

/// A stored event of an unknown kind, or with a field its kind lacks, fails to
/// read with an error that names the kind or the field.
#[cfg(feature = "events")]
#[test]
fn event_decoding_errors_name_the_kind_or_field() {
    let read = |json| serde_json::from_str::<events::DomainEvent>(json).expect_err(json);
    let unknown = read(r#"{"kind":"from_a_newer_release","data":{}}"#).to_string();
    assert!(
        unknown.contains("unknown variant `from_a_newer_release`"),
        "{unknown}"
    );
    let field = read(r#"{"kind":"passkey_added","data":{"passkey":"x"}}"#).to_string();
    assert!(field.contains("missing field `passkey_id`"), "{field}");
}

/// A reference displays by its name, or as deleted, and keeps the JSON keys and
/// values scripts read: its ID, its name, or both, without a name once deleted.
#[cfg(feature = "admin")]
#[test]
fn a_reference_reads_by_name_and_keeps_its_json() {
    use serde_json::json;
    /// A view holding each form.
    #[derive(Serialize)]
    struct View {
        /// Written as its ID.
        owner_id: Option<AccountRef>,
        /// Written as its name.
        #[serde(serialize_with = "AccountRef::name_only")]
        owner_handle: Option<AccountRef>,
        /// Written as both.
        #[serde(flatten, serialize_with = "ClientRef::with_name")]
        client: ClientRef,
        /// Written as nothing.
        #[serde(flatten, serialize_with = "AccountRef::with_name")]
        nobody: Option<AccountRef>,
    }
    let owner = AccountRef {
        id: UserId::new(),
        name: Some("alice".parse().expect("handle")),
    };
    let mut client = ClientRef {
        id: "notes".parse().expect("client ID"),
        name: Some("Notes".into()),
    };
    assert_eq!(
        (owner.to_string(), client.to_string()),
        ("@alice".into(), "Notes".into())
    );
    let view = |client| View {
        owner_id: Some(owner.clone()),
        owner_handle: Some(owner.clone()),
        client,
        nobody: None,
    };
    assert_eq!(
        json!(view(client.clone())),
        json!({"owner_id": owner.id, "owner_handle": "alice", "client_id": "notes", "client_name": "Notes"})
    );
    client.name = None;
    assert_eq!(client.to_string(), "Deleted client");
    assert_eq!(
        json!(view(client)),
        json!({"owner_id": owner.id, "owner_handle": "alice", "client_id": "notes"})
    );
}
