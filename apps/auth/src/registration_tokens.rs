//! Initial access tokens for dynamic client registration: the settings an issuer
//! chooses, issuing and revoking them in the caller's transaction, and the
//! [`AccountService`] operations on those an account issues for its own apps.

use crate::{
    account::{AccountError, AccountService, Owner},
    admin::{InvalidLifetime, RegistrationExpiry},
    security::ApiError,
};
use sourceorigin_common::{
    InvalidName, Name, TokenId, UserId,
    admin::RegistrationToken,
    events::{DomainEvent, RegistrationTokenEvent},
};
use sourceorigin_crypto::{CryptoError, InitialAccessToken};
use sourceorigin_database::{DatabaseError, DatabaseTransaction};
use std::num::{ParseIntError, TryFromIntError};
use thiserror::Error;

/// Usable registration tokens an account may have at once. Revoking one, its
/// expiry or its last use frees its place.
pub(crate) const MAX_USABLE_REGISTRATION_TOKENS: u32 = 10;

/// Why a registration token could not be issued or revoked.
#[derive(Debug, Error)]
pub(crate) enum RegistrationTokenError {
    /// The label breaks the name rules.
    #[error("Use a label of {InvalidName}")]
    Label,
    /// The lifetime is malformed or out of range.
    #[error("The lifetime {0}")]
    Lifetime(#[from] InvalidLifetime),
    /// The lifetime cannot be stored in seconds.
    #[error("The lifetime is too long")]
    Seconds(#[from] TryFromIntError),
    /// The limit cannot be read as a whole number.
    #[error("Enter a whole number of registrations or leave the limit blank")]
    Uses(#[from] ParseIntError),
    /// The limit allows no registrations.
    #[error("Enter at least one registration or leave the limit blank")]
    Empty,
    /// The account to issue a token for is unknown or inactive.
    #[error("no account has this ID, handle or verified email")]
    UnknownOwner,
    /// No unrevoked registration token has the requested ID.
    #[error("no unrevoked registration token has this ID")]
    NotFound,
    /// The account already has [`MAX_USABLE_REGISTRATION_TOKENS`] usable tokens.
    #[error(
        "an account may have at most {MAX_USABLE_REGISTRATION_TOKENS} usable registration tokens; revoke one to create another"
    )]
    QuotaExceeded,
    /// Secret generation failed.
    #[error(transparent)]
    Crypto(#[from] CryptoError),
    /// Persistence failed.
    #[error(transparent)]
    Database(#[from] DatabaseError),
}

impl RegistrationTokenError {
    /// Names the failure in its log line.
    pub(crate) const fn reason(&self) -> &'static str {
        match self {
            Self::Label | Self::Lifetime(_) | Self::Seconds(_) | Self::Uses(_) | Self::Empty => {
                "invalid_registration_token"
            }
            Self::UnknownOwner => "user_not_found",
            Self::NotFound => "registration_token_not_found",
            Self::QuotaExceeded => "registration_token_quota_exceeded",
            Self::Crypto(_) => "crypto",
            Self::Database(_) => "database",
        }
    }
}

impl From<RegistrationTokenError> for ApiError {
    /// Maps every failure to a stable status and its message.
    fn from(error: RegistrationTokenError) -> Self {
        let message = error.to_string();
        match error {
            RegistrationTokenError::Label
            | RegistrationTokenError::Lifetime(_)
            | RegistrationTokenError::Seconds(_)
            | RegistrationTokenError::Uses(_)
            | RegistrationTokenError::Empty => Self::bad_request(message),
            RegistrationTokenError::UnknownOwner | RegistrationTokenError::NotFound => {
                Self::not_found(message)
            }
            RegistrationTokenError::QuotaExceeded => Self::conflict(message),
            error @ RegistrationTokenError::Crypto(_) => Self::internal(error),
            RegistrationTokenError::Database(error) => error.into(),
        }
    }
}

/// What the issuer chose for an initial access token.
pub(crate) struct NewRegistrationToken {
    /// A name recognizable to the issuer.
    label: Name,
    /// Its lifetime in seconds.
    seconds: i32,
    /// The number of registrations allowed, or none for unlimited use.
    uses: Option<i32>,
}

impl NewRegistrationToken {
    /// Validates a token's label, lifetime and optional positive use limit.
    pub(crate) fn new(
        label: String,
        expires: RegistrationExpiry,
        uses: Option<i32>,
    ) -> Result<Self, RegistrationTokenError> {
        let label = Name::try_from(label).map_err(|InvalidName| RegistrationTokenError::Label)?;
        if uses.is_some_and(|n| n <= 0) {
            return Err(RegistrationTokenError::Empty);
        }
        Ok(Self {
            label,
            seconds: expires.duration().num_seconds().try_into()?,
            uses,
        })
    }

    /// Reads the fields shared by both creation forms. A blank limit allows unlimited use.
    pub(crate) fn form(
        label: String,
        expires: &str,
        uses: &str,
    ) -> Result<Self, RegistrationTokenError> {
        let expires = expires.trim().parse()?;
        let uses = match uses.trim() {
            "" => None,
            value => Some(value.parse()?),
        };
        Self::new(label, expires, uses)
    }
}

/// Issues and revokes registration tokens in one transaction. Each change returns
/// its event, which the caller records before it commits.
pub(crate) struct RegistrationTokens<'a, 't> {
    /// Where the changes are written; the caller commits it.
    tx: &'a mut DatabaseTransaction<'t>,
}

impl<'a, 't> RegistrationTokens<'a, 't> {
    /// Changes tokens in `tx`.
    pub(crate) const fn new(tx: &'a mut DatabaseTransaction<'t>) -> Self {
        Self { tx }
    }

    /// Stores the digest of a `new` token, which `owner` manages, or operators
    /// when `None`, and returns the only copy of the token and its event. The
    /// owner's account stays locked until the transaction ends, so concurrent
    /// issues count one another. Fails with
    /// [`RegistrationTokenError::UnknownOwner`] if the account is unknown or
    /// inactive, or [`RegistrationTokenError::QuotaExceeded`] if it already has
    /// [`MAX_USABLE_REGISTRATION_TOKENS`] usable tokens.
    pub(crate) async fn issue(
        &mut self,
        owner: Option<UserId>,
        new: NewRegistrationToken,
    ) -> Result<(InitialAccessToken, DomainEvent), RegistrationTokenError> {
        if let Some(owner) = owner {
            self.tx
                .users()
                .find_active_by_id_for_update(owner)
                .await?
                .ok_or(RegistrationTokenError::UnknownOwner)?;
        }
        self.issue_locked(owner, new).await
    }

    /// [`Self::issue`], in a transaction that already holds the lock on the active
    /// account of `owner`, if any.
    async fn issue_locked(
        &mut self,
        owner: Option<UserId>,
        new: NewRegistrationToken,
    ) -> Result<(InitialAccessToken, DomainEvent), RegistrationTokenError> {
        if let Some(owner) = owner
            && self.tx.oidc().count_usable_initial_tokens(owner).await?
                >= u64::from(MAX_USABLE_REGISTRATION_TOKENS)
        {
            return Err(RegistrationTokenError::QuotaExceeded);
        }
        let token_id = TokenId::new();
        let token = InitialAccessToken::generate(token_id)?;
        let digest = token.digest();
        self.tx
            .oidc()
            .create_initial_token(
                token_id,
                owner,
                digest.as_bytes(),
                new.label.as_str(),
                new.seconds,
                new.uses,
            )
            .await?;
        Ok((
            token,
            DomainEvent::RegistrationToken(RegistrationTokenEvent::Created { token_id }),
        ))
    }

    /// Locks and revokes `token_id`, restricting the change to `owner` when supplied.
    /// Returns the token's owner and the event, or fails with
    /// [`RegistrationTokenError::NotFound`] for an unknown, revoked or differently
    /// owned token.
    pub(crate) async fn revoke(
        &mut self,
        token_id: TokenId,
        owner: Option<UserId>,
    ) -> Result<(Option<UserId>, DomainEvent), RegistrationTokenError> {
        let subject = self
            .tx
            .oidc()
            .revoke_initial_token(token_id, owner)
            .await
            .map_err(|error| match error {
                DatabaseError::NotFound => RegistrationTokenError::NotFound,
                error => error.into(),
            })?;
        Ok((
            subject,
            DomainEvent::RegistrationToken(RegistrationTokenEvent::Revoked { token_id }),
        ))
    }
}

impl AccountService {
    /// Lists the account's registration tokens without their credentials.
    pub(crate) async fn registration_tokens(
        &self,
        owner: &Owner,
    ) -> Result<Vec<RegistrationToken>, AccountError> {
        Ok(self
            .database
            .oidc()
            .initial_tokens(Some(owner.user()))
            .await?)
    }

    /// Locks the owner's account and session and requires recent passkey
    /// confirmation. Returns the new initial access token, or an error if the
    /// account already has [`MAX_USABLE_REGISTRATION_TOKENS`] usable ones.
    pub(crate) async fn create_registration_token(
        &self,
        owner: &Owner,
        new: NewRegistrationToken,
    ) -> Result<InitialAccessToken, AccountError> {
        let mut tx = self.database.begin().await?;
        owner.lock_confirmed(&mut tx).await?;
        let subject = Some(owner.user());
        let (token, event) = RegistrationTokens::new(&mut tx)
            .issue_locked(subject, new)
            .await?;
        tx.record(&owner.context(), subject, event).await?;
        tx.commit().await?;
        Ok(token)
    }

    /// Locks the owner's account and session and requires recent passkey
    /// confirmation. Revokes the owner's token or returns an error if it is
    /// missing, already revoked or belongs to someone else.
    pub(crate) async fn revoke_registration_token(
        &self,
        owner: &Owner,
        id: TokenId,
    ) -> Result<(), AccountError> {
        let mut tx = self.database.begin().await?;
        owner.lock_confirmed(&mut tx).await?;
        let (subject, event) = RegistrationTokens::new(&mut tx)
            .revoke(id, Some(owner.user()))
            .await?;
        tx.record(&owner.context(), subject, event).await?;
        tx.commit().await?;
        Ok(())
    }
}
