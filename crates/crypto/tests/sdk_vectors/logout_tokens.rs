//! Cases for back-channel logout tokens.

use super::{CLIENT, Expected, ISSUER, NEW_KID, OLD_KID, Vectors, at};
use chrono::Duration;
use serde_json::{Value, json};
use sourceorigin_common::protocol::{
    claims::LogoutTokenClaims,
    jwt::TokenType,
    sdk::{ErrorCategory, ErrorReason},
};

impl Vectors {
    /// Back-channel logout token cases, validated for the client (OIDC Back-Channel
    /// Logout 1.0 §2.6).
    pub(super) fn logout_tokens(&mut self) {
        let jwks = self.jwks(&[OLD_KID, NEW_KID]);
        let logout = Self::logout_claims();
        let logout_case = |token: String| {
            json!({
                "issuer": ISSUER, "jwks": jwks, "kind": "logout", "audience": CLIENT,
                "token": token,
            })
        };
        self.token(
            "logout-valid",
            "a session logout token as auth sends it",
            logout_case(Self::sign(&self.old, TokenType::Logout, &logout)),
            Expected::ok(&logout),
        );
        let subject = LogoutTokenClaims {
            sid: None,
            ..logout.clone()
        };
        self.token(
            "logout-subject",
            "a subject logout token names sub alone",
            logout_case(Self::sign(&self.old, TokenType::Logout, &subject)),
            Expected::ok(&subject),
        );
        let boundary = LogoutTokenClaims {
            exp: logout.iat + Duration::minutes(10),
            ..logout.clone()
        };
        self.token(
            "logout-lifetime-boundary",
            "a token valid for exactly 10 minutes is accepted",
            logout_case(Self::sign(&self.old, TokenType::Logout, &boundary)),
            Expected::ok(&boundary),
        );
        self.token(
            "logout-wrong-type",
            "an ID token is not a logout token",
            logout_case(Self::sign(&self.old, TokenType::Id, &Self::id_claims())),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::WrongType),
        );
        for (name, description, change, reason) in [
            (
                "logout-issued-in-future",
                "iat more than 30 seconds in the future is rejected",
                (|claims: &mut Value| {
                    claims["iat"] = json!(at(31).timestamp());
                    claims["exp"] = json!(at(151).timestamp());
                }) as fn(&mut Value),
                ErrorReason::IssuedInFuture,
            ),
            (
                "logout-expired",
                "exp 30 seconds in the past is expired: the leeway ends there",
                |claims| {
                    claims["iat"] = json!(at(-150).timestamp());
                    claims["exp"] = json!(at(-30).timestamp());
                },
                ErrorReason::Expired,
            ),
            (
                "logout-lifetime-too-long",
                "exp more than 10 minutes after iat is rejected",
                |claims| claims["exp"] = json!(at(-10 + 601).timestamp()),
                ErrorReason::LifetimeTooLong,
            ),
            (
                "logout-missing-events",
                "a token without the back-channel logout event is rejected",
                |claims| drop(claims.as_object_mut().expect("claims").remove("events")),
                ErrorReason::InvalidClaims,
            ),
            (
                "logout-nonce",
                "a nonce, even null, is rejected, so an ID token never passes as a logout token",
                |claims| claims["nonce"] = Value::Null,
                ErrorReason::InvalidClaims,
            ),
            (
                "logout-no-target",
                "a token naming neither sub nor sid is rejected",
                |claims| {
                    let claims = claims.as_object_mut().expect("claims");
                    claims.remove("sub");
                    claims.remove("sid");
                },
                ErrorReason::InvalidClaims,
            ),
            (
                "logout-wrong-audience",
                "aud must be the client",
                |claims| claims["aud"] = json!("another-client"),
                ErrorReason::WrongAudience,
            ),
            (
                "logout-extra-audience",
                "aud naming another client too is rejected",
                |claims| claims["aud"] = json!([CLIENT, "another-client"]),
                ErrorReason::WrongAudience,
            ),
        ] {
            let mut claims = serde_json::to_value(&logout).expect("serialize claims");
            change(&mut claims);
            self.token(
                name,
                description,
                logout_case(Self::sign(&self.old, TokenType::Logout, &claims)),
                Expected::error(ErrorCategory::InvalidToken, reason),
            );
        }
    }
}
