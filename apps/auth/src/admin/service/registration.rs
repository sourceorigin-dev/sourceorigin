//! Initial access tokens issued by operators or by an account for its own apps.

use super::{AdminError, AdminService, Operator, Reason};
use crate::{
    account::{AccountError, AccountService, Owner},
    admin::RegistrationExpiry,
};
use sourceorigin_common::{
    TokenId, UserId,
    admin::RegistrationToken,
    events::{DomainEvent, RegistrationTokenEvent},
    is_valid_name,
};
use sourceorigin_crypto::InitialAccessToken;
use sourceorigin_database::{DatabaseError, DatabaseTransaction};

/// Usable registration tokens an account may have at once. Revoking one, its
/// expiry or its last use frees its place.
pub(crate) const MAX_USABLE_REGISTRATION_TOKENS: u32 = 10;

/// Why a registration token could not be issued.
#[derive(Debug, thiserror::Error)]
pub(crate) enum InvalidRegistrationToken {
    /// The label breaks the name rules.
    #[error("Use a label of 1 to 80 characters without control characters")]
    Label,
    /// The lifetime is malformed or out of range.
    #[error("The lifetime {0}")]
    Lifetime(#[from] crate::admin::InvalidLifetime),
    /// The lifetime cannot be stored in seconds.
    #[error("The lifetime is too long")]
    Seconds(#[from] std::num::TryFromIntError),
    /// The limit cannot be read as a whole number.
    #[error("Enter a whole number of registrations or leave the limit blank")]
    Uses(#[from] std::num::ParseIntError),
    /// The limit allows no registrations.
    #[error("Enter at least one registration or leave the limit blank")]
    Empty,
    /// Only the CLI may issue a token for a named account.
    #[error("the dashboard only creates operator tokens")]
    Owner,
}

/// What the issuer chose for an initial access token.
pub(crate) struct NewRegistrationToken {
    /// A name recognizable to the issuer.
    label: String,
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
    ) -> Result<Self, AdminError> {
        if !is_valid_name(&label) {
            return Err(InvalidRegistrationToken::Label.into());
        }
        if uses.is_some_and(|n| n <= 0) {
            return Err(InvalidRegistrationToken::Empty.into());
        }
        let seconds = i32::try_from(expires.duration().num_seconds())
            .map_err(InvalidRegistrationToken::from)?;
        Ok(Self {
            label,
            seconds,
            uses,
        })
    }

    /// Reads the fields shared by both creation forms. A blank limit allows unlimited use.
    pub(crate) fn form(label: String, expires: &str, uses: &str) -> Result<Self, AdminError> {
        let expires = expires
            .trim()
            .parse::<RegistrationExpiry>()
            .map_err(InvalidRegistrationToken::from)?;
        let uses = match uses.trim() {
            "" => None,
            value => Some(
                value
                    .parse::<i32>()
                    .map_err(InvalidRegistrationToken::from)?,
            ),
        };
        Self::new(label, expires, uses)
    }

    /// Locks the account of `owner`, if any, stores the digest for it and returns
    /// the only copy of the token and its event. Fails with
    /// [`AdminError::UserNotFound`] if the account is unknown or inactive, or
    /// [`AdminError::RegistrationTokenQuotaExceeded`] if it already has
    /// [`MAX_USABLE_REGISTRATION_TOKENS`] usable tokens.
    async fn issue(
        self,
        tx: &mut DatabaseTransaction<'_>,
        owner: Option<UserId>,
    ) -> Result<(InitialAccessToken, DomainEvent), AdminError> {
        if let Some(owner) = owner {
            tx.users()
                .find_active_by_id_for_update(owner)
                .await?
                .ok_or(AdminError::UserNotFound)?;
            let usable = tx.oidc().count_usable_initial_tokens(owner).await?;
            if usable >= u64::from(MAX_USABLE_REGISTRATION_TOKENS) {
                return Err(AdminError::RegistrationTokenQuotaExceeded);
            }
        }
        let token_id = TokenId::new();
        let token = InitialAccessToken::generate(token_id)?;
        let digest = token.digest();
        tx.oidc()
            .create_initial_token(
                token_id,
                owner,
                digest.as_bytes(),
                &self.label,
                self.seconds,
                self.uses,
            )
            .await?;
        Ok((
            token,
            DomainEvent::RegistrationToken(RegistrationTokenEvent::Created { token_id }),
        ))
    }
}

impl AdminService {
    /// Lists all registration tokens, or only those managed by `owner`.
    pub(crate) async fn list_registration_tokens(
        &self,
        operator: &Operator,
        owner: Option<UserId>,
    ) -> Result<Vec<RegistrationToken>, AdminError> {
        operator.authorize_read(&self.database).await?;
        Ok(self.database.oidc().initial_tokens(owner).await?)
    }

    /// Returns a new operator token or, for a CLI request with `owner`, locks the
    /// active account and returns its new token. Rejects an owner supplied by a
    /// dashboard session, an unknown or inactive account, or one that already has
    /// [`MAX_USABLE_REGISTRATION_TOKENS`] usable tokens.
    pub(crate) async fn create_registration_token(
        &self,
        operator: &Operator,
        owner: Option<UserId>,
        new: NewRegistrationToken,
        reason: Reason,
    ) -> Result<InitialAccessToken, AdminError> {
        if owner.is_some() && operator.session().is_some() {
            return Err(InvalidRegistrationToken::Owner.into());
        }
        let mut tx = self.database.begin().await?;
        let (token, event) = new.issue(&mut tx, owner).await?;
        Self::finish(tx, operator, &reason, owner, vec![event]).await?;
        Ok(token)
    }

    /// Revokes the named token for `reason`, leaving existing clients alone.
    pub(crate) async fn revoke_registration_token(
        &self,
        operator: &Operator,
        id: TokenId,
        reason: Reason,
    ) -> Result<(), AdminError> {
        let mut tx = self.database.begin().await?;
        let (owner, event) = Self::revoke_initial(&mut tx, id, None).await?;
        Self::finish(tx, operator, &reason, owner, vec![event]).await
    }

    /// Locks and revokes `token_id`, restricting the change to `owner` when supplied.
    /// Returns the owner and event, or `RegistrationTokenNotFound` for an unknown,
    /// revoked or differently owned token.
    async fn revoke_initial(
        tx: &mut DatabaseTransaction<'_>,
        token_id: TokenId,
        owner: Option<UserId>,
    ) -> Result<(Option<UserId>, DomainEvent), AdminError> {
        let subject = tx
            .oidc()
            .revoke_initial_token(token_id, owner)
            .await
            .map_err(|error| match error {
                DatabaseError::NotFound => AdminError::RegistrationTokenNotFound,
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
        let (token, event) = new.issue(&mut tx, subject).await?;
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
        let (subject, event) =
            AdminService::revoke_initial(&mut tx, id, Some(owner.user())).await?;
        tx.record(&owner.context(), subject, event).await?;
        tx.commit().await?;
        Ok(())
    }
}
