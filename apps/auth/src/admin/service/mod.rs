//! Every administrative operation, shared by the admin dashboard and the CLI.

/// Invitations and administrator rights: who may join, and who administers.
mod access;
/// Initial access tokens for dynamic client registration.
mod registration;
pub(crate) use registration::{
    InvalidRegistrationToken, MAX_USABLE_REGISTRATION_TOKENS, NewRegistrationToken,
};
/// Accounts: finding, viewing, disabling and deleting them, their sessions and
/// their handles.
mod accounts;
/// The alerts administrators are shown, and the updates they post on them.
mod alerts;
/// Announcements to accounts: drafting, changing and sending them.
mod announcements;
/// OIDC clients and the origins approved for their pages.
mod clients;
/// The event log, the audit chain that signs it, and the deliveries events cause.
mod events;
/// Signing keys, through the key store the caller holds.
mod keys;
/// Recovering an account whose owner lost every passkey, and undoing it.
mod recovery;
/// APIs registered as resources, their scopes and the clients they admit.
mod resources;

pub(crate) use alerts::ALERTS_SHOWN;

use super::{AdminError, Operator, Reason};
use sourceorigin_common::{UserId, events::DomainEvent};
use sourceorigin_database::{Database, DatabaseTransaction};

/// Owns each administrative operation. Dashboard pages and CLI commands are thin adapters
/// that say which [`Operator`] acts. Every mutation, and viewing an account's details, records
/// a domain event attributed to the operator in the same transaction; a mutation takes the
/// operator's [`Reason`], which its events carry. Every operation checks its [`Operator`]:
/// reads require an administrator to still hold their rights and session, signed in with a
/// passkey (`Operator::authorize_read`), and mutations recheck them after their last write.
/// Those on accounts refuse administrator accounts unless the CLI acts, and nothing revokes,
/// disables or deletes the last active administrator.
#[derive(Clone)]
pub(crate) struct AdminService {
    /// Accounts, sessions, invitations, clients, events, deliveries and administrators.
    pub(super) database: Database,
    /// Whether email is enabled, so a recovery link or an invitation can be
    /// mailed.
    mails: bool,
}

impl AdminService {
    /// Operates on `database`, mailing recovery links and invitations if
    /// `mails`, as email is enabled.
    #[must_use]
    pub(crate) const fn new(database: Database, mails: bool) -> Self {
        Self { database, mails }
    }

    /// Whether email is enabled, so an invitation can be mailed: pages offer to
    /// mail or resend one only while it is.
    #[must_use]
    pub(crate) const fn mails(&self) -> bool {
        self.mails
    }

    /// Ends every mutation: rechecks `operator`, records `events` about `subject`
    /// with their `reason`, then commits. Every mutation ends here, so none
    /// commits without a reason; a draft announcement's changes, which are not
    /// mutations, commit on their own. The check runs after the mutation's last
    /// write, so it waits for nothing afterwards, and a failure rolls the writes
    /// back.
    async fn finish(
        mut tx: DatabaseTransaction<'_>,
        operator: &Operator,
        reason: &Reason,
        subject: Option<UserId>,
        events: Vec<DomainEvent>,
    ) -> Result<(), AdminError> {
        operator.authorize(&mut tx).await?;
        let context = operator.context(reason);
        for event in events {
            tx.record(&context, subject, event).await?;
        }
        Ok(tx.commit().await?)
    }

    /// Shows each stored record without what the dashboard and CLI never show.
    fn views<S: Into<T>, T>(records: Vec<S>) -> Vec<T> {
        records.into_iter().map(Into::into).collect()
    }
}
