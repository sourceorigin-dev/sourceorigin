//! The apps that keep access to the account, and removing that access: what
//! [`AccountService`] serves the settings' connected apps, the `/account/apps`
//! routes and the `account … apps` command. Their scenarios run with the OIDC flow
//! tests, which issue the grants they remove.
use crate::account::{AccountError, AccountService, Subject, Viewer};
use serde::Serialize;
use sourceorigin_common::{
    ClientId,
    admin::GrantedResource,
    events::{DomainEvent, GrantEvent},
    protocol::oauth::Scope,
};
use sourceorigin_repository::{SessionScope, StoredApp};

/// Removal failures and their browser response mapping.
mod error;
pub(crate) use error::GrantError;

/// An app that keeps access to the account: one it consented to, or one whose
/// refresh grant still works.
#[derive(Serialize)]
pub(crate) struct ConnectedApp {
    /// Its client ID, to remove it.
    pub(crate) client_id: ClientId,
    /// The name its consent screen shows.
    pub(crate) name: String,
    /// Whether it is first-party: it signs in without the consent screen, so
    /// its next sign-in grants it access again.
    pub(crate) first_party: bool,
    /// What it can read, `offline_access` and the scopes of resources aside.
    pub(crate) scopes: Vec<String>,
    /// The APIs it can use as the account, each with what it can do there.
    pub(crate) resources: Vec<GrantedResource>,
    /// Whether it holds a refresh grant, so it can act while the user is away.
    pub(crate) offline: bool,
}

impl From<StoredApp> for ConnectedApp {
    /// Says `offline_access` as whether the app holds a refresh grant, and a
    /// resource's scopes with their resource, rather than among what it reads.
    fn from(app: StoredApp) -> Self {
        let defined = app.resources.iter().flat_map(|resource| &resource.scopes);
        let scopes = app
            .scopes
            .into_iter()
            .filter(|scope| scope != Scope::OfflineAccess.as_str())
            .filter(|scope| !defined.clone().any(|definition| definition.name == *scope))
            .collect();
        Self {
            client_id: app.client_id,
            name: app.name,
            first_party: app.trusted,
            scopes,
            resources: app.resources,
            offline: app.offline,
        }
    }
}

impl AccountService {
    /// Lists the apps that keep access to the account, by name.
    pub(crate) async fn apps(&self, viewer: &Viewer) -> Result<Vec<ConnectedApp>, AccountError> {
        viewer.authorize(&self.database).await?;
        Ok(self
            .database
            .oidc()
            .list_apps(viewer.user())
            .await?
            .into_iter()
            .map(ConnectedApp::from)
            .collect())
    }

    /// Removes `client`'s access to `subject`'s account in one transaction, under the account lock:
    /// revokes its refresh grants, withdraws the consent, so an untrusted client asks again before
    /// its next sign-in, expires its outstanding codes and the device codes approved for it that no
    /// device collected yet, and signs out the devices that signed in to it with a code, whose
    /// sessions are its alone. Recorded as one `SessionRevoked` per device signed out and one
    /// `ConsentRevoked`, with the reason of an administrator or operator who removes it. The owner
    /// needs no passkey confirmation, since it only takes access away; access tokens already issued
    /// expire within minutes.
    pub(crate) async fn remove_app(
        &self,
        subject: &Subject,
        client: &ClientId,
    ) -> Result<(), AccountError> {
        let mut tx = self.database.begin().await?;
        subject.lock(&mut tx).await?;
        let user = subject.user();
        let revoked = tx.tokens().revoke_for_user(user, Some(client)).await?;
        let withdrawn = tx.oidc().revoke_consents(user, Some(client)).await?;
        tx.oidc().expire_codes(user, client).await?;
        (tx.oidc())
            .expire_approved_device_authorizations(user, client)
            .await?;
        let sessions = tx.sessions().list_active_for_user(user).await?;
        for device in sessions
            .iter()
            .filter(|s| s.client_id.as_ref() == Some(client))
        {
            let scope = SessionScope::One(device.id);
            (tx.revoke_sessions(&subject.context(), user, scope, &subject.revocation())).await?;
        }
        if revoked == 0 && withdrawn.is_empty() {
            return Err(GrantError::NotFound.into());
        }
        let removed = DomainEvent::Grant(GrantEvent::ConsentRevoked {
            client_id: client.clone(),
        });
        tx.record(&subject.context(), Some(user), removed).await?;
        subject.commit(tx).await
    }
}
