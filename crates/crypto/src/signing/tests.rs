//! JWT policy, tampering, protected-header trust boundaries and key selection.
use super::*;
use serde_json::{Value, json};
use sourceorigin_common::protocol::{
    claims::{AccessTokenClaims, Audience, AuthenticationClaims, ProfileClaims},
    registered::ClaimsError,
};

/// The issuer every token here names.
const ISSUER: &str = "https://auth.example";

/// The instant every check here runs at: long past, so a check reading the system
/// clock would refuse every token.
fn now() -> DateTime<Utc> {
    DateTime::from_timestamp(1_767_225_600, 0).expect("time")
}

/// ID token claims, issued at [`now`] and valid for five minutes, with `changes`.
/// They also hold the claims an access token needs, so they sign one too.
fn claims(changes: &Value) -> Value {
    let now = now().timestamp();
    let mut claims = json!({"iss":ISSUER,"sub":"user","aud":"client","iat":now,"exp":now+300,
        "client_id":"client","jti":"01936f3e-8c00-7000-8000-000000000003","scope":"openid"});
    for (claim, value) in changes.as_object().expect("changes") {
        claims[claim] = value.clone();
    }
    claims
}

/// Verification checks the type, signature and issuer, and the times at the time
/// it is given: `exp` without leeway, except for hints, which may have expired,
/// and `nbf` and `iat` with it. A malformed token is refused for its reason.
#[test]
fn verifies_types_signatures_issuers_and_times_at_the_given_time() {
    let keys = SigningKeySet::single(Rs256Key::generate("test").expect("generate RSA test key"));
    let at = |seconds: i64| now() + chrono::TimeDelta::seconds(seconds);
    let verify = |claims: &Value| {
        let token = keys.sign(TokenType::Id, claims).expect("sign");
        (
            keys.verify::<IdTokenClaims>(&token, ISSUER, now()),
            keys.verify_id_token_hint(&token, ISSUER, now()),
        )
    };
    let (token, hint) = verify(&claims(&json!({})));
    assert_eq!(token.expect("verify").sub, "user");
    assert_eq!(hint.expect("hint").sub, "user");

    let (token, hint) = verify(&claims(&json!({"exp": at(-1).timestamp()})));
    assert!(matches!(
        token,
        Err(CryptoError::Claims(ClaimsError::Expired(exp))) if exp == at(-1)
    ));
    hint.expect("an expired hint is read");
    for changes in [
        json!({"iss": "https://evil.example"}),
        json!({"nbf": at(31).timestamp()}),
        json!({"iat": at(31).timestamp()}),
    ] {
        let (token, hint) = verify(&claims(&changes));
        assert!(matches!(token, Err(CryptoError::Claims(_))), "{changes}");
        assert!(matches!(hint, Err(CryptoError::Claims(_))), "{changes}");
    }
    for changes in [
        json!({"nbf": at(30).timestamp()}),
        json!({"iat": at(30).timestamp()}),
    ] {
        let (token, hint) = verify(&claims(&changes));
        assert!(token.is_ok() && hint.is_ok(), "{changes} within the leeway");
    }
    let mut no_exp = claims(&json!({}));
    no_exp.as_object_mut().expect("claims").remove("exp");
    for claims in [
        no_exp,
        claims(&json!({"exp": null})),
        claims(&json!({"exp": "not a timestamp"})),
        claims(&json!({"iat": null})),
        claims(&json!({"iat": "not a timestamp"})),
    ] {
        let (token, hint) = verify(&claims);
        assert!(
            matches!(token, Err(CryptoError::InvalidClaims(_))),
            "{claims}"
        );
        assert!(
            matches!(hint, Err(CryptoError::InvalidClaims(_))),
            "{claims}"
        );
    }

    let token = keys
        .sign(TokenType::Access, &claims(&json!({})))
        .expect("sign access token");
    keys.verify::<AccessTokenClaims>(&token, ISSUER, now())
        .expect("should be accepted");
    assert!(matches!(
        keys.verify::<IdTokenClaims>(&token, ISSUER, now()),
        Err(CryptoError::UnexpectedHeader)
    ));
    let mut bytes = token.into_bytes();
    let n = bytes.len();
    bytes[n - 10] = if bytes[n - 10] == b'A' { b'B' } else { b'A' };
    let tampered = std::str::from_utf8(&bytes).expect("modified compact token remains ASCII");
    assert!(matches!(
        keys.verify::<AccessTokenClaims>(tampered, ISSUER, now()),
        Err(CryptoError::Signature)
    ));
    let oversized = "x".repeat(16385);
    for (malformed, reason) in [
        ("", "the token is not three segments"),
        ("one.two", "the token is not three segments"),
        ("a.b.c.d", "the token is not three segments"),
        (&oversized, "the token exceeds 16 KiB"),
    ] {
        assert!(
            matches!(
                keys.verify::<AccessTokenClaims>(malformed, ISSUER, now()),
                Err(CryptoError::MalformedToken(crate::Malformed(found, None))) if found == reason
            ),
            "{reason}"
        );
    }
}

/// Even correctly RSA-signed inputs cannot choose an algorithm, type, key or critical extension.
#[test]
fn rejects_algorithm_confusion_and_unrecognized_headers() {
    let keys = SigningKeySet::single(Rs256Key::generate("headers").expect("RSA key"));
    let key = keys.signer();
    let claims = claims(&json!({}));
    for (field, value) in [
        ("alg", json!("none")),
        ("alg", json!("HS256")),
        ("alg", json!("RS512")),
        ("typ", json!("at+jwt")),
        ("kid", json!("untrusted")),
        ("crit", json!([])),
        ("crit", json!(["b64"])),
    ] {
        let mut header =
            json!({"alg":Algorithm::Rs256.as_str(), "kid":key.kid(), "typ":TokenType::Id.as_str()});
        header[field] = value;
        let input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&header).expect("header")),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).expect("claims"))
        );
        let token = key.signed(&input).expect("signature");
        assert!(
            matches!(
                keys.verify::<IdTokenClaims>(&token, ISSUER, now()),
                Err(CryptoError::UnexpectedHeader | CryptoError::UnknownKey | CryptoError::Json(_))
            ),
            "accepted {field}"
        );
    }
    let header = URL_SAFE_NO_PAD.encode(br#"{"alg":"HS256","kid":"headers","typ":"JWT"}"#);
    let payload = URL_SAFE_NO_PAD.encode(serde_json::to_vec(&claims).expect("claims"));
    let input = format!("{header}.{payload}");
    let signature = Digest::hmac(key.public_key().pem().as_bytes(), input.as_bytes()).encoded();
    let token = format!("{input}.{signature}");
    assert!(matches!(
        keys.verify::<IdTokenClaims>(&token, ISSUER, now()),
        Err(CryptoError::Json(_))
    ));
}

/// During a rotation, tokens of every published key verify and JWKS lists them;
/// a retired key verifies only ID token hints, and a key outside the set nothing.
#[test]
fn key_set_verifies_by_kid_and_limits_retired_keys_to_hints() {
    let [retiring, active, retired, unknown] = ["retiring", "active", "retired", "unknown"]
        .map(|kid| Rs256Key::generate(kid).expect("key"));
    let claims = claims(&json!({}));
    let [by_retiring, by_retired, by_unknown] =
        [&retiring, &retired, &unknown].map(|key| key.sign(TokenType::Id, &claims).expect("sign"));
    assert!(matches!(
        SigningKeySet::new(unknown, vec![retiring.public_key().clone()], vec![]),
        Err(CryptoError::KeySet)
    ));
    let published = vec![retiring.public_key().clone(), active.public_key().clone()];
    let keys =
        SigningKeySet::new(active, published, vec![retired.public_key().clone()]).expect("key set");
    let by_active = keys.sign(TokenType::Id, &claims).expect("sign");
    for token in [&by_active, &by_retiring] {
        keys.verify::<IdTokenClaims>(token, ISSUER, now())
            .expect("should be accepted");
        keys.verify_id_token_hint(token, ISSUER, now())
            .expect("should be accepted");
    }
    assert!(matches!(
        keys.verify::<IdTokenClaims>(&by_retired, ISSUER, now()),
        Err(CryptoError::UnknownKey)
    ));
    keys.verify_id_token_hint(&by_retired, ISSUER, now())
        .expect("should be accepted");
    assert!(matches!(
        keys.verify_id_token_hint(&by_unknown, ISSUER, now()),
        Err(CryptoError::UnknownKey)
    ));
    let kids: Vec<_> = keys
        .jwks()
        .keys
        .iter()
        .map(|key| key.kid.as_str())
        .collect();
    assert_eq!(kids, ["retiring", "active"]);

    let signer = Rs256Key::generate("same").expect("key");
    let twin = Rs256Key::generate("same").expect("key");
    let published = vec![signer.public_key().clone()];
    assert!(matches!(
        SigningKeySet::new(signer, published, vec![twin.public_key().clone()]),
        Err(CryptoError::KeySet)
    ));
}

/// A private key exports as the PKCS#8 PEM `openssl` writes, byte for byte, so
/// a key read from a fixture writes back the same file. The export fills the
/// buffer it was allocated, so it never reallocated and left a copy unzeroized.
#[test]
fn private_key_pem_writes_back_the_pem_it_was_read_from() {
    let pem = include_str!("../../../../tests/sdk-vectors/keys/key-2025.pem");
    let key = Rs256Key::from_pem("2025", pem).expect("fixture key");
    let exported = key.private_key_pem().expect("export PEM");
    assert_eq!(exported.as_str(), pem);
    assert_eq!(exported.capacity(), exported.len());
}

/// A JWK thumbprint matches RFC 7638's example, and names the key whatever its ID.
#[test]
fn thumbprints_match_rfc() {
    let jwk = Jwk {
        alg: None,
        e: "AQAB".to_owned(),
        key_ops: None,
        kid: "example".to_owned(),
        kty: KeyType::Rsa,
        n: "0vx7agoebGcQSuuPiLJXZptN9nndrQmbXEps2aiAFbWhM78LhWx4cbbfAAtVT86zwu1RK7aPFFxuhDR1L6tSoc_BJECPebWKRXjBZCiFV4n3oknjhMstn64tZ_2W-5JsGY4Hc5n9yBXArwl93lqt7_RN5w6Cf0h4QyQ5v-65YGjQR0_FDW2QvzqY368QQMicAtaSqzs8KJZgnYb9c7d0zgdAZHzu6qMQvRL5hajrn1n91CbOpbISD08qNLyrdkt-bFTWhAI4vMQFh6WeZu0fM4lFd2NcRwr3XPksINHaQ-G_xBniIqbw0Ls1jF44-csFCur-kEgU8awapJzKnqDKgw".to_owned(),
        key_use: None,
    };
    let thumbprint = |jwk: Jwk| PublicKey::from_jwk(jwk).expect("key").thumbprint();
    let example = thumbprint(jwk.clone());
    assert_eq!(
        example.encoded(),
        "NzbLsXh8uDCcd-6MNwXF4W_7noWXFZAfHkxZsRGC9Xs"
    );
    let renamed = Jwk {
        kid: "renamed".to_owned(),
        ..jwk
    };
    assert_eq!(thumbprint(renamed), example);
}

/// Text that is not PEM, a key ID with whitespace and an undersized key are refused.
#[test]
fn rsa_configuration_boundaries() {
    assert!(Rs256Key::from_pem("key", "not PEM").is_err());
    assert!(Rs256Key::generate("has whitespace").is_err());
    let small = include_str!("../../../../tests/sdk-vectors/keys/key-weak.pem");
    assert!(matches!(
        Rs256Key::from_pem("small", small),
        Err(CryptoError::Key(rejected)) if rejected.to_string() == "TooSmall"
    ));
}

/// A key restored from its PEM or DER export publishes the same key and verifies
/// the original's tokens, which another key of the same ID refuses.
#[test]
fn exported_keys_verify_the_original_keys_tokens() {
    let key = Rs256Key::generate("persistent").expect("RSA key");
    let claims = IdTokenClaims {
        iss: ISSUER.into(),
        sub: "user".into(),
        aud: Audience::One("client".into()),
        azp: None,
        iat: now(),
        exp: now() + chrono::TimeDelta::minutes(5),
        nbf: None,
        nonce: None,
        authentication: AuthenticationClaims::default(),
        profile: ProfileClaims::default(),
    };
    let token = key.sign(TokenType::Id, &claims).expect("sign");
    let pem = key.private_key_pem().expect("export PEM");
    let der = key.private_key_der().expect("export DER");
    for restored in [
        Rs256Key::from_pem("persistent", &pem).expect("restore PEM"),
        Rs256Key::from_der("persistent", &der).expect("restore DER"),
    ] {
        assert_eq!(restored.jwks(), key.jwks());
        let verified =
            SigningKeySet::single(restored).verify::<IdTokenClaims>(&token, ISSUER, now());
        assert_eq!(verified.expect("verify"), claims);
    }
    let unrelated = SigningKeySet::single(Rs256Key::generate("persistent").expect("RSA key"));
    assert!(matches!(
        unrelated.verify::<IdTokenClaims>(&token, ISSUER, now()),
        Err(CryptoError::Signature)
    ));
}
