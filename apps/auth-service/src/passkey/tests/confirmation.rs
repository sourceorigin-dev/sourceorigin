//! Browser binding, session confirmation and admin proofs, from a handoff or the
//! dashboard's own page.

use super::*;
use crate::{
    config::PasskeyConfig,
    security::{Cached, SessionError},
};
use axum::{Json, extract::State, response::IntoResponse};
use sourceorigin_common::{
    config::Origin,
    events::{PasskeyEvent, RevocationReason, SessionEvent},
};

/// Checks browser binding, and that a passkey confirmation belongs to one session,
/// counts from its own time and is required only where an action needs it.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
#[expect(
    clippy::too_many_lines,
    reason = "Keep one session's confirmation lifecycle in a single scenario."
)]
async fn ceremonies_require_browser_binding_and_confirmation_belongs_to_one_session() {
    let mut fixture = Fixture::new().await;
    let (started, _) = fixture
        .start(
            "/webauthn/authenticate/start",
            "",
            json!({"handle":fixture.username}),
        )
        .await;
    let assertion = fixture.assertion(&started);
    let body = json!({"ceremony_id":started["ceremony_id"],"credential":assertion});
    for cookies in [
        String::new(),
        format!(
            "{}={}",
            BrowserCookie::Ceremony.as_str(),
            Secret::generate().expect("browser secret").encoded()
        ),
    ] {
        let response = fixture
            .request(
                "/webauthn/authenticate/finish",
                Method::POST,
                &cookies,
                body.clone(),
            )
            .await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        assert!(response.headers().get(header::SET_COOKIE).is_none());
    }
    let signed_in = fixture.login().await;
    fixture
        .start("/account/passkeys/enroll/start", &signed_in, json!({}))
        .await;
    let Browser {
        session_id,
        cookie: social,
        ..
    } = fixture.social_sign_in().await;
    security::tests::assert_step_up_required(
        fixture
            .request(
                routes::passkey::ENROLL_START,
                Method::POST,
                &social,
                json!({}),
            )
            .await,
    )
    .await;
    let refused = fixture.revoke(&social, fixture.key_id).await;
    assert!(
        matches!(
            refused,
            Err(AccountError::Owner(SessionError::StepUpRequired { .. }))
        ),
        "removing needs a confirmation: {refused:?}"
    );
    let subject = Subject::from(fixture.owner(&social).await);
    AccountService::new(fixture.database().clone())
        .rename_passkey(&subject, fixture.key_id, "Renamed".into())
        .await
        .expect("renaming needs no confirmation");
    let (started, browser) = fixture
        .start("/account/passkeys/confirm/start", &social, json!({}))
        .await;
    let assertion = fixture.assertion(&started);
    let response = fixture
        .request(
            "/account/passkeys/confirm/finish",
            Method::POST,
            &format!("{signed_in}; {browser}"),
            json!({"ceremony_id":started["ceremony_id"],"credential":assertion}),
        )
        .await;
    assert_eq!(
        response.status(),
        StatusCode::BAD_REQUEST,
        "confirmation is bound to the initiating session"
    );
    let (started, browser) = fixture
        .start("/account/passkeys/confirm/start", &social, json!({}))
        .await;
    let assertion = fixture.assertion(&started);
    let response = fixture
        .request(
            "/account/passkeys/confirm/finish",
            Method::POST,
            &format!("{social}; {browser}"),
            json!({"ceremony_id":started["ceremony_id"],"credential":assertion}),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    let stale = social;
    let social = Fixture::cookie(&response);
    assert!(fixture.session(&stale).await.is_none());
    assert_eq!(
        fixture.session(&social).await.expect("same session").id,
        session_id
    );
    assert_eq!(
        fixture.events().await.first(),
        Some(&DomainEvent::Passkey(PasskeyEvent::Confirmed {
            session_id
        }))
    );
    let confirming = fixture.app.database.sessions().passkey(session_id).await;
    assert_eq!(confirming.expect("passkey"), Some(fixture.key_id));
    let confirmed_at = || async {
        fixture
            .app
            .database
            .sessions()
            .find_active_by_id(session_id)
            .await
            .expect("lookup")
            .expect("session")
            .passkey_confirmed_at
            .expect("confirmed")
    };
    let confirmed = confirmed_at().await;
    let (started, browser) = fixture
        .start("/account/passkeys/enroll/start", &social, json!({}))
        .await;
    fixture
        .app
        .database
        .sessions()
        .confirm_passkey(
            session_id,
            PasskeyId::new(),
            confirmed - chrono::Duration::hours(1),
        )
        .await
        .expect("stale confirmation");
    let credential = fixture.credential(&started);
    let response = fixture
        .request(
            "/account/passkeys/enroll/finish",
            Method::POST,
            &format!("{social}; {browser}"),
            json!({"ceremony_id":started["ceremony_id"],"friendly_name":"Second","credential":credential}),
        )
        .await;
    assert_eq!(response.status(), StatusCode::NO_CONTENT);
    fixture
        .app
        .database
        .sessions()
        .confirm_passkey(session_id, PasskeyId::new(), confirmed)
        .await
        .expect("restore confirmation");
    fixture.social_sign_in().await;
    fixture
        .revoke(&social, fixture.key_id)
        .await
        .expect("removed");
    assert_eq!(confirmed_at().await, confirmed);
    let events = fixture.events().await;
    let removed = events
        .iter()
        .position(|event| {
            *event
                == DomainEvent::Passkey(PasskeyEvent::Removed {
                    passkey_id: fixture.key_id,
                })
        })
        .expect("removal recorded");
    let mut revoked: Vec<_> = events[..removed]
        .iter()
        .map(|event| match event {
            DomainEvent::Session(SessionEvent::Revoked {
                session_id,
                reason: RevocationReason::CredentialRemoved,
            }) => *session_id,
            event => panic!("unexpected {event:?}"),
        })
        .collect();
    revoked.dedup();
    assert_eq!(revoked.len(), 2, "one revocation per other session");
    assert!(!revoked.contains(&session_id), "the acting session stays");
    let keys = fixture
        .app
        .database
        .passkeys()
        .list_active(fixture.user_id)
        .await
        .expect("keys");
    assert_eq!(keys.len(), 1);
    assert!(
        matches!(
            fixture.revoke(&social, keys[0].id).await,
            Err(AccountError::Passkey(PasskeyError::LastPasskey))
        ),
        "last passkey cannot be removed"
    );
    assert!(
        fixture.session(&signed_in).await.is_none(),
        "removing a passkey revokes other sessions"
    );
}

/// Adding a passkey asks an unconfirmed session to confirm before anything else,
/// so the browser confirms first: even a body the route refuses from a confirmed
/// session answers `step_up_required`.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn enrolling_asks_for_confirmation_first() {
    let mut fixture = Fixture::new().await;
    let confirmed = fixture.login().await;
    let social = fixture.social_sign_in().await.cookie;
    let enroll = async |cookie: &str| {
        let unreadable = json!({"passkey_kind": "no such kind"});
        fixture
            .request(
                routes::passkey::ENROLL_START,
                Method::POST,
                cookie,
                unreadable,
            )
            .await
    };
    assert_eq!(
        enroll(&confirmed).await.status(),
        StatusCode::UNPROCESSABLE_ENTITY
    );
    security::tests::assert_step_up_required(enroll(&social).await).await;
}

/// A passkey proof of a handoff to the admin dashboard counts for that handoff
/// only: its ceremony is bound to the browser and session that started it, is
/// used once, and leaves a passkey session's own confirmation, and its cookie,
/// as they were. A session that signed in with a provider is confirmed by it,
/// as by a confirmation of its own, and gets a new cookie. A ceremony confirming
/// the session is no proof of a handoff.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn an_admin_proof_counts_for_its_handoff_only() {
    let mut fixture = Fixture::new().await;
    let cookie = fixture.login().await;
    let session = fixture.session(&cookie).await.expect("session");
    let owner = fixture.owner(&cookie).await;
    let prove = async |fixture: &mut Fixture, start: &str, cookie: &str| {
        let (started, browser) = fixture.start(start, cookie, json!({})).await;
        let credential = fixture.assertion(&started);
        let assertion = json!({"ceremony_id": started["ceremony_id"], "credential": credential});
        (assertion.to_string(), format!("{cookie}; {browser}"))
    };
    let renewed = |proof: &AdminProof| {
        let mut response = StatusCode::OK.into_response();
        proof.set_on(&mut response).expect("cookie");
        (response.headers().get(header::SET_COOKIE).is_some()).then(|| Fixture::cookie(&response))
    };

    let (confirmation, browser) =
        prove(&mut fixture, routes::passkey::CONFIRM_START, &cookie).await;
    let refused = fixture
        .app
        .verify_admin_proof(&cookies(&browser), &owner, &confirmation)
        .await;
    assert!(refused.is_err(), "a confirmation of the session");

    let (assertion, browser) =
        prove(&mut fixture, routes::passkey::ADMIN_PROOF_START, &cookie).await;
    let refused = fixture
        .app
        .verify_admin_proof(&cookies(&cookie), &owner, &assertion)
        .await;
    assert!(refused.is_err(), "another browser");
    let proof = fixture
        .app
        .verify_admin_proof(&cookies(&browser), &owner, &assertion)
        .await
        .expect("proved");
    assert_eq!(proof.session_id(), session.id);
    assert_eq!(renewed(&proof), None, "the cookie stays");
    let after = fixture.session(&cookie).await.expect("session");
    assert_eq!(
        after.passkey_confirmed_at, session.passkey_confirmed_at,
        "the session's own confirmation is as it was"
    );
    let replayed = fixture
        .app
        .verify_admin_proof(&cookies(&browser), &owner, &assertion)
        .await;
    assert!(replayed.is_err(), "once only");

    let social = fixture.social_sign_in().await;
    let owner = social.owner(fixture.database()).await;
    let (assertion, browser) = prove(
        &mut fixture,
        routes::passkey::ADMIN_PROOF_START,
        &social.cookie,
    )
    .await;
    let proof = fixture
        .app
        .verify_admin_proof(&cookies(&browser), &owner, &assertion)
        .await
        .expect("proved");
    assert_eq!(proof.session_id(), social.session_id);
    let renewed = renewed(&proof).expect("a new cookie");
    assert!(fixture.session(&social.cookie).await.is_none(), "replaced");
    let confirmed = fixture.session(&renewed).await.expect("the same session");
    assert_eq!(confirmed.id, social.session_id);
    assert!(confirmed.passkey_confirmed_at.is_some(), "confirmed");
    let confirming = (fixture.database().sessions())
        .passkey(social.session_id)
        .await;
    assert_eq!(confirming.expect("passkey"), Some(fixture.key_id));
}

/// The admin dashboard confirms on its own page with a passkey signed for its
/// origin, which `/.well-known/webauthn` lists for browsers. That proof counts
/// for the dashboard only: auth's handoff refuses it, and the dashboard refuses
/// one signed for auth's own pages.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn the_dashboard_proves_with_passkeys_signed_for_its_origin() {
    let mut fixture = Fixture::new().await;
    let cookie = fixture.login().await;
    let session = fixture.session(&cookie).await.expect("session");
    let dashboard: Origin = "https://admin.auth.sourceorigin.dev"
        .parse()
        .expect("dashboard origin");
    let app = PasskeyApplication::new(
        fixture.database().clone(),
        &PasskeyConfig {
            origin: AUTH_ORIGIN.parse().expect("origin"),
            invite_required: false,
        },
        &fixture.app.email,
        Some(&dashboard),
        fixture.app.oidc.clone(),
    )
    .expect("passkeys");
    let Cached(_, Json(listed)) = PasskeyApplication::related_origins(State(app.clone()))
        .await
        .expect("related origins");
    assert!(
        listed
            .origins
            .iter()
            .any(|origin| origin.as_str() == "https://admin.auth.sourceorigin.dev")
    );
    let owner = fixture.owner(&cookie).await;
    let prove = async |fixture: &mut Fixture, origin: &Url| {
        let (started, browser) = fixture
            .start(routes::passkey::ADMIN_PROOF_START, &cookie, json!({}))
            .await;
        let credential = fixture.assertion_for(origin.clone(), &started);
        let assertion = json!({"ceremony_id": started["ceremony_id"], "credential": credential});
        (assertion, cookies(&format!("{cookie}; {browser}")))
    };
    let verify = async |headers: &HeaderMap, assertion: &Value| {
        let input = serde_json::from_value(assertion.clone()).expect("assertion");
        app.verify_dashboard_proof(
            headers,
            RequestContext::TEST,
            session.user_id,
            session.id,
            &input,
        )
        .await
    };

    let auth = fixture.origin.clone();
    let (assertion, browser) = prove(&mut fixture, &auth).await;
    assert!(
        verify(&browser, &assertion).await.is_err(),
        "auth's own origin"
    );

    let (assertion, browser) = prove(&mut fixture, dashboard.as_url()).await;
    let refused = app
        .verify_admin_proof(&browser, &owner, &assertion.to_string())
        .await;
    assert!(refused.is_err(), "a handoff");

    let (assertion, browser) = prove(&mut fixture, dashboard.as_url()).await;
    let proof = verify(&browser, &assertion).await.expect("proved");
    assert_eq!(proof.session_id(), session.id);
}
