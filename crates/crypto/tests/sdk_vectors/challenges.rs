//! Cases for `WWW-Authenticate` challenges.

use super::{Case, Expected, RESOURCE, Vectors};
use serde_json::json;
use sourceorigin_common::protocol::{
    challenge::{BearerChallenge, BearerError},
    step_up::StepUpRequirement,
};

impl Vectors {
    /// Challenge cases. Format cases go both ways: the challenge formats to exactly
    /// the header and the header parses back. Parse cases only parse.
    pub(super) fn challenges(&mut self) {
        let metadata = || {
            Some(
                format!("{RESOURCE}/.well-known/oauth-protected-resource")
                    .parse()
                    .expect("metadata URL"),
            )
        };
        let scope = |scopes: &str| Some(scopes.parse().expect("scopes"));
        for (name, description, challenge) in [
            (
                "missing-token",
                "no token was sent and the resource has no metadata",
                BearerChallenge::default(),
            ),
            (
                "missing-token-scope",
                "no token was sent; the challenge names the scope the handler enforces",
                BearerChallenge {
                    scope: scope("notes:read"),
                    resource_metadata: metadata(),
                    ..BearerChallenge::default()
                },
            ),
            (
                "invalid-token",
                "the token failed validation",
                BearerChallenge {
                    error_description: "the access token expired".parse().ok(),
                    resource_metadata: metadata(),
                    ..BearerChallenge::error(BearerError::InvalidToken)
                },
            ),
            (
                "insufficient-scope",
                "the token lacks a scope; the challenge names every scope required",
                BearerChallenge {
                    scope: scope("notes:read notes:write"),
                    resource_metadata: metadata(),
                    ..BearerChallenge::error(BearerError::InsufficientScope)
                },
            ),
            (
                "insufficient-user-authentication",
                "the user must confirm with a passkey within the last five minutes",
                BearerChallenge {
                    error_description: "A passkey confirmation is required".parse().ok(),
                    resource_metadata: metadata(),
                    ..BearerChallenge::step_up(StepUpRequirement::passkey_within(300))
                },
            ),
            (
                "invalid-request",
                "the request sent a token in more than one way",
                BearerChallenge::error(BearerError::InvalidRequest),
            ),
        ] {
            let header = challenge.to_string();
            assert_eq!(
                header.parse::<BearerChallenge>().as_ref(),
                Ok(&challenge),
                "{name}: the header does not parse back to the challenge"
            );
            self.case(
                &format!("challenges/{name}.json"),
                &Case {
                    description,
                    now: None,
                    input: json!({ "challenge": challenge }),
                    expected: Expected::Ok(json!({
                        "status": challenge.status(),
                        "header": header,
                    })),
                },
            );
        }
        for (name, description, header) in [
            (
                "parse-unknown-error",
                "an error code this version does not know is kept, with the rest of \
                 the challenge",
                "Bearer error=\"invalid_dpop_proof\", scope=\"notes:read\"",
            ),
            (
                "parse-reordered",
                "parameters in any order, with token values; the first known acr is the target",
                "Bearer max_age=300, acr_values=\"urn:example:gold phr\", \
                 error=insufficient_user_authentication",
            ),
            (
                "parse-other-schemes",
                "the Bearer challenge is found among others, including token68 credentials; \
                 escapes resolve and unknown parameters are ignored",
                "Negotiate YWJjZA==, DPoP algs=\"ES256 PS256\", bearer realm=\"no\\tes\", \
                 error=\"invalid_token\", error_description=\"token 'abc' expired\"",
            ),
            (
                "parse-missing-comma",
                "parameters must be separated by commas, so this header has no valid challenge",
                "Bearer error=\"invalid_token\"scope=\"notes:write\"",
            ),
            (
                "parse-scheme-without-space",
                "parameters follow the scheme after a space (RFC 9110 §11), so this header \
                 has no valid challenge",
                "Bearer,error=invalid_token",
            ),
            (
                "parse-tab-in-scope",
                "scope tokens are separated by single spaces (RFC 6750 §3), so this header \
                 has no valid challenge",
                "Bearer error=\"insufficient_scope\", scope=\"notes:read\tnotes:write\"",
            ),
            (
                "parse-forbidden-description",
                "error_description may not contain a quote (RFC 6750 §3), so this header has \
                 no valid challenge",
                "Bearer error=\"invalid_token\", error_description=\"say \\\"hi\\\"\"",
            ),
        ] {
            let challenge: Option<BearerChallenge> = header.parse().ok();
            self.case(
                &format!("challenges/{name}.json"),
                &Case {
                    description,
                    now: None,
                    input: json!({ "header": header }),
                    expected: Expected::ok(&json!({ "challenge": challenge })),
                },
            );
        }
    }
}
