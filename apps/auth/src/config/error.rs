//! The error of reading auth's settings.

use crate::{admin::InvalidOperatorName, audit::AuditError};
use sourceorigin_common::config::{ConfigurationError, Variable};
use sourceorigin_crypto::CryptoError;
use sourceorigin_repository::DatabaseConnectionError;
use std::str::FromStr;
use thiserror::Error;

/// Why a setting could not be read. Each message names the variable and what it
/// must look like, never the value.
#[derive(Debug, Error)]
pub(crate) enum ConfigError {
    /// The variable is absent, or its value does not parse as a type of the
    /// shared configuration.
    #[error(transparent)]
    Variable(#[from] ConfigurationError),
    /// The value is invalid for a reason only auth or its dependencies name.
    #[error("{variable} {reason}")]
    Invalid {
        /// Variable to correct.
        variable: &'static str,
        /// What the value must look like, without the supplied value.
        reason: &'static str,
        /// Why the value was refused.
        #[source]
        source: ConfigCause,
    },
}

/// What a setting's value failed on, beyond the shared configuration's own
/// errors.
#[derive(Debug, Error)]
pub(crate) enum ConfigCause {
    /// The audit key is not acceptable.
    #[error(transparent)]
    Audit(#[from] AuditError),
    /// An operator name that is not acceptable.
    #[error(transparent)]
    Operator(#[from] InvalidOperatorName),
    /// An email address that does not parse.
    #[error(transparent)]
    Address(#[from] lettre::address::AddressError),
    /// A key or secret that is not acceptable.
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// A database URL that is not acceptable.
    #[error(transparent)]
    Database(#[from] DatabaseConnectionError),
    /// The SMTP relay could not be set up.
    #[error(transparent)]
    Smtp(#[from] lettre::transport::smtp::Error),
    /// Text, such as the SMTP URL's user, that is not UTF-8.
    #[error(transparent)]
    Utf8(#[from] std::str::Utf8Error),
    /// A number out of range.
    #[error(transparent)]
    OutOfRange(#[from] std::num::TryFromIntError),
    /// An IP address that does not parse.
    #[error(transparent)]
    Ip(#[from] std::net::AddrParseError),
    /// A network that does not parse.
    #[error(transparent)]
    Network(#[from] ipnet::AddrParseError),
    /// A URL that does not parse.
    #[error(transparent)]
    Url(#[from] url::ParseError),
    /// A shared-configuration failure, such as a secret that is not text.
    #[error(transparent)]
    Variable(#[from] ConfigurationError),
}

/// Reports a variable's value as invalid for a reason beyond the shared
/// configuration's errors.
pub(crate) trait VariableExt: Copy {
    /// Rejects the value with `reason`, which says what the operator must change.
    fn refuse(self, reason: &'static str) -> ConfigError;

    /// Rejects the value with `reason`, keeping `source`.
    fn because(self, reason: &'static str, source: impl Into<ConfigCause>) -> ConfigError;

    /// Parses the optional setting into `T`, whose error is one of auth's.
    fn parse_optional_with<T: FromStr>(self) -> Result<Option<T>, ConfigError>
    where
        T::Err: Into<ConfigCause>;

    /// Parses the optional setting into `T`, or `default`, whose error is one
    /// of auth's.
    fn parse_or_with<T: FromStr>(self, default: &str) -> Result<T, ConfigError>
    where
        T::Err: Into<ConfigCause>;
}

impl VariableExt for Variable {
    fn refuse(self, reason: &'static str) -> ConfigError {
        self.invalid(reason).into()
    }

    fn because(self, reason: &'static str, source: impl Into<ConfigCause>) -> ConfigError {
        ConfigError::Invalid {
            variable: self.name(),
            reason,
            source: source.into(),
        }
    }

    fn parse_optional_with<T: FromStr>(self) -> Result<Option<T>, ConfigError>
    where
        T::Err: Into<ConfigCause>,
    {
        self.optional()?
            .map(|value| {
                value
                    .parse()
                    .map_err(|source: T::Err| self.because("is invalid", source))
            })
            .transpose()
    }

    fn parse_or_with<T: FromStr>(self, default: &str) -> Result<T, ConfigError>
    where
        T::Err: Into<ConfigCause>,
    {
        self.optional()?
            .as_deref()
            .unwrap_or(default)
            .parse()
            .map_err(|source: T::Err| self.because("is invalid", source))
    }
}
