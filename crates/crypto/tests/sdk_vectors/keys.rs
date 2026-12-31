//! Cases for key sets and the key cache.

use super::{Case, Expected, NEW_KID, NOW, OLD_KID, Vectors};
use serde_json::json;
use sourceorigin_common::protocol::{
    jwt::TokenType,
    sdk::{ErrorCategory, ErrorReason, SdkError},
};

impl Vectors {
    /// Key set cases: which `kid`s a set makes usable.
    pub(super) fn jwks_cases(&mut self) {
        for (name, description, kids) in [
            (
                "rotation-before",
                "before a rotation only the old key is published",
                &[OLD_KID][..],
            ),
            (
                "rotation-during",
                "during a rotation both keys are published, so tokens from either verify",
                &[OLD_KID, NEW_KID][..],
            ),
            (
                "rotation-after",
                "after a rotation only the new key is published",
                &[NEW_KID][..],
            ),
        ] {
            self.case(
                &format!("jwks/{name}.json"),
                &Case {
                    description,
                    now: None,
                    input: json!({ "jwks": self.jwks(kids) }),
                    expected: Expected::Ok(json!({ "kids": kids })),
                },
            );
        }
        let mut duplicate = self.jwks(&[OLD_KID, NEW_KID]);
        duplicate["keys"][1]["kid"] = json!(OLD_KID);
        self.case(
            "jwks/duplicate-kid.json",
            &Case {
                description: "two keys sharing a kid make the set ambiguous, so it is \
                              rejected and the previous set stays in use",
                now: None,
                input: json!({ "jwks": duplicate }),
                expected: Expected::error(ErrorCategory::Keys, ErrorReason::DuplicateKeyId),
            },
        );
        let mut unsupported = self.jwks(&[OLD_KID]);
        let keys = unsupported["keys"].as_array_mut().expect("keys array");
        keys.insert(
            0,
            json!({
                "kty": "EC", "crv": "P-256", "kid": "ec-1", "use": "sig", "alg": "ES256",
                "x": "f83OJ3D2xF1Bg8vub9tLe1gHMzV76e8Tus9uPHvRVEU",
                "y": "x_FEzRu9m36HLN_tue659LNpXW6pCyStikYjKIWI5a0",
            }),
        );
        keys.push(json!({ "kty": "oct", "kid": "hmac-1", "k": "c2VjcmV0" }));
        self.case(
            "jwks/unsupported-kty.json",
            &Case {
                description: "keys of an unsupported kty are skipped (RFC 7517 §5), not fatal",
                now: None,
                input: json!({ "jwks": unsupported }),
                expected: Expected::Ok(json!({ "kids": [OLD_KID] })),
            },
        );
        let mut encryption = self.jwks(&[OLD_KID, NEW_KID]);
        encryption["keys"][1]["use"] = json!("enc");
        self.case(
            "jwks/encryption-key.json",
            &Case {
                description: "a key published for encryption is never used to verify",
                now: None,
                input: json!({ "jwks": encryption }),
                expected: Expected::Ok(json!({ "kids": [OLD_KID] })),
            },
        );
    }

    /// Key cache cases: how long cached keys keep verifying while every refresh
    /// fails. The bound is auth's own `STALE_AFTER` for its stale key set.
    pub(super) fn key_cache(&mut self) {
        /// The `max-age` auth serves its key set with.
        const MAX_AGE: i64 = 3600;
        /// How long keys verify past their freshness while refreshes fail.
        const STALE_AFTER: i64 = 15 * 60;
        let input = json!({
            "jwks": self.jwks(&[NEW_KID]),
            "max_age": MAX_AGE,
            "fetched": NOW,
            "token": Self::sign(&self.new, TokenType::Access, &Self::access_claims()),
        });
        let verified = Expected::Ok(json!({ "kid": NEW_KID }));
        for (name, description, now, expected) in [
            (
                "fresh",
                "fresh keys verify without a fetch",
                NOW + MAX_AGE - 1,
                verified.clone(),
            ),
            (
                "stale",
                "stale keys keep verifying while refreshes fail, until 15 minutes past \
                 their freshness",
                NOW + MAX_AGE + STALE_AFTER - 1,
                verified,
            ),
            (
                "past-deadline",
                "15 minutes past their freshness, stale keys may trust a revoked key, so \
                 verification fails as keys unavailable and a resource server answers 503",
                NOW + MAX_AGE + STALE_AFTER,
                Expected::refused(&SdkError::category(ErrorCategory::Network)),
            ),
        ] {
            self.case(
                &format!("key-cache/{name}.json"),
                &Case {
                    description,
                    now: Some(now),
                    input: input.clone(),
                    expected,
                },
            );
        }
    }
}
