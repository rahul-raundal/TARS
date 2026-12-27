use std::{cmp::Reverse, sync::Arc};

use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::{Checklist, Color, FileHash, FolderId, PageId, SmartRules, Tag};

/// What the notes list needs to know about a note, without its content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NoteSummary {
    pub id: PageId,
    /// `None` means the note is in the built-in Notes folder, or in a page.
    pub folder: Option<FolderId>,
    /// The page that this one is inside.
    pub parent: Option<PageId>,
    pub title: String,
    pub preview: String,
    pub created_at: Timestamp,
    pub edited_at: Timestamp,
    /// Set while the note is in Recently Deleted.
    pub deleted_at: Option<Timestamp>,
    pub pinned: bool,
    pub look: PageLook,
    /// Whether the page is protected from accidental edits.
    pub locked: bool,
    /// Whether its content is encrypted with the user's password.
    pub sealed: bool,
    /// Set while it is only found by links and in the archive.
    pub archived_at: Option<Timestamp>,
    /// Its place among the favourites, if it is one.
    pub favorite: Option<i64>,
    pub opened_at: Option<Timestamp>,
    /// Whether it is only there to make other pages from.
    pub is_template: bool,
    pub tags: Vec<Tag>,
    pub checklist: Checklist,
    pub icon: Option<PageIcon>,
    pub cover: Option<Cover>,
    /// The first picture in the note.
    pub thumbnail: Option<FileHash>,
}

/// The small picture beside a page's title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PageIcon {
    Emoji(Arc<str>),
    /// One of the icons that come with Tars, by its name.
    Symbol {
        name: Arc<str>,
        color: Option<Color>,
    },
    Image(FileHash),
}

/// The wide picture above a page's title.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Cover {
    pub picture: CoverPicture,
    /// Which part of a tall picture is shown, in thousandths from the top.
    #[serde(default)]
    pub position: u16,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoverPicture {
    /// One of the colours that come with Tars, by its number.
    Gradient(u8),
    Image(FileHash),
}

/// How a page is shown. It does not change the text.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct PageLook {
    pub font: PageFont,
    pub small_text: bool,
    pub full_width: bool,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum PageFont {
    #[default]
    Default,
    Serif,
    Mono,
}

impl PageFont {
    pub const ALL: [Self; 3] = [Self::Default, Self::Serif, Self::Mono];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Default => "Default",
            Self::Serif => "Serif",
            Self::Mono => "Mono",
        }
    }
}

impl NoteSummary {
    pub fn new(folder: Option<FolderId>) -> Self {
        let now = now();
        Self {
            id: PageId::new(),
            folder,
            parent: None,
            title: String::new(),
            preview: String::new(),
            created_at: now,
            edited_at: now,
            deleted_at: None,
            pinned: false,
            look: PageLook::default(),
            locked: false,
            sealed: false,
            archived_at: None,
            favorite: None,
            opened_at: None,
            is_template: false,
            tags: Vec::new(),
            checklist: Checklist::None,
            icon: None,
            cover: None,
            thumbnail: None,
        }
    }

    /// Whether it is neither in Recently Deleted nor in the archive.
    pub const fn is_listed(&self) -> bool {
        self.deleted_at.is_none() && self.archived_at.is_none()
    }

    /// The title, or what to call a note without one.
    pub fn display_title(&self) -> &str {
        match self.title.trim() {
            "" => "New Note",
            title => title,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Folder {
    pub id: FolderId,
    pub parent: Option<FolderId>,
    pub name: String,
    /// Order among folders with the same parent.
    pub position: i64,
    /// `None` uses the order chosen in settings.
    pub sort: Option<NoteSort>,
    /// Set for a smart folder. It holds no notes of its own.
    pub rules: Option<SmartRules>,
}

/// Order of the notes list. Pinned notes always come first.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NoteSort {
    #[default]
    Edited,
    Created,
    Title,
}

impl NoteSort {
    pub const ALL: [Self; 3] = [Self::Edited, Self::Created, Self::Title];

    /// Puts pinned notes first, then sorts the rest.
    pub fn apply(self, notes: &mut [&NoteSummary]) {
        match self {
            Self::Edited => notes.sort_by_key(|note| Reverse(note.edited_at)),
            Self::Created => notes.sort_by_key(|note| Reverse(note.created_at)),
            Self::Title => notes.sort_by_cached_key(|note| note.title.to_lowercase()),
        }
        notes.sort_by_key(|note| !note.pinned);
    }

    /// The date this order is about. Sorting by title has none.
    pub fn date(self, note: &NoteSummary) -> Option<Timestamp> {
        match self {
            Self::Edited => Some(note.edited_at),
            Self::Created => Some(note.created_at),
            Self::Title => None,
        }
    }
}

/// Whether `folder` is `ancestor` or anywhere inside it.
pub fn is_inside(folders: &[Folder], folder: FolderId, ancestor: FolderId) -> bool {
    let mut current = Some(folder);
    // Bounded by the number of folders, in case damaged data contains a loop.
    for _ in 0..=folders.len() {
        match current {
            Some(id) if id == ancestor => return true,
            Some(id) => current = folders.iter().find(|f| f.id == id).and_then(|f| f.parent),
            None => return false,
        }
    }
    false
}

/// The time now, in the millisecond precision that the database stores.
pub fn now() -> Timestamp {
    let now = Timestamp::now();
    Timestamp::from_millisecond(now.as_millisecond()).unwrap_or(now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(title: &str, edited: i64, pinned: bool) -> NoteSummary {
        NoteSummary {
            title: title.into(),
            edited_at: Timestamp::from_second(edited).unwrap(),
            pinned,
            ..NoteSummary::new(None)
        }
    }

    fn titles(sort: NoteSort, notes: &[NoteSummary]) -> Vec<&str> {
        let mut notes: Vec<_> = notes.iter().collect();
        sort.apply(&mut notes);
        notes.iter().map(|note| note.title.as_str()).collect()
    }

    #[test]
    fn pinned_notes_come_first_in_every_order() {
        let notes = [note("b", 3, false), note("C", 1, true), note("a", 2, false)];
        assert_eq!(titles(NoteSort::Edited, &notes), ["C", "b", "a"]);
        assert_eq!(titles(NoteSort::Title, &notes), ["C", "a", "b"]);
    }

    #[test]
    fn nested_folders_are_inside_their_ancestors() {
        let folder = |parent| Folder {
            id: FolderId::new(),
            parent,
            name: String::new(),
            position: 0,
            sort: None,
            rules: None,
        };
        let top = folder(None);
        let middle = folder(Some(top.id));
        let bottom = folder(Some(middle.id));
        let folders = [top.clone(), middle, bottom.clone()];
        assert!(is_inside(&folders, bottom.id, top.id));
        assert!(is_inside(&folders, top.id, top.id));
        assert!(!is_inside(&folders, top.id, bottom.id));
    }
}
