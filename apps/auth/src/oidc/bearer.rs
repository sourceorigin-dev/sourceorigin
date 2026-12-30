//! Bearer credentials (RFC 6750) of the endpoints that take a token.

use super::{AuthScheme, Challenge, OAuthCode, OAuthError, Reject};
use axum::{
    extract::FromRequestParts,
    http::{HeaderValue, header, request::Parts},
};
use sourceorigin_common::protocol::{
    challenge::{BearerChallenge, BearerCredentials, BearerError},
    claims::AccessTokenClaims,
};
use sourceorigin_crypto::{InitialAccessToken, RegistrationAccessToken};
use std::marker::PhantomData;

/// A kind of token an endpoint takes as bearer credentials.
pub(super) trait BearerToken {
    /// What a rejection asks the client to send.
    const NAME: &'static str;
}

impl BearerToken for AccessTokenClaims {
    const NAME: &'static str = "an access token";
}

impl BearerToken for InitialAccessToken {
    const NAME: &'static str = "an initial access token";
}

impl BearerToken for RegistrationAccessToken {
    const NAME: &'static str = "the registration access token";
}

/// Extracts the request's bearer token, a `T` that is still to be verified (RFC
/// 6750 §2.1). A missing token is challenged without an error code, and a
/// malformed `Authorization` header with `invalid_request` (RFC 6750 §3.1).
pub(super) struct Bearer<T> {
    /// The token, as sent.
    pub(super) token: String,
    /// The kind of token.
    kind: PhantomData<fn() -> T>,
}

impl<S: Send + Sync, T: BearerToken> FromRequestParts<S> for Bearer<T> {
    type Rejection = OAuthError;

    fn from_request_parts(
        parts: &mut Parts,
        _: &S,
    ) -> impl Future<Output = Result<Self, OAuthError>> + Send {
        let expected = || format!("send {} as {} credentials", T::NAME, AuthScheme::Bearer);
        let values = parts.headers.get_all(header::AUTHORIZATION);
        let token = match BearerCredentials::read(values.iter().map(HeaderValue::as_bytes)) {
            BearerCredentials::Token(token) => Ok(token.to_owned()),
            BearerCredentials::Missing => Err(OAuthCode::InvalidToken
                .reject(expected())
                .challenged(Challenge::Bearer(BearerChallenge::default()))),
            BearerCredentials::Malformed => Err(OAuthCode::InvalidRequest
                .reject(format!(
                    "the Authorization header is malformed: {}",
                    expected()
                ))
                .challenged(Challenge::bearer(BearerError::InvalidRequest))),
        };
        let kind = PhantomData;
        std::future::ready(token.map(|token| Self { token, kind }))
    }
}
