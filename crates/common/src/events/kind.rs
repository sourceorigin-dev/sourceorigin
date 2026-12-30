use super::DomainEvent;
use crate::VocabularyError;
use serde::{Deserialize, Deserializer, Serialize, de::Error};
use std::str::FromStr;

/// The kind a [`DomainEvent`] is stored under, e.g. `signed_in`, to search events
/// by. It parses only from the kinds this release defines.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct EventKind(&'static str);

impl EventKind {
    /// Every kind, in declaration order.
    pub fn all() -> impl Iterator<Item = Self> {
        DomainEvent::KINDS.iter().copied().map(Self)
    }

    /// The kind as it is stored.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        self.0
    }
}

impl FromStr for EventKind {
    type Err = VocabularyError;
    /// Finds the kind stored as `value`, or fails when this release defines none.
    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::all()
            .find(|kind| kind.0 == value)
            .ok_or(VocabularyError {
                vocabulary: "EventKind",
            })
    }
}

impl<'de> Deserialize<'de> for EventKind {
    /// Reads a stored kind as `FromStr` does.
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        String::deserialize(deserializer)?
            .parse()
            .map_err(D::Error::custom)
    }
}
