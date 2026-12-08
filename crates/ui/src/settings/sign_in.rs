//! Passkeys and social sign-in.

use super::{Audience, Part};
use crate::{
    Recovery, RecoveryPasskey, RecoveryStage,
    form::{Ceremony, Precision, Query, change_form, new_passkey, open, passkey_form, time},
    icons::{Icon, icon},
    layout::{dialog, dialog_button, info, page_head},
};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{
    MAX_NAME_CHARS, PasskeyId, Provider,
    protocol::api::{Identity, Passkey},
};
use topcoat::{
    Result,
    view::{View, component, view},
};

/// A change the sign-in methods page posts, named by its `action` field. A field
/// the user types is left empty here, and the form renders its input instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum SignInChange {
    /// Renames a passkey.
    Rename {
        /// The passkey.
        id: PasskeyId,
        /// Its new name, which the user types.
        #[serde(skip_serializing_if = "String::is_empty")]
        friendly_name: String,
    },
    /// Removes a passkey, once confirmed with one.
    Remove {
        /// The passkey.
        id: PasskeyId,
    },
    /// Starts linking a provider, at the provider.
    Link {
        /// The provider.
        provider: Provider,
    },
    /// Unlinks a provider, once confirmed with a passkey.
    Unlink {
        /// The provider.
        provider: Provider,
    },
    /// Shows that the passkey script just added a passkey, through its enrollment
    /// ceremony: this changes nothing.
    Enrolled {},
}

/// Which row of the sign-in methods is open, as the page's query names it.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SignInState {
    /// The passkey being renamed.
    #[serde(rename = "rename")]
    pub renaming: Option<PasskeyId>,
    /// The passkey whose removal awaits confirmation.
    #[serde(rename = "remove")]
    pub removing: Option<PasskeyId>,
    /// The provider whose unlinking awaits confirmation.
    #[serde(rename = "unlink")]
    pub unlinking: Option<Provider>,
    /// The name a rename that failed asked for, to ask for it again.
    #[serde(skip)]
    pub name: Option<String>,
    /// Whether the dialog adding a passkey shows open, as a link to it asks.
    #[serde(rename = "add", default, skip_serializing_if = "std::ops::Not::not")]
    pub adding: bool,
}

impl Query for SignInState {}

impl SignInState {
    /// The page with its dialog adding a passkey open, as a link to it asks.
    pub(crate) fn adds() -> Self {
        Self {
            adding: true,
            ..Self::default()
        }
    }
}

/// The element ID of the dialog adding a passkey.
const ADD_DIALOG: &str = "dialog-add-passkey";

/// A social sign-in provider, as the sign-in methods list it.
#[derive(Clone, Copy, Debug)]
pub struct ProviderRow<'a> {
    /// The provider.
    pub provider: Provider,
    /// The account's identity there, if linked.
    pub identity: Option<&'a Identity>,
    /// Whether SourceOrigin offers it now. A linked provider since disabled is still
    /// listed, so it can be unlinked.
    pub enabled: bool,
}

/// The sign-in methods page: the account's `passkeys`, and the social sign-in
/// `providers`. Its rows open on
/// `page` as `state` says, and its changes post there, for `audience`. On Android,
/// adding a passkey offers Google Password Manager. While the account has a
/// `recovery` that can still be undone, only its passkey can be removed.
#[component]
pub async fn sign_in_methods<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// The account's passkeys.
    passkeys: &'a [Passkey],
    /// The social sign-in providers.
    providers: &'a [ProviderRow<'a>],
    /// Which row is open, and what the last attempt said.
    state: &'a SignInState,
    /// Whom the page is shown to.
    audience: Audience<'a>,
    /// Whether the browser is on Android.
    android: bool,
    /// The recovery in progress, if any.
    recovery: Option<&'a Recovery>,
) -> Result<impl View> {
    Ok(view! {
        if audience.owns() {
            page_head(title: "Sign-in methods")
        }
        passkey_list(
            page: page,
            passkeys: passkeys,
            state: state,
            audience: audience,
            android: android,
            recovery: recovery,
        )
        social(page: page, providers: providers, state: state, audience: audience)
    })
}

/// The passkeys section of [`sign_in_methods`]: each passkey with the icons
/// renaming and removing it, and, for the owner, the plus in its header, which
/// opens the dialog adding one.
#[component]
async fn passkey_list<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// The account's passkeys.
    passkeys: &'a [Passkey],
    /// Which row is open, and what the last attempt said.
    state: &'a SignInState,
    /// Whom the page is shown to.
    audience: Audience<'a>,
    /// Whether the browser is on Android.
    android: bool,
    /// The recovery in progress, if any.
    recovery: Option<&'a Recovery>,
) -> Result<impl View> {
    let count = passkeys.len();
    let added = recovery.and_then(Recovery::passkey);
    Ok(view! {
        <section class="card" aria-labelledby=(Part::Passkeys.id())>
            <header>
                <h2 id=(Part::Passkeys.id())>
                    "Passkeys " <span class="count">(count.to_string())</span>
                </h2>
                if audience.owns() {
                    info(text: "Saved with your device or password manager. Keep a second one so you can always get back in.")
                }
                if audience.owns() {
                    dialog_button(id: ADD_DIALOG, kind: Icon::Plus, name: "Add a passkey", class: "tip-end")
                }
            </header>
            <ul class="list">
                for passkey in passkeys {
                    let recovered = added == Some(passkey.id);
                    passkey_row(
                        page: page,
                        passkey: passkey,
                        recovered: recovered,
                        kept: if count == 1 {
                            Some(if audience.owns() { "Your last passkey can’t be removed" } else { "The account’s last passkey can’t be removed" })
                        } else if recovery.is_some_and(|recovery| recovery.keeps(passkey.id)) {
                            Some("It can’t be removed during the recovery")
                        } else {
                            None
                        },
                        state: state,
                        audience: audience,
                    )
                }
            </ul>
            if passkeys.is_empty() {
                <p class="empty">
                    (if audience.owns() { "Add your first passkey to protect your account." } else { "No passkey." })
                </p>
            }
            match recovery.map(|recovery| recovery.stage) {
                Some(RecoveryStage::Open { .. }) => {
                    <p class="help">"Passkeys can't be removed while the recovery can be cancelled."</p>
                }
                Some(RecoveryStage::Probation { settles_at, .. }) => {
                    <p class="help">
                        (if added.is_some() && count > 1 {
                            format!("Only {} can be removed until the recovery settles on ", RecoveryPasskey::NAME)
                        } else {
                            "Passkeys can't be removed until the recovery settles on ".to_owned()
                        })
                        time(at: settles_at, precision: Precision::Day)
                        "."
                    </p>
                }
                None => {}
            }
        </section>
        if audience.owns() {
            dialog(id: ADD_DIALOG, title: "Add a passkey", shown: state.adding, back: page,
                enroll(page: page, android: android)
            )
        }
    })
}

/// One passkey of [`passkey_list`]: its name and when it was added, with the
/// icons renaming and removing it, or the open rename or removal row, which
/// takes the focus. The passkey a recovery added, which whoever used its link may
/// have named, is `recovered`: it goes by [`RecoveryPasskey`]'s phrase, with a
/// mark, the minute it was added and its ID, and it is never renamed here.
/// Whoever is not the owner is shown every passkey's ID, which the terminal's
/// commands take. A
/// passkey that is `kept` says why in its removal icon's tip, and never opens its
/// removal row, even from a hand-made link. A reader gets neither icon nor row.
#[component]
async fn passkey_row<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// The passkey.
    passkey: &'a Passkey,
    /// Whether a recovery added it.
    recovered: bool,
    /// Why it can't be removed, if it can't.
    kept: Option<&'a str>,
    /// Which row is open, and what the last attempt said.
    state: &'a SignInState,
    /// Whom the page is shown to.
    audience: Audience<'a>,
) -> Result<impl View> {
    let id = passkey.id;
    let (name, removal, precision) = if recovered {
        let removal = format!("Remove {}?", RecoveryPasskey::NAME);
        (RecoveryPasskey::TITLE, removal, Precision::Minute)
    } else {
        let name = passkey.friendly_name.as_str();
        (name, format!("Remove “{name}”?"), Precision::Day)
    };
    Ok(view! {
        if state.renaming == Some(id) && !recovered && audience.changes() {
            <li class="open">
                change_form(
                    action: page,
                    change: SignInChange::Rename { id, friendly_name: String::new() },
                    label: "Save name",
                    reason: audience.asks_reason(),
                    cancel: page.to_owned(),
                    <label>
                        "Passkey name"
                        <input
                            name="friendly_name"
                            value=(state.name.as_deref().unwrap_or(name))
                            maxlength=(MAX_NAME_CHARS.to_string())
                            required=""
                            autofocus=""
                        >
                    </label>
                )
            </li>
        } else if state.removing == Some(id) && kept.is_none() && audience.changes() {
            <li class="open">
                <strong tabindex="-1" autofocus="">(removal)</strong>
                <p class="help">
                    (if audience.owns() { "You won’t be able to use this passkey to sign in again." } else { "The owner won’t be able to use this passkey to sign in again." })
                </p>
                change_form(
                    action: page,
                    change: SignInChange::Remove { id },
                    label: "Confirm removal",
                    class: "danger",
                    confirm: audience.confirms(),
                    reason: audience.asks_reason(),
                    cancel: page.to_owned(),
                )
            </li>
        } else {
            <li>
                <div class="text">
                    <strong>(name)</strong>
                    if recovered {
                        " " <span class="badge warning">"Added by the recovery"</span>
                    }
                    <small>
                        "added "
                        time(at: passkey.created_at, precision: precision)
                        if recovered || !audience.owns() {
                            (format!(" · ID {id}"))
                        }
                    </small>
                </div>
                if !recovered && audience.changes() {
                    open(
                        page: page,
                        opens: SignInState { renaming: Some(id), ..SignInState::default() },
                        label: "Rename",
                        glyph: Icon::Pencil,
                        aria_label: format!("Rename {name}"),
                    )
                }
                if audience.changes() {
                    open(
                        page: page,
                        opens: SignInState { removing: Some(id), ..SignInState::default() },
                        label: "Remove",
                        glyph: Icon::Trash,
                        tip: kept,
                        aria_label: format!("Remove {name}"),
                        disabled: kept.is_some(),
                        danger: true,
                    )
                }
            </li>
        }
    })
}

/// Adding a passkey, which the passkey script runs, then posts the form to `page`,
/// which says so. On Android, it offers Google Password Manager.
#[component]
async fn enroll(
    /// Where the page is, which its changes post to.
    page: &str,
    /// Whether the browser is on Android.
    android: bool,
) -> Result<impl View> {
    Ok(view! {
        passkey_form(
            action: page,
            ceremony: Ceremony::Enroll,
            change: SignInChange::Enrolled {},
            label: "Create the passkey",
            class: "",
            new_passkey(label: "New passkey name", android: android)
        )
    })
}

/// The social sign-in section of [`sign_in_methods`].
#[component]
async fn social<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// The providers.
    providers: &'a [ProviderRow<'a>],
    /// Which row is open, and what the last attempt said.
    state: &'a SignInState,
    /// Whom the page is shown to.
    audience: Audience<'a>,
) -> Result<impl View> {
    let linked = providers
        .iter()
        .filter(|row| row.identity.is_some())
        .count();
    Ok(view! {
        <section class="card" aria-labelledby=(Part::Social.id())>
            <header>
                <h2 id=(Part::Social.id())>
                    "Social sign-in"
                    <span class="count">(format!("{linked} / {}", providers.len()))</span>
                </h2>
                if audience.owns() {
                    info(text: "A linked provider signs you in. Only a passkey changes these settings.")
                }
            </header>
            <ul class="list">
                for row in providers {
                    provider_row(
                        page: page,
                        row: *row,
                        unlinking: state.unlinking == Some(row.provider),
                        audience: audience,
                    )
                }
            </ul>
            if providers.is_empty() {
                <p class="empty">
                    (if audience.owns() { "Social sign-in is not available yet." } else { "No linked provider." })
                </p>
            }
        </section>
    })
}

/// One provider of [`social`]: whether it is linked, and linking or unlinking it,
/// unless a reader looks. The open unlinking row takes the focus.
#[component]
async fn provider_row<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// The provider.
    row: ProviderRow<'a>,
    /// Whether its unlinking row is open.
    unlinking: bool,
    /// Whom the page is shown to.
    audience: Audience<'a>,
) -> Result<impl View> {
    let provider = row.provider;
    let name = provider.name();
    Ok(view! {
        if row.identity.is_some() && unlinking && audience.changes() {
            <li class="open">
                <p tabindex="-1" autofocus="">
                    (format!("Remove {name} sign-in? {} passkeys will still work.", if audience.owns() { "Your" } else { "The account’s" }))
                </p>
                change_form(
                    action: page,
                    change: SignInChange::Unlink { provider },
                    label: "Confirm unlink",
                    class: "danger",
                    confirm: audience.confirms(),
                    reason: audience.asks_reason(),
                    cancel: page.to_owned(),
                )
            </li>
        } else {
            <li>
                icon(kind: provider)
                <div class="text">
                    <strong>(name)</strong>
                    <small>
                        (match row.identity {
                            Some(identity) => identity.linked_email.as_deref().unwrap_or(
                                if audience.owns() { "linked to your account" } else { "linked" },
                            ),
                            None => "not linked",
                        })
                        if !row.enabled {
                            (format!(" · {name} sign-in is currently unavailable."))
                        }
                    </small>
                </div>
                if row.identity.is_some() && audience.changes() {
                    open(
                        page: page,
                        opens: SignInState { unlinking: Some(provider), ..SignInState::default() },
                        label: "Unlink",
                        aria_label: format!("Unlink {name}"),
                        danger: true,
                    )
                } else if row.identity.is_none() && row.enabled && audience.owns() {
                    change_form(
                        action: page,
                        change: SignInChange::Link { provider },
                        label: format!("Link {name}"),
                        class: "secondary small",
                    )
                }
            </li>
        }
    })
}
