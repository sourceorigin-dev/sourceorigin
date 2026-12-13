//! Environment variables, validated origins and secret references, read once at startup.

/// The configuration reference, rendered from the variables' declarations.
mod reference;

pub use reference::{Documented, GeneratedFile, Section, Stale};
use secrecy::zeroize::Zeroizing;
use std::{env, ffi::OsString, fmt, fs, path::PathBuf, str::FromStr};
use thiserror::Error;
use url::Url;

/// An operator-facing configuration error; supplied values are never displayed.
#[derive(Debug, Error)]
pub enum ConfigurationError {
    /// A required variable is absent.
    #[error("{variable} is required")]
    Missing {
        /// Variable to set.
        variable: &'static str,
    },
    /// A value violates its contract, e.g. `AUTH_TOKEN_DIGEST_KEY must contain at least 32 bytes`.
    #[error("{variable} {reason}")]
    Invalid {
        /// Variable to correct.
        variable: &'static str,
        /// What the value must look like, without the supplied value.
        reason: &'static str,
        /// The underlying parse or resolution failure, when there is one.
        #[source]
        source: Option<ConfigurationCause>,
    },
    /// A variable that must hold an `env://NAME` or `file://PATH` reference holds
    /// something else, such as the secret itself.
    #[error(
        "{variable} must be a secret reference, env://NAME or file://PATH without spaces, \
         not the secret itself"
    )]
    MalformedReference {
        /// Variable to correct.
        variable: &'static str,
    },
    /// Resolved secret bytes are not text.
    #[error("secret must contain UTF-8 text")]
    Utf8(#[from] std::str::Utf8Error),
}

/// What a setting's value failed on, as the error that reports it keeps it. A
/// type that parses a setting converts into one, with `From`.
#[derive(Debug, Error)]
#[non_exhaustive]
pub enum ConfigurationCause {
    /// A URL that does not parse.
    #[error(transparent)]
    Url(#[from] url::ParseError),
    /// An origin that is not acceptable.
    #[error(transparent)]
    Origin(#[from] OriginError),
    /// A number that does not parse.
    #[error(transparent)]
    Integer(#[from] std::num::ParseIntError),
    /// A boolean that is neither `true` nor `false`.
    #[error(transparent)]
    Bool(#[from] std::str::ParseBoolError),
    /// A socket address that does not parse.
    #[error(transparent)]
    Address(#[from] std::net::AddrParseError),
    /// A secret reference that does not resolve.
    #[error(transparent)]
    Secret(#[from] SecretError),
}

/// A named environment variable, declared once beside its configuration section.
#[derive(Clone, Copy, Debug)]
pub struct Variable(&'static str);
impl Variable {
    /// Names an environment variable without reading it.
    #[must_use]
    pub const fn new(name: &'static str) -> Self {
        Self(name)
    }
    /// Returns the name for diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        self.0
    }
    /// Rejects the value with `reason`, which says what the operator must change.
    #[must_use]
    pub const fn invalid(self, reason: &'static str) -> ConfigurationError {
        ConfigurationError::Invalid {
            variable: self.0,
            reason,
            source: None,
        }
    }
    /// Like [`Self::invalid`], keeping the underlying failure as the error's source.
    pub fn error(
        self,
        reason: &'static str,
        source: impl Into<ConfigurationCause>,
    ) -> ConfigurationError {
        ConfigurationError::Invalid {
            variable: self.0,
            reason,
            source: Some(source.into()),
        }
    }
    /// The environment variable `name` as the operating system holds it, if set.
    /// The only read of the process environment: `env::var` would put a
    /// non-Unicode value into its error, so every read takes the raw value.
    #[expect(
        clippy::disallowed_methods,
        reason = "`Variable` is where the environment is read"
    )]
    pub(crate) fn os(name: &str) -> Option<OsString> {
        env::var_os(name)
    }
    /// The value as the operating system holds it, if set. For a setting that is
    /// not text, such as a flag whose presence is its value.
    #[must_use]
    pub fn raw(self) -> Option<OsString> {
        Self::os(self.0)
    }
    /// Whether the variable is set, even to nothing.
    #[must_use]
    pub fn is_set(self) -> bool {
        self.raw().is_some()
    }
    /// Reads an optional UTF-8 setting.
    ///
    /// # Errors
    /// Returns an error for non-Unicode environment values, without exposing them.
    pub fn optional(self) -> Result<Option<String>, ConfigurationError> {
        match self.raw().map(OsString::into_string) {
            None => Ok(None),
            Some(Ok(value)) => Ok(Some(value)),
            Some(Err(_)) => Err(self.invalid("must contain UTF-8 text")),
        }
    }
    /// Reads a required setting.
    ///
    /// # Errors
    /// Returns an error when absent or non-Unicode.
    pub fn required(self) -> Result<String, ConfigurationError> {
        self.optional()?
            .ok_or(ConfigurationError::Missing { variable: self.0 })
    }
    /// Reads an exact `true` or `false`, using `default` when absent.
    ///
    /// # Errors
    /// Returns an error for any other value.
    pub fn flag(self, default: bool) -> Result<bool, ConfigurationError> {
        match self.optional()?.as_deref() {
            None => Ok(default),
            Some(value) => value
                .parse()
                .map_err(|source| self.error("must be true or false", source)),
        }
    }
    /// Parses a required setting into its validated type.
    ///
    /// # Errors
    /// Preserves the parsing failure and names the variable.
    pub fn parse<T: FromStr>(self) -> Result<T, ConfigurationError>
    where
        T::Err: Into<ConfigurationCause>,
    {
        self.parse_value(&self.required()?)
    }
    /// Parses an optional setting, falling back to `default` when it is absent.
    ///
    /// # Errors
    /// Preserves the parsing failure and names the variable.
    pub fn parse_or<T: FromStr>(self, default: &str) -> Result<T, ConfigurationError>
    where
        T::Err: Into<ConfigurationCause>,
    {
        self.parse_value(self.optional()?.as_deref().unwrap_or(default))
    }
    /// Reads this required variable as a secret reference.
    ///
    /// # Errors
    /// Returns an error when absent, non-Unicode or not a secret reference, as
    /// [`Self::secret_reference_from`] does.
    pub fn secret_reference(self) -> Result<SecretReference, ConfigurationError> {
        self.secret_reference_from(&self.required()?)
    }
    /// Parses `value`, already read from this variable, as an `env://NAME` or
    /// `file://PATH` secret reference.
    ///
    /// # Errors
    /// Returns [`ConfigurationError::MalformedReference`], naming this variable.
    pub fn secret_reference_from(self, value: &str) -> Result<SecretReference, ConfigurationError> {
        value.parse().map_err(
            |MalformedReference| ConfigurationError::MalformedReference { variable: self.0 },
        )
    }
    /// Parses an optional setting; `None` when it is absent.
    ///
    /// # Errors
    /// Preserves the parsing failure and names the variable.
    pub fn parse_optional<T: FromStr>(self) -> Result<Option<T>, ConfigurationError>
    where
        T::Err: Into<ConfigurationCause>,
    {
        self.optional()?
            .map(|value| self.parse_value(&value))
            .transpose()
    }
    /// Parses `value`, read from this variable, into its validated type.
    fn parse_value<T: FromStr>(self, value: &str) -> Result<T, ConfigurationError>
    where
        T::Err: Into<ConfigurationCause>,
    {
        value
            .parse()
            .map_err(|source| self.error("is invalid", source))
    }
}

/// Why a configured origin was rejected. Each message tells the operator what to change.
#[derive(Debug, Error)]
pub enum OriginError {
    /// The value is not an absolute URL.
    #[error("must be an absolute URL, e.g. https://auth.sourceorigin.dev")]
    Malformed(#[source] url::ParseError),
    /// Only HTTPS is accepted; every environment is served over TLS.
    #[error("must use https://")]
    NotHttps,
    /// The URL has no host.
    #[error("must include a host name")]
    MissingHost,
    /// Credentials in a URL would leak into logs and redirects.
    #[error("must not contain a user name or password")]
    Credentials,
    /// Queries and fragments are not part of an origin.
    #[error("must not contain a query or fragment")]
    QueryOrFragment,
    /// An origin cannot carry a path.
    #[error("must be an origin without a path, e.g. https://auth.sourceorigin.dev")]
    Path,
}

/// An HTTPS origin such as `https://auth.sourceorigin.dev`, validated once at startup.
#[derive(Clone, Debug)]
pub struct Origin {
    /// The origin as a URL, always with the root path.
    url: Url,
    /// Host name, kept separately because parsing guarantees it exists.
    host: String,
}
impl Origin {
    /// Exposes the validated URL, whose path is always `/`.
    #[must_use]
    pub const fn as_url(&self) -> &Url {
        &self.url
    }
    /// The origin's host name, e.g. `auth.sourceorigin.dev`.
    #[must_use]
    pub fn host(&self) -> &str {
        &self.host
    }
    /// The origin without its trailing slash, as used in `Origin` headers and OIDC issuers.
    #[must_use]
    pub fn serialized(&self) -> String {
        self.url.origin().ascii_serialization()
    }
    /// The absolute URL of `path`, which must start with `/`, on this origin.
    #[must_use]
    pub fn url(&self, path: &str) -> Url {
        let mut url = self.url.clone();
        url.set_path(path);
        url
    }
    /// Like [`Self::url`], as text.
    #[must_use]
    pub fn join(&self, path: &str) -> String {
        self.url(path).into()
    }
}
impl FromStr for Origin {
    type Err = OriginError;
    /// Accepts an HTTPS origin without path, credentials, query or fragment.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let url = Url::parse(value).map_err(OriginError::Malformed)?;
        if url.scheme() != "https" {
            return Err(OriginError::NotHttps);
        }
        let host = url.host_str().ok_or(OriginError::MissingHost)?.to_owned();
        if !url.username().is_empty() || url.password().is_some() {
            return Err(OriginError::Credentials);
        }
        if url.query().is_some() || url.fragment().is_some() {
            return Err(OriginError::QueryOrFragment);
        }
        if url.path() != "/" {
            return Err(OriginError::Path);
        }
        Ok(Self { url, host })
    }
}

/// A value is not an `env://NAME` or `file://PATH` secret reference. The message
/// never contains the value, which may be the secret itself.
#[derive(Debug, Error)]
#[error("secret reference is not env://NAME or file://PATH")]
pub struct MalformedReference;

/// Why a secret reference could not be resolved. Messages never contain the
/// reference or the secret.
#[derive(Debug, Error)]
pub enum SecretError {
    /// The referenced environment variable is not set.
    #[error("secret environment variable is not set")]
    MissingVariable,
    /// The referenced environment variable is not UTF-8. The rejected value is the
    /// secret itself, so it is dropped instead of kept as a source.
    #[error("secret environment variable must contain UTF-8 text")]
    NotUnicode,
    /// The referenced file could not be read.
    #[error("could not read the secret file")]
    Unreadable(#[source] std::io::Error),
    /// The secret resolved to zero bytes.
    #[error("secret must not be empty")]
    Empty,
}

/// A validated `env://NAME` or `file://PATH` secret locator, redacted in diagnostics.
#[derive(Clone, PartialEq, Eq)]
pub struct SecretReference(SecretLocation);

/// Where a [`SecretReference`] points, kept private so every value is validated.
#[derive(Clone, PartialEq, Eq)]
enum SecretLocation {
    /// Name of the process variable holding the secret.
    Environment(String),
    /// Path of the mounted secret file.
    File(PathBuf),
}
impl SecretReference {
    /// Prefix of environment variable references.
    const ENVIRONMENT_PREFIX: &str = "env://";
    /// Prefix of mounted file references.
    const FILE_PREFIX: &str = "file://";

    /// Parses an `env://NAME` or `file://PATH` secret locator.
    ///
    /// # Errors
    /// Rejects unsupported, empty or whitespace-containing references.
    pub fn parse(value: &str) -> Result<Self, MalformedReference> {
        value.parse()
    }
    /// Reads the secret without ever logging it.
    ///
    /// # Errors
    /// Reports a missing, non-UTF-8, unreadable or empty secret.
    #[cfg_attr(
        dylint_lib = "standard_lints",
        expect(
            map_err_ignore,
            reason = "The error of a non-UTF-8 variable returns the secret's own bytes"
        )
    )]
    pub fn resolve(&self) -> Result<SecretBytes, SecretError> {
        let bytes = match &self.0 {
            SecretLocation::Environment(name) => Variable::os(name)
                .ok_or(SecretError::MissingVariable)?
                .into_string()
                .map_err(|_| SecretError::NotUnicode)?
                .into_bytes(),
            SecretLocation::File(path) => fs::read(path).map_err(SecretError::Unreadable)?,
        };
        if bytes.is_empty() {
            return Err(SecretError::Empty);
        }
        Ok(SecretBytes(Zeroizing::new(bytes)))
    }
}
impl FromStr for SecretReference {
    type Err = MalformedReference;
    /// Accepts a known prefix followed by a nonempty locator without whitespace.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let valid = |locator: &str| !locator.is_empty() && !locator.contains(char::is_whitespace);
        let location = match (
            value.strip_prefix(Self::ENVIRONMENT_PREFIX),
            value.strip_prefix(Self::FILE_PREFIX),
        ) {
            (Some(name), _) if valid(name) => SecretLocation::Environment(name.to_owned()),
            (_, Some(path)) if valid(path) => SecretLocation::File(path.into()),
            _ => return Err(MalformedReference),
        };
        Ok(Self(location))
    }
}

/// A resolved secret, zeroized when dropped and redacted in diagnostics.
pub struct SecretBytes(Zeroizing<Vec<u8>>);
impl SecretBytes {
    /// The secret's bytes as read, for a key that is raw bytes, such as the token
    /// digest key. Any other secret is text: read it with [`Self::text`].
    #[must_use]
    pub fn expose_secret(&self) -> &[u8] {
        &self.0
    }
    /// The secret as text: UTF-8, without one trailing line ending (`\n` or
    /// `\r\n`), which a file ends with when a shell or an editor writes it. Every
    /// text secret is read by this one rule, so the same value gives the same
    /// secret through `env://` and `file://`.
    ///
    /// # Errors
    /// Preserves invalid UTF-8 diagnostics without displaying secret bytes.
    pub fn text(&self) -> Result<&str, ConfigurationError> {
        let text = std::str::from_utf8(&self.0)?;
        Ok(text
            .strip_suffix('\n')
            .map_or(text, |line| line.strip_suffix('\r').unwrap_or(line)))
    }
}
impl fmt::Debug for SecretBytes {
    /// Renders a safe diagnostic representation without exposing secrets.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretBytes(REDACTED)")
    }
}
impl fmt::Debug for SecretReference {
    /// Renders a safe diagnostic representation without exposing secrets.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SecretReference(REDACTED)")
    }
}
impl fmt::Display for SecretReference {
    /// Renders a safe diagnostic representation without exposing secrets.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("[REDACTED]")
    }
}

/// Focused tests for configuration validation and its redaction contracts.
#[cfg(test)]
mod tests;
