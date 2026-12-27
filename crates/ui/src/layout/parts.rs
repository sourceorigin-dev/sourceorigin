//! The parts of a page within its frame: its opening and messages, its
//! navigations, the pager below a list, a private address, and an
//! announcement's text.

use crate::{
    Alert, Messages,
    icons::{Icon, icon},
};
use sourceorigin_common::admin::{Announcement, Paging};
use std::fmt::Display;
use topcoat::{
    Result,
    view::{Child, View, component, view},
};

/// Something a navigation links, by its label.
pub(crate) trait Label: Copy + PartialEq + Send + Sync + 'static {
    /// The `aria-current` of the current one's link: `page` when the link opens
    /// the page shown, as a tab's does.
    const CURRENT: &'static str = "page";

    /// The link's text.
    fn label(self) -> &'static str;
}

/// Where a list's page stands, and the links to the pages before and after it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pager {
    /// Where the page stands.
    pub paging: Paging,
    /// The previous page, if there is one.
    pub previous: Option<String>,
    /// The next page, if there is one.
    pub next: Option<String>,
}

impl Pager {
    /// The pager of `paging`, linking each page `link` names.
    ///
    /// # Errors
    ///
    /// Fails as `link` does.
    pub fn of<E>(
        paging: Paging,
        mut link: impl FnMut(u32) -> Result<String, E>,
    ) -> Result<Self, E> {
        Ok(Self {
            previous: paging.previous().map(&mut link).transpose()?,
            next: paging.next().map(&mut link).transpose()?,
            paging,
        })
    }
}

/// `count` and the singular `noun`, with an `s` added unless `count` is 1:
/// `1 passkey`, `2 passkeys`.
pub(crate) fn counted<N: Copy + Display + PartialEq + From<u8>>(count: N, noun: &str) -> String {
    let plural = if count == N::from(1) { "" } else { "s" };
    format!("{count} {noun}{plural}")
}

/// The pager below a list of `what`: which items the page shows of how many, and
/// the previous and next pages. A list that fits one page shows only its count.
#[component]
pub(crate) async fn pager<'a>(
    /// The page of items shown, among how many.
    pages: &'a Pager,
    /// What the items are called.
    what: &'a str,
) -> Result<impl View> {
    let paging = pages.paging;
    let shown = match paging.range() {
        Some((first, last)) => format!("{first}–{last} of {} {what}", paging.total),
        None => format!("No {what}"),
    };
    Ok(view! {
        <nav class="pager" aria-label="Pages">
            <span class="muted">(shown.as_str())</span>
            if paging.pages > 1 {
                <span class="row">
                    match &pages.previous {
                        Some(href) => <a class="button secondary small" href=(href.as_str()) rel="prev">"Previous"</a>,
                        None => <span class="button secondary small" aria-disabled="true">"Previous"</span>,
                    }
                    <span class="mono muted">(format!("page {} of {}", paging.page, paging.pages))</span>
                    match &pages.next {
                        Some(href) => <a class="button secondary small" href=(href.as_str()) rel="next">"Next"</a>,
                        None => <span class="button secondary small" aria-disabled="true">"Next"</span>,
                    }
                </span>
            }
        </nav>
    })
}

/// A page's opening: its `title`, with what counts or marks the page beside it as
/// `mark`, outside the heading, which keeps its plain name, then the info mark
/// saying what the page is for, `tip`, the `id` of what it shows under it, if
/// any, and what acts on the whole page as `actions`, beside them. A page says
/// nothing more under its title: what it is for goes in the tip.
#[component]
pub async fn page_head<'a>(
    /// What the page is titled.
    #[into]
    title: String,
    #[into]
    #[default]
    /// What follows the title on its line, such as a count.
    mark: Child<'_>,
    #[default]
    /// What the page is for, in its info mark.
    tip: Option<&'a str>,
    #[default]
    /// The identifier of what the page shows, such as a client ID.
    id: Option<&'a str>,
    #[into]
    #[default]
    /// What acts on the whole page.
    actions: Child<'_>,
) -> Result<impl View> {
    Ok(view! {
        <div class="page-head">
            <div>
                <div class="title">
                    <h1>(title)</h1>
                    (mark)
                    if let Some(tip) = tip {
                        info(text: tip)
                    }
                </div>
                if let Some(id) = id {
                    <p class="lead mono">(id)</p>
                }
            </div>
            <div class="row">(actions)</div>
        </div>
    })
}

/// A text, `body`, as paragraphs, keeping its line breaks: an announcement's as
/// its administrators wrote it, or any notification's.
#[component]
pub(crate) async fn announcement_text<'a>(
    /// The text.
    body: &'a str,
) -> Result<impl View> {
    let paragraphs = Announcement::paragraphs(body);
    Ok(view! {
        for lines in &paragraphs {
            <p>
                for (index, line) in lines.iter().enumerate() {
                    if index > 0 {
                        <br>
                    }
                    (*line)
                }
            </p>
        }
    })
}

/// What a page says: the `alert` of a change that failed, and the `notice` of
/// the one just made.
#[component]
pub(crate) async fn page_messages<'a>(
    /// The failure and the notice to show.
    messages: Messages<'a>,
) -> Result<impl View> {
    Ok(view! {
        if let Some(Alert::Page(alert)) = messages.alert {
            alert_notice(message: alert)
        }
        if let Some(notice) = messages.notice {
            <p class="notice" role="status">
                icon(kind: Icon::Check)
                <span class="text">(notice.message())</span>
                <label class="dismiss" title="Dismiss">
                    <input type="checkbox" aria-label="Dismiss">
                    icon(kind: Icon::Close)
                </label>
            </p>
        }
    })
}

/// Why a change failed, as `message` says it, or nothing without one. A
/// `passkey` notice is instead the placeholder a page's passkey script says a
/// failed ceremony in: hidden until then, when the script writes why into its
/// `.text` and shows it.
#[component]
pub(crate) async fn alert_notice<'a>(
    #[into]
    #[default]
    /// Why the change failed, if it did.
    message: Option<&'a str>,
    /// Whether the notice is the passkey script's placeholder.
    #[default]
    passkey: bool,
) -> Result<impl View> {
    Ok(view! {
        if message.is_some() || passkey {
            <p class="notice error" role="alert" data-passkey-error=(passkey) hidden=(passkey)>
                icon(kind: Icon::Warning)
                <span class="text">(message.unwrap_or_default())</span>
            </p>
        }
    })
}

/// A dialog titled `title`, its element `id`, holding `child`. A button naming
/// `id` as its `popovertarget` opens it, and the browser closes it on Escape or a
/// click outside, with no script. Once `shown`, as when a change it holds was
/// refused, it is open as the page loads, saying the refusal's `alert` above its
/// form, over a scrim, and closing it, by its Close or a click outside, goes
/// `back`. A dialog that asks no input says to `focus_close`, so the focus moves
/// into it as it opens; one that does autofocuses its input.
#[component]
pub(crate) async fn dialog<'a>(
    /// The dialog's element ID, which a button names to open it.
    id: &'a str,
    /// What the dialog is titled.
    title: &'a str,
    /// Whether the dialog is open as the page loads.
    shown: bool,
    /// Where closing it goes.
    back: &'a str,
    /// Why the last attempt failed, if it did.
    #[default]
    alert: Option<&'a str>,
    /// Whether the focus moves to the close button as it opens.
    #[default]
    focus_close: bool,
    /// What the dialog holds.
    child: Child<'_>,
) -> Result<impl View> {
    let heading = format!("{id}-title");
    Ok(view! {
        if shown {
            <a class="dialog-scrim" href=(back) tabindex="-1" aria-hidden="true"></a>
        }
        <div
            class=(if shown { "dialog shown" } else { "dialog" })
            id=(id)
            popover=((!shown).then_some(""))
            role="dialog"
            aria-labelledby=(heading.as_str())
        >
            <header>
                <h2 id=(heading.as_str())>(title)</h2>
                if shown {
                    <a class="close" href=(back) aria-label="Close" autofocus=(focus_close)>icon(kind: Icon::Close)</a>
                } else {
                    <button type="button" class="close" popovertarget=(id) popovertargetaction="hide" aria-label="Close" autofocus=(focus_close)>
                        icon(kind: Icon::Close)
                    </button>
                }
            </header>
            alert_notice(message: alert.filter(|_| shown))
            (child)
        </div>
    })
}

/// A button drawn as `kind` alone, opening the [`dialog`] `id`: `name` is its
/// tip, and what assistive technology calls it. Its `class` places the tip, as
/// `tip-start` or `tip-end`, at a card's edge. A change `refused` draws it as a
/// [`refused_button`] does, saying why, and opens nothing.
#[component]
pub(crate) async fn dialog_button<'a>(
    /// The dialog's element ID.
    id: &'a str,
    /// The icon it draws.
    kind: Icon,
    /// What it is called.
    name: &'a str,
    /// Where its tip sits, if not centred above it.
    #[default]
    class: &'a str,
    /// Why the change is refused, if it is.
    #[default]
    refused: Option<&'a str>,
) -> Result<impl View> {
    let classes = format!("icon-button {class}");
    Ok(view! {
        if let Some(reason) = refused {
            refused_button(name: name, reason: reason, class: classes.trim_end(), glyph: kind)
        } else {
            <button type="button" class=(classes.trim_end()) popovertarget=(id) aria-label=(name) data-tip=(name)>
                icon(kind: kind)
            </button>
        }
    })
}

/// A mark whose tip says `text`: what is worth knowing of what it follows, but
/// not worth a sentence on the page. The pointer or the keyboard's focus shows
/// the tip, and assistive technology reads the text in its place.
#[component]
pub(crate) async fn info<'a>(
    /// What the tip says.
    text: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <span class="info" tabindex="0" data-tip=(text)>
            icon(kind: Icon::Info)
            <span class="visually-hidden">(text)</span>
        </span>
    })
}

/// An abbreviation, `short`, whose tip spells it out as `long`. The pointer or
/// the keyboard's focus shows the tip, and assistive technology reads `long`
/// after `short`.
#[component]
pub(crate) async fn abbreviation<'a>(
    /// The abbreviation.
    short: &'a str,
    /// What it stands for.
    long: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <abbr tabindex="0" data-tip=(long)>
            (short)
            <span class="visually-hidden">(format!(": {long}"))</span>
        </abbr>
    })
}

/// A button for a change refused for `reason`, styled by `class`: `glyph`
/// alone, named `name`, or `name` itself. It does nothing, but takes the focus,
/// so its tip says why on hover or focus, as assistive technology does.
#[component]
pub(crate) async fn refused_button<'a>(
    /// What the change is called.
    name: &'a str,
    /// Why it is refused.
    reason: &'a str,
    /// The button's classes.
    class: &'a str,
    #[into]
    #[default]
    /// The icon drawn in place of the name, if any.
    glyph: Option<Icon>,
) -> Result<impl View> {
    Ok(view! {
        <button type="button" class=(class) aria-label=(glyph.map(|_| name)) aria-disabled="true" aria-description=(reason) data-tip=(reason)>
            match glyph {
                Some(glyph) => icon(kind: glyph),
                None => (name),
            }
        </button>
    })
}

/// An email `address`, blurred until clicked so a shared screen does not show it;
/// clicking again blurs it. A checkbox, visually hidden, holds whether it shows,
/// so it needs no script.
#[component]
pub(crate) async fn private_address<'a>(
    /// The email address.
    address: &'a str,
) -> Result<impl View> {
    Ok(view! {
        <label class="private-address">
            <input type="checkbox" aria-label="Show address">
            <span>(address)</span>
        </label>
    })
}

/// The navigation named `label`, of `class`, linking each of `links` to its URL,
/// `current` among them, whose link is marked [`Label::CURRENT`].
#[component]
pub(crate) async fn navigation<'a, T: Label>(
    /// What the navigation is named for assistive technology.
    label: &'a str,
    /// The navigation's CSS class.
    class: &'a str,
    /// The links, each with its URL.
    links: &'a [(T, &'a str)],
    /// The link marked as the current page.
    current: T,
) -> Result<impl View> {
    Ok(view! {
        <nav class=(class) aria-label=(label)>
            for (link, href) in links {
                <a href=(*href) aria-current=((*link == current).then_some(T::CURRENT))>(link.label())</a>
            }
        </nav>
    })
}
