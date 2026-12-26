//! Cases for the issuer's metadata document.

use super::{Case, Expected, ISSUER, Vectors};
use serde_json::json;
use sourceorigin_common::protocol::{
    claims::Acr,
    jwt::{Algorithm, Claim},
    metadata::ServerMetadata,
    oauth::{
        ClientAuthMethod, CodeChallengeMethod, GrantType, ResponseMode, ResponseType, Scope,
        SubjectType,
    },
    sdk::{ErrorCategory, ErrorReason},
};

impl Vectors {
    /// Discovery cases: the document is checked before anything else is trusted.
    pub(super) fn discovery(&mut self) {
        let metadata = Self::metadata();
        let valid = serde_json::to_value(&metadata).expect("serialize metadata");
        self.case(
            "discovery/valid.json",
            &Case {
                description: "auth's metadata document for the configured issuer",
                now: None,
                input: json!({ "issuer": ISSUER, "document": valid }),
                expected: Expected::ok(&metadata),
            },
        );
        let mut mismatch = valid.clone();
        mismatch["issuer"] = json!(format!("{ISSUER}/"));
        self.case(
            "discovery/issuer-mismatch.json",
            &Case {
                description: "the returned issuer must equal the configured one exactly, \
                              so a trailing slash fails",
                now: None,
                input: json!({ "issuer": ISSUER, "document": mismatch }),
                expected: Expected::error(ErrorCategory::Discovery, ErrorReason::IssuerMismatch),
            },
        );
        let mut newer = valid.clone();
        newer["code_challenge_methods_supported"] = json!(["plain", "S256"]);
        newer["grant_types_supported"]
            .as_array_mut()
            .expect("grant types")
            .push(json!("urn:example:grant-type:future"));
        newer["acr_values_supported"] = json!(["phrh", "phr", "urn:sourceorigin:acr:social"]);
        self.case(
            "discovery/unknown-values.json",
            &Case {
                description: "advertised values this version does not know are dropped, \
                              so a newer issuer does not break older SDKs",
                now: None,
                input: json!({ "issuer": ISSUER, "document": newer }),
                expected: Expected::ok(&metadata),
            },
        );
        let without_registration = ServerMetadata {
            registration_endpoint: None,
            ..metadata
        };
        self.case(
            "discovery/without-registration.json",
            &Case {
                description: "an issuer need not support dynamic registration",
                now: None,
                input: json!({ "issuer": ISSUER, "document": without_registration }),
                expected: Expected::ok(&without_registration),
            },
        );
        for (case, field, path) in [
            ("insecure-endpoint", "token_endpoint", "token"),
            ("insecure-registration", "registration_endpoint", "register"),
        ] {
            let mut insecure = valid.clone();
            insecure[field] = json!(format!("http://auth.example.com/oauth/{path}"));
            self.case(
                &format!("discovery/{case}.json"),
                &Case {
                    description: "every endpoint must use https, or credentials and keys would \
                                  cross the network in the clear (OIDC Discovery 1.0 §3)",
                    now: None,
                    input: json!({ "issuer": ISSUER, "document": insecure }),
                    expected: Expected::error(
                        ErrorCategory::Discovery,
                        ErrorReason::InvalidDocument,
                    ),
                },
            );
        }
        let mut no_pkce = valid;
        no_pkce
            .as_object_mut()
            .expect("metadata object")
            .remove("code_challenge_methods_supported");
        self.case(
            "discovery/missing-code-challenge-methods.json",
            &Case {
                description: "without code_challenge_methods_supported the issuer does not \
                              support PKCE (RFC 8414 §2), so it cannot be used",
                now: None,
                input: json!({ "issuer": ISSUER, "document": no_pkce }),
                expected: Expected::error(ErrorCategory::Discovery, ErrorReason::PkceUnsupported),
            },
        );
    }

    /// The metadata auth publishes for [`ISSUER`].
    fn metadata() -> ServerMetadata {
        let url = |path: &str| format!("{ISSUER}{path}").parse().expect("endpoint URL");
        ServerMetadata {
            issuer: ISSUER.into(),
            authorization_endpoint: url("/oauth/authorize"),
            token_endpoint: url("/oauth/token"),
            introspection_endpoint: Some(url("/oauth/introspect")),
            revocation_endpoint: url("/oauth/revoke"),
            userinfo_endpoint: url("/oidc/userinfo"),
            pushed_authorization_request_endpoint: Some(url("/oauth/par")),
            device_authorization_endpoint: Some(url("/oauth/device_authorization")),
            registration_endpoint: Some(url("/oauth/register")),
            require_pushed_authorization_requests: false,
            end_session_endpoint: url("/oidc/logout"),
            jwks_uri: url("/.well-known/jwks.json"),
            service_documentation: "https://github.com/sourceorigin-dev/sourceorigin#oidc-clients"
                .parse()
                .expect("documentation URL"),
            op_policy_uri: Some(
                "https://sourceorigin.dev/privacy"
                    .parse()
                    .expect("policy URL"),
            ),
            op_tos_uri: Some("https://sourceorigin.dev/terms".parse().expect("terms URL")),
            scopes_supported: Scope::ALL.into(),
            response_types_supported: ResponseType::ALL.into(),
            response_modes_supported: ResponseMode::ALL.into(),
            grant_types_supported: GrantType::ALL.into(),
            token_endpoint_auth_methods_supported: ClientAuthMethod::ALL.into(),
            revocation_endpoint_auth_methods_supported: ClientAuthMethod::ALL.into(),
            code_challenge_methods_supported: CodeChallengeMethod::ALL.into(),
            subject_types_supported: SubjectType::ALL.into(),
            id_token_signing_alg_values_supported: Algorithm::ALL.into(),
            claims_supported: vec![
                Claim::Subject,
                Claim::Name,
                Claim::Username,
                Claim::Picture,
                Claim::Email,
                Claim::EmailVerified,
                Claim::ProfileVersion,
                Claim::AuthTime,
                Claim::Methods,
                Claim::AuthenticationClass,
                Claim::Session,
                Claim::Actor,
            ],
            acr_values_supported: Acr::ALL.into(),
            claims_parameter_supported: false,
            request_parameter_supported: false,
            request_uri_parameter_supported: false,
            authorization_response_iss_parameter_supported: true,
            backchannel_logout_supported: true,
            backchannel_logout_session_supported: true,
        }
    }
}
