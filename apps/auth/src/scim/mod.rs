//! Outbound SCIM 2.0 provisioning: auth pushes each account holding a consent
//! for a client to the client's app, as a SCIM User, and keeps it up to date as
//! the account changes. See the SCIM section of
//! `docs/dev/architecture/delivery-queue.md`.

/// The requests that bring an app's user to the desired state.
mod client;
/// Reconciliation against a fixture SCIM server, and the mapping's rules.
#[cfg(test)]
mod tests;
/// The SCIM User auth pushes, the changes between two, and the desired state.
mod user;

pub(crate) use client::{Reconciled, ScimEndpoint};
pub(crate) use user::{Desired, ScimPatch, ScimUser};

use crate::{KeyEncryptionKeys, deliveries::Failure};
use secrecy::zeroize::Zeroizing;
use sourceorigin_common::{ClientId, net::PublicAddress};
use sourceorigin_crypto::CryptoError;
use std::{fmt, net::IpAddr, str::FromStr};
use url::{Host, Url};

/// Separates sealed SCIM tokens from every other value the key-encryption key
/// seals; the client's ID follows, binding each token to its target.
const TOKEN_CONTEXT: &str = "sourceorigin-scim-token-v1:";
/// The longest token accepted.
const MAX_TOKEN_LENGTH: usize = 4096;

/// Why a SCIM target could not be set or changed.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ScimError {
    /// The client has no SCIM target.
    #[error("the client has no SCIM target; set one with `auth-service scim set`")]
    NoTarget,
    /// The client was deleted.
    #[error("the client was deleted, so nothing is provisioned to it")]
    ClientDeleted,
    /// The base URL is not `https`, has no host, or has credentials, a query or
    /// a fragment.
    #[error(
        "the SCIM base URL must be an https URL with a host, without credentials, a query or a fragment"
    )]
    InvalidBaseUrl,
    /// The base URL does not parse as a URL.
    #[error("the SCIM base URL is not a URL")]
    UnparsableBaseUrl(#[source] url::ParseError),
    /// The base URL's host is an address that is not public.
    #[error("the SCIM base URL's host is not a public address")]
    PrivateBaseUrl,
    /// The token is not one a bearer token can be.
    #[error("the SCIM token must be 1 to 4096 visible ASCII characters")]
    InvalidToken,
    /// The app did not answer a lookup by `externalId` with the token.
    #[error("the app did not answer a SCIM lookup by externalId with this token")]
    Unanswered(#[source] Failure),
    /// The target is already enabled.
    #[error("SCIM provisioning is already enabled")]
    AlreadyEnabled,
    /// The target is already disabled.
    #[error("SCIM provisioning is already disabled")]
    AlreadyDisabled,
    /// The token could not be sealed.
    #[error("could not seal the SCIM token")]
    Sealing(#[source] CryptoError),
}

/// A SCIM target's base URL: `https`, with a host that is a name or a public
/// address, without credentials, a query, a fragment or a trailing slash.
/// `/Users` follows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct ScimBaseUrl(String);

impl FromStr for ScimBaseUrl {
    type Err = ScimError;

    /// Parses and checks a base URL. A name is checked when it resolves, at every
    /// send.
    fn from_str(text: &str) -> Result<Self, ScimError> {
        let url = Url::parse(text).map_err(ScimError::UnparsableBaseUrl)?;
        if url.scheme() != "https"
            || !url.username().is_empty()
            || url.password().is_some()
            || url.query().is_some()
            || url.fragment().is_some()
        {
            return Err(ScimError::InvalidBaseUrl);
        }
        let address = match url.host() {
            None => return Err(ScimError::InvalidBaseUrl),
            Some(Host::Domain(_)) => None,
            Some(Host::Ipv4(address)) => Some(IpAddr::V4(address)),
            Some(Host::Ipv6(address)) => Some(IpAddr::V6(address)),
        };
        if address.is_some_and(|address| !address.is_public()) {
            return Err(ScimError::PrivateBaseUrl);
        }
        Ok(Self(url.as_str().trim_end_matches('/').to_owned()))
    }
}

impl ScimBaseUrl {
    /// The URL, as stored.
    pub(crate) fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ScimBaseUrl {
    /// Writes the URL.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

/// The bearer token an app's SCIM endpoint takes, sealed when stored. Its
/// `Debug` never shows it.
pub(crate) struct ScimToken(Zeroizing<String>);

impl fmt::Debug for ScimToken {
    /// Never shows the token.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("ScimToken(…)")
    }
}

impl ScimToken {
    /// The token `text`, without surrounding whitespace, such as the newline
    /// ending a file.
    ///
    /// # Errors
    ///
    /// Refuses an empty token, a longer one than 4096 characters, or one with a
    /// character that is not visible ASCII.
    pub(crate) fn new(text: &str) -> Result<Self, ScimError> {
        let token = text.trim();
        if token.is_empty()
            || token.len() > MAX_TOKEN_LENGTH
            || !token.bytes().all(|byte| byte.is_ascii_graphic())
        {
            return Err(ScimError::InvalidToken);
        }
        Ok(Self(Zeroizing::new(token.to_owned())))
    }

    /// Seals the token for `client`'s target under the current key-encryption
    /// key.
    ///
    /// # Errors
    ///
    /// Preserves failures from the random source and the cryptographic provider.
    pub(crate) fn seal(
        &self,
        keys: &KeyEncryptionKeys,
        client: &ClientId,
    ) -> Result<Vec<u8>, CryptoError> {
        keys.seal(self.0.as_bytes(), &Self::associated_data(client))
    }

    /// Opens `client`'s target's `sealed` token, under either key-encryption key.
    ///
    /// # Errors
    ///
    /// Returns [`CryptoError::Unsealable`] when neither key opens it, or it was
    /// sealed for another client.
    pub(crate) fn open(
        keys: &KeyEncryptionKeys,
        client: &ClientId,
        sealed: &[u8],
    ) -> Result<Self, CryptoError> {
        let opened = keys.open(sealed, &Self::associated_data(client))?;
        #[cfg_attr(
            dylint_lib = "standard_lints",
            expect(
                map_err_ignore,
                reason = "A token sealed by auth is UTF-8; one that is not was not sealed by it"
            )
        )]
        let text = std::str::from_utf8(&opened).map_err(|_| CryptoError::Unsealable)?;
        Ok(Self(Zeroizing::new(text.to_owned())))
    }

    /// What binds a sealed token to `client`'s target.
    fn associated_data(client: &ClientId) -> Vec<u8> {
        [TOKEN_CONTEXT.as_bytes(), client.as_str().as_bytes()].concat()
    }

    /// The token, to send.
    pub(crate) fn expose(&self) -> &str {
        &self.0
    }
}
