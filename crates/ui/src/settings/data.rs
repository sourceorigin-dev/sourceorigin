//! The account's data: downloading it, its part in usage statistics, and
//! deleting the account.

use super::Part;
use crate::{
    form::{Checkbox, Precision, Query, change_form, open, time},
    icons::{Icon, icon},
    layout::{info, page_head},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// A change the data page posts, named by its `action` field. Downloading and
/// deleting need a recent passkey confirmation. A field the user types is left
/// empty here, and the form renders its input instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum DataChange {
    /// Downloads every record of the account.
    Export,
    /// Turns the account's part in usage statistics on, or off.
    Statistics {
        /// Whether it takes part from now on.
        #[serde(default, skip_serializing_if = "Checkbox::is_off")]
        included: Checkbox,
    },
    /// Schedules the account's deletion.
    Delete {
        /// The account's handle, typed to confirm.
        #[serde(skip_serializing_if = "String::is_empty")]
        handle: String,
    },
}

/// Whether the data page's deletion row is open, as its query names it.
#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize)]
pub struct DataState {
    /// The deletion awaits its confirmation.
    #[serde(rename = "delete", default)]
    pub deleting: bool,
}

impl Query for DataState {}

/// The data page: one card, with a row downloading the account's records, a
/// row turning its part in usage statistics (`statistics`) on or off, and a row
/// deleting the account, whose `handle` confirms it, after `grace_days` days.
/// Its changes post to `page`, which `state` opens; `confirmed` says whether
/// the session needs no passkey confirmation for them.
#[component]
pub async fn account_data<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// The handle the owner types to confirm deleting the account.
    handle: &'a str,
    /// Whether the account takes part in usage statistics.
    statistics: bool,
    /// Days the owner has to cancel deletion.
    grace_days: i64,
    /// Whether the deletion row is open.
    state: DataState,
    /// Whether the session needs no passkey confirmation for the page's changes.
    confirmed: bool,
) -> Result<impl View> {
    let leaving = format!(
        "It stops working at once, and is deleted for good after {grace_days} days. Until then, signing in with your passkey restores it."
    );
    Ok(view! {
        page_head(title: "Your data")
        <section class="card" aria-label="Your data">
            <ul class="list">
                <li>
                    icon(kind: Icon::Download)
                    <div class="text">
                        <h2 id=(Part::Export.id())>
                            "Download your data"
                        </h2>
                        info(text: "Your profile and its picture, handles, email addresses, passkeys and linked accounts, devices, connected apps, the apps you registered, account recoveries, your inbox and every event recorded about your account. What you removed is in it until it is deleted. It holds no passkey keys or secrets.")
                        <small>"Everything SourceOrigin keeps about your account, in one JSON file."</small>
                    </div>
                    change_form(
                        action: page,
                        change: DataChange::Export,
                        label: "Download",
                        aria_label: "Download your data".to_owned(),
                        class: "secondary small",
                        confirm: !confirmed,
                        download: true,
                    )
                </li>
                <li>
                    icon(kind: Icon::Chart)
                    <div class="text">
                        <h2 id=(Part::Statistics.id())>
                            "Usage statistics"
                        </h2>
                        info(text: "Counts such as which kinds of passkeys people sign in with, to see what works and what fails. They never say who you are. A browser that sends Global Privacy Control is always left out.")
                        <small>"Count your activity, anonymously, in how SourceOrigin is used."</small>
                    </div>
                    change_form(
                        action: page,
                        change: DataChange::Statistics { included: Checkbox(!statistics) },
                        label: "Include my activity in usage statistics",
                        on: Some(statistics),
                    )
                </li>
                if state.deleting {
                    <li class="open">
                        <h2 id=(Part::Delete.id()) tabindex="-1" autofocus="">"Delete your account?"</h2>
                        <p class="help">(leaving.as_str())</p>
                        change_form(
                            action: page,
                            change: DataChange::Delete { handle: String::new() },
                            label: "Delete my account",
                            class: "danger",
                            confirm: !confirmed,
                            cancel: page.to_owned(),
                            <label>
                                (format!("Type your handle, {handle}, to confirm"))
                                <input
                                    name="handle"
                                    autocomplete="off"
                                    autocapitalize="none"
                                    spellcheck="false"
                                    required=""
                                >
                            </label>
                        )
                    </li>
                } else {
                    <li>
                        icon(kind: Icon::Trash)
                        <div class="text">
                            <h2 id=(Part::Delete.id())>
                                "Delete your account"
                            </h2>
                            info(text: "Every device is signed out, and the apps you registered are deleted with it. Apps you signed in to keep their own records of you.")
                            <small>(leaving.as_str())</small>
                        </div>
                        open(
                            page: page,
                            opens: DataState { deleting: true },
                            label: "Delete account",
                            danger: true,
                        )
                    </li>
                }
            </ul>
        </section>
    })
}

/// How the history says the account's part in usage statistics changed to
/// `included`, e.g. "Usage statistics turned off".
pub(crate) const fn statistics_change(included: bool) -> &'static str {
    if included {
        "Usage statistics turned on"
    } else {
        "Usage statistics turned off"
    }
}

/// The account just scheduled for deletion, which is purged at `purge_after`
/// unless its owner signs in at `sign_in` with their passkey before then.
#[component]
pub async fn account_deleted<'a>(
    /// When the account is purged.
    purge_after: DateTime<Utc>,
    /// Where the owner signs in to stop it.
    sign_in: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <h1>"Your account is scheduled for deletion"</h1>
        <p class="lead">
            "Every device was signed out. Your account will be deleted for good on "
            time(at: purge_after, precision: Precision::Day)
            ". Changed your mind? Sign in with your passkey before then to restore it."
        </p>
        <a class="button secondary" href=(sign_in)>"Restore my account"</a>
    })
}
