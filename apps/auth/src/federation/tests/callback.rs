//! The provider callback: strict return destinations and browser bindings, pending
//! evidence for unregistered subjects, and failed or cancelled authorizations.

use super::*;

/// Keeps an accepted path, returns to the settings by default, and rejects
/// duplicated pending-browser cookies. `return_to`'s rule is common's, which
/// `tests/sdk-vectors/return-to` pins.
#[test]
fn return_destinations_and_browser_bindings_are_strict() {
    ReturnTo::parse(Some("https://evil.test")).expect_err("should be rejected");
    let path = "/oauth/authorize?request=abc";
    assert_eq!(ReturnTo::parse(Some(path)).expect(path).as_str(), path);
    assert_eq!(
        ReturnTo::parse(None).expect("default return").as_str(),
        DEFAULT_RETURN_TO
    );
    let secret = Secret::generate().expect("browser secret");
    let mut headers = HeaderMap::new();
    headers.insert(
        header::COOKIE,
        HeaderValue::from_str(&format!(
            "{0}={1}; {0}={1}",
            BrowserCookie::FederationPending.as_str(),
            secret.encoded()
        ))
        .expect("cookie"),
    );
    assert!(BrowserCookie::FederationPending.read(&headers).is_none());
}

/// Callbacks require browser state and retain unregistered subjects as pending
/// evidence. One whose state names no flow of this browser's, such as a forged
/// one, leaves the sign-in under way in it as it is.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn provider_mock_callback_requires_browser_state_and_stays_pending() {
    let test = TestApp::new().await;
    let (state, cookie) = test.start(DEFAULT_RETURN_TO).await;
    let path = format!("/login/github/callback?code=mock-code&state={state}");
    let response = test.visit(&path, None).await;
    assert_eq!(TestApp::refused(&response, "social_expired"), None);
    let forged = test
        .visit(
            "/login/github/callback?code=mock-code&state=forged",
            Some(&cookie),
        )
        .await;
    TestApp::refused(&forged, "social_expired");
    assert!(forged.headers().get(header::SET_COOKIE).is_none());
    let response = test.visit(&path, Some(&cookie)).await;
    assert_eq!(response.status(), StatusCode::SEE_OTHER);
    assert_eq!(response.headers()[header::LOCATION], "/login?social=signup");
    assert!(
        !response
            .headers()
            .get_all(header::SET_COOKIE)
            .iter()
            .any(|value| value
                .to_str()
                .expect("cookie")
                .starts_with("__Host-sourceorigin_session="))
    );
    let response = test.visit(&path, Some(&cookie)).await;
    TestApp::refused(&response, "social_expired");
}

/// Cancelled or failed authorization preserves the original continuation and consumes state.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn failed_provider_preserves_stored_continuation_and_consumes_state() {
    let mut test = TestApp::new().await;
    test.app
        .endpoints
        .get_mut(&Provider::GitHub)
        .expect("GitHub facts")
        .token
        .push_str("/missing");
    let destination = "/oauth/authorize/resume?transaction=trusted-transaction";
    for (callback_query, error) in [
        ("error=access_denied", "social_cancelled"),
        ("code=invalid", "social_failed"),
        ("code=", "social_failed"),
        ("", "social_failed"),
    ] {
        let (state, cookie) = test.start(destination).await;
        let path = format!(
            "/login/github/callback?{callback_query}&state={state}&return_to=https://evil.example"
        );
        let response = test.visit(&path, Some(&cookie)).await;
        assert_eq!(response.status(), StatusCode::SEE_OTHER);
        let target = location(&response);
        assert_eq!(target.origin(), test.app.origin.as_url().origin());
        assert_eq!(parameter(&target, "return_to"), destination);
        assert_eq!(parameter(&target, "error"), error);
        let response = test.visit(&path, Some(&cookie)).await;
        TestApp::refused(&response, "social_expired");
    }
}
