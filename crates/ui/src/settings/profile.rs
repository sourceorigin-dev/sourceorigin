//! The profile: what apps see of the account, its picture, display name and
//! handle, in one card, each changed in a dialog of its own.

use super::Audience;
use crate::{
    form::{Precision, Query, change_form, handle_input, hidden},
    icons::{Icon, icon},
    layout::{AvatarSize, Spot, Who, alert_notice, avatar, dialog, dialog_button, info, page_head},
};
use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sourceorigin_common::{MAX_NAME_CHARS, PICTURE_TYPES};
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

sourceorigin_common::str_enum! {
    /// The fields of the multipart form an upload posts.
    pub enum UploadField {
        /// The change's `action`, as `ProfileChange` names it.
        Action = "action",
        /// The file input an upload sends its picture in.
        Picture = "picture",
        /// The hidden input holding the left edge of the square to keep, in the
        /// picture's pixels once upright. The picture script fills the crop
        /// inputs as the owner moves and zooms the picture; without a script they
        /// stay empty, and auth keeps the centred square.
        CropX = "crop_x",
        /// The top edge of the square to keep, as [`Self::CropX`].
        CropY = "crop_y",
        /// The side of the square to keep, as [`Self::CropX`].
        CropSize = "crop_size",
    }
}

/// A change the profile page posts, named by its `action` field. A field the user
/// types is left empty here, and the form renders its input instead.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case")]
pub enum ProfileChange {
    /// Makes the image in the [`UploadField::Picture`] file the account's picture. Its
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

/// A dialog of the profile page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProfileDialog {
    /// Choosing a new picture.
    Picture,
    /// Removing the picture.
    Remove,
    /// Changing the display name.
    Name,
    /// Changing the handle.
    Handle,
}

impl ProfileDialog {
    /// Whether the page has this dialog, for `audience`: the owner's alone choose a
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

    /// Its element's ID, which its button opens.
    const fn id(self) -> &'static str {
        match self {
            Self::Picture => "dialog-picture",
            Self::Remove => "dialog-remove-picture",
            Self::Name => "dialog-name",
            Self::Handle => "dialog-handle",
        }
    }
}

/// Which dialog of the profile page shows open as it loads, as the page's query
/// names it: one whose change was refused, holding what was typed, or one a link
/// opens.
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

/// The profile page: one card showing `who` as apps see them. Its head holds
/// their picture, or their initials while none shows, their name and handle,
/// and the icons choosing a picture and removing the one the account `stored`.
/// A row each for the display name and the handle ends in the pencil changing
/// it; the handle's says when it may change while `changeable_at` is to come.
/// Changes post to `page`, the dialog `state` names showing open, for
/// `audience`: the owner changes each in a dialog, an administrator removes the
/// picture and changes the rest on the dashboard's `pages`, and a reader changes
/// nothing. The `alert` of the change just refused shows in its dialog, or above
/// the card.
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
    /// Which dialog is open, and what the last attempt said.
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
    let handle = format!("@{}", who.handle);
    let shown = state
        .open
        .filter(|which| which.available(audience, stored, changeable_at));
    let blocked = changeable_at
        .filter(|_| pages.is_none())
        .map(|at| format!("You can change it again on {}", Precision::Day.write(at)));
    Ok(view! {
        let dialogs = Child::new(view! {
            profile_dialogs(
                page: page,
                who: who,
                stored: stored,
                changeable_at: changeable_at,
                state: state,
                shown: shown,
                audience: audience,
                alert: alert.filter(|_| shown.is_some()),
            )
        });
        if audience.owns() {
            page_head(
                title: "Profile",
                mark: view! { info(text: "What apps you sign in to with Origin Auth see of you.") },
            )
        }
        alert_notice(message: alert.filter(|_| shown.is_none()))
        <section class="card profile" aria-labelledby="profile-name">
            <div class="identity">
                avatar(who: who, size: AvatarSize::Large)
                <div class="names">
                    <h2 id="profile-name">(who.name)</h2>
                    <p class="handle">(handle.as_str())</p>
                </div>
                <div class="row nowrap">
                    if audience.owns() {
                        dialog_button(
                            id: ProfileDialog::Picture.id(),
                            kind: Icon::Camera,
                            name: if stored { "Change picture" } else { "Add a picture" },
                            class: "tip-end",
                        )
                    }
                    if stored && audience.changes() {
                        <button
                            type="button"
                            class="icon-button danger tip-end"
                            popovertarget=(ProfileDialog::Remove.id())
                            aria-label="Remove picture"
                            aria-description=(who.picture.is_none().then_some("Shown nowhere while the account is not active"))
                            data-tip=(if who.picture.is_some() { "Remove picture" } else { "Remove picture: shown nowhere while the account is not active" })
                        >
                            icon(kind: Icon::Trash)
                        </button>
                    }
                </div>
            </div>
            <dl class="fields">
                <div class="field">
                    <dt>"Display name"</dt>
                    <dd>(who.name)</dd>
                    if audience.owns() || pages.is_some() {
                        <dd class="actions">
                            edit_button(which: ProfileDialog::Name, name: "Change display name", change: pages.map(|pages| pages.display_name))
                        </dd>
                    }
                </div>
                <div class="field">
                    <dt>"Handle"</dt>
                    <dd class="mono">(handle.as_str())</dd>
                    if audience.owns() || pages.is_some() {
                        <dd class="actions">
                            edit_button(which: ProfileDialog::Handle, name: "Change handle", blocked: blocked.as_deref(), change: pages.map(|pages| pages.handle))
                        </dd>
                    }
                </div>
            </dl>
        </section>
        (dialogs)
    })
}

/// The pencil at the end of a profile row, named `name`: for the owner, a
/// button opening the dialog `which`, disabled while `blocked` says why; for an
/// administrator, a link to the dashboard's page making the `change`, which
/// confirms first.
#[component]
async fn edit_button<'a>(
    /// The dialog it opens.
    which: ProfileDialog,
    /// What the pencil is called.
    name: &'a str,
    /// Why the dialog can't open now, if it can't.
    #[default]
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
            dialog_button(id: which.id(), kind: Icon::Pencil, name: name, class: "tip-end", blocked: blocked)
        }
    })
}

/// The dialogs of [`profile_settings`], each changing what its row shows: for the
/// owner, unless `changeable_at` is still to come, the handle, the display name
/// and choosing a picture; and removing the picture the account `stored`, for
/// either audience. The one `shown` is open, holding what `state` says was typed,
/// with the `alert` saying why its change was refused.
#[component]
async fn profile_dialogs<'a>(
    /// Where the page is, which its changes post to.
    page: &'a str,
    /// Who the account is.
    who: Who<'a>,
    /// Whether a picture is stored.
    stored: bool,
    /// When the handle may next change, if not now.
    changeable_at: Option<DateTime<Utc>>,
    /// What the last attempt said.
    state: &'a ProfileState,
    /// The dialog that is open, if any.
    shown: Option<ProfileDialog>,
    /// Whom the page is shown to.
    audience: Audience<'a>,
    /// Why the last attempt failed, if it did.
    alert: Option<&'a str>,
) -> Result<impl View> {
    let available = move |which: ProfileDialog| which.available(audience, stored, changeable_at);
    let shown = move |which: ProfileDialog| shown == Some(which);
    let handle = format!("@{}", who.handle);
    Ok(view! {
        if available(ProfileDialog::Handle) {
            dialog(id: ProfileDialog::Handle.id(), title: "Change your handle", shown: shown(ProfileDialog::Handle), back: page, alert: alert,
                change_form(
                    action: page,
                    change: ProfileChange::Handle { handle: String::new() },
                    label: "Change handle",
                    confirm: audience.confirms(),
                    handle_input(new: true, value: state.handle.as_deref().or(Some(who.handle)), focus: true)
                    <div class="notice warning stack">
                        <p>
                            <strong>(format!("{handle} stops working right away."))</strong>
                            " Links to it, and apps that look you up by it, stop finding you."
                        </p>
                        <p>"It stays reserved for you, so nobody else can take it, and you can take it back later. After this change, you can change it again in 30 days."</p>
                    </div>
                )
            )
        }
        if available(ProfileDialog::Name) {
            dialog(id: ProfileDialog::Name.id(), title: "Change your display name", shown: shown(ProfileDialog::Name), back: page, alert: alert,
                <p class="help">"Apps show it as your name. It needs no passkey: a name grants nothing."</p>
                change_form(
                    action: page,
                    change: ProfileChange::DisplayName { display_name: String::new() },
                    label: "Save name",
                    <label>
                        "Display name"
                        <input
                            name="display_name"
                            value=(state.display_name.as_deref().unwrap_or(who.name))
                            maxlength=(MAX_NAME_CHARS.to_string())
                            required=""
                            autofocus=""
                        >
                    </label>
                )
            )
        }
        if available(ProfileDialog::Picture) {
            dialog(id: ProfileDialog::Picture.id(), title: "Choose a picture", shown: shown(ProfileDialog::Picture), back: page, alert: alert,
                <p class="help">"A PNG, JPEG or GIF of up to 10 MB, cropped to a square. Nothing but the image is kept, so not where a photo was taken."</p>
                <form method="post" action=(page) enctype="multipart/form-data" data-submit-once="">
                    hidden(fields: ProfileChange::Upload)
                    <label>
                        "Picture"
                        <input type="file" name=(UploadField::Picture.as_str()) accept=(PICTURE_TYPES) required="" autofocus="">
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
                    <input type="hidden" name=(UploadField::CropX.as_str()) data-crop="x">
                    <input type="hidden" name=(UploadField::CropY.as_str()) data-crop="y">
                    <input type="hidden" name=(UploadField::CropSize.as_str()) data-crop="size">
                    <div class="row actions">
                        <button>"Upload picture"</button>
                    </div>
                </form>
            )
        }
        if available(ProfileDialog::Remove) {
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
