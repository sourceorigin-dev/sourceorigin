//! The glyphs the pages draw inline: icons, as 16-pixel line glyphs (the
//! navigation's, the controls' and the marks of a message's kind), and the
//! sign-in providers' logos.

use sourceorigin_common::Provider;
use topcoat::{
    Result,
    view::{View, component, view},
};

/// An icon, by what it stands for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Icon {
    /// An overview.
    Home,
    /// Passkeys and sign-in methods.
    Key,
    /// The profile.
    Profile,
    /// Email addresses.
    Mail,
    /// Notifications.
    Bell,
    /// Devices.
    Device,
    /// Connected apps.
    Grid,
    /// History.
    Clock,
    /// Data.
    Database,
    /// The developer console.
    Code,
    /// Users.
    Users,
    /// Administrators.
    Shield,
    /// Invitations.
    Invitation,
    /// OIDC clients.
    Client,
    /// Events.
    Events,
    /// Analytics: three columns on a baseline.
    Chart,
    /// The audit chain.
    Audit,
    /// Searching.
    Search,
    /// A chevron pointing left, which collapsing the sidebar turns around.
    Chevron,
    /// The light theme.
    Sun,
    /// The dark theme.
    Moon,
    /// The menu, on phones.
    Menu,
    /// Closing.
    Close,
    /// Signing out.
    SignOut,
    /// Done.
    Check,
    /// A warning.
    Warning,
    /// Linking.
    Link,
    /// Outbound deliveries.
    Send,
    /// Handles.
    At,
    /// Announcements.
    Megaphone,
    /// Going back, to the page a page is under.
    ArrowLeft,
    /// A notification read: an opened envelope.
    MailOpen,
    /// Every notification read: two checks.
    CheckAll,
    /// Adding one more.
    Plus,
    /// Renaming or editing.
    Pencil,
    /// Removing for good.
    Trash,
    /// Choosing a picture.
    Camera,
    /// Downloading a file.
    Download,
    /// Preferences: two sliders.
    Sliders,
    /// What cannot be changed.
    Lock,
    /// More about what it follows, in a tip.
    Info,
    /// Copying a value to the clipboard.
    Copy,
    /// Trying again: an arrow turning back on itself.
    Retry,
}

impl Icon {
    /// The glyph's paths, in a 16-pixel box, stroked.
    const fn paths(self) -> &'static [&'static str] {
        match self {
            Self::Home => &["M2 7.5L8 2.5l6 5V13a1 1 0 01-1 1H3a1 1 0 01-1-1z"],
            Self::Key => &["M8.5 10.5a3 3 0 11-3-3 3 3 0 013 3z", "M8 8l6-6M11 5l2 2"],
            Self::Mail => &["M2 3.5h12v9H2z", "M2 5l6 4 6-4"],
            Self::Bell => &[
                "M4 11.5V7a4 4 0 018 0v4.5l1.5 1.5h-11z",
                "M6.5 14a1.5 1.5 0 003 0",
            ],
            Self::Device => &["M2 2.5h12v8H2z", "M5.5 13.5h5"],
            Self::Grid => &["M2 2h5v5H2zM9 2h5v5H9zM2 9h5v5H2zM9 9h5v5H9z"],
            Self::Clock => &["M14 8A6 6 0 112 8a6 6 0 0112 0z", "M8 4.5V8l2.5 1.5"],
            Self::Database => &[
                "M13.5 4c0 1.1-2.5 2-5.5 2S2.5 5.1 2.5 4s2.5-2 5.5-2 5.5.9 5.5 2z",
                "M2.5 4v8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2V4M2.5 8c0 1.1 2.5 2 5.5 2s5.5-.9 5.5-2",
            ],
            Self::Code => &["M5.5 4.5L2 8l3.5 3.5M10.5 4.5L14 8l-3.5 3.5"],
            Self::Profile => &[
                "M10.5 5a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z",
                "M3 14c0-2.8 2.2-4.5 5-4.5s5 1.7 5 4.5",
            ],
            Self::Users => &[
                "M8.5 5.5a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z",
                "M1.5 13.5c0-2.5 2-4 4.5-4s4.5 1.5 4.5 4M11 3.5a2.5 2.5 0 010 4.5M14.5 13.5c0-2-1.2-3.3-3-3.8",
            ],
            Self::Shield => &["M8 1.5l5.5 2v4.5c0 3-2.3 5.5-5.5 6.5-3.2-1-5.5-3.5-5.5-6.5V3.5z"],
            Self::Invitation => &["M14 8A6 6 0 112 8a6 6 0 0112 0z", "M8 5v6M5 8h6"],
            Self::Client => &["M2 3h12v10H2z", "M5 7l2 1.5L5 10M8.5 10h3"],
            Self::Events => &["M2 8h3l2-4 2 8 2-4h3"],
            Self::Chart => &["M2 14h12", "M4 11.5v-3M8 11.5v-7M12 11.5v-5"],
            Self::Audit => &["M4 2h6l3 3v9H4zM10 2v3h3M6.5 8.5h4M6.5 11h4"],
            Self::Search => &[
                "M11.5 7a4.5 4.5 0 11-9 0 4.5 4.5 0 019 0z",
                "M10.5 10.5L14 14",
            ],
            Self::Chevron => &["M10 3L5 8l5 5"],
            Self::Sun => &[
                "M11 8a3 3 0 11-6 0 3 3 0 016 0z",
                "M8 1.5v2M8 12.5v2M1.5 8h2M12.5 8h2M3.4 3.4l1.4 1.4M11.2 11.2l1.4 1.4M3.4 12.6l1.4-1.4M11.2 4.8l1.4-1.4",
            ],
            Self::Moon => &["M13.5 9.5A6 6 0 016.5 2.5a6 6 0 107 7z"],
            Self::Menu => &["M2 4h12M2 8h12M2 12h12"],
            Self::Close => &["M4 4l8 8M12 4l-8 8"],
            Self::SignOut => &["M6 2H3v12h3M10 11l3-3-3-3M13 8H6"],
            Self::Check => &["M3 8.5l3 3 7-7"],
            Self::Warning => &["M8 2l6.5 11.5h-13zM8 6.5v3.5M8 12.2v.3"],
            Self::Megaphone => &[
                "M2 6.5h2.5L11 3v10L4.5 9.5H2z",
                "M4.5 9.5l1 4h2L7 10.2M13.5 6.5v3",
            ],
            Self::Link => &[
                "M6.5 9.5a3 3 0 004.2 0l2-2a3 3 0 00-4.2-4.2l-1 1M9.5 6.5a3 3 0 00-4.2 0l-2 2a3 3 0 004.2 4.2l1-1",
            ],
            Self::Send => &["M14 2L7 9", "M14 2l-4.5 12L7 9 2 6.5z"],
            Self::ArrowLeft => &["M13 8H3M7 4L3 8l4 4"],
            Self::MailOpen => &["M2 6.5l6-4 6 4v7H2z", "M2 6.5l6 4 6-4"],
            Self::CheckAll => &["M1 8.5l3 3 6.5-7M7.5 11.5l6.5-7"],
            Self::Plus => &["M8 3v10M3 8h10"],
            Self::Pencil => &["M11 2.5l2.5 2.5L6 12.5l-3.5 1 1-3.5z", "M9.5 4l2.5 2.5"],
            Self::Trash => &[
                "M2.5 4.5h11M6.5 4.5v-2h3v2M4 4.5l.6 9h6.8l.6-9",
                "M6.7 7.2v3.6M9.3 7.2v3.6",
            ],
            Self::Camera => &[
                "M2 5h2.5L6 3h4l1.5 2H14v8H2z",
                "M10.5 8.8a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z",
            ],
            Self::Download => &["M8 2.5v8M4.5 7L8 10.5 11.5 7M2.5 13.5h11"],
            Self::Sliders => &[
                "M2 4.5h6M11 4.5h3M2 11.5h3M8 11.5h6",
                "M11 4.5a1.5 1.5 0 11-3 0 1.5 1.5 0 013 0zM8 11.5a1.5 1.5 0 11-3 0 1.5 1.5 0 013 0z",
            ],
            Self::Lock => &["M3.5 7.5h9v6h-9z", "M5.5 7.5v-2a2.5 2.5 0 015 0v2"],
            Self::Info => &["M14 8A6 6 0 112 8a6 6 0 0112 0z", "M8 7.5V11M8 5v.3"],
            Self::Copy => &["M6 6h7.5v7.5H6z", "M10 6V2.5H2.5V10H6"],
            Self::Retry => &["M13 8a5 5 0 11-1.5-3.5", "M13.5 2v3h-3"],
            Self::At => &[
                "M10.5 8a2.5 2.5 0 11-5 0 2.5 2.5 0 015 0z",
                "M10.5 8v1a2 2 0 004 0V8a6.5 6.5 0 10-2.5 5.1",
            ],
        }
    }
}

/// A sign-in provider's logo, as its brand guidelines draw it: filled paths in
/// a square box. Every provider has one: [`Logo::of`] does not compile for a
/// provider without it.
#[derive(Clone, Copy, Debug)]
struct Logo {
    /// The box the paths are drawn in.
    view_box: &'static str,
    /// Each path's fill and data (`d`); a `currentColor` fill follows the text.
    paths: &'static [(&'static str, &'static str)],
}

impl Logo {
    /// The logo of `provider`.
    const fn of(provider: Provider) -> Self {
        match provider {
            Provider::GitHub => Self {
                view_box: "0 0 16 16",
                paths: &[(
                    "currentColor",
                    "M8 0C3.58 0 0 3.58 0 8c0 3.54 2.29 6.53 5.47 7.59.4.07.55-.17.55-.38 0-.19-.01-.82-.01-1.49-2.01.37-2.53-.49-2.69-.94-.09-.23-.48-.94-.82-1.13-.28-.15-.68-.52-.01-.53.63-.01 1.08.58 1.23.82.72 1.21 1.87.87 2.33.66.07-.52.28-.87.51-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.21 2.2.82.64-.18 1.32-.27 2-.27.68 0 1.36.09 2 .27 1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.27.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48 0 1.07-.01 1.93-.01 2.2 0 .21.15.46.55.38A8.01 8.01 0 0016 8c0-4.42-3.58-8-8-8z",
                )],
            },
            Provider::Google => Self {
                view_box: "0 0 48 48",
                paths: &[
                    (
                        "#ea4335",
                        "M24 9.5c3.54 0 6.71 1.22 9.21 3.6l6.85-6.85C35.9 2.38 30.47 0 24 0 14.62 0 6.51 5.38 2.56 13.22l7.98 6.19C12.43 13.72 17.74 9.5 24 9.5z",
                    ),
                    (
                        "#4285f4",
                        "M46.98 24.55c0-1.57-.15-3.09-.38-4.55H24v9.02h12.94c-.58 2.96-2.26 5.48-4.78 7.18l7.73 6c4.51-4.18 7.09-10.36 7.09-17.65z",
                    ),
                    (
                        "#fbbc05",
                        "M10.53 28.59c-.48-1.45-.76-2.99-.76-4.59s.27-3.14.76-4.59l-7.98-6.19C.92 16.46 0 20.12 0 24c0 3.88.92 7.54 2.56 10.78l7.97-6.19z",
                    ),
                    (
                        "#34a853",
                        "M24 48c6.48 0 11.93-2.13 15.89-5.81l-7.73-6c-2.15 1.45-4.92 2.3-8.16 2.3-6.26 0-11.57-4.22-13.47-9.91l-7.98 6.19C6.51 42.62 14.62 48 24 48z",
                    ),
                ],
            },
        }
    }
}

/// What [`icon`] draws: a line glyph, or a sign-in provider's logo.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Glyph {
    /// A line glyph, stroked in the text's colour.
    Icon(Icon),
    /// A provider's logo, filled in its own colours. It holds the provider
    /// rather than its [`Logo`], which keeps the pages' futures small.
    Logo(Provider),
}

impl From<Icon> for Glyph {
    fn from(line: Icon) -> Self {
        Self::Icon(line)
    }
}

impl From<Provider> for Glyph {
    fn from(provider: Provider) -> Self {
        Self::Logo(provider)
    }
}

/// The glyph `kind`, decorative: the text beside it names what it stands for.
#[component]
pub(crate) async fn icon(
    /// Which icon or logo.
    #[into]
    kind: Glyph,
) -> Result<impl View> {
    let (class, view_box) = match kind {
        Glyph::Icon(_) => ("icon", "0 0 16 16"),
        Glyph::Logo(provider) => ("icon logo", Logo::of(provider).view_box),
    };
    Ok(view! {
        <svg class=(class) viewBox=(view_box) aria-hidden="true" focusable="false">
            match kind {
                Glyph::Icon(line) => {
                    for path in line.paths() {
                        <path d=(*path)></path>
                    }
                },
                Glyph::Logo(provider) => {
                    for (fill, path) in Logo::of(provider).paths {
                        <path fill=(*fill) d=(*path)></path>
                    }
                },
            }
        </svg>
    })
}
