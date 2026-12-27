//! What the editor needs to know about other pages.

use std::{ops::Range, path::PathBuf, rc::Rc, sync::Arc};

use gpui::{AnyView, App, SharedString, Task, Window};
use jiff::civil::{Date, DateTime};
use tars_core::{
    Block, BlockId, Bookmark, FileHash, PageIcon, PageId, PageLink, StoredFile, SyncId, Tag,
};
use tars_data::Layout;

/// A page that a menu offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPage {
    pub page: PageId,
    pub title: Arc<str>,
    /// Where it is, such as the name of its folder.
    pub place: SharedString,
}

/// Where a new file comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewFile {
    Path(PathBuf),
    Bytes {
        name: SharedString,
        bytes: Vec<u8>,
    },
    /// Downloaded from this address.
    Web(Arc<str>),
}

/// Shows or hides something.
pub type Show = Rc<dyn Fn(bool, &mut App)>;

/// A web page that is shown live.
#[derive(Clone)]
pub struct WebPage {
    pub view: AnyView,
    /// Windows draws web pages over everything else, so they are hidden while a
    /// menu is open.
    pub show: Show,
}

/// What a new database starts with.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum NewDatabase {
    Blank(Layout),
    /// The rows of another database, with views of its own.
    Linked(PageId),
    /// The text of a table: the names of its columns, and its lines.
    Filled {
        names: Vec<String>,
        lines: Vec<Vec<String>>,
    },
}

/// What went wrong, in words for the user.
pub type Failure = SharedString;

/// Answers questions about other pages and makes new ones. The owner of the
/// editor provides it, so the editor never needs the notes themselves.
pub trait PageHost {
    /// The day it is where the user is.
    fn today(&self) -> Date;

    /// The time it is where the user is.
    fn now(&self) -> DateTime {
        self.today().at(0, 0, 0, 0)
    }

    /// Pages whose title fits what was typed, best first and without the open
    /// one. With nothing typed, the ones used last.
    fn find_pages(&self, typed: &str, cx: &App) -> Vec<FoundPage>;

    /// The page with exactly this title, ignoring capital letters.
    fn page_titled(&self, title: &str, cx: &App) -> Option<FoundPage>;

    /// `None` if the page doesn't exist.
    fn title(&self, page: PageId, cx: &App) -> Option<Arc<str>>;

    /// Whether a page is inside the open one.
    fn lives_here(&self, page: PageId, cx: &App) -> bool;

    /// Tags in use that start with what was typed.
    fn find_tags(&self, typed: &str, cx: &App) -> Vec<Tag>;

    /// Whether the open page can hold text but no files, pages or databases.
    fn holds_only_text(&self, _: &App) -> bool {
        false
    }

    /// Makes a page with this ID, inside the open one or beside it.
    fn create_page(
        &self,
        page: PageId,
        title: &str,
        blocks: Vec<Block>,
        inside: bool,
        cx: &mut App,
    );

    /// Adds blocks to the end of another page. Returns false if they can't go
    /// there, such as a page that would end up inside itself.
    fn append_blocks(&self, page: PageId, blocks: Vec<Block>, cx: &mut App) -> bool;

    /// A link to a block of the open page.
    fn link_to(&self, block: BlockId) -> Option<PageLink>;

    /// The pages that the open one is inside, outermost first.
    fn pages_around(&self, _: &App) -> Vec<FoundPage> {
        Vec::new()
    }

    fn icon(&self, _: PageId, _: &App) -> Option<PageIcon> {
        None
    }

    /// How many other pages show a synced block.
    fn synced_elsewhere(&self, _: SyncId, _: &App) -> usize {
        0
    }

    // Databases

    fn is_database(&self, _: PageId, _: &App) -> bool {
        false
    }

    /// Databases whose name fits what was typed.
    fn find_databases(&self, _: &str, _: &App) -> Vec<FoundPage> {
        Vec::new()
    }

    /// Makes a database with this ID inside the open page.
    fn create_database(&self, _: PageId, _: NewDatabase, _: &mut App) {}

    /// Shows a whole database inside the open page.
    fn inline_view(&self, _: PageId, _: &mut Window, _: &mut App) -> Option<AnyView> {
        None
    }

    // Files

    /// Where a stored file is.
    fn file_path(&self, _: &FileHash) -> Option<PathBuf> {
        None
    }

    /// Keeps a copy of a file with the notes.
    fn add_file(&self, _: NewFile, _: &mut App) -> Task<Result<StoredFile, Failure>> {
        Task::ready(Err("Files can't be added here.".into()))
    }

    /// Opens a file with the app that Windows uses for it.
    fn open_file(&self, _: &StoredFile, _: &mut App) {}

    /// Asks where to save a copy of a file.
    fn save_file(&self, _: &StoredFile, _: &mut App) {}

    /// Emoji that the user made, whose name fits what was typed.
    fn find_emoji(&self, _: &str, _: &App) -> Vec<(Arc<str>, FileHash)> {
        Vec::new()
    }

    // Spelling

    /// The words of a text that no dictionary has.
    fn check_spelling(&self, _: &str, _: &mut App) -> Task<Vec<Range<usize>>> {
        Task::ready(Vec::new())
    }

    /// Words that the user may have meant, the likeliest first.
    fn spelling_suggestions(&self, _: &str, _: &mut App) -> Task<Vec<String>> {
        Task::ready(Vec::new())
    }

    /// Accepts a word, for good or until Tars closes.
    fn learn_word(&self, _: &str, _for_good: bool, _: &mut App) {}

    // The web

    /// Reads what a web page says about itself.
    fn read_web_page(&self, _: &str, _: &mut App) -> Task<Result<Bookmark, Failure>> {
        Task::ready(Err("Web pages can't be read here.".into()))
    }

    /// Opens a web page to show it inside the page.
    fn show_web_page(&self, _: &str, _: &mut Window, _: &mut App) -> Result<WebPage, Failure> {
        Err("Web pages can't be shown here.".into())
    }
}
