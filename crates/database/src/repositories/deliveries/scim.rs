//! SCIM 2.0 provisioning: when an account changes in a way an app's copy of it
//! shows, every enabled SCIM target the account holds a consent for, or was
//! pushed to, is told to bring its user up to date.

use super::{Channel, NewDelivery};
use crate::{DatabaseError, DatabaseTransaction, Notified, repositories::scim::ScimDestination};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    ClientId, UserId,
    admin::DeliveryChannel,
    events::{AccountEvent, ClientEvent, DomainEvent, EmailEvent, GrantEvent, ProfileEvent},
};

/// Brings an app's user for an account up to date. A delivery holds no
/// attributes: its send reads the account, its consent and the target as they
/// are then, so a late or repeated delivery never sends anything stale.
pub struct Scim;

/// Whose user at which app a SCIM delivery brings up to date, copied when it is
/// created, so a purge or a change of target never misdirects it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ScimRecipient {
    /// The target's client.
    pub client_id: ClientId,
    /// The account, the app's user's `externalId`.
    pub sub: UserId,
}

impl Channel for Scim {
    const NAME: &'static str = DeliveryChannel::Scim.as_str();
    type Recipient = ScimRecipient;
    /// The send reads what it pushes when it runs.
    type Payload = ();

    /// One delivery per enabled target concerned: a consent for its client
    /// granted or withdrawn, a change to what the app's user shows (the handle,
    /// the display name, the primary verified address) or to whether the account
    /// may sign in, or a sync of the target, which reaches every account it
    /// concerns.
    async fn deliveries(
        event: &DomainEvent,
        subject: Option<UserId>,
        _: &[Notified],
        tx: &mut DatabaseTransaction<'_>,
    ) -> Result<Vec<NewDelivery<Self>>, DatabaseError> {
        let destinations = match (event, subject) {
            (DomainEvent::Client(ClientEvent::ScimSyncRequested { client_id }), _) => {
                tx.scim().sync_destinations(client_id).await?
            }
            (
                DomainEvent::Grant(
                    GrantEvent::ConsentGranted { client_id, .. }
                    | GrantEvent::ConsentRevoked { client_id },
                ),
                Some(user),
            ) => tx.scim().destinations(user, Some(client_id)).await?,
            (
                DomainEvent::Profile(
                    ProfileEvent::HandleChanged { .. } | ProfileEvent::DisplayNameChanged { .. },
                )
                | DomainEvent::Email(
                    EmailEvent::Verified { .. }
                    | EmailEvent::PrimaryChanged { .. }
                    | EmailEvent::Removed { .. },
                )
                | DomainEvent::Account(
                    AccountEvent::Disabled { .. }
                    | AccountEvent::Enabled {}
                    | AccountEvent::DeletionScheduled { .. }
                    | AccountEvent::Restored {}
                    | AccountEvent::Purged {},
                ),
                Some(user),
            ) => tx.scim().destinations(user, None).await?,
            _ => return Ok(Vec::new()),
        };
        Ok(destinations
            .into_iter()
            .map(|destination: ScimDestination| NewDelivery {
                destination: destination.base_url,
                recipient: ScimRecipient {
                    client_id: destination.client_id,
                    sub: destination.user_id,
                },
                payload: (),
            })
            .collect())
    }
}
