//! Reconciliation against a fixture SCIM server, and the mapping's rules.

use super::*;
use crate::{
    deletion::Deletions,
    deliveries::{DeliveryError, OutboundClient, ScimSender},
    tests::{
        TlsListener, key_encryption_keys, operator, reason, register, registration,
        verified_address,
    },
};
use axum::{
    Router,
    body::Bytes,
    extract::{Path, Query, State},
    http::{HeaderMap, StatusCode},
    response::{IntoResponse, Response},
    routing::{get, put},
};
use serde_json::{Value, json};
use sourceorigin_common::{
    AccountStatus, Handle, Personal, UserId,
    admin::ScimDeprovision,
    clients::ClientKind,
    events::{AccountEvent, DomainEvent, GrantEvent},
};
use sourceorigin_database::{Database, InsertScimTarget, ScimAccount, ScimRecipient, ScimResource};
use std::{
    collections::{BTreeMap, HashMap},
    sync::Arc,
};
use tokio::sync::Mutex;

/// The token the fixture server takes.
const TOKEN: &str = "fixture-token";

/// What the fixture SCIM server holds, and how it misbehaves on purpose.
#[derive(Default)]
struct Directory {
    /// Its users, by ID.
    users: BTreeMap<String, Value>,
    /// The ID its next user gets.
    next: u32,
    /// Answers the next create with a 500 after creating the user, as a lost
    /// response would.
    lose_next_create: bool,
    /// Answers the next lookup with no user, as one racing a create would.
    hide_next_lookup: bool,
    /// Refuses every token, as an app whose token was revoked does.
    refuse: bool,
    /// Every request, as `METHOD /path`.
    requests: Vec<String>,
}

/// The fixture server's shared state.
type Shared = Arc<Mutex<Directory>>;

/// A fixture SCIM server on loopback, and the client that reaches it.
struct Fixture {
    /// What it holds.
    directory: Shared,
    /// Its base URL.
    base_url: String,
    /// A client trusting its certificate.
    outbound: OutboundClient,
}

impl Fixture {
    /// Starts one.
    async fn start() -> Self {
        let tcp = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base_url = format!(
            "https://localhost:{}/scim/v2",
            tcp.local_addr().expect("address").port()
        );
        let directory = Shared::default();
        let router = Router::new()
            .route("/scim/v2/Users", get(Self::list).post(Self::create))
            .route(
                "/scim/v2/Users/{id}",
                put(Self::replace).patch(Self::patch).delete(Self::delete),
            )
            .with_state(Arc::clone(&directory));
        let outbound = OutboundClient::local(TlsListener::serve(tcp, router));
        Self {
            directory,
            base_url,
            outbound,
        }
    }

    /// The endpoint, with the fixture's token.
    fn endpoint(&self) -> ScimEndpoint<'_> {
        ScimEndpoint::new(&self.outbound, &self.base_url, TOKEN).expect("endpoint")
    }

    /// The users whose `externalId` is `sub`.
    async fn users_of(&self, sub: UserId) -> Vec<Value> {
        let directory = self.directory.lock().await;
        let sub = sub.to_string();
        (directory.users.values())
            .filter(|user| user["externalId"] == sub.as_str())
            .cloned()
            .collect()
    }

    /// Records the request, and returns its refusal unless it carries the token.
    fn refusal(
        directory: &mut Directory,
        method: &str,
        path: &str,
        headers: &HeaderMap,
    ) -> Option<Response> {
        directory.requests.push(format!("{method} {path}"));
        let bearer = format!("Bearer {TOKEN}");
        let given = headers
            .get("authorization")
            .and_then(|value| value.to_str().ok());
        if directory.refuse || given != Some(bearer.as_str()) {
            return Some(StatusCode::UNAUTHORIZED.into_response());
        }
        None
    }

    /// `GET /Users?filter=externalId eq "…"`.
    async fn list(
        State(directory): State<Shared>,
        Query(query): Query<HashMap<String, String>>,
        headers: HeaderMap,
    ) -> Response {
        let mut directory = directory.lock().await;
        if let Some(refused) = Self::refusal(&mut directory, "GET", "/Users", &headers) {
            return refused;
        }
        let filter = query.get("filter").cloned().unwrap_or_default();
        let wanted = filter
            .strip_prefix("externalId eq \"")
            .and_then(|rest| rest.strip_suffix('"'))
            .unwrap_or_default()
            .to_owned();
        if std::mem::take(&mut directory.hide_next_lookup) {
            return axum::Json(json!({"totalResults": 0, "Resources": []})).into_response();
        }
        let found: Vec<Value> = (directory.users.iter())
            .filter(|(_, user)| user["externalId"] == wanted.as_str())
            .map(|(id, _)| json!({ "id": id }))
            .collect();
        axum::Json(json!({ "totalResults": found.len(), "Resources": found })).into_response()
    }

    /// `POST /Users`: 409 for a `userName` taken.
    async fn create(State(directory): State<Shared>, headers: HeaderMap, body: Bytes) -> Response {
        let mut directory = directory.lock().await;
        if let Some(refused) = Self::refusal(&mut directory, "POST", "/Users", &headers) {
            return refused;
        }
        let user: Value = serde_json::from_slice(&body).expect("JSON");
        if (directory.users.values()).any(|existing| existing["userName"] == user["userName"]) {
            return StatusCode::CONFLICT.into_response();
        }
        directory.next += 1;
        let id = format!("user-{}", directory.next);
        directory.users.insert(id.clone(), user);
        if std::mem::take(&mut directory.lose_next_create) {
            return StatusCode::INTERNAL_SERVER_ERROR.into_response();
        }
        (StatusCode::CREATED, axum::Json(json!({ "id": id }))).into_response()
    }

    /// `PUT /Users/{id}`.
    async fn replace(
        State(directory): State<Shared>,
        Path(id): Path<String>,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let mut directory = directory.lock().await;
        if let Some(refused) = Self::refusal(&mut directory, "PUT", "/Users/{id}", &headers) {
            return refused;
        }
        match directory.users.get_mut(&id) {
            Some(user) => {
                *user = serde_json::from_slice(&body).expect("JSON");
                StatusCode::OK.into_response()
            }
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }

    /// `PATCH /Users/{id}`, applying `replace` and `remove` to top-level
    /// attributes.
    async fn patch(
        State(directory): State<Shared>,
        Path(id): Path<String>,
        headers: HeaderMap,
        body: Bytes,
    ) -> Response {
        let mut directory = directory.lock().await;
        if let Some(refused) = Self::refusal(&mut directory, "PATCH", "/Users/{id}", &headers) {
            return refused;
        }
        let request: Value = serde_json::from_slice(&body).expect("JSON");
        let Some(Value::Object(user)) = directory.users.get_mut(&id) else {
            return StatusCode::NOT_FOUND.into_response();
        };
        for operation in request["Operations"].as_array().expect("operations") {
            let attribute = operation["path"].as_str().expect("path").to_owned();
            match operation["op"].as_str() {
                Some("replace") => {
                    user.insert(attribute, operation["value"].clone());
                }
                Some("remove") => {
                    user.remove(&attribute);
                }
                other => panic!("unexpected operation {other:?}"),
            }
        }
        StatusCode::NO_CONTENT.into_response()
    }

    /// `DELETE /Users/{id}`.
    async fn delete(
        State(directory): State<Shared>,
        Path(id): Path<String>,
        headers: HeaderMap,
    ) -> Response {
        let mut directory = directory.lock().await;
        if let Some(refused) = Self::refusal(&mut directory, "DELETE", "/Users/{id}", &headers) {
            return refused;
        }
        match directory.users.remove(&id) {
            Some(_) => StatusCode::NO_CONTENT.into_response(),
            None => StatusCode::NOT_FOUND.into_response(),
        }
    }
}

/// An active account named Ada, whose primary verified address is
/// `ada@example.com`.
fn ada() -> ScimAccount {
    ScimAccount {
        status: AccountStatus::Active,
        handle: Handle::parse("ada").expect("handle"),
        display_name: "Ada Lovelace".into(),
        email: Some("ada@example.com".into()),
        scopes: None,
    }
}

/// The scopes `text` lists, space-separated.
fn scopes(text: &str) -> Vec<String> {
    text.split_whitespace().map(str::to_owned).collect()
}

/// Without `profile`, the user is named by the account's ID, and without
/// `email` it has no address: only what the scopes release is sent.
#[test]
fn only_granted_scopes_are_released() {
    let sub = UserId::new();
    let bare = ScimUser::for_grant(sub, &ada(), &scopes("openid")).stored();
    assert_eq!(
        bare,
        json!({ "externalId": sub.to_string(), "userName": sub.to_string(), "active": true })
    );
    let full = ScimUser::for_grant(sub, &ada(), &scopes("openid profile email")).stored();
    assert_eq!(
        full,
        json!({
            "externalId": sub.to_string(),
            "userName": "ada",
            "displayName": "Ada Lovelace",
            "name": { "formatted": "Ada Lovelace" },
            "emails": [{ "value": "ada@example.com", "primary": true }],
            "active": true,
        })
    );
}

/// Withdrawing `email`, or the address going, removes `emails`; a rename
/// replaces `userName`; an unchanged user patches nothing.
#[test]
fn patches_remove_what_is_no_longer_released() {
    let sub = UserId::new();
    let granted = scopes("openid profile email");
    let pushed = ScimUser::for_grant(sub, &ada(), &granted);
    let without_email = ScimUser::for_grant(sub, &ada(), &scopes("openid profile"));
    let patch = serde_json::to_value(ScimPatch::between(&pushed, &without_email)).expect("JSON");
    assert_eq!(
        patch["Operations"],
        json!([{ "op": "remove", "path": "emails" }])
    );
    let renamed = ScimAccount {
        handle: Handle::parse("countess").expect("handle"),
        email: None,
        ..ada()
    };
    let patch = ScimPatch::between(&pushed, &ScimUser::for_grant(sub, &renamed, &granted));
    assert_eq!(
        serde_json::to_value(patch).expect("JSON")["Operations"],
        json!([
            { "op": "remove", "path": "emails" },
            { "op": "replace", "path": "userName", "value": "countess" },
        ])
    );
    assert!(ScimPatch::between(&pushed, &pushed).is_empty());
}

/// A create whose response is lost is retried by looking the user up first,
/// so the app ends with one user; a create that conflicts adopts the user the
/// lookup missed.
#[tokio::test]
async fn creates_never_duplicate_a_user() {
    let fixture = Fixture::start().await;
    let endpoint = fixture.endpoint();
    let sub = UserId::new();
    let desired = Desired::Provisioned(ScimUser::for_grant(sub, &ada(), &scopes("profile")));
    fixture.directory.lock().await.lose_next_create = true;
    assert!(matches!(
        endpoint.reconcile(None, &desired).await,
        Err(DeliveryError::Retryable { .. })
    ));
    let Ok(Reconciled::Saved(adopted)) = endpoint.reconcile(None, &desired).await else {
        panic!("adopted");
    };
    assert_eq!(fixture.users_of(sub).await.len(), 1);
    assert_eq!(adopted.remote_id, "user-1");

    let other = UserId::new();
    let desired = Desired::Provisioned(ScimUser::for_grant(other, &ada(), &scopes("openid")));
    fixture.directory.lock().await.users.insert(
        "user-2".into(),
        json!({ "externalId": other.to_string(), "userName": other.to_string() }),
    );
    fixture.directory.lock().await.hide_next_lookup = true;
    let Ok(Reconciled::Saved(adopted)) = endpoint.reconcile(None, &desired).await else {
        panic!("adopted after a conflict");
    };
    assert_eq!(adopted.remote_id, "user-2");
    assert_eq!(fixture.users_of(other).await.len(), 1);
}

/// A known user the app deleted is created again while the account is
/// provisioned, and forgotten as done while it is deprovisioned.
#[tokio::test]
async fn a_missing_user_is_recreated_only_while_provisioned() {
    let fixture = Fixture::start().await;
    let endpoint = fixture.endpoint();
    let sub = UserId::new();
    let user = ScimUser::for_grant(sub, &ada(), &scopes("profile"));
    let gone = ScimResource {
        remote_id: "deleted-out-of-band".into(),
        pushed: user.stored(),
    };
    let renamed = ScimUser::for_grant(sub, &ada(), &scopes("openid"));
    assert!(matches!(
        endpoint
            .reconcile(Some(&gone), &Desired::Provisioned(renamed.clone()))
            .await,
        Ok(Reconciled::Saved(_))
    ));
    assert_eq!(fixture.users_of(sub).await.len(), 1);
    for desired in [Desired::Deactivated(renamed), Desired::Absent] {
        assert_eq!(
            endpoint.reconcile(Some(&gone), &desired).await,
            Ok(Reconciled::Forgotten)
        );
    }
}

/// The SCIM deliveries queued for `fixture`'s target.
async fn queued(database: &Database, fixture: &Fixture) -> usize {
    let mut deliveries = database.deliveries();
    deliveries
        .payloads(&fixture.base_url)
        .await
        .expect("deliveries")
        .len()
}

/// The fixture's one user for `sub`.
async fn only_user(fixture: &Fixture, sub: UserId) -> Value {
    let mut users = fixture.users_of(sub).await;
    assert_eq!(users.len(), 1, "{users:?}");
    users.remove(0)
}

/// End to end through the database: consenting provisions the account, in the
/// consent's transaction or not at all; disabling and enabling it, withdrawing
/// the consent and purging the account each reach the app; a sync queues every
/// account; and an app refusing the token pauses the target.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn provisioning_follows_the_account_lifecycle() {
    let database = Database::test().await;
    let fixture = Fixture::start().await;
    let keys = key_encryption_keys();
    let client = registration(ClientKind::Public, "https://notes.example");
    register(&database, &client).await.expect("client");
    let client = client.id;
    let sealed = ScimToken::new(TOKEN)
        .expect("token")
        .seal(&keys, &client)
        .expect("sealed");
    database
        .scim()
        .set_target(
            &client,
            &InsertScimTarget {
                base_url: &fixture.base_url,
                sealed_token: &sealed,
                deprovision: ScimDeprovision::Deactivate,
            },
        )
        .await
        .expect("target");
    let sub = database.users().insert_named("ada").await;
    verified_address(&database, sub, &format!("{sub}@example.com"), true).await;
    let sender = ScimSender::new(
        fixture.outbound.clone(),
        Arc::clone(&keys),
        database.clone(),
    );
    let recipient = ScimRecipient {
        client_id: client.clone(),
        sub,
    };
    let context = operator().context(&reason());
    let record = async |event: DomainEvent, commit: bool| {
        let mut tx = database.begin().await.expect("transaction");
        match &event {
            DomainEvent::Grant(GrantEvent::ConsentGranted { scopes, .. }) => {
                let consents = &mut tx.oidc();
                consents
                    .save_consent(sub, &client, client.as_str(), scopes)
                    .await
                    .expect("consent");
            }
            DomainEvent::Grant(GrantEvent::ConsentRevoked { .. }) => {
                tx.oidc()
                    .revoke_consents(sub, Some(&client))
                    .await
                    .expect("revoked");
            }
            DomainEvent::Account(AccountEvent::Disabled { .. }) => {
                tx.users()
                    .set_status(sub, AccountStatus::Disabled)
                    .await
                    .expect("disabled");
            }
            DomainEvent::Account(AccountEvent::Enabled {}) => {
                tx.users()
                    .set_status(sub, AccountStatus::Active)
                    .await
                    .expect("enabled");
            }
            _ => {}
        }
        tx.record(&context, Some(sub), event).await.expect("event");
        if commit {
            tx.commit().await.expect("commit");
        }
    };
    let granted = DomainEvent::Grant(GrantEvent::ConsentGranted {
        client_id: client.clone(),
        scopes: scopes("openid profile"),
    });

    record(granted.clone(), false).await;
    assert_eq!(queued(&database, &fixture).await, 0, "rolled back");
    record(granted, true).await;
    assert_eq!(queued(&database, &fixture).await, 1);
    sender.push(&recipient).await.expect("provisioned");
    let user = only_user(&fixture, sub).await;
    assert_eq!(user["active"], true);
    assert!(user["userName"].as_str().expect("name").starts_with("ada-"));
    assert_eq!(user.get("emails"), None, "email was not granted");

    let disabled = DomainEvent::Account(AccountEvent::Disabled {
        reason: Personal::Value("Abuse".to_owned()),
    });
    record(disabled, true).await;
    sender.push(&recipient).await.expect("deactivated");
    assert_eq!(only_user(&fixture, sub).await["active"], false);
    record(DomainEvent::Account(AccountEvent::Enabled {}), true).await;
    sender.push(&recipient).await.expect("reactivated");
    assert_eq!(only_user(&fixture, sub).await["active"], true);

    let revoked = DomainEvent::Grant(GrantEvent::ConsentRevoked {
        client_id: client.clone(),
    });
    record(revoked, true).await;
    sender.push(&recipient).await.expect("revoked");
    let user = only_user(&fixture, sub).await;
    assert_eq!(user["active"], false);
    assert_eq!(user["userName"], sub.to_string(), "profile is withdrawn");
    assert_eq!(user.get("displayName"), None);

    let service = crate::AdminService::new(database.clone(), false);
    let synced = service
        .sync_scim_target(&operator(), &client, reason())
        .await
        .expect("sync");
    assert_eq!(synced, 1, "the account the app holds a user for");

    let before = queued(&database, &fixture).await;
    let mut tx = database.begin().await.expect("transaction");
    let account = Deletions::lock(&mut tx, sub).await.expect("locked");
    Deletions::new(&mut tx, operator().context(&reason()))
        .purge(&account)
        .await
        .expect("purged");
    tx.commit().await.expect("commit");
    assert_eq!(queued(&database, &fixture).await, before + 1);
    sender.push(&recipient).await.expect("deleted");
    assert!(
        fixture.users_of(sub).await.is_empty(),
        "a purge deletes the user"
    );
    let target = database.scim().target(&client).await.expect("read");
    assert_eq!(target.expect("target").provisioned, 0);

    let other = database.users().insert_named("bob").await;
    let mut tx = database.begin().await.expect("transaction");
    tx.oidc()
        .save_consent(other, &client, client.as_str(), &scopes("openid"))
        .await
        .expect("consent");
    tx.commit().await.expect("commit");
    fixture.directory.lock().await.refuse = true;
    let refused = ScimRecipient {
        client_id: client.clone(),
        sub: other,
    };
    assert_eq!(
        sender.push(&refused).await,
        Err(DeliveryError::Permanent(Failure::Status(
            StatusCode::UNAUTHORIZED
        )))
    );
    let target = database.scim().target(&client).await.expect("read");
    let target = target.expect("target");
    assert!(!target.enabled, "paused");
    assert_eq!(target.last_error.as_deref(), Some("HTTP 401"));
}
