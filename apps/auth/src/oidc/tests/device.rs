//! The device authorization grant: a device's codes, its user's decision on the
//! device page, and what each poll answers.

use super::*;
use crate::oidc::device::UserCode;
use sourceorigin_common::{
    SessionId,
    clients::GrantTypes,
    events::{GrantEvent, SessionEvent},
};
use sourceorigin_database::SessionScope;
use std::net::IpAddr;

/// A scenario whose public client is registered for the device grant and for
/// refresh tokens, sending its requests from an address of its own, so its
/// lookups by user code spend no other scenario's budget.
async fn device_flow(trusted: bool) -> Flow {
    device_flow_of(false, trusted).await
}

/// [`device_flow`], with a confidential client if `confidential`.
async fn device_flow_of(confidential: bool, trusted: bool) -> Flow {
    let mut flow = Flow::new(confidential, trusted).await;
    flow.client.grant_types = GrantTypes::new([GrantType::DeviceCode, GrantType::RefreshToken])
        .expect("the device and refresh grants");
    crate::tests::replace(&flow.app.database, &flow.client)
        .await
        .expect("register the device grant");
    flow.context = RequestContext::from_ip(IpAddr::from(*UserId::new().as_uuid().as_bytes()));
    flow
}

impl Flow {
    /// Starts a device authorization for `scope`, and returns its answer.
    async fn device_authorization(&self, scope: &str) -> Value {
        let fields = [("client_id", self.client.id.as_str()), ("scope", scope)];
        let response = self
            .request(
                Method::POST,
                routes::oidc::DEVICE_AUTHORIZATION,
                &fields,
                self.basic.as_deref(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::OK);
        json(response).await
    }

    /// Polls the token endpoint with `device_code`, as the scenario's client.
    async fn poll(&self, device_code: &str) -> Response {
        let fields = [
            ("grant_type", GrantType::DeviceCode.as_str()),
            ("client_id", self.client.id.as_str()),
            ("device_code", device_code),
        ];
        self.request(
            Method::POST,
            routes::oidc::TOKEN,
            &fields,
            self.basic.as_deref(),
        )
        .await
    }

    /// The error code of a poll with `device_code`.
    async fn poll_error(&self, device_code: &str) -> String {
        let response = self.poll(device_code).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        json(response).await["error"]
            .as_str()
            .expect("an error code")
            .to_owned()
    }

    /// Posts the device page's form: the code typed, and the decision, if any.
    async fn device_page(&self, user_code: &str, decision: Option<&str>) -> Response {
        let fields: Vec<_> = [("user_code", user_code)]
            .into_iter()
            .chain(decision.map(|decision| ("decision", decision)))
            .collect();
        self.request(Method::POST, routes::page::DEVICE, &fields, None)
            .await
    }

    /// Signs a device in with a code its user approves, and returns its tokens.
    async fn signed_in_device(&self) -> Value {
        let started = self.device_authorization(REFRESH_SCOPES).await;
        let user_code = started["user_code"].as_str().expect("user code");
        self.device_page(user_code, Some("approve")).await;
        let device_code = started["device_code"].as_str().expect("device code");
        json(self.poll(device_code).await).await
    }

    /// The active sessions of the scenario's account that are a device's.
    async fn device_sessions(&self) -> Vec<sourceorigin_database::StoredSession> {
        (self.app.database.sessions())
            .list_active_for_user(self.user_id)
            .await
            .expect("sessions")
            .into_iter()
            .filter(|session| session.client_id.is_some())
            .collect()
    }
}

/// A user code is eight letters without vowels, read back whatever its case,
/// dashes and spaces, and nothing else is one.
#[test]
fn user_codes_are_read_as_typed() {
    let code = UserCode::parse("bdfg hjkl").expect("a code");
    assert_eq!(code.to_string(), "BDFG-HJKL");
    assert_eq!(UserCode::parse(" BDFG-HJKL\n"), Some(code));
    for typed in ["", "BDFG-HJK", "BDFG-HJKLM", "ADFG-HJKL", "BDFG_HJKL"] {
        assert_eq!(UserCode::parse(typed), None, "{typed}");
    }
}

/// A device gets its codes, waits while its user decides, is slowed down when it
/// polls too soon, and collects its tokens once: the user approves on the device
/// page, which always names the app first, even a trusted one whose link carried
/// the code, since the link only fills the code in. The device signs in to a
/// session of its own. An approval is collected even by a poll that comes before
/// the interval, and a decision is made once.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_device_signs_in_once_its_user_approves() {
    let flow = device_flow(true).await;
    let started = flow.device_authorization(REFRESH_SCOPES).await;
    let (device_code, user_code) = (
        started["device_code"].as_str().expect("device code"),
        started["user_code"].as_str().expect("user code"),
    );
    assert_eq!(started["expires_in"], 600);
    assert_eq!(started["interval"], 5);
    assert_eq!(started["verification_uri"], format!("{AUTH_ORIGIN}/device"));
    assert_eq!(
        started["verification_uri_complete"],
        format!("{AUTH_ORIGIN}/device?user_code={user_code}")
    );

    assert_eq!(
        flow.poll_error(device_code).await,
        OAuthCode::AuthorizationPending.as_str()
    );
    assert_eq!(
        flow.poll_error(device_code).await,
        OAuthCode::SlowDown.as_str()
    );

    let link = format!("{}?user_code={user_code}", routes::page::DEVICE);
    let form = html(flow.request(Method::GET, &link, &[], None).await).await;
    assert!(form.contains(&format!(r#"value="{user_code}""#)), "{form}");
    assert!(!form.contains(flow.client.display_name.as_str()), "{form}");

    let approval = html(flow.device_page(&user_code.to_lowercase(), None).await).await;
    assert!(
        approval.contains("Sign in to Test app on your device?"),
        "{approval}"
    );
    assert!(
        approval.contains("Only continue if you started this on your own device."),
        "{approval}"
    );
    assert!(flow.device_sessions().await.is_empty());

    let decided = flow.device_page(user_code, Some("approve")).await;
    assert_eq!(decided.status(), StatusCode::OK);
    let decided = html(decided).await;
    assert!(decided.contains("Your device is signed in"), "{decided}");

    let (tokens, claims) = flow.id_token(flow.poll(device_code).await).await;
    assert!(tokens["refresh_token"].is_string(), "{tokens}");
    let device = flow.device_sessions().await.pop().expect("device session");
    assert_eq!(claims["sid"], device.id.to_string());
    assert_eq!(
        claims["acr"],
        Acr::Social.as_str(),
        "an approval can be phished, so the device's tokens are never phishing-resistant"
    );
    assert_eq!(device.client_id.as_ref(), Some(&flow.client.id));
    assert!(device.expires_at > Utc::now() + chrono::Duration::days(29));
    assert_eq!(
        flow.poll_error(device_code).await,
        OAuthCode::InvalidGrant.as_str()
    );
    let events = flow.events().await;
    assert!(
        events.contains(&DomainEvent::Grant(GrantEvent::DeviceAuthorized {
            client_id: flow.client.id.clone(),
            session_id: device.id,
        })),
        "{events:?}"
    );
    let again = flow.device_page(user_code, Some("approve")).await;
    assert_eq!(again.status(), StatusCode::NOT_FOUND);
    let alerts = flow.notifications().await;
    assert_eq!(alerts, [Notification::DeviceApproved], "one alert");
}

/// A device is told when its user refused, and when its code expired before
/// they decided.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_refused_or_expired_device_code_says_so() {
    let flow = device_flow(false).await;
    let refused = flow.device_authorization(Scope::OpenId.as_str()).await;
    let user_code = refused["user_code"].as_str().expect("user code");
    let decided = html(flow.device_page(user_code, Some("deny")).await).await;
    assert!(decided.contains("Sign-in cancelled"), "{decided}");
    assert_eq!(
        flow.poll_error(refused["device_code"].as_str().expect("device code"))
            .await,
        OAuthCode::AccessDenied.as_str()
    );
    assert!(flow.device_sessions().await.is_empty());

    let expired = flow.device_authorization(Scope::OpenId.as_str()).await;
    flow.app
        .database
        .oidc()
        .expire_device_authorizations(&flow.client.id)
        .await
        .expect("expire");
    assert_eq!(
        flow.poll_error(expired["device_code"].as_str().expect("device code"))
            .await,
        OAuthCode::ExpiredToken.as_str()
    );
    let page = flow
        .device_page(expired["user_code"].as_str().expect("user code"), None)
        .await;
    assert_eq!(page.status(), StatusCode::NOT_FOUND);
}

/// A device's sign-in counts its app's steps, as a browser's does, naming no
/// account: its code requested, the request shown, then the decision.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn each_step_of_a_device_sign_in_is_counted() {
    let analytics = sourceorigin_telemetry::analytics::AnalyticsCapture::start();
    let flow = device_flow(false).await;
    for decision in ["approve", "deny"] {
        let started = flow.device_authorization(Scope::OpenId.as_str()).await;
        let user_code = started["user_code"].as_str().expect("user code");
        flow.device_page(user_code, None).await;
        flow.device_page(user_code, Some(decision)).await;
    }
    let rows = analytics.rows("authorization_steps");
    let steps: Vec<&str> = rows
        .iter()
        .map(|row| row["step"].as_str().expect("a step"))
        .collect();
    assert_eq!(
        steps,
        [
            "requested",
            "consent",
            "authorized",
            "requested",
            "consent",
            "denied"
        ]
    );
    for row in &rows {
        assert_eq!(row["client"], flow.client.id.as_str());
        let columns: Vec<_> = row.as_object().expect("a row").keys().collect();
        assert_eq!(columns, ["client", "step"]);
    }
}

/// An account that left usage statistics counts only its device's request for
/// a code, which comes from the device and names nobody.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn an_account_that_left_usage_statistics_counts_only_its_devices_request() {
    let analytics = sourceorigin_telemetry::analytics::AnalyticsCapture::start();
    let flow = device_flow(false).await;
    let left = flow
        .app
        .database
        .users()
        .set_analytics_included(flow.user_id, false)
        .await;
    assert!(left.expect("left"));
    let started = flow.device_authorization(Scope::OpenId.as_str()).await;
    let user_code = started["user_code"].as_str().expect("user code");
    for decision in [None, Some("approve")] {
        let page = flow.device_page(user_code, decision).await;
        assert_eq!(page.status(), StatusCode::OK);
    }
    let polled = flow
        .poll(started["device_code"].as_str().expect("device code"))
        .await;
    assert_eq!(polled.status(), StatusCode::OK);
    let rows = analytics.rows("authorization_steps");
    let steps: Vec<&str> = rows
        .iter()
        .map(|row| row["step"].as_str().expect("a step"))
        .collect();
    assert_eq!(steps, ["requested"]);
}

/// Only a client registered for the device grant starts a device authorization,
/// and only the client that started one polls it.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn device_codes_belong_to_their_client_and_grant() {
    let flow = device_flow(false).await;
    let other = Flow::new(false, false).await;
    let fields = [
        ("client_id", other.client.id.as_str()),
        ("scope", Scope::OpenId.as_str()),
    ];
    let refused = other
        .request(
            Method::POST,
            routes::oidc::DEVICE_AUTHORIZATION,
            &fields,
            None,
        )
        .await;
    assert_eq!(refused.status(), StatusCode::BAD_REQUEST);
    assert_eq!(
        json(refused).await["error"],
        OAuthCode::UnauthorizedClient.as_str()
    );

    let started = flow.device_authorization(Scope::OpenId.as_str()).await;
    let device_code = started["device_code"].as_str().expect("device code");
    assert_eq!(
        other.poll_error(device_code).await,
        OAuthCode::InvalidGrant.as_str()
    );
    assert_eq!(
        flow.poll_error(device_code).await,
        OAuthCode::AuthorizationPending.as_str()
    );
}

/// A device's session and the browser that approved it end apart: signing out
/// every session but the device's, so the browser's, leaves the device
/// refreshing, and signing the device out leaves the browser signed in.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_device_and_its_approving_browser_sign_out_apart() {
    let mut flow = device_flow(false).await;
    let started = flow.device_authorization(REFRESH_SCOPES).await;
    let user_code = started["user_code"].as_str().expect("user code");
    flow.device_page(user_code, Some("approve")).await;
    let tokens = json(
        flow.poll(started["device_code"].as_str().expect("device code"))
            .await,
    )
    .await;
    let device = flow.device_sessions().await.pop().expect("device session");
    let (database, user_id) = (flow.app.database.clone(), flow.user_id);
    let end = async |scope: SessionScope| {
        let mut tx = database.begin().await.expect("transaction");
        let context = RequestContext::TEST.actor(Actor::Anonymous);
        tx.revoke_sessions(&context, user_id, scope, &RevocationReason::UserRevoked)
            .await
            .expect("sessions end");
        tx.commit().await.expect("commit");
    };

    end(SessionScope::AllExcept(device.id)).await;
    let refreshed = flow
        .refresh(tokens["refresh_token"].as_str().expect("refresh token"))
        .await;
    assert_eq!(refreshed.status(), StatusCode::OK);
    let rotated = json(refreshed).await;

    flow.sign_in_again(AuthenticationMethod::Passkey).await;
    end(SessionScope::One(device.id)).await;
    Flow::assert_invalid_grant(
        flow.refresh(rotated["refresh_token"].as_str().expect("rotated token"))
            .await,
    )
    .await;
    let page = flow
        .request(Method::GET, routes::page::DEVICE, &[], None)
        .await;
    assert_eq!(page.status(), StatusCode::OK, "the browser stays signed in");
}

/// A device stays signed in while it refreshes its tokens at least every 30
/// days, whether its client rotates its refresh token or keeps it, and for a
/// year from its approval at most: then its user approves it again.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_device_stays_signed_in_while_it_refreshes_for_a_year_at_most() {
    for confidential in [false, true] {
        let flow = device_flow_of(confidential, true).await;
        let started = flow.device_authorization(REFRESH_SCOPES).await;
        let user_code = started["user_code"].as_str().expect("user code");
        flow.device_page(user_code, Some("approve")).await;
        let device_code = started["device_code"].as_str().expect("device code");
        let tokens = json(flow.poll(device_code).await).await;
        let mut token = tokens["refresh_token"]
            .as_str()
            .expect("refresh token")
            .to_owned();
        let device = flow.device_sessions().await.pop().expect("device session");
        let age = async || {
            let mut sessions = flow.app.database.sessions();
            sessions.age(device.id, 29).await.expect("age the session");
        };

        for month in 1..=12 {
            age().await;
            let refreshed = flow.refresh(&token).await;
            assert_eq!(refreshed.status(), StatusCode::OK, "month {month}");
            let refreshed = json(refreshed).await;
            assert_eq!(refreshed["refresh_token"].is_string(), !confidential);
            if let Some(rotated) = refreshed["refresh_token"].as_str() {
                rotated.clone_into(&mut token);
            }
        }
        let renewed = flow.device_sessions().await.pop().expect("device session");
        let left = renewed.expires_at - Utc::now();
        assert_eq!(
            left.num_days(),
            365 - 12 * 29 - 1,
            "a year from its approval"
        );

        age().await;
        Flow::assert_invalid_grant(flow.refresh(&token).await).await;
    }
}

/// Removing an app's access stops a device its user approved that has not
/// collected its tokens yet, even a trusted app's, which no consent check stops.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn removing_the_app_stops_an_approved_device() {
    let flow = device_flow(true).await;
    let started = flow.device_authorization(REFRESH_SCOPES).await;
    let user_code = started["user_code"].as_str().expect("user code");
    flow.device_page(user_code, Some("approve")).await;
    let service = crate::account::AccountService::new(flow.app.database.clone());
    let owner = flow.owner().await;
    service
        .remove_app(&crate::account::Subject::from(owner), &flow.client.id)
        .await
        .expect("remove");
    assert_eq!(
        flow.poll_error(started["device_code"].as_str().expect("device code"))
            .await,
        OAuthCode::ExpiredToken.as_str()
    );
}

/// A device whose user withdrew consent after approving it is refused at every
/// poll, and none of them changes anything: the authorization stays approved, so
/// the next poll gives the same answer, and the device's session neither starts
/// nor lists the app among those holding its tokens.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn polls_after_consent_was_withdrawn_change_nothing() {
    let flow = device_flow(false).await;
    let started = flow.device_authorization(REFRESH_SCOPES).await;
    let user_code = started["user_code"].as_str().expect("user code");
    flow.device_page(user_code, Some("approve")).await;
    let approved = flow.device_sessions().await.pop().expect("device session");
    (flow.app.database.oidc())
        .revoke_consents(flow.user_id, Some(&flow.client.id))
        .await
        .expect("withdraw");
    let device_code = started["device_code"].as_str().expect("device code");
    for poll in 1..=2 {
        let refused = flow.poll(device_code).await;
        assert_eq!(refused.status(), StatusCode::BAD_REQUEST, "poll {poll}");
        let refused = json(refused).await;
        assert_eq!(
            refused["error"],
            OAuthCode::InvalidGrant.as_str(),
            "poll {poll}"
        );
        assert_eq!(
            refused["error_description"], "the user withdrew consent for this application",
            "poll {poll}"
        );
    }
    let device = flow.device_sessions().await.pop().expect("device session");
    assert_eq!(device.expires_at, approved.expires_at, "not started");
    let listed = (flow.app.database.sessions())
        .is_inline_for(device.id, &flow.client.id)
        .await
        .expect("the session's clients");
    assert!(!listed, "the app is not among the session's clients");
}

/// A device is signed out when its app revokes its refresh token, and when its
/// user removes the app: its session is the app's alone, so it is not left
/// listed among the user's devices with nothing to sign in with. Other accounts'
/// devices stay signed in to the app.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_device_signs_out_with_its_app() {
    let flow = device_flow(false).await;
    let tokens = flow.signed_in_device().await;
    let token = tokens["refresh_token"].as_str().expect("refresh token");
    let fields = [("token", token), ("client_id", flow.client.id.as_str())];
    let revoked = (flow.request(Method::POST, routes::oidc::REVOKE, &fields, None)).await;
    assert_eq!(revoked.status(), StatusCode::OK);
    assert!(
        flow.device_sessions().await.is_empty(),
        "revoking signs it out"
    );

    flow.signed_in_device().await;
    assert_eq!(flow.device_sessions().await.len(), 1);
    let database = &flow.app.database;
    let other = Browser::new_account(database).await;
    let ends = Utc::now() + chrono::Duration::hours(1);
    (database.sessions())
        .insert_for_device(SessionId::new(), other.session_id, &flow.client.id, ends)
        .await
        .expect("insert")
        .expect("another account's device");
    let service = crate::account::AccountService::new(database.clone());
    let owner = crate::account::Subject::from(flow.owner().await);
    (service.remove_app(&owner, &flow.client.id))
        .await
        .expect("remove");
    assert!(
        flow.device_sessions().await.is_empty(),
        "removing signs it out"
    );
    let kept = (database
        .sessions()
        .list_active_for_user(other.user_id)
        .await)
        .expect("sessions");
    assert_eq!(kept.len(), 2, "the other account's device is kept");
}

/// Deleting an app signs out the devices that signed in to it, as removing it
/// from an account does. The account's history says its device signed out, by
/// the app, so it never names whoever deleted it, and the deleted app is sent no
/// logout token.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_device_signs_out_when_its_app_is_deleted() {
    let mut flow = device_flow(false).await;
    let uri = "https://deleted-device-app.example/backchannel-logout";
    flow.client.backchannel_logout_uri = Some(uri.parse().expect("logout URI"));
    crate::tests::replace(&flow.app.database, &flow.client)
        .await
        .expect("register the logout URI");
    flow.signed_in_device().await;
    let devices = flow.device_sessions().await;
    assert_eq!(devices.len(), 1);
    let client_id = flow.client.id.clone();
    crate::tests::change(&flow.app.database, async |registry| {
        registry.delete(&client_id).await
    })
    .await
    .expect("delete");
    assert!(
        flow.device_sessions().await.is_empty(),
        "deleting signs it out"
    );
    let signed_out = DomainEvent::Session(SessionEvent::Revoked {
        session_id: devices[0].id,
        reason: RevocationReason::RelyingPartyLogout {
            client_id: client_id.clone(),
        },
    });
    let history = (flow.app.database.events())
        .history_for_user(flow.user_id, 100)
        .await
        .expect("history");
    let stored = history
        .iter()
        .find(|stored| stored.event.known() == Some(&signed_out))
        .expect("recorded");
    assert_eq!(stored.actor.known(), Some(&Actor::Client { client_id }));
    let queued = (flow.app.database.deliveries()).payloads(uri).await;
    assert!(
        queued.expect("deliveries").is_empty(),
        "a logout was queued"
    );
}

/// A deletion locks a device's account before its family, as the app's logout of
/// the device does, so the two never deadlock. Here a transaction holds the
/// device's family while the deletion, then the app's logout naming the device's
/// session in its `id_token_hint`, queue for it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn deletion_and_an_rp_logout_never_deadlock() {
    let flow = device_flow(false).await;
    let tokens = flow.signed_in_device().await;
    let hint = tokens["id_token"].as_str().expect("ID token").to_owned();
    let database = flow.app.database.clone();
    let grants = database.tokens().list_for_user(flow.user_id).await;
    let family = grants.expect("grants")[0].id;

    let mut holder = database.begin().await.expect("transaction");
    holder
        .tokens()
        .lock_family(family)
        .await
        .expect("hold the device's family");
    let client = flow.client.id.clone();
    let deletion = tokio::spawn({
        let database = database.clone();
        async move {
            crate::tests::change(&database, async |registry| registry.delete(&client).await).await
        }
    });
    holder.until_blocked(1).await;
    let app = Flow {
        cookie: String::new(),
        ..flow.clone()
    };
    let logout =
        tokio::spawn(async move { app.log_out(&[("id_token_hint", &hint)]).await.status() });
    holder.until_blocked(2).await;
    holder.commit().await.expect("commit");
    deletion.await.expect("task").expect("deletion");
    assert_eq!(logout.await.expect("task"), StatusCode::SEE_OTHER);
}

/// A device's approval waits for its app's deletion, so the deletion never misses
/// a device that signs in meanwhile. Here a transaction holds the client while the
/// deletion, then the approval, queue: the approval is refused, and no device is signed
/// in.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "requires TEST_DATABASE_URL"]
async fn a_device_approved_during_its_apps_deletion_is_refused() {
    let flow = device_flow(false).await;
    let database = flow.app.database.clone();
    let started = flow.device_authorization(REFRESH_SCOPES).await;
    let user_code = started["user_code"].as_str().expect("user code").to_owned();

    let mut holder = database.begin().await.expect("transaction");
    let client = flow.client.id.clone();
    let locked = holder.oidc().lock_client(&client).await;
    locked.expect("client");
    let deletion = tokio::spawn({
        let database = database.clone();
        async move {
            crate::tests::change(&database, async |registry| registry.delete(&client).await).await
        }
    });
    holder.until_blocked(1).await;
    let approval = tokio::spawn({
        let flow = flow.clone();
        async move { flow.device_page(&user_code, Some("approve")).await.status() }
    });
    holder.until_blocked(2).await;
    holder.commit().await.expect("commit");
    deletion.await.expect("task").expect("deletion");
    assert_eq!(approval.await.expect("task"), StatusCode::NOT_FOUND);
    assert!(
        flow.device_sessions().await.is_empty(),
        "a device signed in"
    );
}

/// Reporting a device's approval as not the owner's withdraws the consent it
/// saved, as reporting any consent does: the app asks again before it signs the
/// owner in, rather than getting a code with no screen.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn reporting_a_device_approval_withdraws_its_consent() {
    let mut flow = device_flow(false).await;
    flow.client.grant_types = GrantTypes::new([
        GrantType::AuthorizationCode,
        GrantType::RefreshToken,
        GrantType::DeviceCode,
    ])
    .expect("the code, refresh and device grants");
    crate::tests::replace(&flow.app.database, &flow.client)
        .await
        .expect("register the code grant");
    flow.signed_in_device().await;
    let approval = (flow.app.database.events())
        .history_for_user(flow.user_id, 100)
        .await
        .expect("history")
        .into_iter()
        .find(|stored| {
            matches!(
                stored.event.known(),
                Some(DomainEvent::Grant(GrantEvent::DeviceAuthorized { .. }))
            )
        })
        .expect("the approval's entry");
    crate::account::AccountService::new(flow.app.database.clone())
        .report(&flow.owner().await, approval.id)
        .await
        .expect("This wasn't me");
    let silent = flow
        .authorize(REFRESH_SCOPES, Some(Prompt::None.as_str()))
        .await;
    assert_eq!(
        parameter(&flow.client_redirect(&silent), "error"),
        OAuthCode::ConsentRequired.as_str()
    );
}

/// Guessing user codes is throttled: a browser's lookups are counted, whatever
/// they find, and refused past ten a minute, each refusal a `throttled` row.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn guessing_user_codes_is_throttled() {
    let flow = device_flow(false).await;
    let analytics = sourceorigin_telemetry::analytics::AnalyticsCapture::start();
    for _ in 0..10 {
        let guess = flow.device_page("BCDF-GHJK", None).await;
        assert_eq!(guess.status(), StatusCode::NOT_FOUND);
    }
    let throttled = flow.device_page("BCDF-GHJK", None).await;
    assert_eq!(throttled.status(), StatusCode::TOO_MANY_REQUESTS);
    assert!(
        html(throttled).await.contains("Too many codes tried."),
        "the page says why"
    );
    assert_eq!(
        analytics.rows("throttled"),
        [serde_json::json!({"category": "device"})]
    );
}
