//! The export's JSON shape, which downloads keep across releases.
use super::*;
use chrono::TimeZone;
use serde_json::json;
use sourceorigin_common::{
    AccountRef, AnnouncementId, ApiRef, AuthenticationMethod, ClientRef, EmailId, EventId,
    NotificationId, Provider, ResourceId, TokenId,
    admin::{
        DashboardSession, DelegationTerms, IncomingDelegation, OutgoingDelegation, RecoveryPasskey,
        Resource, ResourceAccess, ScopeDefinition,
    },
    clients::ClientKind,
    events::{Browser, Platform, UserAgentFamily},
    notifications::{EmailCategory, NotificationPreference},
    protocol::oauth::GrantType,
    resources::{ClientResource, Delegation, Offer},
};

/// Every section but the events serializes under its documented name and shape.
/// A delegation names its other API, and that API's owner by handle.
#[test]
fn serializes_every_section_in_its_documented_shape() {
    let at = Utc
        .with_ymd_and_hms(2026, 10, 22, 9, 30, 0)
        .single()
        .expect("time");
    let user = UserId::new();
    let passkey = PasskeyId::new();
    let email = EmailId::new();
    let recovery = RecoveryId::new();
    let session = SessionId::new();
    let grant = TokenId::new();
    let registration = TokenId::new();
    let event = EventId::new();
    let picture = PictureId::new();
    let (notification, newer) = (NotificationId::new(), NotificationId::new());
    let announcement = AnnouncementId::new();
    let resource = ResourceId::new();
    let client: ClientId = "notes".parse().expect("client");
    let named = ClientRef {
        id: client.clone(),
        name: Some("Notes".into()),
    };
    let theirs = ApiRef {
        id: ResourceId::new(),
        name: Some("Files API".into()),
    };
    let terms = DelegationTerms {
        owner: Some(AccountRef {
            id: UserId::new(),
            name: Some("bob".parse().expect("handle")),
        }),
        from_description: "Read files".into(),
        to_description: "Read notes".into(),
        sensitive: false,
    };
    let device = UserAgentFamily {
        browser: Browser::Firefox,
        platform: Platform::Linux,
    };
    let ip: std::net::IpAddr = [192, 0, 2, 1].into();
    let project_id = sourceorigin_common::project_names::ProjectId::new();
    let records = Records {
        format: FORMAT,
        version: VERSION,
        exported_at: at,
        profile: Profile {
            id: user,
            handle: "ada".parse().expect("handle"),
            handle_changed_at: Some(at),
            display_name: "Ada".into(),
            status: AccountStatus::Active,
            created_at: at,
            updated_at: at,
            left_usage_statistics_at: Some(at),
        },
        picture: Some(Picture::new(
            StoredPicture {
                id: picture,
                created_at: at,
            },
            b"jpeg",
        )),
        project_names: vec![sourceorigin_common::project_names::ConfirmedProject {
            name: "ada".parse().expect("project name"),
            project_id,
        }],
        handles: vec![HandleHeld::from(StoredHandle {
            handle: "ada".parse().expect("handle"),
            user_id: Some(user),
            claimed_at: at,
            released_at: None,
        })],
        administrator: Some(Administrator { granted_at: at }),
        emails: vec![EmailView {
            id: email,
            address: "ada@example.com".into(),
            verified: true,
            primary: true,
        }],
        passkeys: vec![Passkey {
            id: passkey,
            friendly_name: "Laptop".into(),
            created_at: at,
            last_used_at: None,
            revoked_at: Some(at),
            backup_eligible: Some(true),
            backed_up: Some(false),
        }],
        identities: vec![IdentityRecord {
            provider: Provider::GitHub,
            subject: "1234".into(),
            linked_email: Some("ada@example.com".into()),
            linked_at: at,
            last_login_at: at,
            revoked_at: None,
        }],
        sessions: vec![Session {
            record: SessionRecord {
                id: session,
                authentication_methods: vec![AuthenticationMethod::Passkey],
                authenticated_at: at,
                device: Some(device),
                created_ip: Some(ip),
                last_seen_at: at,
                last_seen_ip: Some(ip),
                passkey_confirmed_at: Some(at),
                passkey_id: Some(passkey),
                expires_at: at,
                revoked_at: None,
                device_of: None,
                clients: vec![client.clone()],
            },
            current: true,
            dashboard: vec![DashboardSession {
                session_id: session,
                signed_in_at: at,
                last_used_at: at,
                expires_at: at,
            }],
        }],
        known_devices: vec![KnownDevice {
            device: Some(device),
            first_seen_at: at,
            last_seen_at: at,
        }],
        consents: vec![Consent {
            implicit: false,
            client: named.clone(),
            audience: "notes".into(),
            scopes: vec!["openid".into()],
        }],
        grants: vec![StoredGrant {
            id: grant,
            client_id: client.clone(),
            audience: "notes".into(),
            scopes: vec!["openid".into(), "offline_access".into()],
            created_at: at,
            revoked_at: None,
        }],
        registration_tokens: vec![admin::RegistrationToken {
            id: registration,
            owner: Some(AccountRef {
                id: user,
                name: Some("ada".parse().expect("handle")),
            }),
            label: "Notes installer".into(),
            remaining_uses: Some(0),
            created_at: at,
            expires_at: at + chrono::Duration::days(1),
            revoked_at: None,
            clients: vec![named.clone()],
        }],
        clients: vec![Client {
            view: OwnedClientView {
                id: client.clone(),
                display_name: "Notes".into(),
                kind: ClientKind::Public,
                redirect_uris: vec!["https://notes.example/callback".into()],
                post_logout_uris: Vec::new(),
                allowed_scopes: vec!["openid".into()],
                resources: vec![ClientResource {
                    resource: "https://notes.example/api".into(),
                    scopes: vec!["notes:read".into()],
                }],
                grant_types: vec![GrantType::AuthorizationCode],
                require_pushed_authorization_requests: false,
                backchannel_logout_uri: None,
                enabled: true,
                suspended_at: None,
                last_used_at: Some(at),
            },
            created_at: at,
            deleted_at: None,
            related_origins: vec![ApprovedOrigin {
                origin: "https://notes.example".parse().expect("origin"),
                client: named.clone(),
                approved_at: at,
            }],
        }],
        resources: vec![ResourceDetail {
            resource: Resource {
                id: resource,
                client: Some(named.clone()),
                identifier: "https://notes.example/api".into(),
                display_name: "Notes API".into(),
                owner: Some(AccountRef {
                    id: user,
                    name: Some("ada".parse().expect("handle")),
                }),
                created_at: at,
                updated_at: at,
            },
            scopes: vec![ScopeDefinition {
                name: "notes:read".into(),
                description: "Read your notes".into(),
                sensitive: false,
            }],
            delegations: vec![IncomingDelegation {
                source: theirs.clone(),
                mapping: Delegation {
                    source: "https://files.example/api".parse().expect("identifier"),
                    from_scope: "files:read".parse().expect("scope"),
                    to_scope: "notes:read".parse().expect("scope"),
                },
                terms: terms.clone(),
                accepted: true,
            }],
            outgoing: vec![OutgoingDelegation {
                target: theirs,
                offer: Offer {
                    target: "https://files.example/api".parse().expect("identifier"),
                    from_scope: "notes:read".parse().expect("scope"),
                    to_scope: "files:read".parse().expect("scope"),
                },
                terms,
                accepted: false,
            }],
            access: vec![ResourceAccess {
                client: named,
                scopes: vec!["notes:read".into()],
                granted_at: at,
            }],
        }],
        recoveries: vec![Recovery::from(admin::Recovery {
            id: recovery,
            started_at: at,
            expires_at: at,
            completed_at: Some(at),
            cancelled_at: None,
            undone_at: None,
            state: RecoveryState::Probation { settles_at: at },
            passkey: Some(RecoveryPasskey {
                id: passkey,
                friendly_name: Some("Laptop".into()),
                active: true,
            }),
        })],
        notifications: vec![
            Notification::from(NotificationRecord {
                id: notification,
                created_at: at,
                read_at: None,
                event_id: Some(event),
                payload: json!({"kind": "account_enabled"}),
            }),
            Notification::from(NotificationRecord {
                id: newer,
                created_at: at,
                read_at: Some(at),
                event_id: None,
                payload: json!({"kind": "from_a_newer_release", "detail": 1}),
            }),
        ],
        announcements: vec![AnnouncementRecord {
            id: announcement,
            subject: "Maintenance".into(),
            body: "Tonight.".into(),
            everyone: true,
            sent_at: at,
        }],
        notification_preferences: vec![NotificationPreference {
            category: EmailCategory::Announcements,
            email: false,
        }],
    };
    assert_eq!(
        records.file_name(),
        "sourceorigin-account-ada-2026-10-22.json"
    );
    let time = "2026-10-22T09:30:00Z";
    assert_eq!(
        serde_json::to_value(&records).expect("export"),
        json!({
            "format": "sourceorigin.account-export",
            "version": VERSION,
            "exported_at": time,
            "profile": {
                "id": user,
                "handle": "ada",
                "handle_changed_at": time,
                "display_name": "Ada",
                "status": "active",
                "created_at": time,
                "updated_at": time,
                "left_usage_statistics_at": time,
            },
            "picture": {
                "id": picture,
                "created_at": time,
                "content_type": "image/jpeg",
                "data": "anBlZw==",
            },
            "project_names": [{"name": "ada", "project_id": project_id}],
            "handles": [{"handle": "ada", "claimed_at": time, "released_at": null}],
            "administrator": {"granted_at": time},
            "emails": [{"id": email, "address": "ada@example.com", "verified": true, "primary": true}],
            "passkeys": [{
                "id": passkey,
                "friendly_name": "Laptop",
                "created_at": time,
                "last_used_at": null,
                "revoked_at": time,
                "backup_eligible": true,
                "backed_up": false,
            }],
            "identities": [{
                "provider": "github",
                "subject": "1234",
                "linked_email": "ada@example.com",
                "linked_at": time,
                "last_login_at": time,
                "revoked_at": null,
            }],
            "sessions": [{
                "id": session,
                "authentication_methods": ["passkey"],
                "authenticated_at": time,
                "device": {"browser": "firefox", "platform": "linux"},
                "created_ip": "192.0.2.1",
                "last_seen_at": time,
                "last_seen_ip": "192.0.2.1",
                "passkey_confirmed_at": time,
                "passkey_id": passkey,
                "expires_at": time,
                "revoked_at": null,
                "device_of": null,
                "clients": ["notes"],
                "current": true,
                "dashboard": [{
                    "session_id": session,
                    "signed_in_at": time,
                    "last_used_at": time,
                    "expires_at": time,
                }],
            }],
            "known_devices": [{
                "device": {"browser": "firefox", "platform": "linux"},
                "first_seen_at": time,
                "last_seen_at": time,
            }],
            "consents": [{"implicit": false, "client": {"id": "notes", "name": "Notes"}, "audience": "notes", "scopes": ["openid"]}],
            "grants": [{
                "id": grant,
                "client_id": "notes",
                "audience": "notes",
                "scopes": ["openid", "offline_access"],
                "created_at": time,
                "revoked_at": null,
            }],
            "registration_tokens": [{
                "id": registration,
                "owner": {"id": user, "name": "ada"},
                "label": "Notes installer",
                "remaining_uses": 0,
                "created_at": time,
                "expires_at": "2026-10-23T09:30:00Z",
                "revoked_at": null,
                "clients": [{"id": "notes", "name": "Notes"}],
            }],
            "clients": [{
                "id": "notes",
                "display_name": "Notes",
                "kind": "public",
                "redirect_uris": ["https://notes.example/callback"],
                "post_logout_uris": [],
                "allowed_scopes": ["openid"],
                "resources": [{
                    "resource": "https://notes.example/api",
                    "scopes": ["notes:read"],
                }],
                "grant_types": ["authorization_code"],
                "require_pushed_authorization_requests": false,
                "backchannel_logout_uri": null,
                "enabled": true,
                "suspended_at": null,
                "last_used_at": time,
                "created_at": time,
                "deleted_at": null,
                "related_origins": [{
                    "origin": "https://notes.example",
                    "client": {"id": "notes", "name": "Notes"},
                    "approved_at": time,
                }],
            }],
            "resources": [{
                "id": resource,
                "client": {"id": "notes", "name": "Notes"},
                "delegations": [{
                    "source_name": "Files API",
                    "source": "https://files.example/api",
                    "from_scope": "files:read",
                    "to_scope": "notes:read",
                    "owner_handle": "bob",
                    "from_description": "Read files",
                    "to_description": "Read notes",
                    "sensitive": false,
                    "accepted": true,
                }],
                "outgoing": [{
                    "target_name": "Files API",
                    "target": "https://files.example/api",
                    "from_scope": "notes:read",
                    "to_scope": "files:read",
                    "owner_handle": "bob",
                    "from_description": "Read files",
                    "to_description": "Read notes",
                    "sensitive": false,
                    "accepted": false,
                }],
                "identifier": "https://notes.example/api",
                "display_name": "Notes API",
                "owner": {"id": user, "name": "ada"},
                "created_at": time,
                "updated_at": time,
                "scopes": [{ "name": "notes:read", "description": "Read your notes", "sensitive": false }],
                "access": [{
                    "client": {"id": "notes", "name": "Notes"},
                    "scopes": ["notes:read"],
                    "granted_at": time,
                }],
            }],
            "recoveries": [{
                "id": recovery,
                "started_at": time,
                "expires_at": time,
                "completed_at": time,
                "passkey_id": passkey,
                "cancelled_at": null,
                "undone_at": null,
                "state": "probation",
                "settles_at": time,
            }],
            "notifications": [{
                "id": notification,
                "created_at": time,
                "read_at": null,
                "event_id": event,
                "kind": "account_enabled",
                "subject": "Your account was enabled again",
                "body": "You can sign in to it again.",
            }, {
                "id": newer,
                "created_at": time,
                "read_at": time,
                "event_id": null,
                "kind": "from_a_newer_release",
                "detail": 1,
                "subject": null,
                "body": null,
            }],
            "announcements": [{
                "id": announcement,
                "subject": "Maintenance",
                "body": "Tonight.",
                "everyone": true,
                "sent_at": time,
            }],
            "notification_preferences": [{"category": "announcements", "email": false}],
        })
    );
}
