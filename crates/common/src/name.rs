//! The rule every name a person chooses for others to read follows: an account's
//! display name, a passkey's label, a client's name and a registration token's label.

use std::str::FromStr;
use thiserror::Error;

/// Most Unicode characters in a name, which the forms that type one limit too.
pub const MAX_NAME_CHARS: usize = 80;

/// Whether `value` is a name: [`is_shown_text`] of at most [`MAX_NAME_CHARS`]
/// characters.
///
/// ```
/// use sourceorigin_common::is_valid_name;
///
/// assert!(is_valid_name("Notes"));
/// assert!(!is_valid_name("  "));
/// assert!(!is_valid_name("line\nbreak"));
/// assert!(is_valid_name(&"é".repeat(80)));
/// assert!(!is_valid_name(&"é".repeat(81)));
/// ```
#[must_use]
pub fn is_valid_name(value: &str) -> bool {
    is_shown_text(value, MAX_NAME_CHARS)
}

/// Whether `value` is text a page or a terminal shows, of at most `max`
/// characters: not blank, and without control characters, which could rewrite
/// what shows it, or Unicode's explicit direction formatting characters, which
/// reorder the text beside it. The direction marks that Arabic and Hebrew keyboards
/// type are accepted. Names follow it, and so does a longer text such as the
/// description of a resource's scope.
///
/// ```
/// use sourceorigin_common::is_shown_text;
///
/// assert!(is_shown_text("Read your notes", 200));
/// assert!(!is_shown_text(" ", 200));
/// assert!(!is_shown_text(&"é".repeat(201), 200));
/// assert!(!is_shown_text("\u{202e}Read your notes", 200));
/// assert!(is_shown_text("קריאת הערות\u{200f}", 200));
/// ```
#[must_use]
pub fn is_shown_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty()
        && value.chars().count() <= max
        && !value.chars().any(|character| {
            character.is_control()
                || matches!(character, '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
        })
}

/// A name [`is_valid_name`] accepts, exactly as given: parse trimmed text where a
/// form or a request may surround it with spaces.
///
/// ```
/// use sourceorigin_common::{InvalidName, Name};
///
/// let name: Name = "Notes".parse()?;
/// assert_eq!(name.as_str(), "Notes");
/// assert_eq!("line\nbreak".parse::<Name>(), Err(InvalidName));
/// # Ok::<(), InvalidName>(())
/// ```
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Name(String);

/// Text [`is_valid_name`] refuses. Its message is the rule alone, for a sentence that
/// says what breaks it, e.g. "Choose a display name of 1 to 80 characters, without
/// control characters or invisible characters that reorder text."
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error(
    "1 to {MAX_NAME_CHARS} characters, without control characters or invisible characters that reorder text"
)]
pub struct InvalidName;

impl Name {
    /// The name as shown.
    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl FromStr for Name {
    type Err = InvalidName;
    /// Accepts `value` unchanged if [`is_valid_name`] accepts it.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        if is_valid_name(value) {
            Ok(Self(value.to_owned()))
        } else {
            Err(InvalidName)
        }
    }
}

text_conversions!(Name, display);
