use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    ops::Range,
    path::PathBuf,
    rc::Rc,
    sync::Arc,
};

use gpui::{AnyView, App, AppContext as _, Entity, Task, Window};
use jiff::civil::Date;
use tars_core::{
    Block, BlockId, Bookmark, FileHash, NoteSummary, PageIcon, PageId, PageLink, StoredFile,
    SyncId, Tag,
};
use tars_data::Schema;
use tars_editor::{Failure, FoundPage, NewDatabase, NewFile, PageHost, WebPage};
use tars_store::Files;

use crate::{
    database::{DatabaseView, Opener, Place},
    dates, desktop,
    library::{Library, files},
    web_view,
};

const PAGES_IN_MENU: usize = 8;
const TAGS_IN_MENU: usize = 8;

/// Tells the editor about the other notes.
pub(crate) struct LibraryHost {
    pub library: Entity<Library>,
    /// The page in the editor.
    pub page: Rc<Cell<Option<PageId>>>,
    /// Kept here too, as the editor asks for paths while the library is busy.
    pub files: Files,
    pub databases: Databases,
    /// Opens the rows of the databases inside the page.
    pub opener: Opener,
}

/// The databases between the blocks of a page, kept while it is open.
pub(crate) type Databases = Rc<RefCell<HashMap<PageId, Entity<DatabaseView>>>>;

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

    fn find_databases(&self, typed: &str, cx: &App) -> Vec<FoundPage> {
        let library = self.library.read(cx);
        let databases = library.databases_titled(typed).into_iter();
        databases
            .take(PAGES_IN_MENU)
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

    fn find_emoji(&self, typed: &str, cx: &App) -> Vec<(Arc<str>, FileHash)> {
        self.library.read(cx).emoji_like(typed)
    }

    fn check_spelling(&self, text: &str, cx: &mut App) -> Task<Vec<Range<usize>>> {
        let Some(desktop) = desktop::desktop(cx) else {
            return Task::ready(Vec::new());
        };
        let wrong = desktop.check_spelling(text.to_owned());
        // Without an answer, the checker has stopped.
        cx.background_spawn(async move { wrong.await.unwrap_or_default() })
    }

    fn spelling_suggestions(&self, word: &str, cx: &mut App) -> Task<Vec<String>> {
        let Some(desktop) = desktop::desktop(cx) else {
            return Task::ready(Vec::new());
        };
        let words = desktop.spelling_suggestions(word.to_owned());
        cx.background_spawn(async move { words.await.unwrap_or_default() })
    }

    fn learn_word(&self, word: &str, for_good: bool, cx: &mut App) {
        if let Some(desktop) = desktop::desktop(cx) {
            desktop.learn_word(word.to_owned(), for_good);
        }
    }

    fn now(&self) -> jiff::civil::DateTime {
        dates::now_here()
    }

    fn holds_only_text(&self, cx: &App) -> bool {
        let library = self.library.read(cx);
        self.page.get().is_some_and(|page| library.is_sealed(page))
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

    fn is_database(&self, page: PageId, cx: &App) -> bool {
        self.library.read(cx).is_database(page)
    }

    fn create_database(&self, page: PageId, new: NewDatabase, cx: &mut App) {
        let note = NoteSummary {
            id: page,
            parent: self.page.get(),
            ..NoteSummary::new(None)
        };
        self.library.update(cx, |library, cx| {
            library.create_page(note, Vec::new(), cx);
            match new {
                NewDatabase::Blank(layout) => {
                    library.turn_into_database(page, Schema::new(layout), cx);
                }
                NewDatabase::Filled { names, lines } => {
                    library.fill_database(page, &names, lines, cx);
                }
                NewDatabase::Linked(source) => library.link_database(page, source, cx),
            }
        });
    }

    fn inline_view(&self, page: PageId, window: &mut Window, cx: &mut App) -> Option<AnyView> {
        let known = self.databases.borrow().get(&page).cloned();
        if let Some(view) = known {
            return Some(view.into());
        }
        if !self.library.read(cx).is_database(page) {
            return None;
        }
        let (library, opener) = (self.library.clone(), self.opener.clone());
        let view = cx.new(|cx| DatabaseView::new(library, page, Place::Inline, opener, window, cx));
        self.databases.borrow_mut().insert(page, view.clone());
        Some(view.into())
    }

    fn link_to(&self, block: BlockId) -> Option<PageLink> {
        Some(PageLink {
            page: self.page.get()?,
            block: Some(block),
        })
    }

    fn pages_around(&self, cx: &App) -> Vec<FoundPage> {
        let library = self.library.read(cx);
        let Some(page) = self.page.get().and_then(|page| library.note(page)) else {
            return Vec::new();
        };
        library
            .ancestors(page.id)
            .into_iter()
            .chain([page])
            .map(|note| found(library, note))
            .collect()
    }

    fn icon(&self, page: PageId, cx: &App) -> Option<PageIcon> {
        self.library.read(cx).note(page)?.icon.clone()
    }

    fn synced_elsewhere(&self, sync: SyncId, cx: &App) -> usize {
        self.library
            .read(cx)
            .synced_elsewhere(sync, self.page.get())
    }

    fn file_path(&self, hash: &FileHash) -> Option<PathBuf> {
        Some(self.files.path(hash))
    }

    fn add_file(&self, file: NewFile, cx: &mut App) -> Task<Result<StoredFile, Failure>> {
        if self.holds_only_text(cx) {
            return Task::ready(Err("Locked notes can't hold files.".into()));
        }
        self.library
            .update(cx, |library, cx| library.add_file(file, cx))
    }

    fn open_file(&self, file: &StoredFile, cx: &mut App) {
        files::open_file(&self.library, file, cx);
    }

    fn save_file(&self, file: &StoredFile, cx: &mut App) {
        files::save_file(&self.library, file, cx);
    }

    fn read_web_page(&self, url: &str, cx: &mut App) -> Task<Result<Bookmark, Failure>> {
        self.library
            .update(cx, |library, cx| library.read_web_page(url.to_owned(), cx))
    }

    fn show_web_page(
        &self,
        url: &str,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<WebPage, Failure> {
        web_view::open(&self.library, url, window, cx)
    }
}
