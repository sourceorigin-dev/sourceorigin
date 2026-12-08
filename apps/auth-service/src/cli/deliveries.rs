//! The break-glass view of the outbound delivery queue.

use super::{
    CliError, Console, Why,
    output::{Cell, Style, Time, report},
};
use clap::Subcommand;
use sourceorigin_common::{DeliveryId, admin::DeliverySummary};
use sourceorigin_repository::DeliveryStatus;

/// Inspecting, retrying and cancelling outbound deliveries.
#[derive(Subcommand)]
pub(super) enum DeliveriesCommand {
    /// List deliveries, newest first.
    List {
        /// Only deliveries with this status: pending, succeeded, failed or cancelled.
        #[arg(long)]
        status: Option<DeliveryStatus>,
        /// Only deliveries on this channel: `backchannel_logout`, `email`,
        /// `announcement` or `invitation`.
        #[arg(long)]
        channel: Option<String>,
        /// The most deliveries to list.
        #[arg(long, default_value_t = 100)]
        limit: u32,
    },
    /// Attempt a failed or cancelled delivery again now.
    Retry {
        /// The delivery's ID.
        id: DeliveryId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
    /// Cancel a pending or failed delivery.
    Cancel {
        /// The delivery's ID.
        id: DeliveryId,
        /// Why.
        #[command(flatten)]
        why: Why,
    },
}

impl DeliveriesCommand {
    /// Runs this command through the console's service.
    pub(super) async fn run(self, console: &Console) -> Result<(), CliError> {
        let Console {
            service: admin,
            operator,
            out,
            ..
        } = console;
        match self {
            Self::List {
                status,
                channel,
                limit,
            } => out.emit(
                &admin
                    .list_deliveries(operator, status, channel.as_deref(), limit)
                    .await?[..],
            )?,
            Self::Retry { id, why } => {
                admin.retry_delivery(operator, id, why.reason).await?;
                out.info(format_args!("Delivery {id} will be attempted again now."))?;
            }
            Self::Cancel { id, why } => {
                admin.cancel_delivery(operator, id, why.reason).await?;
                out.info(format_args!("Cancelled delivery {id}."))?;
            }
        }
        Ok(())
    }
}

report!([DeliverySummary], self, out, {
    out.table(
        [
            "ID",
            "MESSAGE",
            "TO",
            "STATUS",
            "ATTEMPTS",
            "WHEN",
            "LAST ERROR",
            "DESTINATION",
        ],
        "No deliveries.",
        self.iter().map(|delivery| {
            let (what, at) = delivery.when();
            [
                Cell::new(delivery.id),
                Cell::new(delivery.what()),
                delivery.recipient().into(),
                delivery.status.into(),
                delivery.attempts.into(),
                Cell::new(format_args!("{what} {}", Time(at))),
                delivery
                    .last_error
                    .as_deref()
                    .map(|error| Cell::new(error).style(Style::Bad))
                    .into(),
                Cell::new(&delivery.destination),
            ]
        }),
    )
});
