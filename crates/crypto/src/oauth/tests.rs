//! The form and digests of generated and supplied secrets.
use super::*;

/// Generated client secrets and registration access tokens are their prefix and a
/// random secret, and their debug output is redacted. A client secret's digest is
/// the SHA-256 of exactly what the client presents.
#[test]
fn client_secret_contract() {
    let secret = ClientSecret::generate().expect("secret");
    let (prefix, random) = secret.expose().split_at(CLIENT_SECRET_PREFIX.len());
    assert_eq!(prefix, CLIENT_SECRET_PREFIX);
    Secret::parse(random).expect("should be accepted");
    assert_eq!(
        secret.digest(),
        ClientSecret::digest_presented(secret.expose())
    );
    assert_eq!(secret.digest(), Digest::sha256(secret.expose().as_bytes()));
    assert_eq!(format!("{secret:?}"), "ClientSecret(REDACTED)");
    let token = RegistrationAccessToken::generate().expect("token");
    let (prefix, random) = token.expose().split_at(REGISTRATION_TOKEN_PREFIX.len());
    assert_eq!(prefix, REGISTRATION_TOKEN_PREFIX);
    Secret::parse(random).expect("should be accepted");
    assert_eq!(format!("{token:?}"), "RegistrationAccessToken(REDACTED)");
}

/// A supplied secret is kept exactly as given, with or without the prefix. Other
/// lengths and encodings are refused.
#[test]
fn client_secret_parse() {
    let random = Secret::generate().expect("secret").encoded();
    let generated = ClientSecret::generate().expect("secret");
    for value in [random.as_str(), generated.expose()] {
        let parsed = ClientSecret::parse(value).expect("valid secret");
        assert_eq!(parsed.expose(), value);
    }
    for value in ["", "short", &format!("{random}A"), &format!("{random}\n")] {
        assert!(ClientSecret::parse(value).is_err(), "{value:?}");
    }
}
