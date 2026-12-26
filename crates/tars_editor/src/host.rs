//! What the editor needs to know about other pages.

use std::sync::Arc;

use gpui::{App, SharedString};
use jiff::civil::Date;
use tars_core::{Block, BlockId, PageId, PageLink, Tag};

/// A page that a menu offers.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FoundPage {
    pub page: PageId,
    pub title: Arc<str>,
    /// Where it is, such as the name of its folder.
    pub place: SharedString,
}

/// Answers questions about other pages and makes new ones. The owner of the
/// editor provides it, so the editor never needs the notes themselves.
pub trait PageHost {
    /// The day it is where the user is.
    fn today(&self) -> Date;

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
}
