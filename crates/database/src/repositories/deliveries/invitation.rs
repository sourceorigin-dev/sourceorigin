//! The `invitation` channel: an invitation's link, mailed to the address it
//! invites, which belongs to no account yet.
//!
//! A delivery stores only the invitation's ID. The sender reads the address and
//! the token's digest when it sends, through
//! [`SecurityRepository::open_invitation`], so an invitation redeemed, revoked or
//! expired in the meantime receives nothing, and derives the link's token again
//! from the ID, so it is stored nowhere.
//!
//! [`SecurityRepository::open_invitation`]: crate::SecurityRepository::open_invitation

use super::{Channel, NewDelivery};
use crate::{DatabaseError, DatabaseTransaction, Notified};
use sourceorigin_common::{
    TokenId, UserId,
    admin::DeliveryChannel,
    events::{DomainEvent, InvitationEvent},
};

/// Invitations' emails, sent over SMTP by auth-service.
pub struct Invitation;

impl Channel for Invitation {
    const NAME: &'static str = DeliveryChannel::Invitation.as_str();
    /// The invitation.
    type Recipient = TokenId;
    /// Nothing: the invitation says it all.
    type Payload = ();

    /// One delivery each time an invitation is mailed. Its
    /// `destination` names the invitation, never the address.
    fn deliveries(
        event: &DomainEvent,
        _: Option<UserId>,
        _: &[Notified],
        _: &mut DatabaseTransaction<'_>,
    ) -> impl Future<Output = Result<Vec<NewDelivery<Self>>, DatabaseError>> + Send {
        let deliveries = match event {
            DomainEvent::Invitation(InvitationEvent::Mailed { invitation_id, .. }) => {
                vec![NewDelivery {
                    destination: format!("invitation {invitation_id}"),
                    recipient: *invitation_id,
                    payload: (),
                }]
            }
            DomainEvent::Account(_)
            | DomainEvent::Session(_)
            | DomainEvent::Passkey(_)
            | DomainEvent::Identity(_)
            | DomainEvent::Email(_)
            | DomainEvent::Grant(_)
            | DomainEvent::Invitation(
                InvitationEvent::Created { .. }
                | InvitationEvent::Redeemed { .. }
                | InvitationEvent::Revoked { .. },
            )
            | DomainEvent::Administrator(_)
            | DomainEvent::Profile(_)
            | DomainEvent::Handle(_)
            | DomainEvent::Client(_)
            | DomainEvent::Resource(_)
            | DomainEvent::Recovery(_)
            | DomainEvent::Delivery(_)
            | DomainEvent::RelatedOrigin(_)
            | DomainEvent::Audit(_)
            | DomainEvent::Messaging(_)
            | DomainEvent::Alert(_)
            | DomainEvent::NotificationPreference(_)
            | DomainEvent::SigningKey(_) => Vec::new(),
        };
        std::future::ready(Ok(deliveries))
    }
}
