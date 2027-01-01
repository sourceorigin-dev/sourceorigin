//! The outbound delivery queue.

use super::{Action, Badge, Change, badge, confirm, data_table};
use crate::{
    form::{Precision, time},
    icons::{Icon, icon},
    layout::page_head,
    named::{Pages, name_link},
};
use sourceorigin_common::admin::{DeliveryChannel, DeliveryKind, DeliveryStatus, DeliverySummary};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// A delivery, and the changes an administrator may make to it now.
#[derive(Clone, Debug)]
pub struct DeliveryRow<'a> {
    /// The delivery.
    pub delivery: &'a DeliverySummary,
    /// Attempting it again, while it may be.
    pub retry: Option<Action>,
    /// Cancelling it, while it may be.
    pub cancel: Option<Action>,
}

impl DeliveryRow<'_> {
    /// The icon of what it sends: an email, an announcement, an invitation or a
    /// logout.
    const fn glyph(&self) -> Icon {
        match self.delivery.kind {
            DeliveryKind::VerifyAddress
            | DeliveryKind::RecoveryLink
            | DeliveryKind::Notification => Icon::Mail,
            DeliveryKind::Announcement => Icon::Megaphone,
            DeliveryKind::Invitation => Icon::Invitation,
            DeliveryKind::BackchannelLogout => Icon::SignOut,
            DeliveryKind::Other => Icon::Send,
        }
    }

    /// What its dialogs and its buttons name it by: what it sends, and to whom,
    /// e.g. "New sign-in email to @alice".
    fn subject(&self) -> String {
        let what = self.delivery.what();
        match self.delivery.recipient() {
            Some(whom) => format!("{what} to {whom}"),
            None => what,
        }
    }

    /// What its row leaves out, for an operator to quote: its ID, which
    /// `auth-service deliveries` takes, and its destination as stored.
    fn facts(&self) -> String {
        let DeliverySummary {
            id, destination, ..
        } = self.delivery;
        format!("Delivery {id}, to {destination}")
    }
}

/// A delivery's status, as a badge.
const fn status_badge(status: DeliveryStatus) -> Badge {
    match status {
        DeliveryStatus::Pending => Badge::new("", "Pending"),
        DeliveryStatus::Succeeded => Badge::new("ok", "Delivered"),
        DeliveryStatus::Failed => Badge::new("danger", "Failed"),
        DeliveryStatus::Cancelled => Badge::new("neutral", "Cancelled"),
    }
}

/// The newest deliveries, at most `limit`, `rows`, with the `status` and on the
/// `channel` chosen, if any, and the form choosing others, which sends them to
/// `action` by `GET`. Each row says what it sends, to whom, and what became of
/// it.
#[component]
pub async fn delivery_list<'a>(
    /// Where the filter form sends its choice.
    action: &'a str,
    #[into]
    #[default]
    /// The status chosen, if any.
    status: Option<DeliveryStatus>,
    #[into]
    #[default]
    /// The channel chosen, if any.
    channel: Option<DeliveryChannel>,
    /// The deliveries, newest first.
    rows: &'a [DeliveryRow<'a>],
    /// The dashboard's pages, which the accounts and apps link.
    pages: &'a dyn Pages,
    /// The most deliveries shown.
    limit: u32,
) -> Result<impl View> {
    let about = format!(
        "The newest {limit} emails and back-channel logouts. A failed delivery is not attempted again until it is retried."
    );
    Ok(view! {
        page_head(
            title: "Deliveries",
            tip: Some(about.as_str()),
            actions: view! { filters(action: action, status: status, channel: channel) },
        )
        <section class="card">
            data_table(
                headings: &["delivery", "status", "attempts", "last error", ""],
                empty: if status.is_some() || channel.is_some() {
                    "No delivery matches these filters."
                } else {
                    "No delivery."
                },
                filled: !rows.is_empty(),
                for row in rows {
                    let delivery = row.delivery;
                    let subject = row.subject();
                    let (what, at) = delivery.when();
                    <tr>
                        <td title=(row.facts())>
                            <span class="row nowrap">
                                <span class="muted">icon(kind: row.glyph())</span>
                                <span>(delivery.what()) <br> <small>recipient(delivery: delivery, pages: pages)</small></span>
                            </span>
                        </td>
                        <td>
                            badge(shown: status_badge(delivery.status))
                            <br>
                            <small>
                                if delivery.status == DeliveryStatus::Pending {
                                    (what) " "
                                }
                                time(at: at, precision: Precision::Recent)
                            </small>
                        </td>
                        <td>(delivery.attempts.to_string())</td>
                        <td class="clip" title=(delivery.last_error.as_deref())>
                            <small>(delivery.last_error.as_deref().unwrap_or("—"))</small>
                        </td>
                        <td class="right">
                            if let Some(retry) = &row.retry {
                                confirm(action: retry, change: Change::RetryDelivery, glyph: Icon::Retry, subject: subject.as_str())
                            }
                            if let Some(cancel) = &row.cancel {
                                confirm(action: cancel, change: Change::CancelDelivery, glyph: Icon::Close, subject: subject.as_str())
                            }
                        </td>
                    </tr>
                }
            )
        </section>
    })
}

/// The form choosing which deliveries the list shows, with the `status` and the
/// `channel` chosen, if any, which sends them to `action` by `GET`.
#[component]
async fn filters<'a>(
    /// Where the form posts.
    action: &'a str,
    /// The status chosen, if any.
    status: Option<DeliveryStatus>,
    /// The channel chosen, if any.
    channel: Option<DeliveryChannel>,
) -> Result<impl View> {
    Ok(view! {
        <form method="get" action=(action) class="row filters">
            <select name="status" aria-label="Status">
                <option value="" selected=(status.is_none())>"Every status"</option>
                for each in DeliveryStatus::ALL {
                    <option value=(each.as_str()) selected=(status == Some(each))>(status_badge(each).label)</option>
                }
            </select>
            <select name="channel" aria-label="Channel">
                <option value="" selected=(channel.is_none())>"Every channel"</option>
                for each in DeliveryChannel::ALL {
                    <option value=(each.as_str()) selected=(channel == Some(each))>(each.label())</option>
                }
            </select>
            <button class="secondary small">"Filter"</button>
        </form>
    })
}

/// Whom `delivery` goes to, as its row says below what it sends: "to" the app a
/// logout token tells, by its name, "for" the account, by its handle, each linked
/// to its page. An app reads as its ID once deleted. An invitation goes to an
/// address of no account, and a kind this release does not know to its
/// destination as stored.
#[component]
async fn recipient<'a>(
    /// The delivery.
    delivery: &'a DeliverySummary,
    /// The dashboard's pages.
    pages: &'a dyn Pages,
) -> Result<impl View> {
    Ok(view! {
        "to "
        if let Some(app) = &delivery.client {
            let page = pages.client(&app.id);
            match app.name {
                Some(_) => name_link(to: app, href: page),
                None => <a class="mono" href=(page)>(app.id.as_str())</a>,
            }
            " for "
        }
        match (&delivery.account, delivery.kind) {
            (Some(account), _) if account.name.is_some() =>
                <span class="mono">name_link(to: account, href: pages.account(account.id))</span>,
            (_, DeliveryKind::Invitation) => "an invited address",
            (_, DeliveryKind::Other) => (delivery.destination.as_str()),
            (
                _,
                DeliveryKind::VerifyAddress
                | DeliveryKind::RecoveryLink
                | DeliveryKind::Notification
                | DeliveryKind::Announcement
                | DeliveryKind::BackchannelLogout,
            ) => "a deleted account",
        }
    })
}
