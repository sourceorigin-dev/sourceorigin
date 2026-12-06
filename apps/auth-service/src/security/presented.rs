//! Decoding secret material a request presents.

/// An error decoding secret material, which names a symbol of it and its offset.
pub(crate) trait SecretDecodeError {}

impl SecretDecodeError for sourceorigin_crypto::CryptoError {}

impl SecretDecodeError for base64::DecodeError {}

/// The decode of secret material a request presents, such as a token, a
/// handoff's state or `Authorization: Basic` credentials.
pub(crate) trait PresentedSecret<T> {
    /// The decoded value, or `rejection()` if the material doesn't decode. The
    /// decode error is dropped, so no log or response quotes a symbol of the
    /// secret.
    fn or_reject<R>(self, rejection: impl FnOnce() -> R) -> Result<T, R>;
}

impl<T, E: SecretDecodeError> PresentedSecret<T> for Result<T, E> {
    fn or_reject<R>(self, rejection: impl FnOnce() -> R) -> Result<T, R> {
        #[expect(
            clippy::map_err_ignore,
            reason = "a secret's decode error names a symbol of the secret"
        )]
        self.map_err(|_| rejection())
    }
}
