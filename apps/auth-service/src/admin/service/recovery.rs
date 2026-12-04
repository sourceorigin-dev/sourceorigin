//! Recovering an account whose owner lost every passkey, seeing its recent
//! recoveries, and undoing one.

use super::AdminService;
use crate::{
    account::AccountService,
    admin::{AdminError, Operator, Reason},
    config::TokenLink,
    emails::Emails,
    recovery::{LINK_LIFETIME, PROBATION, RecoveryLinks, Revoke},
    security::Session,
};
use chrono::Utc;
use sourceorigin_common::{
    AccountStatus, RecoveryId, UserId,
    admin::Recovery,
    events::{DomainEvent, EventContext, IdentityEvent, RecoveryEvent, RecoveryRevocation},
};
use sourceorigin_repository::{DatabaseTransaction, InsertRecovery};
use url::Url;

impl AdminService {
    /// Starts recovering the active account `user_id`, whose owner lost every passkey, for
    /// `reason`, in one transaction: it ends the account's sessions and refresh grants, removes
    /// its unverified addresses, cancels an unused older link, and sends the primary verified
    /// address a link that enrolls one passkey, once, within a day. An operator at the terminal
    /// is also given the link; an administrator never sees it, so they need email enabled.
    ///
    /// With `revoke`, for an account that was in someone else's hands, it first takes back every
    /// way in but the passkeys the owner vouched for, and tells every verified address at once.
    /// Refused for an administrator, and while a recovery is in probation ([`Self::undo_recovery`]).
    pub(crate) async fn recover_account(
        &self,
        operator: &Operator,
        user_id: UserId,
        reason: Reason,
        links: &RecoveryLinks,
        revoke: Option<Revoke>,
    ) -> Result<Option<Url>, AdminError> {
        let mut tx = self.database.begin().await?;
        let user = operator.lock(&mut tx, user_id).await?;
        if user.status != AccountStatus::Active {
            return Err(AdminError::RecoveryOfDisabledAccount);
        }
        if tx.administrators().contains(user_id).await? {
            return Err(AdminError::RecoveryOfAdministrator);
        }
        if AccountService::undoable(&mut tx, user_id)
            .await?
            .is_some_and(|undoable| undoable.is_probation())
        {
            return Err(AdminError::RecoveryInProbation);
        }
        let shown = matches!(operator, Operator::Cli { .. });
        let emails = tx.emails().list(user_id).await?;
        let mailed = self.mails
            && revoke.is_none()
            && emails
                .iter()
                .any(|email| email.is_primary && email.verified_at.is_some());
        if !mailed && !shown {
            return Err(AdminError::RecoveryNeedsEmail);
        }
        let context = operator.context(&reason);
        tx.recoveries().cancel_open(user_id).await?;
        let revoke = match revoke {
            Some(revoke) => Some(Self::take_back(&mut tx, &context, user_id, revoke).await?),
            None => None,
        };
        let mut changes = Emails::new(&mut tx, &context, user_id);
        for email in emails.iter().filter(|email| email.verified_at.is_none()) {
            changes.delete_quietly(email.id).await?;
        }
        let id = RecoveryId::new();
        let token = links.token(id);
        let expires_at = Utc::now() + LINK_LIFETIME;
        tx.recoveries()
            .insert(&InsertRecovery {
                id,
                user_id,
                secret_digest: token.digest().as_bytes(),
                expires_at,
            })
            .await?;
        let started = DomainEvent::Recovery(RecoveryEvent::Started {
            recovery_id: id,
            expires_at,
            revoke,
        });
        tx.record(&context, Some(user_id), started).await?;
        Session::end_all(&mut tx, &context, user_id, operator.revocation()).await?;
        let link = shown.then(|| links.url(&token));
        Self::finish(tx, operator, &reason, Some(user_id), vec![]).await?;
        Ok(link)
    }

    /// Takes back every way into `user_id`'s account but the passkeys `revoke`
    /// keeps, recording each change in `context`: every other passkey, the last
    /// included, every identity, and every refresh grant and consent. Fails if a
    /// kept passkey is not an active one of the account, so a typo cannot leave a
    /// stolen one active.
    async fn take_back(
        tx: &mut DatabaseTransaction<'_>,
        context: &EventContext,
        user_id: UserId,
        revoke: Revoke,
    ) -> Result<RecoveryRevocation, AdminError> {
        let passkeys = tx.passkeys().list_active(user_id).await?;
        if let Some(unknown) = revoke
            .keep
            .iter()
            .find(|kept| !passkeys.iter().any(|passkey| passkey.id == **kept))
        {
            return Err(AdminError::UnknownPasskey(*unknown));
        }
        let mut revoked = Vec::new();
        for passkey in passkeys
            .iter()
            .filter(|passkey| !revoke.keep.contains(&passkey.id))
        {
            if AccountService::take_back_passkey(tx, context, user_id, passkey.id).await? {
                revoked.push(passkey.id);
            }
        }
        for identity in tx.federation().list_active(user_id).await? {
            let provider = identity.provider;
            if tx.federation().unlink(user_id, provider).await? {
                tx.record_quietly(
                    context,
                    Some(user_id),
                    DomainEvent::Identity(IdentityEvent::Unlinked { provider }),
                )
                .await?;
            }
        }
        AccountService::withdraw_consents(tx, context, user_id).await?;
        Ok(RecoveryRevocation {
            revoked,
            kept: revoke.keep,
        })
    }

    /// The account's recoveries started or used within the last [`PROBATION`],
    /// newest first, with where each stands and the passkey each enrolled, those
    /// undone included, so support sees a repeated attempt before starting
    /// another. Recorded, as a view of the account.
    pub(crate) async fn recent_recoveries(
        &self,
        operator: &Operator,
        user_id: UserId,
    ) -> Result<Vec<Recovery>, AdminError> {
        operator.authorize_read(&self.database).await?;
        let mut tx = self.database.begin().await?;
        let since = Utc::now() - PROBATION;
        let recent = tx.recoveries().recent(user_id, since).await?;
        operator.record_view(&mut tx, user_id).await?;
        tx.commit().await?;
        Ok(recent)
    }

    /// Undoes the account's recovery that can still be undone, for `reason`, as
    /// support does once it has confirmed the owner, who may have no passkey left
    /// from before it, or whose account is disabled. In probation, it takes back
    /// the recovery's passkey, even the account's last, every consent, every
    /// session and every refresh grant, each change recording `reason`; support
    /// then starts a new recovery if the owner needs one. Its link unused, it
    /// only cancels the link.
    pub(crate) async fn undo_recovery(
        &self,
        operator: &Operator,
        user_id: UserId,
        reason: Reason,
    ) -> Result<(), AdminError> {
        let mut tx = self.database.begin().await?;
        operator.lock(&mut tx, user_id).await?;
        let recovery = AccountService::undoable(&mut tx, user_id)
            .await?
            .ok_or(AdminError::NoRecoveryToUndo)?;
        let context = operator.context(&reason);
        AccountService::revert(&mut tx, &context, &recovery, operator.revocation()).await?;
        Self::finish(tx, operator, &reason, Some(user_id), vec![]).await
    }
}
