//! Focused coverage of embedded file serving.

use super::*;
use std::collections::{BTreeSet, HashSet};

/// The pages' stylesheet, typefaces and scripts are served at the paths
/// naming their content or version, as their own type, so they are cached
/// forever.
#[test]
fn the_pages_files_are_immutable() {
    for (asset, content_type) in [
        (EmbeddedAssets::STYLESHEET, "text/css; charset=utf-8"),
        (EmbeddedAssets::SCRIPT, "text/javascript; charset=utf-8"),
        (
            EmbeddedAssets::PICTURE_SCRIPT,
            "text/javascript; charset=utf-8",
        ),
        (
            EmbeddedAssets::DASHBOARD_SCRIPT,
            "text/javascript; charset=utf-8",
        ),
        (
            EmbeddedAssets::SEARCH_SCRIPT,
            "text/javascript; charset=utf-8",
        ),
        (
            EmbeddedAssets::COPY_SCRIPT,
            "text/javascript; charset=utf-8",
        ),
        (
            EmbeddedAssets::TIPS_SCRIPT,
            "text/javascript; charset=utf-8",
        ),
        (
            EmbeddedAssets::CLIENT_FORM_SCRIPT,
            "text/javascript; charset=utf-8",
        ),
        (
            EmbeddedAssets::VITALS_SCRIPT,
            "text/javascript; charset=utf-8",
        ),
        (sourceorigin_ui::FONTS[0], "font/woff2"),
    ] {
        let response = EmbeddedAssets::serve(&asset.path()).expect("found");
        assert_eq!(response.headers()[header::CONTENT_TYPE], content_type);
        assert_eq!(
            response.extensions().get::<CacheClass>(),
            Some(&CacheClass::Immutable)
        );
    }
}

/// What the pages are made of: the views, which write the markup, and the
/// scripts and the stylesheet, which read it.
struct Pages {
    /// The sources of the views, tests left out: `sourceorigin-ui`'s, auth's
    /// and sourceorigin.dev's, whose pages share the stylesheet.
    views: String,
    /// Every script the pages load.
    scripts: String,
    /// The stylesheet, its comments and `url()`s left out.
    stylesheet: String,
}

impl Pages {
    /// The embedded scripts and stylesheet, and the views' sources from the
    /// repository.
    fn read() -> Self {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../..");
        let mut views = String::new();
        for dir in [
            "crates/ui/src",
            "apps/auth/src",
            "apps/sourceorigin/src",
            "apps/sourceorigin/assets",
        ] {
            Self::append_sources(&root.join(dir), &mut views);
        }
        let text = |asset: Asset| String::from_utf8_lossy(asset.bytes()).into_owned();
        let scripts = EmbeddedAssets::SCRIPTS
            .into_iter()
            .chain([EmbeddedAssets::DASHBOARD_SCRIPT])
            .map(text)
            .collect();
        let mut stylesheet = text(EmbeddedAssets::STYLESHEET);
        for (open, close) in [("/*", "*/"), ("url(", ")")] {
            while let Some(start) = stylesheet.find(open) {
                let end = stylesheet[start..].find(close).expect("closed") + start;
                stylesheet.replace_range(start..end + close.len(), " ");
            }
        }
        Self {
            views,
            scripts,
            stylesheet,
        }
    }

    /// Appends every Rust source and HTML page under `dir` but its tests to
    /// `text`.
    fn append_sources(dir: &std::path::Path, text: &mut String) {
        for entry in std::fs::read_dir(dir).expect("a source directory") {
            let path = entry.expect("an entry").path();
            let name = path.file_name().and_then(|name| name.to_str());
            if matches!(name, Some("tests" | "tests.rs")) {
                continue;
            }
            if path.is_dir() {
                Self::append_sources(&path, text);
            } else if path
                .extension()
                .is_some_and(|extension| extension == "rs" || extension == "html")
            {
                text.push_str(&std::fs::read_to_string(&path).expect("a source"));
            }
        }
    }

    /// The words of `text`: its runs of letters, digits, `_` and `-`, each with
    /// the character before it.
    fn words(text: &str) -> Vec<(Option<char>, &str)> {
        let mut words = Vec::new();
        let (mut start, mut before) = (None, None);
        for (at, c) in text.char_indices() {
            if c.is_ascii_alphanumeric() || c == '_' || c == '-' {
                start.get_or_insert(at);
            } else {
                if let Some(start) = start.take() {
                    words.push((before, &text[start..at]));
                }
                before = Some(c);
            }
        }
        words.extend(start.map(|start| (before, &text[start..])));
        words
    }

    /// The words of `text`'s string literals, each on one line and quoted with
    /// `"`, that could be a list of classes: words of lower-case
    /// letters, digits, `-` and `_`, starting with a letter, or `{…}` placeholders,
    /// which are left out.
    fn class_lists(text: &str) -> HashSet<&str> {
        let class = |word: &str| {
            word.starts_with(|c: char| c.is_ascii_lowercase())
                && word
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || matches!(c, '-' | '_'))
        };
        let mut classes = HashSet::new();
        for mut rest in text.lines() {
            while let Some(open) = rest.find('"') {
                let body = &rest[open + 1..];
                let Some(close) = body.find('"') else {
                    break;
                };
                let words = body[..close].split(' ').filter(|word| !word.is_empty());
                if words.clone().all(|word| class(word) || word.contains('{')) {
                    classes.extend(words.filter(|word| class(word)));
                }
                rest = &body[close + 1..];
            }
        }
        classes
    }

    /// The `data-*` attributes the views write, as `data-*=`, and nothing reads:
    /// neither the stylesheet nor a script, by its name, as `dataset.<property>`,
    /// or, for a name of more than one word, as `.<property>` of any object.
    fn unread_attributes(&self) -> BTreeSet<&str> {
        let read: HashSet<&str> = Self::words(&self.stylesheet)
            .into_iter()
            .chain(Self::words(&self.scripts))
            .map(|(_, word)| word)
            .collect();
        let properties: HashSet<&str> = Self::words(&self.scripts)
            .into_iter()
            .filter(|(before, _)| *before == Some('.'))
            .map(|(_, word)| word)
            .collect();
        Self::words(&self.views)
            .into_iter()
            .map(|(_, word)| word)
            .filter(|word| word.starts_with("data-") && !word.ends_with('-'))
            .filter(|attribute| self.views.contains(&format!("{attribute}=")))
            .filter(|attribute| {
                let property = attribute["data-".len()..]
                    .split('-')
                    .enumerate()
                    .map(|(at, part)| match at {
                        0 => part.to_owned(),
                        _ => {
                            part.get(..1).unwrap_or_default().to_uppercase()
                                + part.get(1..).unwrap_or_default()
                        }
                    })
                    .collect::<String>();
                let camel = property.contains(|c: char| c.is_ascii_uppercase());
                let named = read.contains(attribute)
                    || self.scripts.contains(&format!("dataset.{property}"))
                    || camel && properties.contains(property.as_str());
                !named
            })
            .collect()
    }

    /// The classes the stylesheet styles and no view writes in a string literal.
    /// No script writes a class.
    fn unwritten_classes(&self) -> BTreeSet<&str> {
        let written = Self::class_lists(&self.views);
        Self::words(&self.stylesheet)
            .into_iter()
            .filter(|(before, word)| {
                *before == Some('.') && word.starts_with(|c: char| c.is_ascii_alphabetic())
            })
            .map(|(_, class)| class)
            .filter(|class| !written.contains(class))
            .collect()
    }
}

/// Every `data-*` attribute a view writes is read by a script or the
/// stylesheet, and every class the stylesheet styles is written by a view, so
/// markup nothing uses doesn't outlive what used it.
#[test]
fn the_pages_write_nothing_unread() {
    let pages = Pages::read();
    assert_eq!(
        pages.unread_attributes(),
        BTreeSet::new(),
        "a view writes these attributes, which no script or style reads: stop writing them"
    );
    assert_eq!(
        pages.unwritten_classes(),
        BTreeSet::new(),
        "the stylesheet styles these classes, which no view writes: remove their rules"
    );
}
