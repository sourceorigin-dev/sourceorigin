//! Sends SCIM deliveries: brings an app's user for an account to what the
//! account, its consent and the target say when the delivery is sent.
//!
//! One send at a time per account and app: a send holds a lock on the pair for
//! its transaction, and reads what it pushes under it, so two sends never race
//! each other and the last one always pushes the latest state. A send that finds
//! the lock taken retries later.

use super::{DeliveryError, Failure, Sender, outbound::OutboundClient};
use crate::{
    KeyEncryptionKeys,
    scim::{Desired, Reconciled, ScimEndpoint, ScimToken},
};
use axum::http::StatusCode;
use sourceorigin_common::{
    ClientId, ErrorChain,
    events::{ClientEvent, DomainEvent, EventContext, JobName},
};
use sourceorigin_database::{
    Database, DatabaseError, DatabaseTransaction, Delivery, Scim, ScimRecipient,
};
use std::{sync::Arc, time::Duration};

/// Pushes accounts to apps' SCIM endpoints.
pub(crate) struct ScimSender {
    /// Sends to app endpoints, which must be HTTPS and public.
    outbound: OutboundClient,
    /// Opens targets' tokens.
    keys: Arc<KeyEncryptionKeys>,
    /// Where targets, accounts and what apps acknowledged are read and written.
    database: Database,
}

impl ScimSender {
    /// Reads and writes `database`, opens tokens with `keys`, and sends with
    /// `outbound`.
    pub(crate) const fn new(
        outbound: OutboundClient,
        keys: Arc<KeyEncryptionKeys>,
        database: Database,
    ) -> Self {
        Self {
            outbound,
            keys,
            database,
        }
    }

    /// Takes `recipient`'s lock, reconciles, and commits what the app
    /// acknowledged with the outcome, also when the app refused the request.
    pub(crate) async fn push(&self, recipient: &ScimRecipient) -> Result<(), DeliveryError> {
        let mut tx = self
            .database
            .begin()
            .await
            .map_err(|error| Self::database(&error))?;
        let (client, sub) = (&recipient.client_id, recipient.sub);
        if !tx
            .scim()
            .try_lock(client, sub)
            .await
            .map_err(|error| Self::database(&error))?
        {
            return Err(DeliveryError::retryable(Failure::Busy));
        }
        let result = self.reconcile(&mut tx, recipient).await;
        tx.commit().await.map_err(|error| Self::database(&error))?;
        result
    }

    /// Reconciles `recipient`'s account at its app within `tx`, which holds the
    /// pair's lock, and records what the app now holds. Skips a target that was
    /// removed or disabled since.
    async fn reconcile(
        &self,
        tx: &mut DatabaseTransaction<'_>,
        recipient: &ScimRecipient,
    ) -> Result<(), DeliveryError> {
        let (client, sub) = (&recipient.client_id, recipient.sub);
        let state = tx
            .scim()
            .state(client, sub)
            .await
            .map_err(|error| Self::database(&error))?;
        let Some(state) = state.filter(|state| state.enabled) else {
            return Ok(());
        };
        let token = ScimToken::open(&self.keys, client, &state.sealed_token).map_err(|error| {
            tracing::error!(error = %ErrorChain(&error), %client, "could not open a SCIM token");
            DeliveryError::Permanent(Failure::Credential)
        })?;
        let endpoint = ScimEndpoint::new(&self.outbound, &state.base_url, token.expose())?;
        let reconciled = endpoint
            .reconcile(state.resource.as_ref(), &Desired::of(sub, &state))
            .await;
        let mut scim = tx.scim();
        match reconciled {
            Ok(Reconciled::Saved(resource)) => scim.save_resource(client, sub, &resource).await,
            Ok(Reconciled::Forgotten) => scim.forget_resource(client, sub).await,
            Ok(Reconciled::Unchanged) => Ok(()),
            Err(error) => {
                Self::failed(tx, client, error).await?;
                return Err(error);
            }
        }
        .map_err(|error| Self::database(&error))?;
        tx.scim()
            .record_outcome(client, None)
            .await
            .map_err(|error| Self::database(&error))
    }

    /// Records that a request to `client`'s app failed with `error`, and pauses
    /// its target when the app refused the token (401 or 403).
    async fn failed(
        tx: &mut DatabaseTransaction<'_>,
        client: &ClientId,
        error: DeliveryError,
    ) -> Result<(), DeliveryError> {
        let failure = error.failure();
        let refused = matches!(
            failure,
            Failure::Status(StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN)
        );
        let message = failure.to_string();
        let paused = if refused {
            tx.scim().pause(client, &message).await
        } else {
            tx.scim()
                .record_outcome(client, Some(&message))
                .await
                .map(|()| false)
        }
        .map_err(|error| Self::database(&error))?;
        if paused {
            tracing::warn!(%client, error = %message, "SCIM target paused: its token was refused");
            tx.record(
                &EventContext::system(JobName::ScimProvisioning),
                None,
                DomainEvent::Client(ClientEvent::ScimTargetPaused {
                    client_id: client.clone(),
                }),
            )
            .await
            .map_err(|error| Self::database(&error))?;
        }
        Ok(())
    }

    /// Logs a database failure, which another attempt may get past.
    fn database(error: &DatabaseError) -> DeliveryError {
        tracing::error!(error = %ErrorChain(error), "SCIM delivery could not read or write its state");
        DeliveryError::retryable(Failure::Database)
    }
}

impl Sender for ScimSender {
    type Channel = Scim;
    /// An app unreachable for three days is given up on; `scim sync` repairs
    /// what it missed.
    const MAX_AGE: Duration = Duration::from_hours(72);

    /// Brings the delivery's account at its app up to date, as [`Self::push`]
    /// does.
    async fn send(&self, delivery: &Delivery<Scim>) -> Result<(), DeliveryError> {
        self.push(&delivery.recipient).await
    }
}
