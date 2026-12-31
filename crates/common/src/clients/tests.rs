//! Each registration field's rules at their bounds, and the errors naming them.
use super::*;
use crate::protocol::resource::ResourceScope;

/// Client IDs accept the identifier alphabet up to 64 bytes, and serde enforces it.
#[test]
fn client_ids_are_bounded_identifiers() {
    for (value, valid) in [
        ("", false),
        ("has space", false),
        ("a._-Z09", true),
        (&"x".repeat(64), true),
        (&"x".repeat(65), false),
        ("é", false),
    ] {
        assert_eq!(value.parse::<ClientId>().is_ok(), valid, "{value}");
    }
    serde_json::from_str::<ClientId>("\"bad id\"").expect_err("should be rejected");
    assert_eq!(
        "bad id".parse::<ClientId>().expect_err("space").to_string(),
        "client ID \"bad id\" must be 1 to 64 characters from A-Z, a-z, 0-9, '.', '_' and '-'"
    );
}

/// Redirect URIs need HTTPS, or HTTP on a loopback IP, without credentials,
/// fragments or a form that differs from what clients would send.
#[test]
fn redirect_uris_follow_the_transport_and_exact_match_rules() {
    for valid in [
        "https://app.example/callback?flow=one",
        "https://app.example:8443/",
        "http://127.0.0.1:8080/callback",
        "http://[::1]/callback",
    ] {
        assert_eq!(
            valid
                .parse::<RedirectUri>()
                .map(|uri| uri.to_string())
                .as_deref(),
            Ok(valid)
        );
    }
    assert_eq!(
        "http://example.com/cb"
            .parse::<RedirectUri>()
            .expect_err("http")
            .to_string(),
        "URI http://example.com/cb must use https; http is allowed only on a \
         loopback IP, e.g. http://127.0.0.1:8080/callback, and a native app's own \
         scheme only as a reverse domain name without a host, e.g. \
         com.example.app:/callback"
    );
    for (value, expected) in [
        (
            "http://localhost/cb",
            InvalidRedirectUri::Insecure {
                uri: "http://localhost/cb".into(),
            },
        ),
        (
            "app://callback",
            InvalidRedirectUri::Insecure {
                uri: "app://callback".into(),
            },
        ),
        (
            "https://user:pw@app.example/",
            InvalidRedirectUri::Credentials,
        ),
        (
            "https://app.example/#done",
            InvalidRedirectUri::Fragment {
                uri: "https://app.example/#done".into(),
            },
        ),
        (
            "https://APP.example",
            InvalidRedirectUri::NotCanonical {
                uri: "https://APP.example".into(),
                canonical: "https://app.example/".into(),
            },
        ),
    ] {
        assert_eq!(value.parse::<RedirectUri>(), Err(expected), "{value}");
    }
    let error = "/relative".parse::<RedirectUri>().expect_err("relative");
    assert!(std::error::Error::source(&error).is_some());
    assert_eq!(
        "https://app.example:8443/cb"
            .parse::<RedirectUri>()
            .map(|uri| uri.origin()),
        Ok(Some("https://app.example:8443".into()))
    );
}

/// A native app's private-use scheme is a reverse domain name without a host
/// (RFC 8252 §7.1), and has no origin a browser could send.
#[test]
fn private_use_schemes_are_reverse_domains_without_a_host() {
    let uri: RedirectUri = "com.example.app:/callback".parse().expect("private-use");
    assert!(uri.is_private_use());
    assert_eq!(uri.origin(), None);
    for invalid in [
        "app:/callback",
        "com.example.app://callback",
        "com.example.app:///callback",
        "com.example.app:////evil.example/callback",
        "com.-example.app:/callback",
        "com.example-.app:/callback",
        "com.example.app:callback",
        "com..app:/callback",
        "com.exa+mple:/callback",
    ] {
        assert!(
            matches!(
                invalid.parse::<RedirectUri>(),
                Err(InvalidRedirectUri::Insecure { .. })
            ),
            "{invalid}"
        );
    }
}

/// A public client's HTTP loopback IP callback matches on any port (RFC 8252
/// §7.3); every other URI, and a confidential client's, matches only exactly.
#[test]
fn only_public_loopback_redirects_match_on_any_port() {
    let public = ClientKind::Public;
    for (registered, requested, matches) in [
        ("http://127.0.0.1/cb", "http://127.0.0.1:51004/cb", true),
        (
            "http://127.0.0.1:8080/cb",
            "http://127.0.0.1:51004/cb",
            true,
        ),
        ("http://127.0.0.1:8080/cb", "http://127.0.0.1/cb", true),
        ("http://[::1]/cb", "http://[::1]:51004/cb", true),
        ("http://127.0.0.1/cb", "http://127.0.0.1:51004/other", false),
        ("http://127.0.0.1/cb", "http://127.0.0.2:51004/cb", false),
        (
            "http://127.0.0.1/cb",
            "http://127.0.0.1:51004/cb?x=1",
            false,
        ),
        ("http://127.0.0.1/cb", "http://127.0.0.1:51004/cb#x", false),
        (
            "http://127.0.0.1/cb",
            "http://user@127.0.0.1:51004/cb",
            false,
        ),
        ("http://127.0.0.1/cb", "http://127.0.0.1:051004/cb", false),
        ("http://127.0.0.1/cb", "http://localhost:51004/cb", false),
        (
            "https://app.example/cb",
            "https://app.example:8443/cb",
            false,
        ),
        ("com.example.app:/cb", "com.example.app:/cb", true),
        ("com.example.app:/cb", "com.example.app:/cb/", false),
    ] {
        assert_eq!(
            public.redirects_to(registered, requested),
            matches,
            "{registered} {requested}"
        );
    }
    assert!(
        !ClientKind::Confidential.redirects_to("http://127.0.0.1/cb", "http://127.0.0.1:51004/cb")
    );
}

/// Only a public client registers private-use schemes, as callbacks or
/// post-logout pages.
#[test]
fn only_public_clients_register_private_use_schemes() {
    let native = || {
        "com.example.app:/callback"
            .parse::<RedirectUri>()
            .expect("URI")
    };
    let grants = ClientKind::Public.default_grant_types().iter().copied();
    let grants = GrantTypes::new(grants).expect("grants");
    grants
        .redirect_uris(ClientKind::Public, [native()])
        .expect("public callback");
    ClientKind::Public
        .post_logout_uris([native()])
        .expect("public logout page");
    let refused = Err(InvalidRedirectUris::PrivateUse {
        uri: "com.example.app:/callback".into(),
    });
    assert_eq!(
        grants.redirect_uris(ClientKind::Confidential, [native()]),
        refused
    );
    assert_eq!(
        ClientKind::Confidential.post_logout_uris([native()]),
        refused
    );
}

/// Related origins are HTTPS domain origins, written as browsers send them.
#[test]
fn related_origins_are_bare_https_domain_origins() {
    for valid in ["https://notes.example", "https://notes.example:8443"] {
        let origin: RelatedOrigin = valid.parse().expect(valid);
        assert_eq!(origin.as_str(), valid);
        assert_eq!(origin.host(), "notes.example");
    }
    for (value, expected) in [
        (
            "http://notes.example",
            InvalidRelatedOrigin::Insecure {
                origin: "http://notes.example".into(),
            },
        ),
        (
            "https://127.0.0.1",
            InvalidRelatedOrigin::Insecure {
                origin: "https://127.0.0.1".into(),
            },
        ),
        (
            "https://user@notes.example",
            InvalidRelatedOrigin::Credentials,
        ),
        (
            "https://notes.example/app",
            InvalidRelatedOrigin::NotCanonical {
                origin: "https://notes.example/app".into(),
                canonical: "https://notes.example".into(),
            },
        ),
        (
            "https://Notes.example:443",
            InvalidRelatedOrigin::NotCanonical {
                origin: "https://Notes.example:443".into(),
                canonical: "https://notes.example".into(),
            },
        ),
    ] {
        assert_eq!(value.parse::<RelatedOrigin>(), Err(expected), "{value}");
    }
    serde_json::from_str::<RelatedOrigin>("\"https://notes.example/\"")
        .expect_err("should be rejected");
}

/// Display names are nonblank and count characters, not bytes; neither they nor scope
/// descriptions hold a character that reorders the text beside them, and both keep the
/// direction marks Arabic and Hebrew keyboards type. An API's scopes are tokens, and none
/// of auth's own.
#[test]
fn names_and_scopes_are_bounded() {
    "é".repeat(80)
        .parse::<DisplayName>()
        .expect("should be accepted");
    "é".repeat(81)
        .parse::<DisplayName>()
        .expect_err("should be rejected");
    "  ".parse::<DisplayName>().expect_err("should be rejected");
    "Web\x1b[2J"
        .parse::<DisplayName>()
        .expect_err("should be rejected");
    let reordering = ('\u{202a}'..='\u{202e}').chain('\u{2066}'..='\u{2069}');
    let marks = ['\u{200e}', '\u{200f}', '\u{61c}'];
    for (character, valid) in reordering
        .map(|character| (character, false))
        .chain(marks.map(|mark| (mark, true)))
    {
        let text = format!("הערות{character} Notes");
        assert_eq!(text.parse::<DisplayName>().is_ok(), valid, "{text:?}");
        assert_eq!(text.parse::<ScopeDescription>().is_ok(), valid, "{text:?}");
    }
    for (value, valid) in [
        ("notes:read", true),
        ("", false),
        ("two words", false),
        ("openid", false),
        (&"s".repeat(64), true),
        (&"s".repeat(65), false),
    ] {
        assert_eq!(value.parse::<ResourceScope>().is_ok(), valid, "{value}");
    }
}

/// Bounded lists drop repeats before counting them.
#[test]
fn bounded_lists_count_distinct_values() {
    let scopes = AllowedScopes::new([Scope::OpenId, Scope::OpenId]).expect("one distinct scope");
    assert_eq!(scopes.len(), 1);
    assert_eq!(
        GrantTypes::new([]),
        Err(InvalidCount {
            min: 1,
            max: GrantType::ALL.len(),
            found: 0
        })
    );
    PostLogoutUris::new([]).expect("should be accepted");
}

/// Generated client IDs are valid IDs with the `c_` prefix and 20 base32
/// characters, and differ with their random input.
#[test]
fn generated_client_ids_use_the_prefix_and_base32() {
    let id = ClientId::generated(&[0xff; 32]);
    assert_eq!(id.as_str(), format!("c_{}", "7".repeat(20)));
    assert_eq!(id.as_str().parse::<ClientId>(), Ok(id.clone()));
    let mut random = [0; 32];
    random[19] = 1;
    assert_eq!(
        ClientId::generated(&random).as_str(),
        format!("c_{}b", "a".repeat(19))
    );
}

/// A deletion outranks a suspension, which outranks whether the client is
/// enabled, and each keeps its own date. The database keeps suspended and
/// deleted clients disabled, but the rule holds either way.
#[test]
fn client_status_takes_the_first_that_applies() {
    let suspended = DateTime::<Utc>::UNIX_EPOCH;
    let deleted = suspended + chrono::Duration::days(1);
    for enabled in [false, true] {
        for (suspended_at, deleted_at, status) in [
            (
                Some(suspended),
                Some(deleted),
                ClientStatus::Deleted { at: deleted },
            ),
            (None, Some(deleted), ClientStatus::Deleted { at: deleted }),
            (
                Some(suspended),
                None,
                ClientStatus::Suspended { at: suspended },
            ),
        ] {
            assert_eq!(
                ClientStatus::of(enabled, suspended_at, deleted_at),
                status,
                "enabled: {enabled}"
            );
        }
    }
    assert_eq!(ClientStatus::of(false, None, None), ClientStatus::Disabled);
    assert_eq!(ClientStatus::of(true, None, None), ClientStatus::Enabled);
    assert_eq!(ClientStatus::Deleted { at: deleted }.to_string(), "deleted");
}

/// A client with the authorization code grant lists a redirect URI, where its
/// users come back. One that signs in only devices, or only itself, needs none,
/// and may still list some.
#[test]
fn only_the_authorization_code_grant_needs_a_redirect_uri() {
    let callback = || "https://app.example/callback".parse::<RedirectUri>();
    let browser =
        GrantTypes::new([GrantType::AuthorizationCode, GrantType::DeviceCode]).expect("grants");
    assert_eq!(
        browser.redirect_uris(ClientKind::Public, []),
        Err(InvalidRedirectUris::Missing)
    );
    assert_eq!(
        browser
            .redirect_uris(ClientKind::Public, [callback().expect("URI")])
            .expect("one")
            .len(),
        1
    );
    let device = GrantTypes::new([GrantType::DeviceCode, GrantType::RefreshToken]).expect("grants");
    assert!(
        device
            .redirect_uris(ClientKind::Public, [])
            .expect("none")
            .is_empty()
    );
    assert_eq!(
        device
            .redirect_uris(ClientKind::Public, [callback().expect("URI")])
            .expect("one")
            .len(),
        1
    );
    let many = (0..17).map(|n| format!("https://app.example/{n}").parse().expect("URI"));
    assert!(matches!(
        device.redirect_uris(ClientKind::Public, many),
        Err(InvalidRedirectUris::Count(_))
    ));
}

/// Only a confidential client is registered with the client credentials grant,
/// and a client of either kind needs at least one grant.
#[test]
fn only_confidential_clients_take_the_client_credentials_grant() {
    assert_eq!(
        ClientKind::Public.grant_types([GrantType::TokenExchange]),
        Err(InvalidGrantTypes::Confidential)
    );
    let own = [GrantType::AuthorizationCode, GrantType::ClientCredentials];
    assert_eq!(
        ClientKind::Public.grant_types(own),
        Err(InvalidGrantTypes::Confidential)
    );
    let granted = ClientKind::Confidential.grant_types(own).expect("grants");
    assert!(granted.contains(&GrantType::ClientCredentials));
    for kind in ClientKind::ALL {
        assert!(matches!(
            kind.grant_types([]),
            Err(InvalidGrantTypes::Count(_))
        ));
        let defaults = kind.default_grant_types().iter().copied();
        kind.grant_types(defaults).expect("its defaults");
    }
}
