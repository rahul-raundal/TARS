use std::{cell::Cell, rc::Rc, sync::Arc};

use gpui::{App, Entity};
use jiff::civil::Date;
use tars_core::{Block, BlockId, NoteSummary, PageId, PageLink, Tag};
use tars_editor::{FoundPage, PageHost};

use crate::{dates, library::Library};

const PAGES_IN_MENU: usize = 8;
const TAGS_IN_MENU: usize = 8;

/// Tells the editor about the other notes.
pub(crate) struct LibraryHost {
    pub library: Entity<Library>,
    /// The page in the editor.
    pub page: Rc<Cell<Option<PageId>>>,
}

fn found(library: &Library, note: &NoteSummary) -> FoundPage {
    FoundPage {
        page: note.id,
        title: note.display_title().into(),
        place: library.place_name(note),
    }
}

impl PageHost for LibraryHost {
    fn today(&self) -> Date {
        dates::today()
    }

    fn find_pages(&self, typed: &str, cx: &App) -> Vec<FoundPage> {
        let library = self.library.read(cx);
        library
            .pages_titled(typed, self.page.get(), PAGES_IN_MENU)
            .into_iter()
            .map(|note| found(library, note))
            .collect()
    }

    fn page_titled(&self, title: &str, cx: &App) -> Option<FoundPage> {
        let library = self.library.read(cx);
        Some(found(library, library.page_titled(title)?))
    }

    fn title(&self, page: PageId, cx: &App) -> Option<Arc<str>> {
        self.library.read(cx).title(page)
    }

    fn lives_here(&self, page: PageId, cx: &App) -> bool {
        self.library
            .read(cx)
            .note(page)
            // A page that was just added may not be known yet.
            .is_none_or(|note| note.parent == self.page.get())
    }

    fn find_tags(&self, typed: &str, cx: &App) -> Vec<Tag> {
        let mut tags = self.library.read(cx).tags_like(typed);
        tags.truncate(TAGS_IN_MENU);
        tags
    }

    fn create_page(
        &self,
        page: PageId,
        title: &str,
        blocks: Vec<Block>,
        inside: bool,
        cx: &mut App,
    ) {
        let open = self.page.get();
        self.library.update(cx, |library, cx| {
            let folder = open.and_then(|open| library.folder_of(open));
            let note = NoteSummary {
                id: page,
                title: title.to_owned(),
                parent: open.filter(|_| inside),
                ..NoteSummary::new(folder.filter(|_| !inside))
            };
            library.create_page(note, blocks, cx);
        });
    }

    fn append_blocks(&self, page: PageId, blocks: Vec<Block>, cx: &mut App) -> bool {
        self.library
            .update(cx, |library, cx| library.append_blocks(page, blocks, cx))
    }

    fn link_to(&self, block: BlockId) -> Option<PageLink> {
        Some(PageLink {
            page: self.page.get()?,
            block: Some(block),
        })
    }
}
