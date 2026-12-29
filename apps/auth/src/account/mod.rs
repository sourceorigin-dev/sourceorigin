//! What can be done to an account, as [`AccountService`] operations on the account and who
//! acts on it: an [`Owner`], only for what the owner alone may do; a [`Subject`], for changes
//! any administrator may also make; or a [`Viewer`], for reads.
//!
//! Administrators may view, edit and remove, but never add a way to sign in or to receive
//! the account's email: adding a passkey, linking an identity, adding an address, reporting a
//! history entry and downloading its data take an [`Owner`], which only the session cookie
//! builds. Verifying an address is authorized by its link's token instead.

/// Failures of the account operations.
mod error;
/// Whether the account takes part in usage statistics.
mod statistics;
/// The account acted on, and who acts on it.
mod subject;

pub(crate) use error::AccountError;
pub(crate) use subject::{Authorized, Owner, Subject, Viewer};

use crate::{
    emails::EmailView,
    handles,
    operations::operations,
    passkey::PasskeyError,
    security::{RequestContext, SessionError},
};
use axum::http::HeaderMap;
use chrono::{DateTime, Utc};
use sourceorigin_common::{
    Handle, InvalidName, Name, Personal, PictureId,
    events::{DomainEvent, ProfileEvent},
    protocol::api::{Identity, Passkey},
};
use sourceorigin_database::{Database, StoredUser};

operations! {
    /// Every shared settings operation: one the owner and administrators may both
    /// run. The settings pages serve them to the owner, and the `account` command
    /// has a command for each, which a CLI test checks.
    pub(crate) enum AccountOperation {
        /// List the account's passkeys.
        ListPasskeys,
        /// Rename a passkey.
        RenamePasskey,
        /// Remove a passkey, keeping at least one, and sign the account out
        /// elsewhere.
        RevokePasskey,
        /// List the account's linked social identities.
        ListIdentities,
        /// Unlink a social identity, and sign the account out elsewhere.
        UnlinkIdentity,
        /// List the account's email addresses.
        ListEmails,
        /// Make a verified address the primary one.
        MakeEmailPrimary,
        /// Remove an email address.
        RemoveEmail,
        /// List the account's sessions.
        ListSessions,
        /// Sign one session out.
        RevokeSession,
        /// Sign every other session out.
        RevokeOtherSessions,
        /// List the browsers the account knows, whose sign-ins alert no one.
        ListKnownDevices,
        /// List the apps that keep access to the account.
        ListApps,
        /// Remove one app's access.
        RemoveApp,
        /// Page through the account's security history.
        ViewHistory,
        /// Change the display name.
        ChangeDisplayName,
        /// Show the account's profile picture.
        ViewPicture,
        /// Remove the account's profile picture.
        RemovePicture,
        /// Page through the account's notifications, without marking any read.
        ListNotifications,
        /// Read one notification, without marking it read.
        ViewNotification,
        /// Show which categories of notifications the account receives by
        /// email. Only the owner changes them.
        ViewNotificationPreferences,
    }
    #[cfg(test)]
}

/// Every account settings operation, on any account. The settings pages run them
/// all, and the `account` command the shared ones. An operation only the owner may
/// run takes the [`Owner`] it acts as, a shared change the [`Subject`] it acts on,
/// and a read the [`Viewer`] it shows. Each operation lives with its setting in the
/// passkey, federation, emails, handles, sessions, history, notifications, grants,
/// clients, resources, pictures, deletion or recovery module, and usage statistics
/// in `account::statistics`; the profile's live here.
#[derive(Clone)]
pub(crate) struct AccountService {
    /// Accounts, their settings and events.
    pub(crate) database: Database,
}

impl AccountService {
    /// Operates on `database`.
    pub(crate) const fn new(database: Database) -> Self {
        Self { database }
    }

    /// The owner of the browser session the request's `headers` carry, if any,
    /// acting from `context`: how a server-rendered page, which has no extractors,
    /// finds who acts. It records the session's activity, as the extractors do.
    pub(crate) async fn owner(
        &self,
        context: RequestContext,
        headers: &HeaderMap,
    ) -> Result<Option<Owner>, AccountError> {
        Ok(Owner::resolve(&self.database, context, headers).await?)
    }

    /// The account's handle and display name. A session whose account is gone
    /// reads as signed out.
    pub(crate) async fn profile(&self, viewer: &Viewer) -> Result<Profile, AccountError> {
        viewer.authorize(&self.database).await?;
        Ok(self
            .database
            .users()
            .find_by_id(viewer.user())
            .await?
            .map(Profile::from)
            .ok_or(SessionError::Missing)?)
    }

    /// Changes the account's display name to `name`, trimmed, and bumps its profile version,
    /// so relying parties refresh `name`. A name grants nothing, so the owner's
    /// session is enough. The name the account already has changes nothing.
    pub(crate) async fn change_display_name(
        &self,
        subject: &Subject,
        name: String,
    ) -> Result<(), AccountError> {
        let name = name
            .trim()
            .parse::<Name>()
            .map_err(|InvalidName| PasskeyError::InvalidDisplayName)?;
        let mut tx = self.database.begin().await?;
        subject.lock(&mut tx).await?;
        if let Some(old) = tx.users().rename(subject.user(), name.as_str()).await? {
            tx.record(
                &subject.context(),
                Some(subject.user()),
                DomainEvent::Profile(ProfileEvent::DisplayNameChanged {
                    old: Personal::Value(old),
                    new: Personal::Value(name.into()),
                }),
            )
            .await?;
        }
        subject.commit(tx).await
    }

    /// What the account holds, which its security history and notifications
    /// name, under one authorization: its passkeys, addresses and linked
    /// identities, each read as its own reader does.
    pub(crate) async fn holdings(&self, viewer: &Viewer) -> Result<Holdings, AccountError> {
        let read = viewer.authorize(&self.database).await?;
        Ok(Holdings {
            passkeys: self.authorized_passkeys(&read).await?,
            emails: self.authorized_emails(&read).await?,
            identities: self.authorized_identities(&read).await?,
        })
    }
}

/// What an account holds, as [`AccountService::holdings`] reads it.
pub(crate) struct Holdings {
    /// Its active passkeys.
    pub(crate) passkeys: Vec<Passkey>,
    /// Its addresses, primary first.
    pub(crate) emails: Vec<EmailView>,
    /// Its active social identities.
    pub(crate) identities: Vec<Identity>,
}

/// The account as auth's pages show it to the browser signed in to it: in the
/// account's bar, on the sign-in and undo pages, and in its profile's settings.
pub(crate) struct Profile {
    /// Its handle, the login name.
    pub(crate) handle: Handle,
    /// When the owner may change the handle again, if not yet.
    pub(crate) handle_changeable_at: Option<DateTime<Utc>>,
    /// The name shown to the user and to relying parties.
    pub(crate) display_name: String,
    /// Its profile picture, if any.
    pub(crate) picture: Option<PictureId>,
}

impl From<StoredUser> for Profile {
    /// Keeps what the account's pages show.
    fn from(user: StoredUser) -> Self {
        Self {
            handle_changeable_at: handles::changeable_at(&user),
            handle: user.handle,
            display_name: user.display_name,
            picture: user.picture,
        }
    }
}

impl Profile {
    /// Whether it keeps a default an account starts with: no picture, or its
    /// handle as its display name. A display name kept from before a handle
    /// change no longer matches, so it counts as chosen.
    pub(crate) fn keeps_default(&self) -> bool {
        self.picture.is_none() || self.display_name == self.handle.as_str()
    }
}

/// Database-backed scenarios of administrators acting on another account.
#[cfg(test)]
mod tests;
