//! Cases for the session cookie and the key sealing it.

use super::{CLIENT, Case, Expected, NOW, Vectors, at};
use aws_lc_rs::{
    aead::{AES_256_GCM, Aad, LessSafeKey, Nonce, UnboundKey},
    hkdf::{HKDF_SHA256, Salt},
};
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE, URL_SAFE_NO_PAD},
};
use serde_json::{Value, json};
use std::fmt::Write as _;

/// The app's cookie key, as `openssl rand -base64 32` prints one.
const COOKIE_KEY: &str = "q5xP0Pl8m0l3pkk1Hk0aQe9H6P7l4H6Jt6bq0c5u3jE=";
/// The fixture client's session cookie.
const SESSION_COOKIE: &str = "__Host-sourceorigin-notes-web-session";
/// The HKDF `info` of session cookies' key.
const SESSION_INFO: &str = "sourceorigin-auth session v1";
/// The HKDF `info` of pending login cookies' key.
const PENDING_INFO: &str = "sourceorigin-auth pending login v1";

impl Vectors {
    /// Session cookie cases: the session a `Cookie` header holds for the fixture
    /// client, sealed with [`COOKIE_KEY`]. They are sealed here with OpenSSL, apart
    /// from any SDK's own code, and a fixed nonce, so they are reproducible.
    pub(super) fn sessions(&mut self) {
        let session = json!({
            "claims": Self::id_claims(),
            "access_token": "eyJhbGciOiJSUzI1NiJ9.access.signature",
            "expires_at": at(240).timestamp(),
            "scopes": "offline_access openid profile",
            "refresh_token": "prt_01936f3e-8c00-7000-8000-000000000007.c2VjcmV0",
            "ends_at": at(3600).timestamp(),
        });
        let mut without_refresh = session.clone();
        without_refresh
            .as_object_mut()
            .expect("session object")
            .remove("refresh_token");
        let mut ended = session.clone();
        ended["ends_at"] = json!(NOW);
        let context = |client: &str, name: &str| format!("{client}\0{name}");
        let ours = context(CLIENT, SESSION_COOKIE);
        let other_key = "AAECAwQFBgcICQoLDA0ODxAREhMUFRYXGBkaGxwdHh8=";
        let mut tampered = Self::seal(COOKIE_KEY, SESSION_INFO, &ours, &session).into_bytes();
        tampered[20] = if tampered[20] == b'A' { b'B' } else { b'A' };
        let tampered = String::from_utf8(tampered).expect("base64url");
        for (name, description, value, expected) in [
            (
                "valid",
                "a session sealed for this client and cookie opens",
                Self::seal(COOKIE_KEY, SESSION_INFO, &ours, &session),
                Some(&session),
            ),
            (
                "without-refresh-token",
                "a session without a refresh token has no refresh_token field",
                Self::seal(COOKIE_KEY, SESSION_INFO, &ours, &without_refresh),
                Some(&without_refresh),
            ),
            (
                "ended",
                "a session whose ends_at has come is no session, whatever the cookie's Max-Age",
                Self::seal(COOKIE_KEY, SESSION_INFO, &ours, &ended),
                None,
            ),
            (
                "tampered",
                "a changed ciphertext does not open",
                tampered,
                None,
            ),
            (
                "other-client",
                "a session sealed for another client does not open under this one's cookie",
                Self::seal(
                    COOKIE_KEY,
                    SESSION_INFO,
                    &context("notes-admin", "__Host-sourceorigin-notes-admin-session"),
                    &session,
                ),
                None,
            ),
            (
                "other-cookie",
                "a value sealed for another of the client's cookies does not open as its session",
                Self::seal(
                    COOKIE_KEY,
                    SESSION_INFO,
                    &context(CLIENT, "__Host-sourceorigin-notes-web-step-up"),
                    &session,
                ),
                None,
            ),
            (
                "other-key",
                "a session sealed under another cookie key does not open",
                Self::seal(other_key, SESSION_INFO, &ours, &session),
                None,
            ),
            (
                "pending-login-key",
                "the key sealing pending logins does not open sessions",
                Self::seal(COOKIE_KEY, PENDING_INFO, &ours, &session),
                None,
            ),
        ] {
            self.case(
                &format!("sessions/{name}.json"),
                &Case {
                    description,
                    now: Some(NOW),
                    input: json!({
                        "cookie_key": COOKIE_KEY,
                        "client_id": CLIENT,
                        "cookie": format!("{SESSION_COOKIE}={value}"),
                    }),
                    expected: Expected::Ok(expected.cloned().unwrap_or(Value::Null)),
                },
            );
        }
    }

    /// A cookie key written in each encoding the SDKs read, and texts they refuse:
    /// another length, another encoding, or base64 that is not canonical.
    pub(super) fn cookie_keys(&mut self) {
        let secret: Vec<u8> = [0xfb, 0xef, 0xbe, 0xff, 0xff, 0xff]
            .into_iter()
            .cycle()
            .take(32)
            .collect();
        let hex = |bytes: &[u8]| {
            bytes.iter().fold(String::new(), |mut hex, byte| {
                write!(hex, "{byte:02x}").expect("write to a string");
                hex
            })
        };
        let standard = STANDARD.encode(&secret);
        let unpadded = standard.trim_end_matches('=').to_owned();
        let mut trailing_bits = unpadded.clone();
        trailing_bits.pop();
        trailing_bits.push('9');
        trailing_bits.push('=');
        let accepted = || Expected::ok(&hex(&secret));
        let wrong_length =
            |bytes: usize| Expected::refused(&json!({ "code": "wrong_length", "bytes": bytes }));
        let unrecognized = || Expected::refused(&json!({ "code": "unrecognized" }));
        for (name, description, text, expected) in [
            (
                "base64",
                "standard base64, as `openssl rand -base64 32` prints",
                standard.clone(),
                accepted(),
            ),
            (
                "base64-unpadded",
                "standard base64 without its padding",
                unpadded.clone(),
                accepted(),
            ),
            (
                "base64url",
                "unpadded base64url, as piqueld generates",
                URL_SAFE_NO_PAD.encode(&secret),
                accepted(),
            ),
            (
                "base64url-padded",
                "base64url with padding",
                URL_SAFE.encode(&secret),
                accepted(),
            ),
            ("hex", "hex, as piqueld generates", hex(&secret), accepted()),
            (
                "hex-uppercase",
                "hex in capitals",
                hex(&secret).to_uppercase(),
                accepted(),
            ),
            (
                "whitespace",
                "surrounding ASCII whitespace is ignored",
                format!("  {standard}\n"),
                accepted(),
            ),
            (
                "mixed-alphabets",
                "base64 mixing the standard and URL-safe alphabets is refused",
                standard.replacen('/', "_", 1),
                unrecognized(),
            ),
            (
                "extra-padding",
                "base64 with more padding than it needs is refused",
                format!("{standard}="),
                unrecognized(),
            ),
            (
                "trailing-bits",
                "base64 whose padding bits are not zero is refused",
                trailing_bits,
                unrecognized(),
            ),
            (
                "short",
                "16 bytes are refused",
                STANDARD.encode(&secret[..16]),
                wrong_length(16),
            ),
            (
                "long-hex",
                "33 bytes are refused",
                hex(&[&secret[..], &[0]].concat()),
                wrong_length(33),
            ),
            (
                "not-encoded",
                "text in no encoding is refused",
                "not a cookie key".to_owned(),
                unrecognized(),
            ),
            (
                "hex-short",
                "hex is read before base64, so 32 hex digits hold 16 bytes",
                hex(&secret[..16]),
                wrong_length(16),
            ),
            (
                "byte-order-mark",
                "only ASCII whitespace is ignored: a byte order mark is refused",
                format!("\u{feff}{standard}"),
                unrecognized(),
            ),
            (
                "empty",
                "an empty key holds no bytes",
                String::new(),
                wrong_length(0),
            ),
        ] {
            self.case(
                &format!("cookie-keys/{name}.json"),
                &Case {
                    description,
                    now: None,
                    input: json!({ "cookie_key": text }),
                    expected,
                },
            );
        }
    }

    /// `value` as JSON, sealed as the SDKs seal cookies: AES-256-GCM under the key
    /// HKDF-SHA256 derives from the base64 `secret` with `info` and no salt, with
    /// `context` as associated data, framed as base64url of the nonce, the ciphertext
    /// and the tag. The nonce is fixed, which only a generator of fixed cases may do.
    fn seal(secret: &str, info: &str, context: &str, value: &Value) -> String {
        let secret = STANDARD.decode(secret).expect("cookie key");
        let mut key = [0; 32];
        Salt::new(HKDF_SHA256, &[])
            .extract(&secret)
            .expand(&[info.as_bytes()], &AES_256_GCM)
            .expect("HKDF")
            .fill(&mut key)
            .expect("HKDF derive");
        let key = LessSafeKey::new(UnboundKey::new(&AES_256_GCM, &key).expect("AES key"));
        let nonce = [7; 12];
        let mut sealed = serde_json::to_vec(value).expect("serialize session");
        key.seal_in_place_append_tag(
            Nonce::assume_unique_for_key(nonce),
            Aad::from(context.as_bytes()),
            &mut sealed,
        )
        .expect("AES-GCM");
        URL_SAFE_NO_PAD.encode([&nonce[..], &sealed].concat())
    }
}
