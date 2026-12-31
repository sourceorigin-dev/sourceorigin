//! Cases for ID tokens.

use super::{CLIENT, Expected, ISSUER, NEW_KID, NONCE, OLD_KID, Vectors, at};
use serde_json::json;
use sourceorigin_common::{
    ClientId,
    protocol::{
        claims::{Audience, IdTokenClaims},
        jwt::TokenType,
        sdk::{ErrorCategory, ErrorReason},
    },
};

impl Vectors {
    /// ID token cases, checked against the pending login's nonce and `max_age`. The
    /// fixture session signed in an hour before [`NOW`](super::NOW).
    pub(super) fn id_tokens(&mut self) {
        let jwks = self.jwks(&[OLD_KID, NEW_KID]);
        let id = Self::id_claims();
        let token = Self::sign(&self.old, TokenType::Id, &id);
        let id_case = |nonce: &str, max_age: Option<u64>, token: &str| {
            json!({
                "issuer": ISSUER, "jwks": jwks, "kind": "id", "audience": CLIENT,
                "nonce": nonce, "max_age": max_age, "token": token,
            })
        };
        self.token(
            "id-valid",
            "an ID token as auth issues it, matching the pending login",
            id_case(NONCE, Some(7200), &token),
            Expected::ok(&id),
        );
        self.token(
            "id-max-age-boundary",
            "auth_time exactly max_age plus the leeway ago is accepted",
            id_case(NONCE, Some(3570), &token),
            Expected::ok(&id),
        );
        self.token(
            "id-max-age",
            "auth_time one second older than max_age plus the leeway is rejected",
            id_case(NONCE, Some(3569), &token),
            Expected::error(
                ErrorCategory::InvalidToken,
                ErrorReason::AuthenticationTooOld,
            ),
        );
        self.token(
            "id-nonce-mismatch",
            "an ID token from another login attempt is rejected",
            id_case("another-nonce", None, &token),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::NonceMismatch),
        );
        self.token(
            "id-wrong-type",
            "an ID token signed with the access token typ is rejected",
            id_case(NONCE, None, &Self::sign(&self.old, TokenType::Access, &id)),
            Expected::error(ErrorCategory::InvalidToken, ErrorReason::WrongType),
        );
        for (name, description, change, reason) in [
            (
                "id-missing-auth-time",
                "without auth_time, max_age cannot be checked, so it fails",
                (|claims: &mut IdTokenClaims| claims.authentication.auth_time = None)
                    as fn(&mut IdTokenClaims),
                ErrorReason::AuthenticationTooOld,
            ),
            (
                "id-not-yet-valid",
                "nbf more than 30 seconds in the future is not yet valid",
                |claims| claims.nbf = Some(at(31)),
                ErrorReason::NotYetValid,
            ),
            (
                "id-extra-audience",
                "an audience naming another client is untrusted, even with azp set",
                |claims| {
                    claims.aud = Audience::Many(vec![CLIENT.into(), "untrusted-client".into()]);
                    claims.azp = Some(CLIENT.parse::<ClientId>().expect("client ID"));
                },
                ErrorReason::WrongAudience,
            ),
            (
                "id-wrong-azp",
                "azp naming another client is rejected",
                |claims| {
                    claims.azp = Some("another-client".parse::<ClientId>().expect("client ID"));
                },
                ErrorReason::WrongAuthorizedParty,
            ),
        ] {
            let mut claims = id.clone();
            change(&mut claims);
            self.token(
                name,
                description,
                id_case(
                    NONCE,
                    Some(7200),
                    &Self::sign(&self.old, TokenType::Id, &claims),
                ),
                Expected::error(ErrorCategory::InvalidToken, reason),
            );
        }
    }
}
