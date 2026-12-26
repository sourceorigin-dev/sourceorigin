//! Challenge syntax at the parser's edges; the shared vectors cover the formats.
use super::*;

/// Other schemes, `token68` credentials, escapes and unknown parameters do not hide
/// the Bearer challenge.
#[test]
fn finds_bearer_among_challenges() {
    let challenge: BearerChallenge =
        r#"Negotiate YWJjZA==, Basic realm="a, b", bearer error = invalid_token, error_description="say \'hi\'", foo=bar"#
            .parse()
            .expect("Bearer challenge");
    assert_eq!(challenge.error, Some(BearerError::InvalidToken));
    assert_eq!(
        challenge
            .error_description
            .as_ref()
            .map(ErrorDescription::as_str),
        Some("say 'hi'")
    );
    assert_eq!(
        challenge.to_string(),
        r#"Bearer error="invalid_token", error_description="say 'hi'""#
    );
}

/// No value can break the header: control characters are written as `?`.
#[test]
fn formatting_never_emits_control_characters() {
    let challenge = BearerChallenge::error(BearerError::from("new_error\r\nX-Test: yes"));
    assert_eq!(
        challenge.to_string(),
        r#"Bearer error="new_error??X-Test: yes""#
    );
}

/// Malformed, repeated or non-Bearer headers are rejected, with the reason. The
/// shared vectors' `parse-*` cases cover the other syntax errors.
#[test]
fn rejects_invalid_headers() {
    for (header, expected) in [
        ("Basic realm=\"x\"", ChallengeError::NotBearer),
        ("Bearer error=\"unterminated", ChallengeError::Syntax(13)),
        ("=x", ChallengeError::Syntax(0)),
        ("Bearer error=\"a\r\nb\"", ChallengeError::Syntax(13)),
        ("Negotiate abc==, error=x", ChallengeError::Syntax(17)),
        (
            "Bearer scope=\"a\tb\"",
            ChallengeError::InvalidValue("scope"),
        ),
        (
            "Bearer scope=a, scope=b",
            ChallengeError::Duplicate("scope".into()),
        ),
        (
            "Bearer max_age=soon",
            ChallengeError::InvalidMaxAge("soon".parse::<u32>().expect_err("not a number")),
        ),
        (
            "Bearer error_description=\"say \\\"hi\\\"\"",
            ChallengeError::InvalidErrorDescription(InvalidDescription),
        ),
    ] {
        assert_eq!(header.parse::<BearerChallenge>(), Err(expected), "{header}");
    }
}

/// Credentials are what follows their scheme, in any case, and one or more spaces
/// (RFC 9110 §11.4), byte for byte. Another scheme, or nothing after the scheme
/// but spaces, gives `None`.
#[test]
fn credentials_follow_their_scheme() {
    for (scheme, value, credentials) in [
        (AuthScheme::Bearer, "bEaReR a.B", Some("a.B")),
        (AuthScheme::Bearer, "Bearer   a.B", Some("a.B")),
        (AuthScheme::Bearer, "Bearer", None),
        (AuthScheme::Bearer, "Bearer   ", None),
        (AuthScheme::Basic, "BASIC Zm9v", Some("Zm9v")),
        (AuthScheme::Basic, "Basic  Zm9v", Some("Zm9v")),
        (AuthScheme::Basic, "Bearer Zm9v", None),
        (AuthScheme::Basic, "basic  ", None),
    ] {
        assert_eq!(scheme.credentials(value), credentials, "{value:?}");
    }
}

/// Reads only visible ASCII, spaces and tabs, as `HeaderValue::to_str` does, and
/// trims only spaces and tabs around the token (RFC 9110 §5.6.3).
#[test]
fn bearer_credentials_refuse_bytes_outside_visible_ascii() {
    let read = |value: &'static [u8]| BearerCredentials::read([value]);
    assert_eq!(read(b"Bearer \ta.B\t "), BearerCredentials::Token("a.B"));
    for value in [
        "Bearer \u{a0}a.B\u{a0}".as_bytes(),
        "Bearer \u{2003}a.B".as_bytes(),
        "Basic \u{e9}".as_bytes(),
        "B\u{e9}arer a.B".as_bytes(),
        b"Bearer a.\xff",
        b"Bearer a.B\x0b",
    ] {
        assert_eq!(read(value), BearerCredentials::Malformed, "{value:?}");
    }
}
