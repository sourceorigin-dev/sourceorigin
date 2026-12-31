//! What the pages' forms and links send, what a page says once a change is made or
//! refused, and the parts every form is built of.
//!
//! A change posts one form to its page, naming it in the hidden `action` field. A form that
//! needs a recent passkey confirmation is marked `data-passkey-confirm`, one a passkey ceremony
//! makes is a [`passkey_form`], one a link's fragment fills in is a [`fragment_form`], and every
//! other is marked `data-submit-once`. Each page's changes and query are types, such as
//! [`SignInChange`] and [`SignInState`], which forms and links serialize and the receiving
//! page deserializes, so a field's name is written once.

use crate::{
    AppChange, AppSettingsState, ConnectedAppChange, ConnectedAppsState, DataChange, DeviceChange,
    EmailChange, EmailsState, FieldError, HistoryChange, HistoryState, InboxChange, LoginChange,
    LoginQuery, NewAppChange, NotificationState, ProfileChange, RecoverChange, ResourceChange,
    ResourcesChange, SecretsChange, SignInChange, SignInState, TokenChange, UndoChange,
    admin::OWNER_REASON,
    icons::{Glyph, Icon, icon},
    layout::alert_notice,
};
use chrono::{DateTime, SecondsFormat, Utc};
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::IgnoredAny};
use sourceorigin_common::{
    MAX_NAME_CHARS, Provider, RecoveryId,
    admin::MAX_REASON_CHARS,
    handle::{MAX_LENGTH, MIN_LENGTH},
};
use std::str::FromStr;

/// Why a query could not be written as a link: one of its fields is not a name and
/// a value.
pub use serde_urlencoded::ser::Error as QueryError;
use topcoat::{
    Result,
    view::{Child, View, ViewExt as _, class, component, view},
};

sourceorigin_common::str_enum! {
    /// What the last change did, which the page it goes to says once.
    pub enum Notice {
        /// The handle changed.
        HandleChanged = "handle_changed",
        /// The display name changed.
        DisplayNameChanged = "display_name_changed",
        /// The profile picture changed.
        PictureChanged = "picture_changed",
        /// The profile picture was removed.
        PictureRemoved = "picture_removed",
        /// A passkey was added.
        PasskeyAdded = "passkey_added",
        /// A passkey was renamed.
        PasskeyRenamed = "passkey_renamed",
        /// A passkey was removed.
        PasskeyRemoved = "passkey_removed",
        /// A social sign-in was unlinked.
        IdentityUnlinked = "identity_unlinked",
        /// An address was added and its link sent.
        EmailAdded = "email_added",
        /// Another address became the primary one.
        EmailPrimary = "email_primary",
        /// An address was removed.
        EmailRemoved = "email_removed",
        /// One device was signed out.
        DeviceSignedOut = "device_signed_out",
        /// Every other device was signed out.
        OthersSignedOut = "others_signed_out",
        /// An app's access was removed.
        AppRemoved = "app_removed",
        /// A public app was registered.
        ClientRegistered = "client_registered",
        /// An initial access token stopped working.
        RegistrationTokenRevoked = "registration_token_revoked",
        /// An app's settings were saved.
        ClientSaved = "client_saved",
        /// An app was enabled.
        ClientEnabled = "client_enabled",
        /// An app was disabled.
        ClientDisabled = "client_disabled",
        /// An app's registration access token stopped working.
        ClientRegistrationAccessRevoked = "client_registration_access_revoked",
        /// An app was deleted.
        ClientDeleted = "client_deleted",
        /// An API was registered as a resource.
        ResourceRegistered = "resource_registered",
        /// A resource's name, scopes or access changed.
        ResourceChanged = "resource_changed",
        /// A resource was deleted.
        ResourceDeleted = "resource_deleted",
        /// A recovery link added a passkey, which signed the browser in.
        Recovered = "recovered",
        /// A recovery was undone: its link cancelled, and what the link did, if it
        /// was used, taken back.
        RecoveryUndone = "recovery_undone",
    }
}

impl Notice {
    /// What the page says.
    pub(crate) const fn message(self) -> &'static str {
        match self {
            Self::HandleChanged => "Your handle changed.",
            Self::DisplayNameChanged => "Your display name changed.",
            Self::PictureChanged => {
                "Your profile picture changed. Apps show it once they refresh your profile."
            }
            Self::PictureRemoved => "Your profile picture was removed.",
            Self::PasskeyAdded => "The passkey was added.",
            Self::PasskeyRenamed => "The passkey was renamed.",
            Self::PasskeyRemoved => "The passkey was removed.",
            Self::IdentityUnlinked => "The social sign-in was unlinked.",
            Self::EmailAdded => "We sent a confirmation link. Open it to confirm the address.",
            Self::EmailPrimary => "Your primary address changed. We told your previous one.",
            Self::EmailRemoved => "The address was removed.",
            Self::DeviceSignedOut => "The device was signed out.",
            Self::OthersSignedOut => "Your other devices were signed out.",
            Self::AppRemoved => "The app no longer has access to your account.",
            Self::RegistrationTokenRevoked => "The registration token was revoked.",
            Self::ClientRegistered => "The app was registered.",
            Self::ClientSaved | Self::ResourceChanged => "Your changes were saved.",
            Self::ClientEnabled => "The app was enabled.",
            Self::ClientDisabled => "The app was disabled.",
            Self::ClientRegistrationAccessRevoked => {
                "The app's registration access token was revoked."
            }
            Self::ClientDeleted => "The app was deleted.",
            Self::ResourceRegistered => "The API was registered.",
            Self::ResourceDeleted => "The API was deleted.",
            Self::Recovered => "Your account is recovered. Your new passkey signs you in.",
            Self::RecoveryUndone => {
                "The recovery is undone. Its link no longer works, and if it was used, its passkey is removed, every device is signed out, and apps ask for access again."
            }
        }
    }
}

/// What a page says when its form came from an older page and does not decode.
pub const OUT_OF_DATE: &str = "This page was out of date. Try again.";

/// Why a change that confirms the session with a passkey first stays disabled,
/// until the passkey script finds the browser can run the ceremony.
const CONFIRM_UNAVAILABLE: &str = "This change needs your passkey: open this page in a browser that supports passkeys, with scripts allowed.";

/// What a page says of a form larger than it reads.
pub const TOO_LARGE: &str = "What you entered is too long to send. Shorten it and try again.";

/// Why the change just posted failed.
#[derive(Clone, Copy, Debug)]
pub enum Alert<'a> {
    /// Said above the page.
    Page(&'a str),
    /// Said beside the input of the setting refused, which the page's form shows
    /// again.
    Field(FieldError<'a>),
}

/// What a page says: the last change's `notice`, and the `alert` of a change that
/// failed.
#[derive(Clone, Copy, Debug, Default)]
pub struct Messages<'a> {
    /// What the last change did.
    pub notice: Option<Notice>,
    /// Why the change just posted failed.
    pub alert: Option<Alert<'a>>,
}

impl<'a> Messages<'a> {
    /// The page's alert, taken out when a dialog is `shown` again, so the
    /// dialog says the refusal instead of the page behind its scrim; with no
    /// dialog open, the page keeps it.
    #[must_use]
    pub fn into_dialog(self, shown: bool) -> (Option<&'a str>, Self) {
        match self.alert {
            Some(Alert::Page(alert)) if shown => (
                Some(alert),
                Self {
                    alert: None,
                    ..self
                },
            ),
            _ => (None, self),
        }
    }

    /// Only an `alert`.
    #[must_use]
    pub const fn alert(alert: Alert<'a>) -> Self {
        Self {
            notice: None,
            alert: Some(alert),
        }
    }

    /// The setting the change just posted was refused for, which its form shows
    /// beside its input.
    #[must_use]
    pub const fn field_error(&self) -> Option<FieldError<'a>> {
        match self.alert {
            Some(Alert::Field(error)) => Some(error),
            Some(Alert::Page(_)) | None => None,
        }
    }
}

/// A page's query, such as which of its rows are open, or where a sign-in goes on
/// to. Its links and `GET` forms serialize it, and the page deserializes it back, so
/// both name the same parameters.
pub trait Query: Serialize {
    /// The link to `page` with this query.
    ///
    /// # Errors
    ///
    /// Fails if the query does not serialize as name-value pairs.
    fn on(&self, page: &str) -> std::result::Result<String, QueryError> {
        let query = serde_urlencoded::to_string(self)?;
        Ok(if query.is_empty() {
            page.to_owned()
        } else {
            format!("{page}?{query}")
        })
    }

    /// The URL of `page` on the origin of `base`, with this query: a link to
    /// another origin's page.
    ///
    /// # Errors
    ///
    /// Fails if the query does not serialize as name-value pairs.
    fn url(&self, base: &url::Url, page: &str) -> std::result::Result<url::Url, QueryError> {
        let query = serde_urlencoded::to_string(self)?;
        let mut url = base.clone();
        url.set_path(page);
        url.set_query((!query.is_empty()).then_some(query.as_str()));
        Ok(url)
    }
}

impl Query for () {}

/// Defines [`Fields`], with a conversion from each type a form or link sends.
macro_rules! fields {
    ($($(#[$doc:meta])* $variant:ident($type:ty)),* $(,)?) => {
        /// What a form sends: a page's change, the query opening a page or one of
        /// its rows, or nothing but its inputs.
        #[derive(Clone, Debug, Serialize)]
        #[serde(untagged)]
        pub(crate) enum Fields {
            $($(#[$doc])* $variant($type),)*
        }

        $(impl From<$type> for Fields {
            /// The fields sending it.
            fn from(fields: $type) -> Self {
                Self::$variant(fields)
            }
        })*
    };
}

fields! {
    /// A change made on a sign-in page.
    Login(LoginChange),
    /// A change of the sign-in methods.
    SignIn(SignInChange),
    /// A change of the profile.
    Profile(ProfileChange),
    /// A change of the addresses.
    Email(EmailChange),
    /// A change of the devices.
    Device(DeviceChange),
    /// A change of the account's data.
    Data(DataChange),
    /// A change of the history.
    History(HistoryChange),
    /// A change of the connected apps.
    Connected(ConnectedAppChange),
    /// A registration of an app.
    NewApp(NewAppChange),
    /// A change to registration tokens.
    RegistrationToken(TokenChange),
    /// A change of an app's settings.
    App(AppChange),
    /// A change of an app's secrets.
    Secrets(SecretsChange),
    /// A registration of a resource.
    Resources(ResourcesChange),
    /// A change of a resource.
    Resource(ResourceChange),
    /// A row of the sign-in methods.
    SignInRow(SignInState),
    /// A row of the addresses.
    EmailRow(EmailsState),
    /// A page or row of the history.
    HistoryRow(HistoryState),
    /// A row of the connected apps.
    ConnectedRow(ConnectedAppsState),
    /// A change of the inbox.
    Inbox(InboxChange),
    /// A notification's page, as its query opens it.
    NotificationRow(NotificationState),
    /// A row of an app's settings.
    AppRow(AppSettingsState),
    /// A sign-in page, as its query opens it.
    LoginPage(LoginQuery),
    /// A change made on a recovery link's page.
    Recover(RecoverChange),
    /// A change made on a recovery's undo page.
    Undo(UndoChange),
    /// Nothing: the form sends only its inputs.
    Inputs(()),
}

impl Fields {
    /// The name-value pairs the form sends, as its hidden inputs hold them.
    fn pairs(&self) -> Result<Vec<(String, String)>> {
        let encoded = serde_urlencoded::to_string(self)?;
        Ok(serde_urlencoded::from_str(&encoded)?)
    }

    /// [`known_one`](sourceorigin_common::protocol::known_one), reading a field that does not parse as `T`'s default.
    pub(crate) fn lenient_or_default<'de, D: Deserializer<'de>, T: FromStr + Default>(
        deserializer: D,
    ) -> std::result::Result<T, D::Error> {
        Ok(sourceorigin_common::protocol::known_one(deserializer)?.unwrap_or_default())
    }
}

/// A checkbox, or a flag a query sets by its name alone: checked when the form
/// sends its name, whatever the value, since browsers send nothing for an unchecked
/// one. It decodes from text, as a change's fields must, where a `bool` would not.
/// It is checked as `on`, as browsers send it; leave it out of a form or link with
/// `#[serde(default, skip_serializing_if = "Checkbox::is_off")]`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Checkbox(pub bool);

impl Checkbox {
    /// Whether it is unchecked, so its form sends nothing.
    #[must_use]
    pub const fn is_off(&self) -> bool {
        !self.0
    }
}

impl Serialize for Checkbox {
    /// Writes `on` when checked, as browsers send it.
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        self.0.then_some("on").serialize(serializer)
    }
}

impl<'de> Deserialize<'de> for Checkbox {
    /// Checked, whatever the value: an unchecked box is not sent at all.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        IgnoredAny::deserialize(deserializer).map(|_| Self(true))
    }
}

/// Values typed one per line, as a textarea sends them. Blank lines and the
/// spaces around each value, a browser's `\r` included, are dropped.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Lines(Vec<String>);

impl Lines {
    /// Whether no value was typed.
    pub(crate) const fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    /// The values, one per line, as the textarea shows them.
    pub(crate) fn text(&self) -> String {
        self.0.join("\n")
    }
}

impl From<&str> for Lines {
    /// The values typed in `text`, one per line.
    fn from(text: &str) -> Self {
        text.lines()
            .map(str::trim)
            .filter(|line| !line.is_empty())
            .map(str::to_owned)
            .collect()
    }
}

impl FromIterator<String> for Lines {
    /// The values, as they are.
    fn from_iter<I: IntoIterator<Item = String>>(values: I) -> Self {
        Self(values.into_iter().collect())
    }
}

impl From<Lines> for Vec<String> {
    /// The values.
    fn from(lines: Lines) -> Self {
        lines.0
    }
}

impl Serialize for Lines {
    /// Writes the values one per line.
    fn serialize<S: Serializer>(&self, serializer: S) -> std::result::Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.text())
    }
}

impl<'de> Deserialize<'de> for Lines {
    /// Reads the values typed one per line.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Self, D::Error> {
        String::deserialize(deserializer).map(|text| Self::from(text.as_str()))
    }
}

/// How precisely [`time`] writes a moment.
#[derive(Clone, Copy, Debug)]
pub(crate) enum Precision {
    /// Its day.
    Day,
    /// Its day and minute.
    Minute,
    /// Its day and minute without its year: for what happened within weeks, or
    /// in a feed whose rows open a page saying the whole.
    Recent,
    /// Its minute alone, under a heading naming its day.
    Clock,
}

impl Precision {
    /// The `strftime` format writing a moment this precisely.
    const fn format(self) -> &'static str {
        match self {
            Self::Day => "%-d %b %Y",
            Self::Minute => "%-d %b %Y %H:%M",
            Self::Recent => "%-d %b %H:%M",
            Self::Clock => "%H:%M",
        }
    }

    /// The moment `at`, in UTC, this precisely, as text where a [`time`] cannot
    /// go, such as a title.
    pub(crate) fn write(self, at: DateTime<Utc>) -> String {
        format!("{} UTC", at.format(self.format()))
    }
}

/// A moment, in UTC, at `precision`. Its `datetime` is to the second, as HTML
/// allows no more than three fractional digits.
#[component]
pub(crate) async fn time(
    /// The moment.
    at: DateTime<Utc>,
    /// How exactly it is shown.
    precision: Precision,
) -> Result<impl View> {
    Ok(view! {
        <time datetime=(at.to_rfc3339_opts(SecondsFormat::Secs, true))>(precision.write(at))</time>
    })
}

/// The hidden inputs sending `fields`.
#[component]
pub(crate) async fn hidden(
    /// The fields to send.
    #[into]
    fields: Fields,
) -> Result<impl View> {
    let pairs = fields.pairs()?;
    Ok(view! {
        for (name, value) in &pairs {
            <input type="hidden" name=(name.as_str()) value=(value.as_str())>
        }
    })
}

/// What a [`change_form`]'s button says: text, a sign-in provider's logo and
/// name, or an icon alone, named by a tip. A [`switch`] shows only the text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum ButtonLabel {
    /// Text.
    Text(String),
    /// The provider's logo and name.
    Provider(Provider),
    /// The icon alone, where what it acts on is plain: its name is the button's
    /// tip, and what assistive technology calls it.
    Icon(Icon, String),
}

impl ButtonLabel {
    /// The label as text: what the button says beside any logo, what an icon's
    /// tip says, and what a switch is named.
    fn text(&self) -> &str {
        match self {
            Self::Text(text) | Self::Icon(_, text) => text,
            Self::Provider(provider) => provider.name(),
        }
    }

    /// The glyph the button draws, if any: alone for an icon, before its name
    /// for a provider.
    fn glyph(&self) -> Option<Glyph> {
        match self {
            Self::Text(_) => None,
            Self::Provider(provider) => Some((*provider).into()),
            Self::Icon(glyph, _) => Some((*glyph).into()),
        }
    }

    /// The button's tip, and its name for assistive technology: an icon's name.
    fn tip(&self) -> Option<&str> {
        match self {
            Self::Icon(_, name) => Some(name),
            Self::Text(_) | Self::Provider(_) => None,
        }
    }
}

impl From<(Icon, &str)> for ButtonLabel {
    fn from((glyph, name): (Icon, &str)) -> Self {
        Self::Icon(glyph, name.to_owned())
    }
}

impl From<&str> for ButtonLabel {
    fn from(text: &str) -> Self {
        Self::Text(text.to_owned())
    }
}

impl From<String> for ButtonLabel {
    fn from(text: String) -> Self {
        Self::Text(text)
    }
}

impl From<Provider> for ButtonLabel {
    fn from(provider: Provider) -> Self {
        Self::Provider(provider)
    }
}

/// A change posted to the page at `action`: `change` as hidden inputs, the inputs
/// the user fills in as `child`, the reason an administrator gives when `reason`
/// asks for one, holding what they typed last, and a button labelled `label`, of `class`, beside a link back to
/// `cancel` when there is one. With `confirm`, the passkey script first confirms
/// the session with a passkey; a ceremony that fails says why in the form, and the
/// button stays disabled, saying why, until the script finds the browser can run
/// it. With `on`, the button is instead a [`switch`] named `label`, showing
/// whether the setting `change` toggles is on. A `download` answers with a file,
/// so its page stays: it may post again at once, which only downloads again, and
/// the script lets its passkey button work again as soon as it posted.
#[component]
pub(crate) async fn change_form(
    /// Where the form posts.
    action: &str,
    /// The change the form makes, sent as hidden inputs.
    #[into]
    change: Fields,
    /// What the button says.
    #[into]
    label: ButtonLabel,
    /// The button's CSS class.
    #[default]
    class: &str,
    /// Whether the setting the change toggles is on; this makes the button a switch.
    #[default]
    on: Option<bool>,
    #[into]
    #[default]
    /// What the button is named for assistive technology, if not its label.
    aria_label: Option<String>,
    /// Whether a passkey confirms the change first.
    #[default]
    confirm: bool,
    /// Whether the response is a file, so the page stays.
    #[default]
    download: bool,
    #[into]
    #[default]
    /// What the reason field holds, if the form asks for one.
    reason: Option<&str>,
    #[into]
    #[default]
    /// Where cancelling goes, if it can.
    cancel: Option<String>,
    /// The inputs the user fills in.
    #[default]
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <form
            method="post"
            action=(action)
            data-passkey-confirm=(confirm)
            data-submit-once=(!confirm && !download)
            data-download=(download)
        >
            hidden(fields: change)
            (child)
            if let Some(reason) = reason {
                <label>
                    (OWNER_REASON)
                    <input name="reason" required="" maxlength=(MAX_REASON_CHARS.to_string()) value=(reason)>
                </label>
            }
            if confirm {
                alert_notice(passkey: true)
                <p class="help" data-unavailable="">(CONFIRM_UNAVAILABLE)</p>
            }
            <div class="row actions">
                if let Some(on) = on {
                    switch(on: on, label: label.text(), disabled: confirm)
                } else {
                    <button
                        class=(class)
                        aria-label=(aria_label.as_deref().or(label.tip()))
                        data-tip=(label.tip())
                        disabled=(confirm)
                    >
                        if let Some(glyph) = label.glyph() {
                            icon(kind: glyph)
                        }
                        if label.tip().is_none() {
                            (label.text())
                        }
                    </button>
                }
                if let Some(cancel) = &cancel {
                    <a class="button secondary" href=(cancel.as_str())>"Cancel"</a>
                }
            </div>
        </form>
    }
    .boxed())
}

/// A switch named `label`, showing whether its setting is `on`: a button the
/// stylesheet draws as a sliding toggle, which posts its form, or, `disabled`, only
/// shows the setting: to whom cannot change it, or until the passkey script
/// enables it.
#[component]
pub(crate) async fn switch<'a>(
    /// Whether the setting is on.
    on: bool,
    /// What the switch is called.
    label: &'a str,
    /// Whether the switch only shows the setting.
    #[default]
    disabled: bool,
) -> Result<impl View> {
    Ok(view! {
        <button role="switch" aria-checked=(if on { "true" } else { "false" }) disabled=(disabled)>
            <span class="visually-hidden">(label)</span>
        </button>
    })
}

/// A passkey ceremony the passkey script runs before posting a [`passkey_form`],
/// named by the form's marker.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Ceremony<'a> {
    /// Signing in, with the form's `handle`, if any, or the browser's account
    /// picker: `data-passkey-sign-in`.
    SignIn,
    /// Creating an account with its first passkey, from the form's `handle`,
    /// `friendly_name`, `passkey_kind`, `invitation` and `pending_signup`:
    /// `data-passkey-register`.
    Register,
    /// Adding a passkey to the signed-in account, from the form's `friendly_name`
    /// and `passkey_kind`, confirming first if it must: `data-passkey-enroll`.
    Enroll,
    /// Adding a passkey with a recovery link, which signs the browser in, from the
    /// form's `friendly_name` and `passkey_kind`: `data-passkey-recover`, whose
    /// value is the link's `token`. The token rides in the marker rather than in an
    /// input, so the form's post never sends it again.
    Recover {
        /// The recovery link's token.
        token: &'a str,
    },
    /// Undoing the `recovery` with a passkey the account had before it:
    /// `data-passkey-undo`, whose value is the recovery's ID.
    Undo {
        /// The recovery.
        recovery: RecoveryId,
    },
}

impl Ceremony<'_> {
    /// Why the form's button stays disabled, until the passkey script finds the
    /// browser can run the ceremony.
    const fn unavailable(self) -> &'static str {
        match self {
            Self::SignIn | Self::Register => {
                "Passkeys need a supported browser and a secure connection, with scripts allowed. Open this page in Safari, Chrome, or another browser with passkey support."
            }
            Self::Enroll => {
                "Adding a passkey needs a browser that supports them, with scripts allowed."
            }
            Self::Recover { .. } => {
                "Recovering needs a browser that supports passkeys, with scripts allowed."
            }
            Self::Undo { .. } => {
                "Undoing needs a browser that supports passkeys, with scripts allowed."
            }
        }
    }
}

/// A change posted to the page at `action` once the passkey script ran the passkey
/// `ceremony`: `change` as hidden inputs, the inputs the ceremony reads as `child`,
/// and a button labelled `label`, of `class`. The button stays disabled, and says
/// so, until the passkey script finds the browser can run the ceremony; a ceremony
/// that fails says why in the form.
#[component]
pub(crate) async fn passkey_form<'a>(
    /// Where the form posts.
    action: &'a str,
    /// The passkey ceremony the script runs first.
    ceremony: Ceremony<'a>,
    /// The change the form makes, sent as hidden inputs.
    #[into]
    change: Fields,
    /// What the button says.
    label: &'a str,
    /// The button's CSS class.
    #[default]
    class: &'a str,
    /// The inputs the ceremony reads.
    #[default]
    child: Child<'_>,
) -> Result<impl View> {
    let (recover, undo) = match ceremony {
        Ceremony::Recover { token } => (Some(token), None),
        Ceremony::Undo { recovery } => (None, Some(recovery.to_string())),
        Ceremony::SignIn | Ceremony::Register | Ceremony::Enroll => (None, None),
    };
    Ok(view! {
        <form
            class="stack"
            method="post"
            action=(action)
            data-passkey-sign-in=(ceremony == Ceremony::SignIn)
            data-passkey-register=(ceremony == Ceremony::Register)
            data-passkey-enroll=(ceremony == Ceremony::Enroll)
            data-passkey-recover=(recover)
            data-passkey-undo=(undo.as_deref())
        >
            hidden(fields: change)
            (child)
            alert_notice(passkey: true)
            <p class="help" data-unavailable="">(ceremony.unavailable())</p>
            <button class=(class) disabled="">(label)</button>
        </form>
    })
}

/// The inputs of a [`passkey_form`] creating a passkey: its name, labelled
/// `label` and starting as `value`, if any, and, on `android`, whose browsers may
/// save it with Google Password Manager, where it is saved.
#[component]
pub(crate) async fn new_passkey<'a>(
    /// What the name input is labelled.
    label: &'a str,
    #[into]
    #[default]
    /// What the name input starts as, if anything.
    value: Option<&'a str>,
    /// Whether the browser is on Android.
    android: bool,
) -> Result<impl View> {
    Ok(view! {
        <label>
            (label)
            <input name="friendly_name" value=(value) maxlength=(MAX_NAME_CHARS.to_string()) required="" autocomplete="off">
        </label>
        if android {
            <label>
                "Save this passkey with"
                <select name="passkey_kind">
                    <option value="standard">"Passkey or security key"</option>
                    <option value="google_password_manager">"Google Password Manager on this device"</option>
                </select>
            </label>
            <p class="help">"Choose Google Password Manager only if it is available on this Android device."</p>
        }
    })
}

/// A change posted to the page at `action` with values a link carries in its
/// fragment, which never reaches a server: `change` as hidden inputs, then an input
/// for each of `fragments`, named as the fragment names it, which the passkey
/// script fills in from the fragment as it posts the form, dropping the fragment
/// from the address. The form holds `child`, and a button labelled `label`, which
/// stays disabled without scripts, as the note `unavailable` says. It shows, with
/// its button enabled, while the link has every value; otherwise `missing` shows
/// instead, as after a post that failed, whose `alert` says why: the fragment is
/// gone by then. With `alert_replaces_missing`, the alert says why alone.
#[component]
pub(crate) async fn fragment_form<'a>(
    /// Where the form posts.
    action: &'a str,
    /// The change the form makes, sent as hidden inputs.
    #[into]
    change: Fields,
    /// The fragment values the link must carry.
    fragments: &'a [&'a str],
    /// What the button says.
    label: &'a str,
    /// Why the button stays disabled without scripts.
    unavailable: &'a str,
    /// Why the last attempt failed, if it did.
    #[default]
    alert: Option<&'a str>,
    /// Whether the alert is shown without the missing-values notice.
    #[default]
    alert_replaces_missing: bool,
    /// What shows when the link lacks a value.
    #[into]
    missing: Child<'_>,
    /// What the form holds.
    #[default]
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        alert_notice(message: alert)
        <form class="card stack" method="post" action=(action) data-submit-once="" data-fragment-form="">
            hidden(fields: change)
            for name in fragments {
                <input type="hidden" name=(*name) data-fragment=(*name)>
            }
            (child)
            <p class="help" data-unavailable="">(unavailable)</p>
            <button disabled="">(label)</button>
        </form>
        if !(alert_replaces_missing && alert.is_some()) {
            <div class="card stack" data-fragment-missing="" hidden="">(missing)</div>
        }
    })
}

/// An account's handle, as the passkey script and the handle's settings send it:
/// a `new` one, which creating an account or changing the handle checks against the
/// handle rules, or one to sign in with. It shows `value`, if any, and takes the
/// focus with `focus`.
#[component]
pub(crate) async fn handle_input<'a>(
    /// Whether the handle is a new one, checked against the handle rules.
    new: bool,
    /// What the input holds, if anything.
    #[default]
    value: Option<&'a str>,
    /// Whether the input starts focused.
    #[default]
    focus: bool,
) -> Result<impl View> {
    Ok(view! {
        <label>
            "Handle"
            <input
                name="handle"
                value=(value)
                autocomplete=(if new { "username" } else { "username webauthn" })
                autocapitalize="none"
                spellcheck="false"
                pattern=(new.then_some("[a-z0-9]+(-[a-z0-9]+)*"))
                minlength=(MIN_LENGTH.to_string())
                maxlength=(MAX_LENGTH.to_string())
                required=""
                autofocus=(focus)
                aria-describedby=(new.then_some("handle-rules"))
            >
        </label>
        if new {
            <small id="handle-rules">
                (format!("{MIN_LENGTH}–{MAX_LENGTH} lowercase letters, numbers, or single hyphens between them."))
            </small>
        }
    })
}

/// A button opening `page` with the query `opens`, by a `GET` form: a quiet
/// text button, a `secondary` one, or a `danger` one for a removal. With a
/// `glyph`, it is that icon alone, at the end of its row, and `label` is its tip.
/// A change `refused` draws its button as a
/// [`refused_button`](crate::layout::refused_button) does, saying why.
#[component]
pub(crate) async fn open<'a>(
    /// The page opened.
    page: &'a str,
    /// The query sent to it.
    #[into]
    opens: Fields,
    /// What the button says, or what its icon is called.
    label: &'a str,
    #[into]
    #[default]
    /// The icon drawn in place of the label, if any.
    glyph: Option<Icon>,
    #[into]
    #[default]
    /// What the button is named for assistive technology, if not its label.
    aria_label: Option<String>,
    #[into]
    #[default]
    /// Why the change is refused, if it is.
    refused: Option<&'a str>,
    /// Whether the button is a secondary one.
    #[default]
    secondary: bool,
    /// Whether the button is a danger one.
    #[default]
    danger: bool,
) -> Result<impl View> {
    let class = match (glyph, danger, secondary) {
        (Some(_), true, _) => "icon-button danger tip-end",
        (Some(_), false, _) => "icon-button tip-end",
        (None, true, _) => "danger small",
        (None, false, true) => "secondary small",
        (None, false, false) => "text-button",
    };
    let named = aria_label.or_else(|| glyph.map(|_| label.to_owned()));
    Ok(view! {
        <form method="get" action=(page)>
            hidden(fields: opens)
            <button type=(refused.map(|_| "button")) class=(class) aria-label=(named.as_deref()) aria-disabled=(refused.map(|_| "true")) aria-description=(refused) data-tip=(refused.or(glyph.map(|_| label)))>
                match glyph {
                    Some(glyph) => icon(kind: glyph),
                    None => (label),
                }
            </button>
        </form>
    })
}

/// A link drawn as `kind` alone, to `href`, where where it goes is plain: `name`
/// is its tip, and what assistive technology calls it. Its `class` places the
/// tip, as `tip-start` or `tip-end`, at a card's edge.
#[component]
pub(crate) async fn icon_link<'a>(
    /// Where the link goes.
    href: &'a str,
    /// The icon it draws.
    kind: Icon,
    /// What it is called.
    name: &'a str,
    /// Where its tip sits, if not centred above it.
    #[default]
    class: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <a class=(class!("button", "icon-button", class)) href=(href) aria-label=(name) data-tip=(name)>
            icon(kind: kind)
        </a>
    })
}

/// What a page says, and where.
#[cfg(test)]
mod tests {
    use super::{Alert, Messages};

    /// A dialog shown again says the page's alert instead of the page behind its
    /// scrim; with no dialog shown, the page keeps it.
    #[test]
    fn a_dialog_shown_again_takes_the_page_alert() {
        let refused = Messages::alert(Alert::Page("Refused"));
        let (said, page) = refused.into_dialog(true);
        assert_eq!(said, Some("Refused"));
        assert!(page.alert.is_none());
        let (said, page) = refused.into_dialog(false);
        assert_eq!(said, None);
        assert!(matches!(page.alert, Some(Alert::Page("Refused"))));
    }
}
