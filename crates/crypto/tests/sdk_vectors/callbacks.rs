//! Cases for the authorization response.

use super::{Case, Expected, ISSUER, STATE, Vectors};
use serde_json::json;
use sourceorigin_common::protocol::{
    oauth::{ErrorCode, ErrorDescription, ErrorResponse},
    sdk::{ErrorCategory, ErrorReason},
};

/// Authorization code in callbacks.
const CODE: &str = "pac_v1_01936f3e-8c00-7000-8000-000000000004.c2VjcmV0";

impl Expected {
    /// An `oauth` failure: auth denied the authorization with `access_denied` and
    /// `description`, which the SDK reports with the characters RFC 6749 forbids
    /// replaced.
    fn denied(description: &str) -> Self {
        Self::refused(&json!({
            "code": ErrorCategory::OAuth,
            "response": ErrorResponse {
                error: ErrorCode::AccessDenied,
                error_description: Some(ErrorDescription::lossy(description)),
            },
        }))
    }
}

impl Vectors {
    /// Authorization response cases (RFC 9207 §2.4). Failures happen before any code
    /// exchange.
    pub(super) fn callbacks(&mut self) {
        let other = "https://evil.example.com";
        for (name, description, advertised, parameters, expected) in [
            (
                "iss-match",
                "iss equal to the issuer is accepted",
                true,
                json!({ "code": CODE, "state": STATE, "iss": ISSUER }),
                Expected::Ok(json!({ "code": CODE })),
            ),
            (
                "iss-mismatch",
                "iss naming another issuer is a mix-up attack",
                true,
                json!({ "code": CODE, "state": STATE, "iss": other }),
                Expected::error(ErrorCategory::Callback, ErrorReason::IssuerMismatch),
            ),
            (
                "iss-missing-advertised",
                "iss is required once the metadata advertises it",
                true,
                json!({ "code": CODE, "state": STATE }),
                Expected::error(ErrorCategory::Callback, ErrorReason::MissingIssuer),
            ),
            (
                "iss-missing-not-advertised",
                "iss may be absent when the metadata does not advertise it",
                false,
                json!({ "code": CODE, "state": STATE }),
                Expected::Ok(json!({ "code": CODE })),
            ),
            (
                "state-mismatch",
                "state from another login attempt is rejected before iss is checked",
                true,
                json!({ "code": CODE, "state": "another-state", "iss": other }),
                Expected::error(ErrorCategory::Callback, ErrorReason::StateMismatch),
            ),
            (
                "error-response",
                "an error from the issuer is reported as an OAuth error",
                true,
                json!({ "error": "access_denied", "error_description": "the user denied the request", "state": STATE, "iss": ISSUER }),
                Expected::denied("the user denied the request"),
            ),
            (
                "error-response-lossy-description",
                "a description with characters RFC 6749 forbids is reported with `\"` as `'` \
                 and every other as `?`",
                true,
                json!({ "error": "access_denied", "error_description": "the \"user\" declined \u{e9}", "state": STATE, "iss": ISSUER }),
                Expected::denied("the \"user\" declined \u{e9}"),
            ),
            (
                "error-response-iss-mismatch",
                "iss is checked on error responses too, before the error is trusted",
                true,
                json!({ "error": "access_denied", "state": STATE, "iss": other }),
                Expected::error(ErrorCategory::Callback, ErrorReason::IssuerMismatch),
            ),
            (
                "missing-code",
                "a response with neither code nor error is rejected",
                true,
                json!({ "state": STATE, "iss": ISSUER }),
                Expected::error(ErrorCategory::Callback, ErrorReason::MissingCode),
            ),
        ] {
            self.case(
                &format!("callbacks/{name}.json"),
                &Case {
                    description,
                    now: None,
                    input: json!({
                        "issuer": ISSUER,
                        "authorization_response_iss_parameter_supported": advertised,
                        "state": STATE,
                        "parameters": parameters,
                    }),
                    expected,
                },
            );
        }
    }
}
