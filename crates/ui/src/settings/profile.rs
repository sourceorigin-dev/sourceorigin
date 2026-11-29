//! The profile: what apps see of the account, its picture, display name and
//! handle, in one card: the name and the handle are changed in their own rows,
//! and the picture in a dialog.

use super::Audience;
use crate::{
    form::{Precision, Query, change_form, handle_input, hidden, open},
    icons::{Icon, icon},
    layout::{AvatarSize, Spot, Who, alert_notice, avatar, dialog, dialog_button, info, page_head},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{MAX_NAME_CHARS, PICTURE_TYPES};
use topcoat::{
    Result,
    view::{Child, View, class, component, view},
};

/// The file input an upload sends its picture in.
pub const PICTURE_FIELD: &str = "picture";

/// The hidden inputs an upload sends the square to keep in, in the picture's
/// pixels once upright: its left edge, its top edge and its side. The picture
/// script fills them as the owner moves and zooms the picture; without a script
/// they stay empty, and auth keeps the centred square.
pub const CROP_X: &str = "crop_x";
/// See [`CROP_X`].
pub const CROP_Y: &str = "crop_y";
/// See [`CROP_X`].
pub const CROP_SIZE: &str = "crop_size";

/// A change the profile page posts, named by its `action` field. A field the user
/// types is left empty here, and the form renders its input instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ProfileChange {
    /// Makes the image in the [`PICTURE_FIELD`] file the account's picture. Its
    /// form posts `multipart/form-data`, which the page reads itself; only the
    /// owner sets a picture.
    Upload,
    /// Removes the account's picture.
    Remove,
    /// Changes the account's display name. A name grants nothing, so it needs no
    /// passkey confirmation.
    DisplayName {
        /// The new name, which the user types.
        #[serde(skip_serializing_if = "String::is_empty")]
        display_name: String,
    },
    /// Changes the account's handle, once confirmed with a passkey.
    Handle {
        /// The new handle, which the user types.
        #[serde(skip_serializing_if = "String::is_empty")]
        handle: String,
    },
}

/// What opens on the profile page: a dialog, or a row as its form.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileDialog {
    /// Choosing a new picture.
    Picture,
    /// Removing the picture.
    Remove,
    /// Changing the display name, in its row.
    Name,
    /// Changing the handle, in its row.
    Handle,
}

impl ProfileDialog {
    /// Whether the page has this dialog or form, for `audience`: the owner's alone choose a
    /// picture and change the name, the handle once its cooldown is over, and they
    /// or an administrator remove a picture the account `stored`.
    fn available(
        self,
        audience: Audience<'_>,
        stored: bool,
        changeable_at: Option<DateTime<Utc>>,
    ) -> bool {
        match self {
            Self::Picture | Self::Name => audience.owns(),
            Self::Handle => audience.owns() && changeable_at.is_none(),
            Self::Remove => stored && audience.changes(),
        }
    }

    /// Every dialog.
    pub(crate) const ALL: [Self; 4] = [Self::Picture, Self::Remove, Self::Name, Self::Handle];

    /// What the top bar's search finds it by, which opens it, if it does.
    pub(crate) const fn spot(self) -> Option<Spot> {
        Some(match self {
            Self::Picture => Spot::setting("Profile picture", "avatar photo image upload remove"),
            Self::Name => Spot::setting("Change display name", "name full name rename"),
            Self::Handle => Spot::setting("Change handle", "username @ rename user name"),
            Self::Remove => return None,
        })
    }

    /// Its element's ID: a dialog's, which its button opens, or a row's.
    const fn id(self) -> &'static str {
        match self {
            Self::Picture => "dialog-picture",
            Self::Remove => "dialog-remove-picture",
            Self::Name => "profile-name",
            Self::Handle => "profile-handle",
        }
    }
}

/// Which dialog or row of the profile page shows open as it loads, as the
/// page's query names it: one whose change was refused, holding what was typed,
/// or one a pencil or a link opens.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ProfileState {
    /// The dialog shown open.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub open: Option<ProfileDialog>,
    /// The display name a change that failed asked for, to ask for it again.
    #[serde(skip)]
    pub display_name: Option<String>,
    /// The handle a change that failed asked for, to ask for it again.
    #[serde(skip)]
    pub handle: Option<String>,
}

impl Query for ProfileState {}

/// The administrator's pages changing the display name and the handle, which ask
/// for a reason and take no cooldown; the owner changes them in dialogs instead.
#[derive(Clone, Copy, Debug)]
pub struct ProfilePages<'a> {
    /// Changing the display name.
    pub display_name: &'a str,
    /// Changing the handle.
    pub handle: &'a str,
}

/// The profile page: one card showing `who` as apps see them. Their picture, or
/// their initials while none shows, has the icons choosing and removing the one
/// the account `stored`; the display name and the handle each end in a pencil
/// that turns the row into its form. The handle's pencil says when it may
/// change, while `changeable_at` is to come. Changes post to `page`, with the
/// row or dialog `state` names open, for `audience`: the owner changes each
/// here, an administrator removes the picture and changes the rest on the
/// dashboard's `pages`, and a reader changes nothing. The `alert` of the change
/// just refused shows in its row or dialog, or above the card.
#[component]
pub async fn profile_settings<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// Who the account is.
    who: Who<'a>,
    /// Whether a picture is stored.
    stored: bool,
    /// When the handle may next change, if not now.
    changeable_at: Option<DateTime<Utc>>,
    /// Which row or dialog is open, and what the last attempt said.
    state: &'a ProfileState,
    /// Whom the page is shown to.
    audience: Audience<'a>,
    /// Where an administrator changes the display name and the handle; the owner
    /// has none, and changes them in dialogs.
    #[default]
    pages: Option<ProfilePages<'a>>,
    /// Why the last attempt failed, if it did.
    #[default]
    alert: Option<&'a str>,
) -> Result<impl View> {
    let shown = state
        .open
        .filter(|which| which.available(audience, stored, changeable_at));
    let in_row = matches!(shown, Some(ProfileDialog::Name | ProfileDialog::Handle));
    let in_dialog = shown.is_some() && !in_row;
    Ok(view! {
        if audience.owns() {
            page_head(
                title: "Profile",
                mark: view! { info(text: "What apps you sign in to with Origin Auth see of you.") },
            )
        }
        alert_notice(message: alert.filter(|_| shown.is_none()))
        <section class="card profile" aria-label="Profile">
            <div class="picture">
                avatar(who: who, size: AvatarSize::Large)
                <div class="row nowrap">
                    if audience.owns() {
                        dialog_button(
                            id: ProfileDialog::Picture.id(),
                            kind: Icon::Camera,
                            name: if stored { "Change picture" } else { "Add a picture" },
                            class: "tip-start",
                        )
                    }
                    if stored && audience.changes() {
                        <button
                            type="button"
                            class="icon-button danger tip-start"
                            popovertarget=(ProfileDialog::Remove.id())
                            aria-label="Remove picture"
                            data-tip=(if who.picture.is_some() { "Remove picture" } else { "Remove picture: shown nowhere while the account is not active" })
                        >
                            icon(kind: Icon::Trash)
                        </button>
                    }
                </div>
            </div>
            <dl class="fields">
                name_row(
                    page: page,
                    who: who,
                    editing: shown == Some(ProfileDialog::Name),
                    typed: state.display_name.as_deref(),
                    audience: audience,
                    change: pages.map(|pages| pages.display_name),
                    alert: alert.filter(|_| in_row),
                )
                handle_row(
                    page: page,
                    who: who,
                    editing: shown == Some(ProfileDialog::Handle),
                    typed: state.handle.as_deref(),
                    changeable_at: changeable_at,
                    audience: audience,
                    change: pages.map(|pages| pages.handle),
                    alert: alert.filter(|_| in_row),
                )
            </dl>
        </section>
        profile_dialogs(
            page: page,
            stored: stored,
            shown: shown,
            audience: audience,
            alert: alert.filter(|_| in_dialog),
        )
    })
}

/// The pencil at the end of a profile row, named `name`: for the owner, a
/// button opening `page` with the row `which` as its form, disabled while
/// `blocked` says why; for an administrator, a link to the dashboard's page
/// making the `change`, which confirms first.
#[component]
async fn edit_button<'a>(
    /// Where the page is.
    page: &'a str,
    /// The row it opens.
    which: ProfileDialog,
    /// What the pencil is called.
    name: &'a str,
    /// Why the row can't be changed now, if it can't.
    blocked: Option<&'a str>,
    /// The dashboard's page making the change, for an administrator.
    change: Option<&'a str>,
) -> Result<impl View> {
    Ok(view! {
        if let Some(change) = change {
            <a data-confirm-first="" class="button icon-button tip-end" href=(change) aria-label=(name) data-tip=(name)>
                icon(kind: Icon::Pencil)
            </a>
        } else {
            open(
                page: page,
                opens: ProfileState { open: Some(which), ..ProfileState::default() },
                label: name,
                glyph: Icon::Pencil,
                tip: blocked,
                disabled: blocked.is_some(),
            )
        }
    })
}

/// A row of the profile's card, named `name`: `which`'s value and pencil, or,
/// while `editing`, its form, as `child`. The row holds its content as a child,
/// which keeps the page's future small.
#[component]
async fn field<'a>(
    /// Which row it is, whose ID it takes.
    which: ProfileDialog,
    /// What the row is called.
    name: &'a str,
    /// Whether the row is its form.
    editing: bool,
    /// The value and its pencil, or the form.
    child: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <div class=(class!("field", "open" if editing)) id=(which.id())>
            <dt>(name)</dt>
            (child)
        </div>
    })
}

/// The display name's row of [`profile_settings`]: the name with its pencil,
/// or, while `editing`, its form, holding what was `typed` last and the `alert` of the
/// change just refused. A name grants nothing, so it needs no passkey.
#[component]
async fn name_row<'a>(
    /// Where the page is, which the change posts to.
    page: &'a str,
    /// Who the account is.
    who: Who<'a>,
    /// Whether the row is its form.
    editing: bool,
    /// The name the last attempt asked for, if any.
    typed: Option<&'a str>,
    /// Whom the page is shown to.
    audience: Audience<'a>,
    /// The dashboard's page changing it, for an administrator.
    change: Option<&'a str>,
    /// Why the last attempt failed, if it did.
    alert: Option<&'a str>,
) -> Result<impl View> {
    Ok(view! {
        field(which: ProfileDialog::Name, name: "Display name", editing: editing,
            if editing {
                <dd class="edit inline">
                    alert_notice(message: alert)
                    change_form(
                        action: page,
                        change: ProfileChange::DisplayName { display_name: String::new() },
                        label: "Save name",
                        cancel: page.to_owned(),
                        <input
                            name="display_name"
                            aria-label="Display name"
                            value=(typed.unwrap_or(who.name))
                            maxlength=(MAX_NAME_CHARS.to_string())
                            required=""
                            autofocus=""
                        >
                    )
                </dd>
            } else {
                <dd class="name">(who.name)</dd>
                if audience.owns() || change.is_some() {
                    <dd class="actions">
                        edit_button(page: page, which: ProfileDialog::Name, name: "Change display name", blocked: None, change: change)
                    </dd>
                }
            }
        )
    })
}

/// The handle's row of [`profile_settings`]: the handle with its pencil, whose
/// tip says when it may change again while `changeable_at` is to come, or,
/// while `editing`, its form, holding what was `typed` last and the `alert` of the
/// change just refused, which a passkey confirms.
#[component]
async fn handle_row<'a>(
    /// Where the page is, which the change posts to.
    page: &'a str,
    /// Who the account is.
    who: Who<'a>,
    /// Whether the row is its form.
    editing: bool,
    /// The handle the last attempt asked for, if any.
    typed: Option<&'a str>,
    /// When the handle may next change, if not now.
    changeable_at: Option<DateTime<Utc>>,
    /// Whom the page is shown to.
    audience: Audience<'a>,
    /// The dashboard's page changing it, for an administrator.
    change: Option<&'a str>,
    /// Why the last attempt failed, if it did.
    alert: Option<&'a str>,
) -> Result<impl View> {
    let handle = format!("@{}", who.handle);
    let blocked = changeable_at
        .filter(|_| change.is_none())
        .map(|at| format!("You can change it again on {}", Precision::Day.write(at)));
    Ok(view! {
        field(which: ProfileDialog::Handle, name: "Handle", editing: editing,
            if editing {
                <dd class="edit">
                    alert_notice(message: alert)
                    change_form(
                        action: page,
                        change: ProfileChange::Handle { handle: String::new() },
                        label: "Change handle",
                        confirm: audience.confirms(),
                        cancel: page.to_owned(),
                        handle_input(new: true, value: typed.or(Some(who.handle)), focus: true, bare: true)
                        <p class="notice warning">
                            <span class="text">
                                <strong>(format!("{handle} stops working right away."))</strong>
                                " Links to it, and apps that look you up by it, stop finding you. It stays reserved for you, and you can change it again in 30 days."
                            </span>
                        </p>
                    )
                </dd>
            } else {
                <dd class="mono">(handle.as_str())</dd>
                if audience.owns() || change.is_some() {
                    <dd class="actions">
                        edit_button(page: page, which: ProfileDialog::Handle, name: "Change handle", blocked: blocked.as_deref(), change: change)
                    </dd>
                }
            }
        )
    })
}

/// The dialogs of [`profile_settings`]: choosing a picture, for the owner, and
/// removing the picture the account `stored`, for either audience. The one
/// `shown` is open, with the `alert` saying why its change was refused.
#[component]
async fn profile_dialogs<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// Whether a picture is stored.
    stored: bool,
    /// The dialog that is open, if any.
    shown: Option<ProfileDialog>,
    /// Whom the page is shown to.
    audience: Audience<'a>,
    /// Why the last attempt failed, if it did.
    alert: Option<&'a str>,
) -> Result<impl View> {
    let shown = move |which: ProfileDialog| shown == Some(which);
    Ok(view! {
        if audience.owns() {
            dialog(id: ProfileDialog::Picture.id(), title: "Choose a picture", shown: shown(ProfileDialog::Picture), back: page, alert: alert,
                <p class="help">"A PNG, JPEG or GIF of up to 10 MB, cropped to a square. Nothing but the image is kept, so not where a photo was taken."</p>
                <form method="post" action=(page) enctype="multipart/form-data" data-submit-once="">
                    hidden(fields: ProfileChange::Upload)
                    <label>
                        "Picture"
                        <input type="file" name=(PICTURE_FIELD) accept=(PICTURE_TYPES) required="" autofocus="">
                    </label>
                    <div class="cropper" data-cropper="" hidden="">
                        <div
                            class="crop-stage"
                            data-crop-stage=""
                            tabindex="0"
                            role="application"
                            aria-label="The part of the picture apps show. Drag it, or use the arrow keys, to move it."
                        >
                            <img alt="" data-crop-image="">
                        </div>
                        <label>
                            "Zoom"
                            <input type="range" min="1" max="4" step="0.01" value="1" data-crop-zoom="">
                        </label>
                    </div>
                    <input type="hidden" name=(CROP_X) data-crop="x">
                    <input type="hidden" name=(CROP_Y) data-crop="y">
                    <input type="hidden" name=(CROP_SIZE) data-crop="size">
                    <div class="row actions">
                        <button>"Upload picture"</button>
                    </div>
                </form>
            )
        }
        if stored && audience.changes() {
            dialog(id: ProfileDialog::Remove.id(), title: "Remove the picture?", shown: shown(ProfileDialog::Remove), back: page, alert: alert, focus_close: true,
                <p class="help">
                    if audience.owns() {
                        "Apps show your initials instead."
                    } else {
                        "Apps show the owner's initials instead, and their history says why."
                    }
                </p>
                change_form(
                    action: page,
                    change: ProfileChange::Remove,
                    label: "Remove picture",
                    class: "danger",
                    reason: audience.asks_reason(),
                )
            )
        }
    })
}
