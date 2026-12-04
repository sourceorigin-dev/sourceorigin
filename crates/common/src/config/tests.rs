//! Configuration validation and secret redaction.
use super::*;

/// Origins reject every insecure or ambiguous component.
#[test]
fn urls_validate_once() {
    "https://auth.sourceorigin.dev"
        .parse::<Origin>()
        .expect("should be accepted");
    for value in [
        "http://localhost",
        "https://user@auth.sourceorigin.dev",
        "https://auth.sourceorigin.dev?query",
        "https://auth.sourceorigin.dev#fragment",
        "/relative",
        "https://auth.sourceorigin.dev/path",
    ] {
        assert!(value.parse::<Origin>().is_err(), "accepted {value}");
    }
    "https://[::1]"
        .parse::<Origin>()
        .expect("should be accepted");
}

/// References and resolved bytes redact secrets in all diagnostic formatting.
#[test]
fn secrets_are_redacted() {
    let reference = SecretReference::parse("env://AUTH_KEY").expect("reference");
    assert_eq!(format!("{reference:?}"), "SecretReference(REDACTED)");
    assert_eq!(reference.to_string(), "[REDACTED]");
    for value in [
        "env://",
        "file://",
        "https://example.com/key",
        "env://HAS SPACE",
    ] {
        SecretReference::parse(value).expect_err("should be rejected");
    }
    let secret = |bytes: &[u8]| SecretBytes(Zeroizing::new(bytes.to_vec()));
    assert!(!format!("{:?}", secret(b"private")).contains("private"));
    secret(&[255]).text().expect_err("should be rejected");
    for (bytes, text) in [
        (&b"private"[..], "private"),
        (b"private\n", "private"),
        (b"private\r\n", "private"),
        (b"private\n\n", "private\n"),
        (b" private ", " private "),
    ] {
        assert_eq!(secret(bytes).text().expect("UTF-8"), text);
        assert_eq!(
            secret(bytes).expose_secret(),
            bytes,
            "raw bytes stay as read"
        );
    }
    let missing = SecretReference::parse("file:///nonexistent/sourceorigin-secret-test")
        .expect("reference")
        .resolve()
        .expect_err("missing file");
    assert!(std::error::Error::source(&missing).is_some());
}

/// Missing variables and parse failures name the setting without exposing its value.
#[test]
fn variable_errors_name_the_setting() {
    let variable_name = "SOURCEORIGIN_COMMON_TEST_ABSENT_5A3C";
    let variable = Variable::new(variable_name);
    assert_eq!(variable.optional().expect("optional"), None);
    assert!(!variable.flag(false).expect("default"));
    assert_eq!(variable.parse_or::<u32>("42").expect("default"), 42);
    assert!(
        variable
            .required()
            .expect_err("absent")
            .to_string()
            .contains(variable.name())
    );
    let error = variable
        .secret_reference_from("hunter2")
        .expect_err("not a reference");
    assert!(
        matches!(error, ConfigurationError::MalformedReference { variable } if variable == variable_name),
        "{error:?}"
    );
    assert_eq!(
        error.to_string(),
        "SOURCEORIGIN_COMMON_TEST_ABSENT_5A3C must be a secret reference, env://NAME or \
         file://PATH without spaces, not the secret itself"
    );
    assert!(std::error::Error::source(&error).is_none());
    let source = "not-an-integer".parse::<u32>().expect_err("integer");
    let error = variable.error("must be an integer", source);
    assert!(std::error::Error::source(&error).is_some());
    assert!(!error.to_string().contains("not-an-integer"));
}
