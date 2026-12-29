//! The rule every name a person chooses for others to read follows: an account's
//! display name, a passkey's label, a client's name and a registration token's label.

use serde::{Deserialize, Serialize};
use std::str::FromStr;
use thiserror::Error;

/// Most Unicode characters in a name, which the forms that type one limit too.
pub const MAX_NAME_CHARS: usize = 80;

/// Whether `value` is a name: not blank, at most [`MAX_NAME_CHARS`] characters, and
/// without control characters, which could rewrite the terminal or page showing it.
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
/// what shows it. Names follow it, and so does a longer text such as the
/// description of a resource's scope.
///
/// ```
/// use sourceorigin_common::is_shown_text;
///
/// assert!(is_shown_text("Read your notes", 200));
/// assert!(!is_shown_text(" ", 200));
/// assert!(!is_shown_text(&"é".repeat(201), 200));
/// ```
#[must_use]
pub fn is_shown_text(value: &str, max: usize) -> bool {
    !value.trim().is_empty() && value.chars().count() <= max && !value.chars().any(char::is_control)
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
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Name(String);

/// Text [`is_valid_name`] refuses. Its message is the rule alone, for a sentence that
/// says what breaks it, e.g. "Choose a display name of 1 to 80 characters, without
/// control characters."
#[derive(Clone, Copy, Debug, PartialEq, Eq, Error)]
#[error("1 to {MAX_NAME_CHARS} characters, without control characters")]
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

#[cfg(test)]
mod tests {
    use super::Name;

    /// A name read back from storage keeps its text, and the rule still holds.
    #[test]
    fn a_stored_name_keeps_its_text() {
        let stored: Name = serde_json::from_str("\" Alice \"").expect("stored name");
        assert_eq!(stored.as_str(), " Alice ");
        assert_eq!(serde_json::to_string(&stored).expect("json"), "\" Alice \"");
        for refused in ["\" \\t \"", "\"a\\u0000b\""] {
            serde_json::from_str::<Name>(refused).expect_err("should be rejected");
        }
    }
}
