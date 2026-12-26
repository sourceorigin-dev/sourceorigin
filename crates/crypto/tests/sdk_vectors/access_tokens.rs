//! Cases for access tokens.

use super::{Expected, ISSUER, NEW_KID, OLD_KID, RESOURCE, Vectors, at};
use aws_lc_rs::{
    rand::SystemRandom,
    signature::{RSA_PKCS1_SHA256, RsaKeyPair},
};
use base64::{Engine, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::Serialize;
use serde_json::{Value, json};
use sourceorigin_common::protocol::{
    claims::{AccessTokenClaims, Actor, Amr, Audience, Confirmation},
    jwt::{Algorithm, TokenType},
    sdk::{ErrorCategory, ErrorReason},
};
use sourceorigin_crypto::Digest;

/// A 1024-bit key, too weak for any SDK to accept.
const WEAK_KID: &str = "key-weak";
/// The modulus of `keys/key-weak.pem`, in base64url: aws-lc-rs refuses to load a
/// 1024-bit key at all, so its public half is written here.
const WEAK_MODULUS: &str = "vif7rlXGNRP659r3qzSkhKuklfEcv2Wblz9UyHGx6HCjCuS0RmCLBvaJbW2ok47RCp1DddBovwMfCVmxSzfctbm7I9-juCc5LbOeyS3BZSkTZ10FQerfQFF179XlMOM3Bi7rC7REoWNU_jOvkMzTkZXXMxP-T8phpuEaYxTtJE0";

impl Vectors {
    /// Access token cases: tokens the SDK accepts, and tokens it refuses, each with
    /// the error it reports.
    pub(super) fn access_tokens(&mut self) {
        let during = self.jwks(&[OLD_KID, NEW_KID]);
        let access = Self::access_claims();
        let access_case = |token: String, jwks: &Value| {
            json!({
                "issuer": ISSUER, "jwks": jwks, "kind": "access",
                "audience": RESOURCE, "token": token,
            })
        };
        let valid = Self::sign(&self.old, TokenType::Access, &access);
        self.token(
            "access-valid",
            "an access token as auth issues it",
            access_case(valid.clone(), &during),
            Expected::ok(&access),
        );
        let mut unknown = serde_json::to_value(&access).expect("claims");
        unknown["amr"] = json!(["pop", "hwk"]);
        unknown["acr"] = json!("urn:example:gold");
        let mut known = access.clone();
        known.authentication.amr = vec![Amr::Pop];
        known.authentication.acr = None;
        self.token(
            "access-unknown-authentication",
            "amr values the SDK does not know are dropped, and an unknown acr reads as none",
            access_case(Self::sign(&self.old, TokenType::Access, &unknown), &during),
            Expected::ok(&known),
        );
        let mut reserved = access.clone();
        reserved.act = Some(Actor {
            sub: "orders-api".into(),
            act: Some(Box::new(Actor {
                sub: "gateway".into(),
                act: None,
            })),
        });
        reserved.cnf = Some(Confirmation {
            jkt: Some("0ZcOCORZNYy-DWpqq30jZyJGHTN0d2HglBV3uiguA4I".into()),
        });
        self.token(
            "access-reserved-claims",
            "act and cnf parse",
            access_case(Self::sign(&self.old, TokenType::Access, &reserved), &during),
            Expected::ok(&reserved),
        );
        let mut new_key = access.clone();
        new_key.jti = "01936f3e-8c00-7000-8000-000000000005"
            .parse()
            .expect("token ID");
        self.token(
            "access-new-key",
            "a token signed by the rotated-in key verifies during the rotation",
            access_case(Self::sign(&self.new, TokenType::Access, &new_key), &during),
            Expected::ok(&new_key),
        );
        self.token(
            "access-old-key-after-rotation",
            "once the old key is withdrawn its tokens have an unknown kid",
            access_case(valid.clone(), &self.jwks(&[NEW_KID])),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::UnknownKey),
        );
        self.token(
            "access-unknown-kid",
            "a kid absent from the published set is rejected",
            access_case(
                Self::sign(&self.new, TokenType::Access, &access),
                &self.jwks(&[OLD_KID]),
            ),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::UnknownKey),
        );
        self.token(
            "access-malformed",
            "a token that is not three base64url segments is malformed",
            access_case("eyJhbGciOiJSUzI1NiJ9.e30".into(), &during),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::Malformed),
        );
        self.token(
            "access-wrong-type",
            "an ID token's typ is rejected where an access token is expected",
            access_case(Self::sign(&self.old, TokenType::Id, &access), &during),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::WrongType),
        );
        let header = |alg: &str, kid: &str| {
            json!({
                "alg": alg, "kid": kid, "typ": TokenType::Access.as_str(),
            })
        };
        let unsigned = Self::unsigned(&header("none", OLD_KID), &access);
        self.token(
            "access-alg-none",
            "unsigned tokens are never accepted",
            access_case(format!("{unsigned}."), &during),
            Expected::error(
                ErrorCategory::InvalidToken,
                ErrorReason::UnsupportedAlgorithm,
            ),
        );
        let input = Self::unsigned(&header("HS256", OLD_KID), &access);
        let public_key = self.old.public_key().pem();
        let mac = Digest::hmac(public_key.as_bytes(), input.as_bytes()).encoded();
        self.token(
            "access-alg-hs256",
            "HMAC keyed with the public key (algorithm confusion) is rejected",
            access_case(format!("{input}.{mac}"), &during),
            Expected::error(
                ErrorCategory::InvalidToken,
                ErrorReason::UnsupportedAlgorithm,
            ),
        );
        let (signed, signature) = valid.rsplit_once('.').expect("compact token");
        let mut tampered = URL_SAFE_NO_PAD.decode(signature).expect("signature bytes");
        tampered[10] ^= 1;
        self.token(
            "access-tampered-signature",
            "a signature that does not verify is rejected",
            access_case(
                format!("{signed}.{}", URL_SAFE_NO_PAD.encode(tampered)),
                &during,
            ),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::BadSignature),
        );
        let weak_jwks = json!({ "keys": [{
            "alg": Algorithm::Rs256.as_str(), "e": "AQAB", "kid": WEAK_KID, "kty": "RSA",
            "n": WEAK_MODULUS, "use": "sig",
        }]});
        let weak_input = Self::unsigned(&header(Algorithm::Rs256.as_str(), WEAK_KID), &access);
        self.token(
            "access-weak-key",
            "a 1024-bit RSA key verifies nothing: the key set is at fault",
            access_case(
                format!("{weak_input}.{}", URL_SAFE_NO_PAD.encode([0; 128])),
                &weak_jwks,
            ),
            Expected::error(ErrorCategory::Keys, ErrorReason::UnusableKey),
        );
        let old_key = self.jwks(&[OLD_KID]);
        let altered = |members: &[&str], component: &dyn Fn(Vec<u8>) -> Vec<u8>| {
            let mut jwks = old_key.clone();
            for member in members {
                let value = jwks["keys"][0][member].as_str().expect("key member");
                let bytes = URL_SAFE_NO_PAD.decode(value).expect("base64url");
                jwks["keys"][0][member] = json!(URL_SAFE_NO_PAD.encode(component(bytes)));
            }
            jwks
        };
        self.token(
            "access-small-exponent",
            "an RSA key whose exponent is not 65537 verifies nothing: the key set is at fault",
            access_case(valid.clone(), &altered(&["e"], &|_| vec![3])),
            Expected::error(ErrorCategory::Keys, ErrorReason::UnusableKey),
        );
        self.token(
            "access-zero-modulus",
            "an RSA modulus of zero bytes alone verifies nothing: the key set is at fault",
            access_case(valid.clone(), &altered(&["n"], &|_| vec![0; 257])),
            Expected::error(ErrorCategory::Keys, ErrorReason::UnusableKey),
        );
        let padded = altered(&["n", "e"], &|bytes| [vec![0], bytes].concat());
        self.token(
            "access-padded-key",
            "leading zero bytes in a key's n and e change nothing",
            access_case(valid.clone(), &padded),
            Expected::ok(&access),
        );
        let mut incomplete = serde_json::to_value(&access).expect("serialize claims");
        incomplete
            .as_object_mut()
            .expect("claims object")
            .remove("exp");
        self.token(
            "access-missing-exp",
            "a token without a required claim is rejected",
            access_case(
                Self::sign(&self.old, TokenType::Access, &incomplete),
                &during,
            ),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::InvalidClaims),
        );
        for (name, description, change, reason) in [
            (
                "access-wrong-issuer",
                "iss must equal the issuer exactly",
                (|claims: &mut AccessTokenClaims| claims.iss = format!("{ISSUER}/"))
                    as fn(&mut AccessTokenClaims),
                ErrorReason::IssuerMismatch,
            ),
            (
                "access-wrong-audience",
                "aud must contain the resource",
                |claims| claims.aud = Audience::One("https://files.example.com".into()),
                ErrorReason::WrongAudience,
            ),
            (
                "access-expired",
                "exp 30 seconds in the past is expired: the leeway ends there",
                |claims| claims.exp = at(-30),
                ErrorReason::Expired,
            ),
            (
                "access-not-yet-valid",
                "nbf more than 30 seconds in the future is not yet valid",
                |claims| claims.nbf = Some(at(31)),
                ErrorReason::NotYetValid,
            ),
            (
                "access-issued-in-future",
                "iat more than 30 seconds in the future is rejected",
                |claims| claims.iat = at(31),
                ErrorReason::IssuedInFuture,
            ),
        ] {
            let mut claims = access.clone();
            change(&mut claims);
            self.token(
                name,
                description,
                access_case(Self::sign(&self.old, TokenType::Access, &claims), &during),
                Expected::error(ErrorCategory::InvalidToken, reason),
            );
        }
        let mut leeway = access.clone();
        leeway.exp = at(-29);
        leeway.nbf = Some(at(30));
        leeway.iat = at(30);
        self.token(
            "access-within-leeway",
            "exp 29 seconds past, and nbf and iat 30 seconds ahead, are within the leeway",
            access_case(Self::sign(&self.old, TokenType::Access, &leeway), &during),
            Expected::ok(&leeway),
        );
        let mut media_type = header(Algorithm::Rs256.as_str(), OLD_KID);
        media_type["typ"] = json!("application/at+jwt");
        self.token(
            "access-media-type",
            "typ may be written as the media type application/at+jwt (RFC 9068 §4)",
            access_case(self.sign_header(&media_type, &access), &during),
            Expected::ok(&access),
        );
        let mut critical = header(Algorithm::Rs256.as_str(), OLD_KID);
        critical["crit"] = json!(["unknown_extension"]);
        critical["unknown_extension"] = json!(true);
        self.token(
            "access-critical-header",
            "a correctly signed token with a critical extension the SDK does not \
             understand is rejected (RFC 7515 §4.1.11)",
            access_case(self.sign_header(&critical, &access), &during),
            Expected::error(
                ErrorCategory::InvalidToken,
                ErrorReason::UnsupportedCriticalHeader,
            ),
        );
    }

    /// Signs `claims` under a hand-written `header` with the old key, for headers
    /// auth's signer never writes.
    fn sign_header(&self, header: &Value, claims: &impl Serialize) -> String {
        let input = Self::unsigned(header, claims);
        let key = self.old.private_key_der().expect("DER");
        let pair = RsaKeyPair::from_pkcs8(&key).expect("test key");
        let mut signature = vec![0; pair.public_modulus_len()];
        pair.sign(
            &RSA_PKCS1_SHA256,
            &SystemRandom::new(),
            input.as_bytes(),
            &mut signature,
        )
        .expect("signature");
        format!("{input}.{}", URL_SAFE_NO_PAD.encode(signature))
    }

    /// The part of a compact token a signature covers: `header` and `claims` in base64url.
    fn unsigned(header: &Value, claims: &impl Serialize) -> String {
        format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(header).expect("header")),
            URL_SAFE_NO_PAD.encode(serde_json::to_vec(claims).expect("claims"))
        )
    }
}
