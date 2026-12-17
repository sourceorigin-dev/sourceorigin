//! The outbound delivery queue.

use super::{Action, Badge, Change, badge, confirm, data_table};
use crate::{
    form::{Precision, time},
    icons::{Icon, icon},
    layout::page_head,
};
use sourceorigin_common::admin::{DeliveryChannel, DeliveryKind, DeliveryStatus, DeliverySummary};
use topcoat::{
    Result,
    view::{View, class, component, view},
};

/// A delivery, the pages of whom it goes to, and the changes an administrator
/// may make to it now.
#[derive(Clone, Debug)]
pub struct DeliveryRow<'a> {
    /// The delivery.
    pub delivery: &'a DeliverySummary,
    /// The page of the account it goes to, while the account has a handle.
    pub account: Option<String>,
    /// The page of the app a logout token tells.
    pub client: Option<String>,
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
            DeliveryKind::Scim => Icon::Users,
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
    channel: Option<&'a str>,
    /// The deliveries, newest first.
    rows: &'a [DeliveryRow<'a>],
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
                                <span>(delivery.what()) <br> <small>recipient(row: row)</small></span>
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
/// `channel` chosen, if any, which sends them to `action` by `GET`. A channel
/// that is none of [`DeliveryChannel`]'s, as a link may name, is listed too.
#[component]
async fn filters<'a>(
    /// Where the form posts.
    action: &'a str,
    /// The status chosen, if any.
    status: Option<DeliveryStatus>,
    /// The channel chosen, if any.
    channel: Option<&'a str>,
) -> Result<impl View> {
    let other = channel.filter(|channel| channel.parse::<DeliveryChannel>().is_err());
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
                    <option value=(each.as_str()) selected=(channel == Some(each.as_str()))>(each.label())</option>
                }
                if let Some(other) = other {
                    <option value=(other) selected="">(other)</option>
                }
            </select>
            <button class="secondary small">"Filter"</button>
        </form>
    })
}

/// Whom `row`'s delivery goes to, as its row says below what it sends: "to" the
/// app a logout token tells, by its name, linked to its page, "for" the
/// account, by its handle, linked to its page. An invitation goes to an address
/// of no account, and a kind this release does not know to its destination as
/// stored.
#[component]
async fn recipient<'a>(
    /// The delivery, and the pages of whom it goes to.
    row: &'a DeliveryRow<'a>,
) -> Result<impl View> {
    let delivery = row.delivery;
    let app = delivery.client_id.as_ref().map(|id| {
        let name = delivery.client_name.as_deref();
        name.unwrap_or_else(|| id.as_str())
    });
    let handle = delivery.handle.as_ref().map(|handle| format!("@{handle}"));
    Ok(view! {
        "to "
        if let Some(app) = app {
            match &row.client {
                Some(href) => <a class=(class!("mono" if delivery.client_name.is_none())) href=(href.as_str())>(app)</a>,
                None => (app),
            }
            " for "
        }
        match (&handle, &row.account, delivery.kind) {
            (Some(handle), Some(href), _) => <a class="mono" href=(href.as_str())>(handle.as_str())</a>,
            (Some(handle), None, _) => <span class="mono">(handle.as_str())</span>,
            (None, _, DeliveryKind::Invitation) => "an invited address",
            (None, _, DeliveryKind::Other) => (delivery.destination.as_str()),
            (
                None,
                _,
                DeliveryKind::VerifyAddress
                | DeliveryKind::RecoveryLink
                | DeliveryKind::Notification
                | DeliveryKind::Announcement
                | DeliveryKind::BackchannelLogout
                | DeliveryKind::Scim,
            ) => "a deleted account",
        }
    })
}
