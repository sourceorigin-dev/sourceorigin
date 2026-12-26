//! The browser-origin, CSRF and CORS rules each endpoint family enforces.

use super::*;

/// How the router answers a request.
#[derive(Clone, Copy)]
enum Answer {
    /// Served, with a CORS grant for exactly the request's origin.
    Granted,
    /// Served, without a CORS grant.
    Ungranted,
    /// Refused, as the CSRF header is missing.
    CsrfMissing,
    /// Refused, as the origin is missing or not approved.
    Denied,
}

/// Exercises exact-origin, CSRF and public-client boundaries across endpoint families.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn router_enforces_exact_browser_origins_csrf_and_public_client_cors_boundaries() {
    use Answer::{CsrfMissing, Denied, Granted, Ungranted};
    let fixture = SecurityFixture::new().await;
    let own = Some("https://auth.sourceorigin.dev");
    let external = "https://external.example";
    let client = Some(external);
    let web = Some("https://sourceorigin.dev");
    let evil = Some("https://evil.example");
    let null = Some("null");
    let lookalike = Some("https://auth.sourceorigin.dev.evil.example");
    let other_port = Some("https://auth.sourceorigin.dev:444");
    let insecure = Some("http://auth.sourceorigin.dev");
    let confirm = "/account/passkeys/confirm/start";
    let sign_in = "/webauthn/authenticate/start";
    for (method, path, origin, csrf, answer) in [
        (Method::POST, confirm, own, true, Granted),
        (Method::POST, confirm, own, false, CsrfMissing),
        (Method::POST, confirm, None, true, Denied),
        (Method::POST, confirm, null, true, Denied),
        (Method::POST, confirm, evil, true, Denied),
        (Method::POST, confirm, web, true, Denied),
        (Method::POST, confirm, lookalike, true, Denied),
        (Method::POST, confirm, other_port, true, Denied),
        (Method::POST, confirm, insecure, true, Denied),
        (Method::GET, confirm, client, true, Denied),
        (Method::POST, confirm, client, true, Denied),
        (Method::OPTIONS, confirm, client, true, Denied),
        (Method::OPTIONS, confirm, own, false, Granted),
        (Method::OPTIONS, confirm, None, false, Denied),
        (Method::OPTIONS, confirm, null, false, Denied),
        (Method::OPTIONS, confirm, evil, false, Denied),
        (Method::OPTIONS, confirm, web, false, Denied),
        (Method::POST, sign_in, own, true, Granted),
        (Method::POST, sign_in, web, true, Denied),
        (Method::POST, "/oauth/token", client, false, Granted),
        (Method::POST, "/oauth/revoke", client, false, Granted),
        (Method::GET, "/oidc/userinfo", client, false, Granted),
        (Method::POST, "/oidc/userinfo", client, false, Granted),
        (Method::POST, "/oauth/authorize", client, false, Ungranted),
        (Method::GET, "/oidc/logout", client, false, Ungranted),
    ] {
        let case = format!("{method} {path} from {origin:?}, csrf={csrf}");
        let served = if method == Method::OPTIONS {
            StatusCode::NO_CONTENT
        } else {
            StatusCode::ACCEPTED
        };
        let status = match answer {
            Granted | Ungranted => served,
            CsrfMissing | Denied => StatusCode::FORBIDDEN,
        };
        let response = fixture.request(method, path, origin, csrf).await;
        assert_eq!(response.status(), status, "{case}");
        match answer {
            Granted => {
                SecurityFixture::exact_cors(&response, origin.expect("an origin"), &case);
            }
            Ungranted => assert!(
                !response
                    .headers()
                    .contains_key(header::ACCESS_CONTROL_ALLOW_ORIGIN),
                "{case}"
            ),
            CsrfMissing => {}
            Denied => SecurityFixture::denied(&response, &case),
        }
    }

    let preflight = fixture
        .request(Method::OPTIONS, "/oauth/token", client, false)
        .await;
    assert_eq!(preflight.status(), StatusCode::NO_CONTENT);
    SecurityFixture::exact_cors(&preflight, external, "token preflight");
    assert_eq!(
        preflight.headers()[header::ACCESS_CONTROL_ALLOW_HEADERS],
        "content-type, authorization"
    );
    assert_eq!(
        preflight.headers()[header::ACCESS_CONTROL_ALLOW_METHODS],
        "GET, POST, OPTIONS"
    );
    for path in [
        "/.well-known/openid-configuration",
        "/.well-known/oauth-authorization-server",
        "/.well-known/jwks.json",
        "/audit/checkpoints",
        "/audit/checkpoints/latest",
    ] {
        for (method, status) in [
            (Method::GET, StatusCode::ACCEPTED),
            (Method::OPTIONS, StatusCode::NO_CONTENT),
        ] {
            let response = fixture
                .request(method, path, Some("https://tool.example"), false)
                .await;
            assert_eq!(response.status(), status, "{path}");
            assert_eq!(response.headers()[header::ACCESS_CONTROL_ALLOW_ORIGIN], "*");
            assert!(
                response
                    .headers()
                    .get(header::ACCESS_CONTROL_ALLOW_CREDENTIALS)
                    .is_none()
            );
        }
    }
}

/// A page's report of itself is taken only from auth's own pages, with the CSRF
/// header, so no other site can post reports into the page speed and browser
/// error counts.
#[tokio::test]
#[ignore = "requires TEST_DATABASE_URL"]
async fn only_auth_pages_report_themselves() {
    let fixture = SecurityFixture::new().await;
    let page = crate::routes::telemetry::PAGE;
    let own = "https://auth.sourceorigin.dev";
    let response = fixture.request(Method::POST, page, Some(own), true).await;
    assert_eq!(response.status(), StatusCode::ACCEPTED);
    let response = fixture.request(Method::POST, page, Some(own), false).await;
    assert_eq!(response.status(), StatusCode::FORBIDDEN, "no CSRF header");
    for origin in [
        None,
        Some("https://evil.example"),
        Some("https://sourceorigin.dev"),
    ] {
        let response = fixture.request(Method::POST, page, origin, true).await;
        SecurityFixture::denied(&response, &format!("origin {origin:?}"));
    }
}

/// Browser origin and mutation proof are required everywhere except protocol
/// endpoints, and pages, which have their own rule.
#[test]
fn endpoint_policy_requires_browser_proof_outside_protocol_endpoints() {
    let site = site();
    let check = |endpoint, headers: &HeaderMap, allowed, mutation| {
        HttpSecurity::check_browser(endpoint, headers, allowed, mutation, &site).is_ok()
    };
    for (endpoint, protocol) in [
        (Endpoint::OAuthBackChannel, true),
        (Endpoint::UserInfo, true),
        (Endpoint::Discovery, false),
        (Endpoint::Checkpoints, false),
        (Endpoint::Health, false),
        (Endpoint::Authorize, true),
        (Endpoint::Logout, true),
        (Endpoint::Account, false),
        (Endpoint::Beacon, false),
        (Endpoint::Other, false),
    ] {
        assert_eq!(endpoint.is_protocol(), protocol);
        let anonymous = HeaderMap::new();
        let mut browser = HeaderMap::new();
        browser.insert(
            header::ORIGIN,
            HeaderValue::from_static("https://evil.example"),
        );
        assert_eq!(check(endpoint, &anonymous, false, true), protocol);
        assert_eq!(check(endpoint, &browser, false, false), protocol);
        assert!(check(endpoint, &anonymous, false, false));
        assert_eq!(check(endpoint, &browser, true, true), protocol);
        browser.insert(CSRF_HEADER, HeaderValue::from_static("1"));
        assert!(check(endpoint, &browser, true, true));
    }
}

/// Anyone may navigate to a page, but only auth's own pages may post its form:
/// `Sec-Fetch-Site` decides when the browser sends it, then `Origin`. A form on a
/// `no-referrer` page sends `Origin: null`, and the CSRF header changes nothing.
#[test]
fn pages_take_forms_only_from_auth_pages() {
    let own = Some("https://auth.sourceorigin.dev");
    for (fetch_site, origin, csrf, mutation, accepted) in [
        (None, None, false, false, true),
        (
            Some("cross-site"),
            Some("https://evil.example"),
            false,
            false,
            true,
        ),
        (Some("same-origin"), Some("null"), false, true, true),
        (Some("same-origin"), None, false, true, true),
        (None, own, false, true, true),
        (Some("same-site"), own, false, true, false),
        (Some("cross-site"), Some("null"), true, true, false),
        (Some("none"), None, false, true, false),
        (None, Some("null"), false, true, false),
        (None, None, true, true, false),
    ] {
        let mut headers = HeaderMap::new();
        if let Some(fetch_site) = fetch_site {
            headers.insert(FETCH_SITE_HEADER, HeaderValue::from_static(fetch_site));
        }
        if let Some(origin) = origin {
            headers.insert(header::ORIGIN, HeaderValue::from_static(origin));
        }
        if csrf {
            headers.insert(CSRF_HEADER, HeaderValue::from_static("1"));
        }
        assert_eq!(
            HttpSecurity::check_browser(Endpoint::Page, &headers, true, mutation, &site()).is_ok(),
            accepted,
            "{fetch_site:?} {origin:?} csrf={csrf} mutation={mutation}"
        );
    }
}
