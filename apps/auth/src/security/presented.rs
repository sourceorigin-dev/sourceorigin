//! Decoding secret material a request presents.

use base64::Engine;
use sourceorigin_crypto::Secret;

/// Text a request presents that holds a secret, such as a token, a dashboard
/// handoff's state or code, or `Authorization: Basic` credentials. Its decodes
/// reject what doesn't decode without keeping the decode error, which can name a
/// symbol of the secret and its offset, so no log or response quotes part of the
/// secret.
pub(crate) struct PresentedSecret<'a>(pub(crate) &'a str);

impl PresentedSecret<'_> {
    /// Decodes the text as a [`Secret`], or returns `rejection()`.
    pub(crate) fn secret<R>(self, rejection: impl FnOnce() -> R) -> Result<Secret, R> {
        Self::or_reject(Secret::parse(self.0), rejection)
    }

    /// Decodes the text as standard, padded base64, or returns `rejection()`.
    pub(crate) fn base64<R>(self, rejection: impl FnOnce() -> R) -> Result<Vec<u8>, R> {
        Self::or_reject(
            base64::engine::general_purpose::STANDARD.decode(self.0),
            rejection,
        )
    }

    /// The decoded value, or `rejection()` in place of the decode error.
    fn or_reject<T, E, R>(decoded: Result<T, E>, rejection: impl FnOnce() -> R) -> Result<T, R> {
        #[cfg_attr(
            dylint_lib = "standard_lints",
            expect(
                map_err_ignore,
                reason = "a secret's decode error can name a symbol of the secret"
            )
        )]
        decoded.map_err(|_| rejection())
    }
}
