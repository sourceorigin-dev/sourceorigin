//! Focused tests for exported vocabulary expansion and identifier syntax.
#![expect(
    unreachable_pub,
    reason = "The vocabulary macros make their items public, which a test-private enum cannot reach."
)]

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
#[expect(
    clippy::too_many_lines,
    reason = "one literal per event kind, so it grows with `DomainEvent`"
)]
fn one_event_per_kind() -> Vec<events::DomainEvent> {
    use email::NormalizedEmail;
    use events::{
        CodeRedemptionFailure, DomainEvent, GrantRevocation, RevocationReason, SignInFailure,
        SigningKeyChange,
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
        DomainEvent::AccountCreated {
            method: AuthenticationMethod::Passkey,
            invited: false,
        },
        DomainEvent::SignedIn {
            session_id,
            method: AuthenticationMethod::Federation,
            inline: None,
            new_device: true,
        },
        DomainEvent::SignInFailed {
            method: AuthenticationMethod::Passkey,
            reason: SignInFailure::UnknownAccount,
        },
        DomainEvent::SessionRevoked {
            session_id,
            reason: RevocationReason::Logout,
        },
        DomainEvent::PasskeyConfirmed { session_id },
        DomainEvent::PasskeyAdded { passkey_id },
        DomainEvent::PasskeyRenamed { passkey_id },
        DomainEvent::PasskeyRemoved { passkey_id },
        DomainEvent::IdentityLinked {
            provider: Provider::GitHub,
            subject: Personal::Value("1".into()),
        },
        DomainEvent::IdentityUnlinked {
            provider: Provider::Google,
        },
        DomainEvent::ConsentGranted {
            client_id: client_id.clone(),
            scopes: vec![],
        },
        DomainEvent::ResourceRegistered {
            resource_id: ResourceId::new(),
        },
        DomainEvent::ResourceUpdated {
            resource_id: ResourceId::new(),
        },
        DomainEvent::ResourceDeleted {
            resource_id: ResourceId::new(),
        },
        DomainEvent::ResourceAccessGranted {
            resource_id: ResourceId::new(),
            client_id: client_id.clone(),
            scopes: vec![],
        },
        DomainEvent::ResourceAccessRevoked {
            resource_id: ResourceId::new(),
            client_id: client_id.clone(),
        },
        DomainEvent::DeviceAuthorized {
            client_id: client_id.clone(),
            session_id: SessionId::new(),
        },
        DomainEvent::ConsentRevoked {
            client_id: client_id.clone(),
        },
        DomainEvent::GrantIssued {
            client_id: client_id.clone(),
            family_id: None,
            scopes: vec![],
        },
        DomainEvent::GrantRevoked {
            client_id: client_id.clone(),
            family_id: TokenId::new(),
            reason: GrantRevocation::RefreshReplay,
        },
        DomainEvent::CodeReplayed {
            client_id: client_id.clone(),
        },
        DomainEvent::CodeRedemptionFailed {
            client_id: client_id.clone(),
            reason: CodeRedemptionFailure::InvalidVerifier,
        },
        DomainEvent::InvitationCreated {
            invitation_id: Some(TokenId::new()),
            expires_at: chrono::Utc::now(),
        },
        DomainEvent::InvitationMailed {
            invitation_id: TokenId::new(),
            recipient: Personal::Value(
                NormalizedEmail::parse("jane@example.com").expect("address"),
            ),
        },
        DomainEvent::InvitationRedeemed {
            invitation_id: TokenId::new(),
        },
        DomainEvent::InvitationRevoked {
            invitation_id: TokenId::new(),
        },
        DomainEvent::AccountDisabled {
            reason: Personal::Erased,
        },
        DomainEvent::AccountEnabled {},
        DomainEvent::AccountViewed {},
        DomainEvent::AdministratorGranted {},
        DomainEvent::AdministratorRevoked {},
        DomainEvent::DashboardSignedIn { session_id },
        DomainEvent::DashboardSignedOut { session_id },
        DomainEvent::HandleChanged {
            old: Personal::Value("a_b".into()),
            new: Personal::Value(Handle::parse("a-b").expect("handle")),
        },
        DomainEvent::DisplayNameChanged {
            old: Personal::Value("A B".into()),
            new: Personal::Value("A. B.".into()),
        },
        DomainEvent::HandleReleased {
            handle: Personal::Value(Handle::parse("a-b").expect("handle")),
        },
        DomainEvent::HandleReserved {
            handle: Handle::parse("a-b").expect("handle"),
        },
        DomainEvent::HandleUnreserved {
            handle: Handle::parse("a-b").expect("handle"),
        },
        DomainEvent::ClientRegistered {
            client_id: client_id.clone(),
            kind: clients::ClientKind::Public,
        },
        DomainEvent::ClientUpdated {
            client_id: client_id.clone(),
            changed: vec![clients::ClientField::DisplayName],
        },
        DomainEvent::ClientEnabled {
            client_id: client_id.clone(),
        },
        DomainEvent::ClientDisabled {
            client_id: client_id.clone(),
        },
        DomainEvent::ClientSuspended {
            client_id: client_id.clone(),
        },
        DomainEvent::ClientSuspensionLifted {
            client_id: client_id.clone(),
        },
        DomainEvent::ClientDeleted {
            client_id: client_id.clone(),
        },
        DomainEvent::ClientSecretRotated {
            client_id: client_id.clone(),
            previous_expire_at: chrono::Utc::now(),
        },
        DomainEvent::RelatedOriginApproved {
            client_id: client_id.clone(),
            origin: origin.clone().into(),
        },
        DomainEvent::RelatedOriginRemoved {
            client_id,
            origin: origin.into(),
        },
        DomainEvent::CompromiseReported {
            event_id: EventId::new(),
        },
        DomainEvent::RecoveryStarted {
            recovery_id: RecoveryId::new(),
            expires_at: chrono::Utc::now(),
            revoke: None,
        },
        DomainEvent::RecoveryCompleted {
            recovery_id: RecoveryId::new(),
            passkey_id,
        },
        DomainEvent::RecoveryUndone {
            recovery_id: RecoveryId::new(),
        },
        DomainEvent::EmailAdded {
            email_id: EmailId::new(),
            address: Personal::Value(NormalizedEmail::parse("a@example.com").expect("email")),
            provider: None,
        },
        DomainEvent::EmailVerified {
            email_id: EmailId::new(),
        },
        DomainEvent::PrimaryEmailChanged {
            email_id: EmailId::new(),
            previous_email_id: None,
        },
        DomainEvent::EmailRemoved {
            email_id: EmailId::new(),
        },
        DomainEvent::PictureChanged {
            picture_id: PictureId::new(),
        },
        DomainEvent::PictureRemoved {},
        DomainEvent::DeliveryRetried {
            delivery_id: DeliveryId::new(),
        },
        DomainEvent::DeliveryCancelled {
            delivery_id: DeliveryId::new(),
        },
        DomainEvent::SigningKeyChanged {
            key_id: "key".parse().expect("key ID"),
            change: SigningKeyChange::Generated,
        },
        DomainEvent::AccountExported {},
        DomainEvent::SignedOutEverywhere {
            notification_id: NotificationId::new(),
        },
        DomainEvent::AccountDeletionScheduled {
            purge_after: chrono::Utc::now(),
        },
        DomainEvent::AccountRestored {},
        DomainEvent::AccountPurged {},
        DomainEvent::AuditHistoryPruned {
            through: 1,
            deleted: 1,
        },
        DomainEvent::AuditChainVerified(admin::AuditVerification {
            broken: None,
            events_checked: 0,
            checkpoints_checked: 0,
            unsealed: 0,
            anchor: None,
            newest: None,
            latest_checkpoint: None,
            keys: admin::VerificationKeys::Committed,
        }),
        DomainEvent::AnnouncementSent {
            announcement_id: AnnouncementId::new(),
            recipients: 2,
            essential: true,
        },
        DomainEvent::MessageSent {},
        DomainEvent::AlertRaised {
            alert_id: AlertId::new(),
            alert: alert.clone(),
        },
        DomainEvent::AlertUpdated {
            alert_id: AlertId::new(),
            alert: alert.clone(),
            status: alerts::AlertStatus::Fixing,
        },
        DomainEvent::AlertCleared {
            alert_id: AlertId::new(),
            alert,
        },
        DomainEvent::NotificationPreferenceChanged(notifications::NotificationPreference {
            category: notifications::EmailCategory::Announcements,
            email: false,
        }),
        DomainEvent::UsageStatisticsChanged { included: false },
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
        events::DomainEvent::InvitationCreated {
            invitation_id: None,
            ..
        }
    ));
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
        owner_id: None,
        last_used_at: None,
        suspended_at: None,
        deleted_at: None,
    };
    let detail = admin::ClientDetail {
        client: client.clone(),
        kind: clients::ClientKind::Public,
        created_at: at,
        updated_at: at,
        secrets: Vec::new(),
    };
    let listed = serde_json::to_value(&client).expect("serialize");
    let mut shown = serde_json::to_value(&detail).expect("serialize");
    let shown = shown.as_object_mut().expect("an object");
    for extra in ["kind", "created_at", "updated_at", "secrets"] {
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
    ] {
        check(refused, false);
    }
}

/// Every TLS client offers the hybrid post-quantum key exchange first, so a
/// server that takes the offered key share never settles on a classical curve.
#[cfg(feature = "client-spans")]
#[test]
fn tls_clients_offer_the_hybrid_key_exchange_first() {
    let provider = rustls::crypto::aws_lc_rs::default_provider();
    assert_eq!(
        provider.kx_groups.first().map(|group| group.name()),
        Some(rustls::NamedGroup::X25519MLKEM768)
    );
}
