//! Clients' SCIM targets: where auth pushes the accounts holding a consent for
//! each client, enabling, disabling and removing them, and syncing them.

use super::AdminService;
use crate::{
    KeyEncryptionKeys,
    admin::{AdminError, Operator, Reason},
    deliveries::OutboundClient,
    scim::{ScimBaseUrl, ScimEndpoint, ScimError, ScimToken},
};
use sourceorigin_common::{
    ClientId,
    admin::{ScimDeprovision, ScimTarget},
    events::{ClientEvent, DomainEvent},
};
use sourceorigin_database::{DatabaseError, DatabaseTransaction, InsertScimTarget};

/// A SCIM target to set: where the app's endpoint is, the token it takes, and
/// what becomes of an account it may no longer have.
pub(crate) struct ScimSettings {
    /// The app's SCIM base URL.
    pub(crate) base_url: ScimBaseUrl,
    /// The bearer token the app takes.
    pub(crate) token: ScimToken,
    /// What becomes of an account the app may no longer have.
    pub(crate) deprovision: ScimDeprovision,
}

impl AdminService {
    /// Client `id`'s SCIM target, if it has one.
    pub(crate) async fn scim_target(
        &self,
        operator: &Operator,
        id: &ClientId,
    ) -> Result<Option<ScimTarget>, AdminError> {
        operator.authorize_read(&self.database).await?;
        Ok(self.database.scim().target(id).await?)
    }

    /// Sets client `id`'s SCIM target to `settings`, enabled, once the app
    /// answered a lookup by `externalId` through `outbound` with the token, which
    /// is sealed under `keys`. Accounts already holding a consent are pushed by
    /// [`Self::sync_scim_target`], not by this.
    pub(crate) async fn set_scim_target(
        &self,
        operator: &Operator,
        id: &ClientId,
        settings: &ScimSettings,
        keys: &KeyEncryptionKeys,
        outbound: &OutboundClient,
        reason: Reason,
    ) -> Result<(), AdminError> {
        operator.authorize_read(&self.database).await?;
        let endpoint = ScimEndpoint::new(
            outbound,
            settings.base_url.as_str(),
            settings.token.expose(),
        )
        .map_err(|error| ScimError::Unanswered(error.failure()))?;
        endpoint
            .check()
            .await
            .map_err(|error| ScimError::Unanswered(error.failure()))?;
        let sealed = settings.token.seal(keys, id).map_err(ScimError::Sealing)?;
        let mut tx = self.database.begin().await?;
        Self::live_client(&mut tx, id).await?;
        let target = InsertScimTarget {
            base_url: settings.base_url.as_str(),
            sealed_token: &sealed,
            deprovision: settings.deprovision,
        };
        tx.scim().set_target(id, &target).await?;
        let event = ClientEvent::ScimTargetSet {
            client_id: id.clone(),
            deprovision: settings.deprovision,
        };
        Self::finish(
            tx,
            operator,
            &reason,
            None,
            vec![DomainEvent::Client(event)],
        )
        .await
    }

    /// Enables or disables client `id`'s SCIM target. Changes an account went
    /// through while it was disabled reach the app once it is synced.
    pub(crate) async fn set_scim_enabled(
        &self,
        operator: &Operator,
        id: &ClientId,
        enabled: bool,
        reason: Reason,
    ) -> Result<(), AdminError> {
        let mut tx = self.database.begin().await?;
        Self::live_client(&mut tx, id).await?;
        let changed = tx
            .scim()
            .set_enabled(id, enabled)
            .await
            .map_err(Self::no_target)?;
        let client_id = id.clone();
        let event = match (changed, enabled) {
            (false, true) => return Err(ScimError::AlreadyEnabled.into()),
            (false, false) => return Err(ScimError::AlreadyDisabled.into()),
            (true, true) => ClientEvent::ScimTargetEnabled { client_id },
            (true, false) => ClientEvent::ScimTargetDisabled { client_id },
        };
        Self::finish(
            tx,
            operator,
            &reason,
            None,
            vec![DomainEvent::Client(event)],
        )
        .await
    }

    /// Removes client `id`'s SCIM target, with what auth knew of the accounts it
    /// pushed. The app keeps its users.
    pub(crate) async fn remove_scim_target(
        &self,
        operator: &Operator,
        id: &ClientId,
        reason: Reason,
    ) -> Result<(), AdminError> {
        let mut tx = self.database.begin().await?;
        tx.scim().remove_target(id).await.map_err(Self::no_target)?;
        let event = ClientEvent::ScimTargetRemoved {
            client_id: id.clone(),
        };
        Self::finish(
            tx,
            operator,
            &reason,
            None,
            vec![DomainEvent::Client(event)],
        )
        .await
    }

    /// Queues a SCIM delivery to client `id`'s enabled target for every account
    /// holding a consent for it or pushed to it, and returns how many: each brings
    /// its account's user at the app up to date.
    pub(crate) async fn sync_scim_target(
        &self,
        operator: &Operator,
        id: &ClientId,
        reason: Reason,
    ) -> Result<usize, AdminError> {
        let mut tx = self.database.begin().await?;
        Self::live_client(&mut tx, id).await?;
        let target = tx.scim().target(id).await?.ok_or(ScimError::NoTarget)?;
        if !target.enabled {
            return Err(ScimError::AlreadyDisabled.into());
        }
        let queued = tx.scim().sync_destinations(id).await?.len();
        let event = ClientEvent::ScimSyncRequested {
            client_id: id.clone(),
        };
        Self::finish(
            tx,
            operator,
            &reason,
            None,
            vec![DomainEvent::Client(event)],
        )
        .await?;
        Ok(queued)
    }

    /// Share-locks client `id` until `tx` ends, refusing an unknown or deleted
    /// one.
    async fn live_client(
        tx: &mut DatabaseTransaction<'_>,
        id: &ClientId,
    ) -> Result<(), AdminError> {
        let client = tx.oidc().share_client(id).await?;
        match client {
            None => Err(AdminError::ClientNotFound),
            Some(client) if client.deleted_at.is_some() => Err(ScimError::ClientDeleted.into()),
            Some(_) => Ok(()),
        }
    }

    /// Reports `NotFound` as a client without a SCIM target.
    fn no_target(error: DatabaseError) -> AdminError {
        match error {
            DatabaseError::NotFound => ScimError::NoTarget.into(),
            error => error.into(),
        }
    }
}
