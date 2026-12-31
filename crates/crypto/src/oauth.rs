//! What auth checks of OAuth clients' secrets and registration access tokens.

use super::{CryptoError, Digest, Secret};
use secrecy::{ExposeSecret, SecretString, zeroize::Zeroizing};

/// Starts every generated client secret, so secret scanners can recognize leaked ones.
pub(crate) const CLIENT_SECRET_PREFIX: &str = "socs_";
/// Starts every registration access token, so secret scanners can recognize leaked ones.
pub(crate) const REGISTRATION_TOKEN_PREFIX: &str = "sorat_";
/// Starts every initial access token, so secret scanners can recognize leaked ones.
const INITIAL_ACCESS_TOKEN_PREFIX: &str = "soiat_";

/// Defines a secret type: its prefix followed by 256 random bits in unpadded
/// base64url, shown once, of which only the SHA-256 digest is stored.
///
/// SHA-256 suffices for the digest, rather than a slow password hash: a 256-bit
/// random value cannot be guessed, so slowing each guess down adds nothing but
/// latency to every request. The secret is zeroized when dropped.
macro_rules! prefixed_secret {
    ($(#[$meta:meta])* $name:ident $(($id:ident: $ty:ty))?, $prefix:expr) => {
        $(#[$meta])*
        pub struct $name(SecretString);

        impl $name {
            /// Generates a secret using operating system randomness.
            ///
            /// # Errors
            /// Preserves failures from the random source.
            pub fn generate($($id: $ty)?) -> Result<Self, CryptoError> {
                let prefix = $prefix;
                let encoded = Zeroizing::new(Secret::generate()?.encoded());
                let mut secret = String::with_capacity(prefix.len() + encoded.len());
                secret.push_str(prefix);
                secret.push_str(&encoded);
                Ok(Self(secret.into()))
            }

            /// The secret, to show once.
            #[must_use]
            pub fn expose(&self) -> &str {
                self.0.expose_secret()
            }

            /// The digest stored for this secret.
            #[must_use]
            pub fn digest(&self) -> Digest {
                Self::digest_presented(self.expose())
            }

            /// The digest of a secret a client presents, to compare with stored digests.
            #[must_use]
            pub fn digest_presented(secret: &str) -> Digest {
                Digest::sha256(secret.as_bytes())
            }
        }

        redacted_debug!($name);
    };
}

prefixed_secret!(
    /// A confidential OIDC client's secret: `socs_` followed by 256 random bits in
    /// unpadded base64url. Secrets that predate the prefix are hashed the same way,
    /// so they keep working.
    ClientSecret,
    CLIENT_SECRET_PREFIX
);

prefixed_secret!(
    /// The token a client that registered itself manages its registration with
    /// (RFC 7592 §1.1): `sorat_` followed by 256 random bits in unpadded base64url.
    RegistrationAccessToken,
    REGISTRATION_TOKEN_PREFIX
);

prefixed_secret!(
    /// An initial access token (RFC 7591 §1.2) that authorizes registration:
    /// `soiat_`, its ID, a dot, then 256 random bits in unpadded base64url. The ID
    /// identifies the token to revoke if it leaks.
    InitialAccessToken(id: sourceorigin_common::TokenId),
    &format!("{INITIAL_ACCESS_TOKEN_PREFIX}{id}.")
);

impl ClientSecret {
    /// A secret generated elsewhere, such as by the deployment of the client that
    /// uses it: 256 random bits in unpadded base64url, with or without the prefix.
    ///
    /// # Errors
    /// Rejects other encodings and lengths, so a guessable secret is never stored.
    pub fn parse(value: &str) -> Result<Self, CryptoError> {
        Secret::parse(value.strip_prefix(CLIENT_SECRET_PREFIX).unwrap_or(value))?;
        Ok(Self(value.into()))
    }
}
