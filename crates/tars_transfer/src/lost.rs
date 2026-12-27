//! What a format can't keep.

use std::{cell::RefCell, collections::BTreeMap};

/// Something in a note that is not in the exported file, or looks different
/// there.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Lost {
    Colors,
    Columns,
    Indents,
    Synced,
    Buttons,
    Comments,
    Contents,
    MergedCells,
    TableLook,
    PictureLook,
    Bookmarks,
    Reminders,
    DateMentions,
    CustomEmoji,
    PageLinks,
    EmptyLines,
    IconsAndCovers,
    Views,
    MissingFiles,
    Unknown,
}

impl Lost {
    /// A sentence for the user.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Colors => "Colours were left out",
            Self::Columns => "Columns are written one after the other",
            Self::Indents => "Blocks inside a paragraph are written below it",
            Self::Synced => "Synced blocks are ordinary text",
            Self::Buttons => "Buttons were left out",
            Self::Comments => "Comments were left out",
            Self::Contents => "Tables of contents and breadcrumbs were left out",
            Self::MergedCells => "Merged table cells are separate cells",
            Self::TableLook => "The first column of a table is not marked as a header",
            Self::PictureLook => "The size, shape and crop of pictures were left out",
            Self::Bookmarks => "Bookmarks and embeds are links",
            Self::Reminders => "Reminders were left out",
            Self::DateMentions => "Dates in the text are ordinary text",
            Self::CustomEmoji => "Your own emoji are written by name",
            Self::PageLinks => "Links to pages that are not in this export are ordinary text",
            Self::EmptyLines => "Empty lines were left out",
            Self::IconsAndCovers => "Icons and covers of pages were left out",
            Self::Views => {
                "Databases keep their rows and values, but not their views, formulas, relations \
                 and automations"
            }
            Self::MissingFiles => "Files that are missing on this computer were left out",
            Self::Unknown => "Blocks from a newer version of Tars were left out",
        }
    }
}

/// Counts what is lost while pages are written.
#[derive(Debug, Default)]
pub(crate) struct Losses(RefCell<BTreeMap<Lost, usize>>);

impl Losses {
    pub(crate) fn add(&self, lost: Lost) {
        self.add_many(lost, 1);
    }

    pub(crate) fn add_many(&self, lost: Lost, count: usize) {
        if count > 0 {
            *self.0.borrow_mut().entry(lost).or_default() += count;
        }
    }

    pub(crate) fn into_list(self) -> Vec<(Lost, usize)> {
        self.0.into_inner().into_iter().collect()
    }
}
