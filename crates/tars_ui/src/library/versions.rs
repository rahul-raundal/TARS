//! Old versions of pages, their comments, and the archive.

use gpui::{Context, EntityId};
use tars_core::{Block, Comments, PageId, now};
use tars_store::{PageVersion, Result};

use super::{Library, LibraryEvent};

impl Library {
    // Versions

    pub(crate) fn versions(
        &self,
        page: PageId,
    ) -> impl Future<Output = Result<Vec<PageVersion>>> + Send + use<> {
        self.store.run(move |database| database.versions(page))
    }

    pub(crate) fn version_blocks(
        &self,
        page: PageId,
        version: i64,
    ) -> impl Future<Output = Result<Vec<Block>>> + Send + use<> {
        self.store
            .run(move |database| database.version_blocks(page, version))
    }

    /// Keeps what a page says now, before an old version takes its place.
    pub(crate) fn keep_version(&self, page: PageId, cx: &mut Context<Self>) {
        self.write(cx, move |database| database.keep_version(page));
    }

    // Comments

    pub(crate) fn comments(
        &self,
        page: PageId,
    ) -> impl Future<Output = Result<Comments>> + Send + use<> {
        self.store.run(move |database| database.comments(page))
    }

    pub(crate) fn save_comments(
        &self,
        page: PageId,
        comments: Comments,
        by: EntityId,
        cx: &mut Context<Self>,
    ) {
        self.write(cx, move |database| database.save_comments(page, &comments));
        cx.emit(LibraryEvent::CommentsChanged { page, by });
    }

    // The archive

    /// Takes a page, and the pages inside it, out of every list. Links to it
    /// still work.
    pub(crate) fn archive(&mut self, page: PageId, cx: &mut Context<Self>) {
        self.archive_all(&[page], cx);
    }

    pub(crate) fn archive_all(&mut self, pages: &[PageId], cx: &mut Context<Self>) {
        if pages.is_empty() {
            return;
        }
        let time = now();
        self.change_notes(&self.with_descendants_of(pages), cx, |note| {
            note.archived_at.get_or_insert(time);
        });
    }

    /// Brings back a page, and the pages inside it that were archived with it.
    pub(crate) fn unarchive(&mut self, page: PageId, cx: &mut Context<Self>) {
        let Some(time) = self.note(page).and_then(|note| note.archived_at) else {
            return;
        };
        let mut together = self.with_descendants(page);
        together.retain(|page| {
            self.note(*page)
                .is_some_and(|note| note.archived_at == Some(time))
        });
        self.change_notes(&together, cx, |note| note.archived_at = None);
    }

    pub(crate) fn has_archive(&self) -> bool {
        let mut notes = self.notes.values();
        notes.any(|note| self.contains(&super::Source::Archive, note))
    }
}
