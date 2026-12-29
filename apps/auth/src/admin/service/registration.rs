//! Initial access tokens, which operators issue for themselves or for an account.

use super::{AdminError, AdminService, Operator, Reason};
use crate::registration_tokens::{NewRegistrationToken, RegistrationTokens};
use sourceorigin_common::{TokenId, UserId, admin::RegistrationToken};
use sourceorigin_crypto::InitialAccessToken;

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

    /// Returns a new token that operators manage.
    pub(crate) async fn create_registration_token(
        &self,
        operator: &Operator,
        new: NewRegistrationToken,
        reason: Reason,
    ) -> Result<InitialAccessToken, AdminError> {
        self.issue_registration_token(operator, None, new, reason)
            .await
    }

    /// Locks the active account `owner` and returns a new token that it manages.
    /// Fails if the account is unknown or inactive, or already has
    /// [`MAX_USABLE_REGISTRATION_TOKENS`](crate::registration_tokens::MAX_USABLE_REGISTRATION_TOKENS)
    /// usable tokens. Only the CLI offers it.
    pub(crate) async fn create_account_registration_token(
        &self,
        operator: &Operator,
        owner: UserId,
        new: NewRegistrationToken,
        reason: Reason,
    ) -> Result<InitialAccessToken, AdminError> {
        self.issue_registration_token(operator, Some(owner), new, reason)
            .await
    }

    /// Issues a `new` token, which `owner` manages, or operators when `None`, then
    /// authorizes the operator, records the event and commits.
    async fn issue_registration_token(
        &self,
        operator: &Operator,
        owner: Option<UserId>,
        new: NewRegistrationToken,
        reason: Reason,
    ) -> Result<InitialAccessToken, AdminError> {
        let mut tx = self.database.begin().await?;
        let (token, event) = RegistrationTokens::new(&mut tx).issue(owner, new).await?;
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
        let (owner, event) = RegistrationTokens::new(&mut tx).revoke(id, None).await?;
        Self::finish(tx, operator, &reason, owner, vec![event]).await
    }
}
