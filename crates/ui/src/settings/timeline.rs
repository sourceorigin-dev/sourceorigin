//! Security history.

use super::{Audience, EmailChange, EmailRow, SignInChange, device_name};
use crate::{
    Recovery, RecoveryPasskey,
    form::{Fields, Precision, Query, change_form, open, time},
    layout::page_head,
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    AuthenticationMethod, EmailId, EventId, NotificationId, PasskeyId, Provider,
    events::{FollowUp, HistoryActor, HistoryEntry, RevocationReason, UserAgentFamily},
    protocol::api::Passkey,
};
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

/// A change the history page posts, named by its `action` field. Undoing what a
/// reported entry added posts to the page that holds it.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum HistoryChange {
    /// Reports an entry as not the owner's.
    Report {
        /// The entry.
        event_id: EventId,
        /// The entry the page started after, to stay on it.
        #[serde(default)]
        before: Option<EventId>,
        /// The unread notification that asked about it, which the report marks
        /// read once made.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        notification: Option<NotificationId>,
    },
}

/// Which history the page shows, and which of its rows is open, as its query names
/// them.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct HistoryState {
    /// The entry the page starts after, if not the newest.
    pub before: Option<EventId>,
    /// The entry whose report awaits confirmation.
    #[serde(rename = "report")]
    pub reporting: Option<EventId>,
    /// The entry just reported.
    pub reported: Option<EventId>,
}

impl Query for HistoryState {}

/// One entry of the account's history.
#[derive(Clone, Copy, Debug)]
pub struct HistoryRow<'a> {
    /// The event, to report it.
    pub id: EventId,
    /// When it happened.
    pub occurred_at: DateTime<Utc>,
    /// What happened.
    pub entry: &'a HistoryEntry,
    /// Who did it; `None` for an actor this release does not know.
    pub actor: Option<HistoryActor>,
    /// Whether the account may report it as not theirs, as the service decides.
    pub reportable: bool,
    /// Why, as the administrator or operator who did it wrote it.
    pub reason: Option<&'a str>,
    /// The application involved, by ID and name, if any.
    pub client: Option<(&'a str, Option<&'a str>)>,
    /// The request's IP address, while kept.
    pub ip: Option<std::net::IpAddr>,
    /// The request's browser and platform, while kept.
    pub device: Option<UserAgentFamily>,
    /// Whether retention or a purge deleted the IP address and device.
    pub erased: bool,
}

/// What the account holds now, to name what entries refer to and to offer undoing
/// what a reported entry added while it is still there.
#[derive(Clone, Copy, Debug, Default)]
pub struct Holdings<'a> {
    /// The account's passkeys.
    pub passkeys: &'a [Passkey],
    /// The account's addresses.
    pub emails: &'a [EmailRow<'a>],
    /// The providers linked to the account.
    pub linked: &'a [Provider],
    /// The account's recovery that can still be undone, if any. Its passkey is
    /// never named, since whoever used its link may have named it, and no other
    /// passkey can be removed meanwhile.
    pub recovery: Option<&'a Recovery>,
}

impl Holdings<'_> {
    /// The passkey `id`, if the account still has it.
    fn find_passkey(&self, id: PasskeyId) -> Option<&Passkey> {
        self.passkeys.iter().find(|passkey| passkey.id == id)
    }

    /// The address `id`, if the account still has it.
    fn find_email(&self, id: EmailId) -> Option<&EmailRow<'_>> {
        self.emails.iter().find(|email| email.id == id)
    }

    /// Whether the passkey `id` is the one the account's recovery added.
    fn recovered(&self, id: PasskeyId) -> bool {
        self.recovery.and_then(Recovery::passkey) == Some(id)
    }

    /// The passkey `id`, starting an entry: `Passkey “name”` if the account still
    /// has it, [`RecoveryPasskey::TITLE`] for the one its recovery added, and
    /// `Passkey` otherwise.
    fn passkey(&self, id: PasskeyId) -> String {
        if self.recovered(id) {
            return RecoveryPasskey::TITLE.to_owned();
        }
        self.find_passkey(id).map_or_else(
            || "Passkey".to_owned(),
            |passkey| format!("Passkey “{}”", passkey.friendly_name),
        )
    }

    /// ` address` of the address `id`, if the account still has it.
    fn email(&self, id: EmailId) -> String {
        self.find_email(id)
            .map_or_default(|email| format!(" {}", email.address))
    }
}

impl HistoryRow<'_> {
    /// What happened, naming what the account still holds.
    fn describe(&self, holdings: &Holdings<'_>) -> String {
        match self.entry {
            HistoryEntry::AccountCreated { method } => match method {
                AuthenticationMethod::Passkey => "Account created with a passkey".to_owned(),
                AuthenticationMethod::Federation => {
                    "Account created with social sign-in".to_owned()
                }
            },
            HistoryEntry::SignedIn {
                method,
                origin,
                new_device,
            } => Self::signed_in(*method, origin.as_ref(), *new_device),
            HistoryEntry::SignedOut => "Signed out".to_owned(),
            HistoryEntry::SessionRevoked { reason } => Self::revocation(reason).to_owned(),
            HistoryEntry::PasskeyAdded { passkey_id } => {
                format!("{} added", holdings.passkey(*passkey_id))
            }
            HistoryEntry::PasskeyRenamed { passkey_id } => {
                format!("{} renamed", holdings.passkey(*passkey_id))
            }
            HistoryEntry::PasskeyRemoved { .. } => "Passkey removed".to_owned(),
            HistoryEntry::IdentityLinked { provider } => {
                format!("{} sign-in linked", provider.name())
            }
            HistoryEntry::IdentityUnlinked { provider } => {
                format!("{} sign-in unlinked", provider.name())
            }
            HistoryEntry::EmailAdded {
                email_id,
                address,
                provider,
            } => {
                let address = address.as_ref().map_or_else(
                    || holdings.email(*email_id),
                    |address| format!(" {address}"),
                );
                match provider {
                    Some(provider) => {
                        format!("Email address{address} added from {}", provider.name())
                    }
                    None => format!("Email address{address} added"),
                }
            }
            HistoryEntry::EmailVerified { email_id } => {
                format!("Email address{} confirmed", holdings.email(*email_id))
            }
            HistoryEntry::PrimaryEmailChanged { email_id } => {
                let address = holdings.email(*email_id);
                if address.is_empty() {
                    "Primary email address changed".to_owned()
                } else {
                    format!("Primary email address changed to{address}")
                }
            }
            HistoryEntry::EmailRemoved { .. } => "Email address removed".to_owned(),
            HistoryEntry::ConsentGranted { scopes } => {
                format!("Access approved: {}", scopes.join(", "))
            }
            HistoryEntry::DeviceAuthorized => "Device signed in with a code".to_owned(),
            HistoryEntry::Delegated { source, target } => {
                format!("{source} used {target} as you")
            }
            HistoryEntry::ConsentRevoked => "App access withdrawn".to_owned(),
            HistoryEntry::TokenReused => {
                "An app’s sign-in was used twice, so its access was revoked".to_owned()
            }
            HistoryEntry::AccountDisabled => "Account disabled".to_owned(),
            HistoryEntry::AccountEnabled => "Account re-enabled".to_owned(),
            HistoryEntry::AdministratorGranted => "Administrator rights granted".to_owned(),
            HistoryEntry::AdministratorRevoked => "Administrator rights removed".to_owned(),
            HistoryEntry::DashboardSignedIn => "Signed in to the admin dashboard".to_owned(),
            HistoryEntry::DashboardSignedOut => "Signed out of the admin dashboard".to_owned(),
            HistoryEntry::ProjectNameConfirmed { name } => name.as_ref().map_or_else(
                || "Project name confirmed".to_owned(),
                |name| format!("Project name confirmed for /{name}"),
            ),
            HistoryEntry::HandleChanged => "Handle changed".to_owned(),
            HistoryEntry::DisplayNameChanged => "Display name changed".to_owned(),
            HistoryEntry::PictureChanged => "Profile picture changed".to_owned(),
            HistoryEntry::PictureRemoved => "Profile picture removed".to_owned(),
            HistoryEntry::RecoveryStarted => {
                "Account recovery started by SourceOrigin support".to_owned()
            }
            HistoryEntry::Recovered { .. } => "Account recovered: a passkey was added".to_owned(),
            HistoryEntry::RecoveryUndone => "Account recovery undone".to_owned(),
            HistoryEntry::RegistrationTokenCreated => "Registration token created".to_owned(),
            HistoryEntry::RegistrationTokenRevoked => "Registration token revoked".to_owned(),
            HistoryEntry::AccountExported => "Account data downloaded".to_owned(),
            HistoryEntry::SignedOutEverywhere => {
                "Signed out everywhere with a security email's link".to_owned()
            }
            HistoryEntry::NotificationPreferenceChanged(preference) => preference.change(),
            HistoryEntry::UsageStatisticsChanged { included } => {
                super::statistics_change(*included).to_owned()
            }
            HistoryEntry::DeletionScheduled { purge_after } => format!(
                "Account deletion scheduled for {}",
                Precision::Day.write(*purge_after)
            ),
            HistoryEntry::AccountRestored => "Account restored".to_owned(),
            HistoryEntry::CompromiseReported { .. } => {
                "You reported activity that wasn’t you".to_owned()
            }
        }
    }

    /// A sign-in with `method`, on an application's page at `origin` if it signed
    /// in itself, from a `new_device` or not.
    fn signed_in(
        method: AuthenticationMethod,
        origin: Option<&sourceorigin_common::clients::RelatedOrigin>,
        new_device: bool,
    ) -> String {
        let signed_in = match (method, origin) {
            (_, Some(origin)) => format!("Signed in with a passkey on {}", origin.host()),
            (AuthenticationMethod::Passkey, None) => "Signed in with a passkey".to_owned(),
            (AuthenticationMethod::Federation, None) => {
                "Signed in with a social provider".to_owned()
            }
        };
        if new_device {
            format!("{signed_in} on a new device")
        } else {
            signed_in
        }
    }

    /// Why a session was ended for the user.
    const fn revocation(reason: &RevocationReason) -> &'static str {
        match reason {
            RevocationReason::CredentialRemoved => "Signed out after a passkey was removed",
            RevocationReason::IdentityUnlinked => "Signed out after a social sign-in was unlinked",
            RevocationReason::Admin => "Signed out by an administrator",
            RevocationReason::Operator => "Signed out by an operator",
            RevocationReason::AccountDisabled => "Signed out because the account was disabled",
            RevocationReason::AccountDeletion => "Signed out because the account is being deleted",
            RevocationReason::CompromiseReported => "Signed out after you reported activity",
            RevocationReason::UserRevoked => "Signed out from your devices list",
            RevocationReason::SignOutLink => "Signed out everywhere from an email’s link",
            RevocationReason::Logout
            | RevocationReason::AccountSwitched
            | RevocationReason::RelyingPartyLogout { .. }
            | RevocationReason::Expired => "Signed out",
        }
    }

    /// Whether it is something to look at: a failure, a sign-in on a new device,
    /// a disabled account, a report, a recovery started, used or undone, a scheduled
    /// deletion, or an administrator's or operator's change.
    const fn worrying(&self) -> bool {
        matches!(
            self.entry,
            HistoryEntry::TokenReused
                | HistoryEntry::SignedIn {
                    new_device: true,
                    ..
                }
                | HistoryEntry::AccountDisabled
                | HistoryEntry::CompromiseReported { .. }
                | HistoryEntry::RecoveryStarted
                | HistoryEntry::Recovered { .. }
                | HistoryEntry::RecoveryUndone
                | HistoryEntry::DeletionScheduled { .. }
        ) || matches!(
            self.actor,
            Some(HistoryActor::Admin | HistoryActor::Operator)
        )
    }

    /// The classes of its dot: a warning if it is [`worrying`](Self::worrying).
    const fn dot(&self) -> &'static str {
        if self.worrying() {
            "dot warning"
        } else {
            "dot ok"
        }
    }

    /// From where and through which application, after its time.
    fn details(&self) -> Vec<String> {
        let mut parts = Vec::new();
        if self.erased {
            parts.push("Device details erased".to_owned());
        } else {
            parts.extend(self.device.map(device_name));
            parts.extend(self.ip.map(|ip| ip.to_string()));
        }
        if let Some((id, name)) = self.client {
            parts.push(format!("App: {}", name.unwrap_or(id)));
        }
        parts
    }

    /// Who did it, if not the account itself, and why, if they said.
    fn by(&self) -> Option<String> {
        let actor = match self.actor {
            Some(HistoryActor::Admin) => "By a SourceOrigin administrator",
            Some(HistoryActor::Operator) => "By a SourceOrigin operator",
            Some(HistoryActor::Client) => "By an app",
            Some(HistoryActor::System) => "Automatically by SourceOrigin",
            Some(HistoryActor::Account | HistoryActor::Anonymous) | None => return None,
        };
        Some(match self.reason {
            Some(reason) => format!("{actor}: “{reason}”"),
            None => actor.to_owned(),
        })
    }
}

impl<'a> HistoryRow<'a> {
    /// `rows`, grouped by the UTC day they happened on, newest first.
    fn days(rows: &'a [Self]) -> Vec<(String, Vec<&'a Self>)> {
        let mut days: Vec<(String, Vec<&Self>)> = Vec::new();
        for row in rows {
            let day = row.occurred_at.format("%A %-d %B %Y").to_string();
            match days.last_mut() {
                Some((last, entries)) if *last == day => entries.push(row),
                _ => days.push((day, vec![row])),
            }
        }
        days
    }
}

/// Where the history page and the pages undoing a report are, what it shows, and
/// what a report left to undo.
#[derive(Clone, Copy, Debug)]
pub struct HistoryPage<'a> {
    /// The history page.
    pub page: &'a str,
    /// The sign-in methods page, which removes passkeys and unlinks providers.
    pub sign_in: &'a str,
    /// The addresses page, which removes addresses.
    pub emails: &'a str,
    /// Which history it shows, and which of its rows is open.
    pub shown: HistoryState,
    /// The entry after which older ones follow, if any.
    pub next: Option<EventId>,
    /// The report just made, and what undoes its entry, if anything.
    pub reported: Option<Option<FollowUp>>,
    /// Who reads it: the owner reports entries, confirming with a passkey to undo
    /// one unless the session needs no confirmation; an administrator only reads
    /// it, as the owner sees it.
    pub audience: Audience<'a>,
}

impl HistoryPage<'_> {
    /// What the history shows, as its reader is told.
    #[must_use]
    pub const fn tip(&self) -> &'static str {
        if self.audience.owns() {
            "Every sign-in and change to your account. If something wasn’t you, say so on its entry: we’ll sign out every other device and help you undo it."
        } else {
            "Every sign-in and change to the account, as its owner sees it. Only the owner can report an entry as not theirs."
        }
    }
}

/// The security history page: `rows`, newest first and grouped by day, naming
/// what the account `holds`, on `page`. An open report takes the focus; only the
/// owner reports.
#[component]
pub async fn history<'a>(
    /// The entries, newest first.
    rows: &'a [HistoryRow<'a>],
    /// What the account holds.
    holds: Holdings<'a>,
    /// What the page shows around the entries.
    page: HistoryPage<'a>,
) -> Result<impl View> {
    let before = page.shown.before;
    let back = HistoryState {
        before,
        ..HistoryState::default()
    }
    .on(page.page)?;
    let older = page
        .next
        .map(|next| {
            HistoryState {
                before: Some(next),
                ..HistoryState::default()
            }
            .on(page.page)
        })
        .transpose()?;
    let owner = page.audience.owns();
    let empty = match (before, owner) {
        (Some(_), _) => "No older activity.",
        (None, true) => "Nothing has happened to your account yet.",
        (None, false) => "Nothing has happened to this account yet.",
    };
    Ok(view! {
        if owner {
            page_head(title: "Security history", tip: Some(page.tip()))
        }
        if let Some(follow_up) = page.reported {
            <div class="notice stack" role="status">
                <strong>"Your account is secured."</strong>
                <p>"Every other device was signed out, and every app must sign in again, including on this device."</p>
                if let Some(undo) = follow_up.and_then(|follow_up| Undo::of(follow_up, &holds, &page)) {
                    <p>"Undo the change, too:"</p>
                    change_form(
                        action: undo.action,
                        change: undo.change.clone(),
                        label: undo.label.clone(),
                        class: "danger",
                        confirm: page.audience.confirms(),
                    )
                }
            </div>
        }
        for (day, entries) in HistoryRow::days(rows) {
            <section class="card" aria-label=(day.as_str())>
                <header><h2>(day.as_str())</h2></header>
                <ul class="events">
                    for row in entries {
                        entry(row: row, holds: &holds, page: &page, back: back.as_str())
                    }
                </ul>
            </section>
        }
        if rows.is_empty() && page.next.is_none() {
            <p class="empty">(empty)</p>
        }
        page_links(what: "activity", older: older.as_deref(), newest: before.is_some().then_some(page.page))
    })
}

/// The links below a page of `what`, listed newest first: to the `older` ones,
/// if any follow, and back to the `newest`, unless the page shows them.
#[component]
pub(crate) async fn page_links<'a>(
    /// What the page lists.
    what: &'a str,
    /// Where the older ones are.
    older: Option<&'a str>,
    /// Where the newest ones are.
    newest: Option<&'a str>,
) -> Result<impl View> {
    Ok(view! {
        <div class="row">
            if let Some(older) = older {
                <a class="button secondary" href=(older)>(format!("Show older {what}"))</a>
            }
            if let Some(newest) = newest {
                <a class="button secondary" href=(newest)>(format!("Newest {what}"))</a>
            }
        </div>
    })
}

/// The newest `rows` of the history, naming what the account `holds`, as the
/// overview shows them: each with its day and time.
#[component]
pub(crate) async fn activity_feed<'a>(
    /// The newest entries.
    rows: &'a [HistoryRow<'a>],
    /// What the account holds.
    holds: &'a Holdings<'a>,
) -> Result<impl View> {
    Ok(view! {
        <ul class="events">
            for row in rows {
                <li>
                    time(at: row.occurred_at, precision: Precision::Minute)
                    <span class=(row.dot())></span>
                    <div class="text">
                        (row.describe(holds))
                        <small>(row.details().join(" · "))</small>
                    </div>
                </li>
            }
        </ul>
    })
}

/// One entry of [`history`]: what happened, when, where and by whom, and reporting
/// it, whose confirmation goes back to `back` and takes the focus once open.
#[component]
async fn entry<'a>(
    /// The entry.
    row: &'a HistoryRow<'a>,
    /// What the account holds.
    holds: &'a Holdings<'a>,
    /// The page it is shown on.
    page: &'a HistoryPage<'a>,
    /// Where the report's confirmation goes back to.
    back: &'a str,
) -> Result<impl View> {
    let before = page.shown.before;
    let reportable = row.reportable && page.audience.owns();
    let reporting = reportable && page.shown.reporting == Some(row.id);
    Ok(view! {
        history_entry(
            row: row,
            holds: holds,
            precision: Precision::Clock,
            report: view! {
                if reporting {
                    report_form(row: row, action: page.page, before: before, notification: None, cancel: back)
                }
            },
            if reportable && !reporting {
                open(
                    page: page.page,
                    opens: HistoryState { before, reporting: Some(row.id), reported: None },
                    label: "This wasn’t me",
                    aria_label: format!("This wasn’t me: {}", row.describe(holds)),
                )
            }
        )
    })
}

/// The entry `row` in a list: when it happened, to `precision`, what happened,
/// naming what the account `holds`, from where and by whom, then the open
/// `report` of it, if any, and the button opening one as `child`.
#[component]
pub(crate) async fn history_entry<'a>(
    /// The entry.
    row: &'a HistoryRow<'a>,
    /// What the account holds.
    holds: &'a Holdings<'a>,
    /// How precise its time is.
    precision: Precision,
    #[into]
    /// Its report's confirmation, while open.
    report: Child<'_>,
    /// The button opening the report, if it is offered.
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <li>
            time(at: row.occurred_at, precision: precision)
            <span class=(row.dot())></span>
            <div class="text">
                (row.describe(holds))
                <small class="wrap">(row.details().join(" · "))</small>
                if let Some(by) = row.by() {
                    <small class="wrap">(by)</small>
                }
                (report)
            </div>
            (child)
        </li>
    })
}

/// Confirming that `row` was not the owner's, which posts the report to the
/// history page at `action`, staying on the page that started after `before`, and
/// marks the `notification` that asked about it read, or goes back to `cancel`. It
/// takes the focus once open.
#[component]
pub(crate) async fn report_form<'a>(
    /// The entry reported.
    row: &'a HistoryRow<'a>,
    /// Where the report posts.
    action: &'a str,
    /// The entry the page started after, if any.
    before: Option<EventId>,
    /// The notification it was reached from, if any.
    notification: Option<NotificationId>,
    /// Where cancelling goes.
    cancel: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <div class="notice stack warning">
            <strong tabindex="-1" autofocus="">"Secure your account?"</strong>
            <p>
                "This signs out every device but this one, and every app you use with Origin Auth must sign in again, including on this device. Your passkeys keep working."
            </p>
            if row.entry.follow_up().is_some() {
                <p>"Afterwards, you can confirm with your passkey to undo this change."</p>
            }
            change_form(
                action: action,
                change: HistoryChange::Report { event_id: row.id, before, notification },
                label: "Sign out everywhere else",
                class: "danger",
                cancel: cancel.to_owned(),
            )
        </div>
    })
}

/// The change undoing a reported entry, while what it added is still there.
struct Undo<'a> {
    /// The page whose form removes it.
    action: &'a str,
    /// The change.
    change: Fields,
    /// The button's label.
    label: String,
}

impl<'a> Undo<'a> {
    /// How to undo `follow_up` on the pages `page` names, if the account still
    /// `holds` what it removes.
    fn of(follow_up: FollowUp, holds: &Holdings<'_>, page: &HistoryPage<'a>) -> Option<Self> {
        match follow_up {
            FollowUp::RemovePasskey { passkey_id } => {
                if holds
                    .recovery
                    .is_some_and(|recovery| recovery.keeps(passkey_id))
                {
                    return None;
                }
                let passkey = holds.find_passkey(passkey_id)?;
                let label = if holds.recovered(passkey_id) {
                    format!("Remove {}", RecoveryPasskey::NAME)
                } else {
                    format!("Remove passkey “{}”", passkey.friendly_name)
                };
                Some(Self {
                    action: page.sign_in,
                    change: SignInChange::Remove { id: passkey_id }.into(),
                    label,
                })
            }
            FollowUp::UnlinkIdentity { provider } => {
                holds.linked.contains(&provider).then(|| Self {
                    action: page.sign_in,
                    change: SignInChange::Unlink { provider }.into(),
                    label: format!("Unlink {} sign-in", provider.name()),
                })
            }
            FollowUp::RemoveEmail { email_id } => {
                let email = holds.find_email(email_id)?;
                Some(Self {
                    action: page.emails,
                    change: EmailChange::Remove { id: email_id }.into(),
                    label: format!("Remove {}", email.address),
                })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    //! What history entries say.
    use super::*;
    use chrono::TimeZone;

    /// A scheduled deletion writes its date as every other date is written:
    /// day-first, in UTC.
    #[test]
    fn a_scheduled_deletion_says_its_date_in_utc() {
        let purge_after = Utc
            .with_ymd_and_hms(2026, 12, 3, 9, 30, 0)
            .single()
            .expect("a moment");
        let scheduled = HistoryEntry::DeletionScheduled { purge_after };
        let row = HistoryRow {
            id: EventId::new(),
            occurred_at: Utc::now(),
            entry: &scheduled,
            actor: Some(HistoryActor::Account),
            reportable: false,
            reason: None,
            client: None,
            ip: None,
            device: None,
            erased: false,
        };
        assert_eq!(
            row.describe(&Holdings::default()),
            "Account deletion scheduled for 3 Dec 2026 UTC"
        );
    }
}
