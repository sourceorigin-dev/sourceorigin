use super::{CryptoError, Digest, random_bytes};
use aws_lc_rs::pbkdf2;
use base64::{Engine, engine::general_purpose::STANDARD};
use secrecy::zeroize::Zeroizing;
use std::{fmt, num::NonZeroU32};

/// A SCRAM-SHA-256 verifier of a password (RFC 5802, RFC 7677): what a server
/// stores to check the password without knowing it. Displays in the RFC 5803 form
/// `PostgreSQL` accepts in place of a password,
/// `SCRAM-SHA-256$<iterations>:<salt>$<StoredKey>:<ServerKey>`, so a role's
/// password can be set without the server, or its logs, ever seeing it.
pub struct ScramVerifier {
    /// Random salt.
    salt: [u8; Self::SALT_BYTES],
    /// `SHA-256(HMAC(SaltedPassword, "Client Key"))`.
    stored_key: Digest,
    /// `HMAC(SaltedPassword, "Server Key")`.
    server_key: Digest,
}

impl ScramVerifier {
    /// `PostgreSQL`'s default iteration count.
    const ITERATIONS: NonZeroU32 = NonZeroU32::MIN.saturating_add(4095);
    /// `PostgreSQL`'s default salt length, in bytes.
    const SALT_BYTES: usize = 16;

    /// Derives a verifier of `password` with a fresh random salt. The password is
    /// used as given, as `SQLx`'s client does, not normalized with `SASLprep`; the
    /// two agree on ASCII passwords.
    ///
    /// # Errors
    /// Preserves failures from the random source and the cryptographic provider.
    pub fn new(password: &str) -> Result<Self, CryptoError> {
        Ok(Self::with_salt(password, random_bytes()?))
    }

    /// Derives the verifier of `password` with `salt` and `PostgreSQL`'s
    /// iteration count.
    pub(crate) fn with_salt(password: &str, salt: [u8; Self::SALT_BYTES]) -> Self {
        let mut salted = Zeroizing::new([0; Digest::LENGTH]);
        pbkdf2::derive(
            pbkdf2::PBKDF2_HMAC_SHA256,
            Self::ITERATIONS,
            &salt,
            password.as_bytes(),
            salted.as_mut_slice(),
        );
        let client_key = Digest::hmac(salted.as_slice(), b"Client Key");
        Self {
            salt,
            stored_key: Digest::sha256(client_key.as_bytes()),
            server_key: Digest::hmac(salted.as_slice(), b"Server Key"),
        }
    }
}

impl fmt::Display for ScramVerifier {
    /// Writes the RFC 5803 form, in padded base64.
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "SCRAM-SHA-256${}:{}${}:{}",
            Self::ITERATIONS,
            STANDARD.encode(self.salt),
            STANDARD.encode(self.stored_key.as_bytes()),
            STANDARD.encode(self.server_key.as_bytes()),
        )
    }
}

#[cfg(test)]
mod tests {
    //! The verifier `PostgreSQL` derives.
    use super::*;

    /// A verifier matches the one `PostgreSQL` 18 derived for the same password and
    /// salt, in the form it stores, and each new one has a salt of its own.
    #[test]
    fn scram_verifiers_match_postgresql() {
        const DERIVED: &str = "SCRAM-SHA-256$4096:HGPlm+ubr/bvXpBiFegrkQ==$\
            NEDv+VmjbTTxr+dxm9sg/T4xlN2P4gWRZ38pcY186lk=:\
            UfRHbtxHcFNIlFKAArF+Ly0FCicrMmo3Y/ZpQdQEnlM=";
        let salt = STANDARD
            .decode("HGPlm+ubr/bvXpBiFegrkQ==")
            .expect("salt")
            .try_into()
            .expect("16 bytes");
        let verifier = ScramVerifier::with_salt("pencil", salt);
        assert_eq!(verifier.to_string(), DERIVED);
        let fresh = ScramVerifier::new("pencil").expect("verifier").to_string();
        assert!(fresh.starts_with("SCRAM-SHA-256$4096:"));
        assert_ne!(fresh, DERIVED);
        assert_ne!(
            fresh,
            ScramVerifier::new("pencil").expect("verifier").to_string()
        );
    }
}
