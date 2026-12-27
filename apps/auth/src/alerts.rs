//! Alerts: conditions that need an administrator's attention, such as a broken
//! audit chain. Whatever finds a condition raises its alert while it holds, and
//! clears it once it no longer does, each change recorded as an event.

use sourceorigin_common::{
    alerts::{Alert, AlertKind, StoredAlert},
    events::{AlertEvent, DomainEvent, EventContext},
};
use sourceorigin_database::{DatabaseError, DatabaseTransaction};

/// Raises and clears alerts in a transaction, recording each change as caused
/// as its context says.
pub(crate) struct Alerts<'t, 'c> {
    /// The transaction the changes and their events are made in.
    tx: &'t mut DatabaseTransaction<'c>,
    /// Who found the condition.
    context: &'t EventContext,
}

impl<'t, 'c> Alerts<'t, 'c> {
    /// Changes alerts in `tx`, as `context`.
    pub(crate) const fn new(
        tx: &'t mut DatabaseTransaction<'c>,
        context: &'t EventContext,
    ) -> Self {
        Self { tx, context }
    }

    /// Says `alert` holds. When the current alert of its kind says the same, it
    /// was seen again, and stays acknowledged if it was. Otherwise that one clears
    /// and `alert` is raised.
    pub(crate) async fn raise(&mut self, alert: Alert) -> Result<(), DatabaseError> {
        match self.tx.alerts().current(alert.kind()).await? {
            Some(current) if current.alert.as_ref() == Some(&alert) => {
                return self.tx.alerts().seen(current.id).await;
            }
            Some(current) => self.cleared(current).await?,
            None => {}
        }
        let alert_id = self.tx.alerts().raise(&alert).await?;
        let raised = DomainEvent::Alert(AlertEvent::Raised { alert_id, alert });
        self.tx.record(self.context, None, raised).await?;
        Ok(())
    }

    /// Says `alert`, which was raised, still holds, without raising it again:
    /// when the current alert of its kind says the same, it was seen again, and
    /// this says `true`. Otherwise nothing changes and this says `false`: it
    /// cleared meanwhile, such as by another replica's run or an operator's
    /// verification, so the caller counts afresh before raising it again.
    pub(crate) async fn seen(&mut self, alert: &Alert) -> Result<bool, DatabaseError> {
        match self.tx.alerts().current(alert.kind()).await? {
            Some(current) if current.alert.as_ref() == Some(alert) => {
                self.tx.alerts().seen(current.id).await?;
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    /// Says no alert of `kind` holds: its current one, if any, clears.
    pub(crate) async fn clear(&mut self, kind: AlertKind) -> Result<(), DatabaseError> {
        match self.tx.alerts().current(kind).await? {
            Some(current) => self.cleared(current).await,
            None => Ok(()),
        }
    }

    /// Clears `current`, whose condition no longer holds as it says.
    async fn cleared(&mut self, current: StoredAlert) -> Result<(), DatabaseError> {
        self.tx.alerts().clear(current.id).await?;
        let Some(alert) = current.alert else {
            return Ok(());
        };
        let cleared = DomainEvent::Alert(AlertEvent::Cleared {
            alert_id: current.id,
            alert,
        });
        self.tx.record(self.context, None, cleared).await?;
        Ok(())
    }
}

#[cfg(test)]
impl Alerts<'_, '_> {
    /// The current alert of `kind` on `database`, if any. Waits for a transaction
    /// changing alerts to end.
    pub(crate) async fn stored(
        database: &sourceorigin_database::Database,
        kind: AlertKind,
    ) -> Option<StoredAlert> {
        let mut tx = database.begin().await.expect("transaction");
        let current = tx.alerts().current(kind).await.expect("current");
        tx.commit().await.expect("commit");
        current
    }

    /// What the current alert of `kind` on `database` says, if any, read as
    /// [`Self::stored`] does. Panics when this release cannot read it.
    pub(crate) async fn current(
        database: &sourceorigin_database::Database,
        kind: AlertKind,
    ) -> Option<Alert> {
        Self::stored(database, kind)
            .await
            .map(|current| current.alert.expect("an alert this release reads"))
    }
}

#[cfg(test)]
mod tests;
