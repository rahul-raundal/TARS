use std::{fmt, str::FromStr};

use serde::{Deserialize, Serialize};
use uuid::Uuid;

/// The text was not a valid ID.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
#[error("invalid {kind} ID")]
pub struct ParseIdError {
    kind: &'static str,
    source: uuid::Error,
}

macro_rules! define_id {
    ($(#[$doc:meta])* $name:ident, $kind:literal) => {
        $(#[$doc])*
        #[derive(
            Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, Serialize, Deserialize,
        )]
        #[serde(try_from = "String", into = "String")]
        pub struct $name(Uuid);

        impl $name {
            /// Creates a new unique ID. IDs sort by creation time.
            #[expect(
                clippy::new_without_default,
                reason = "a default value should not be a different ID each time"
            )]
            pub fn new() -> Self {
                Self(Uuid::now_v7())
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                self.0.fmt(f)
            }
        }

        impl From<$name> for String {
            fn from(id: $name) -> Self {
                id.to_string()
            }
        }

        impl TryFrom<String> for $name {
            type Error = ParseIdError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                text.parse()
            }
        }

        impl FromStr for $name {
            type Err = ParseIdError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Uuid::parse_str(text)
                    .map(Self)
                    .map_err(|source| ParseIdError { kind: $kind, source })
            }
        }
    };
}

define_id!(
    /// Permanent ID of a page. Links use it, so renaming a page never breaks them.
    PageId,
    "page"
);
define_id!(
    /// Permanent ID of something that a database does on its own.
    AutomationId,
    "automation"
);
define_id!(
    /// Permanent ID of a calendar of another app.
    CalendarId,
    "calendar"
);
define_id!(
    /// Permanent ID of a folder.
    FolderId,
    "folder"
);
define_id!(
    /// Permanent ID of a block inside a page.
    BlockId,
    "block"
);
define_id!(
    /// Permanent ID of blocks that are shown in more than one place.
    SyncId,
    "sync"
);
define_id!(
    /// Permanent ID of a comment, or of a comment with its replies.
    CommentId,
    "comment"
);
define_id!(
    /// Permanent ID of a property of a database.
    PropertyId,
    "property"
);
define_id!(
    /// Permanent ID of a view of a database.
    ViewId,
    "view"
);
define_id!(
    /// Permanent ID of an option of a select, multi-select or status.
    OptionId,
    "option"
);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn id_survives_a_round_trip_through_text() {
        let id = PageId::new();
        assert_eq!(id.to_string().parse(), Ok(id));
    }

    #[test]
    fn ids_sort_in_the_order_they_were_made() {
        let ids: Vec<_> = (0..1_000).map(|_| BlockId::new()).collect();
        assert!(ids.is_sorted_by(|a, b| a < b));
    }

    #[test]
    fn invalid_text_is_an_error() {
        let error = "not an id".parse::<PageId>().unwrap_err();
        assert_eq!(error.to_string(), "invalid page ID");
    }
}
