//! Links between pages, pages inside pages, favourites and search.

use std::{
    cmp::Reverse,
    collections::{BTreeSet, HashMap, HashSet},
    sync::Arc,
};

use gpui::{Context, SharedString};
use tars_core::{
    Block, BlockId, BlockKind, DateRange, Days, FolderId, Having, LinkKind, MediaKind, NoteSummary,
    OutgoingLink, PageFacts, PageFile, PageFileKind, PageId, SearchWords, SyncRole, now,
};
use tars_store::{Result, SearchHit, SearchQuery};

use super::{Library, LibraryEvent, Source};
use crate::dates;

/// Which pages a search looks at.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub(crate) struct SearchFilter {
    /// `None` looks everywhere except in Recently Deleted.
    pub place: Option<Source>,
    pub created: Option<DateRange>,
    pub edited: Option<DateRange>,
    pub kind: Option<NoteKind>,
    /// What was asked for in everyday words, on top of the rest.
    pub words: SearchWords,
}

/// Searches that Tars suggests.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum NoteKind {
    Checklists,
    UntickedToDos,
    Links,
    Tags,
    Attachments,
    Locked,
}

impl From<Having> for NoteKind {
    fn from(having: Having) -> Self {
        match having {
            Having::Checklists => Self::Checklists,
            Having::UntickedToDos => Self::UntickedToDos,
            Having::Links => Self::Links,
            Having::Tags => Self::Tags,
            Having::Attachments => Self::Attachments,
            Having::Lock => Self::Locked,
        }
    }
}

impl NoteKind {
    pub(crate) const ALL: [Self; 6] = [
        Self::Checklists,
        Self::UntickedToDos,
        Self::Links,
        Self::Tags,
        Self::Attachments,
        Self::Locked,
    ];

    pub(crate) const fn label(self) -> &'static str {
        match self {
            Self::Checklists => "Notes with checklists",
            Self::UntickedToDos => "Notes with unticked to-dos",
            Self::Links => "Notes with links to other notes",
            Self::Tags => "Notes with tags",
            Self::Attachments => "Notes with attachments",
            Self::Locked => "Locked notes",
        }
    }
}

impl Library {
    // Links

    /// Takes in what a page now contains. Returns whether anything changed.
    pub(super) fn set_facts(&mut self, page: PageId, facts: PageFacts) -> bool {
        let Some(note) = self.notes.get_mut(&page) else {
            return false;
        };
        let thumbnail = facts.thumbnail();
        let mut changed = note.tags != facts.tags
            || note.checklist != facts.checklist
            || note.thumbnail.as_ref() != thumbnail;
        note.thumbnail = thumbnail.cloned();
        note.tags = facts.tags;
        note.checklist = facts.checklist;
        changed |= self.set_links(page, facts.links);
        let is_pdf = |file: &PageFile| file.kind == PageFileKind::Media(MediaKind::Pdf);
        let has_pdf = facts.files.iter().any(is_pdf);
        let old = self.files.insert(page, facts.files);
        if old.as_ref() != self.files.get(&page) {
            changed = true;
            if has_pdf {
                self.pdf_reading.again();
            }
        }
        self.synced.insert(page, facts.synced);
        changed
    }

    pub(super) fn set_links(&mut self, from: PageId, links: Vec<OutgoingLink>) -> bool {
        let old = self.links.get(&from).map_or(&[][..], Vec::as_slice);
        if old == links {
            return false;
        }
        for to in targets(old) {
            if let Some(sources) = self.linked_from.get_mut(&to) {
                sources.remove(&from);
            }
        }
        for to in targets(&links) {
            self.linked_from.entry(to).or_default().insert(from);
        }
        self.links.insert(from, links);
        true
    }

    /// The pages that link to `page`, last edited first. A page that only holds
    /// it, or itself, is not one of them.
    pub(crate) fn backlinks(&self, page: PageId) -> Vec<&NoteSummary> {
        let sources = self.linked_from.get(&page).into_iter().flatten();
        let mut notes: Vec<_> = sources
            .filter(|from| **from != page)
            .filter_map(|from| self.notes.get(from))
            .filter(|note| note.is_listed() && !note.is_template)
            .collect();
        notes.sort_by_key(|note| Reverse(note.edited_at));
        notes
    }

    // Pages inside pages

    /// A page and every page inside it, at any depth.
    pub(super) fn with_descendants(&self, page: PageId) -> Vec<PageId> {
        self.with_descendants_of(&[page])
    }

    pub(super) fn with_descendants_of(&self, pages: &[PageId]) -> Vec<PageId> {
        let mut children: HashMap<PageId, Vec<PageId>> = HashMap::new();
        for note in self.notes.values() {
            if let Some(parent) = note.parent {
                children.entry(parent).or_default().push(note.id);
            }
        }
        let mut found = Vec::new();
        let mut next = pages.to_vec();
        while let Some(page) = next.pop() {
            found.push(page);
            // Taken out, as damaged data could have a page inside itself.
            next.extend(children.remove(&page).unwrap_or_default());
        }
        found.sort_unstable();
        found.dedup();
        found
    }

    /// The pages that a page is inside, outermost first.
    pub(crate) fn ancestors(&self, page: PageId) -> Vec<&NoteSummary> {
        let mut found: Vec<&NoteSummary> = Vec::new();
        let mut parent = self.note(page).and_then(|note| note.parent);
        while let Some(note) = parent.and_then(|id| self.note(id)) {
            if note.id == page || found.iter().any(|other| other.id == note.id) {
                break;
            }
            found.push(note);
            parent = note.parent;
        }
        found.reverse();
        found
    }

    fn is_inside(&self, page: PageId, outer: PageId) -> bool {
        page == outer || self.ancestors(page).iter().any(|note| note.id == outer)
    }

    pub(crate) fn create_page(
        &mut self,
        mut note: NoteSummary,
        blocks: Vec<Block>,
        cx: &mut Context<Self>,
    ) {
        let page = note.id;
        let blocks = if blocks.is_empty() {
            vec![Block::paragraph("")]
        } else {
            blocks
        };
        let facts = PageFacts::new(&blocks);
        note.preview = tars_core::preview(&blocks);
        note.tags.clone_from(&facts.tags);
        note.checklist = facts.checklist;
        note.thumbnail = facts.thumbnail().cloned();
        self.notes.insert(page, note.clone());
        self.set_facts(page, facts);
        self.write_note(note, blocks, cx);
        self.adopt_pages(page, cx);
        cx.notify();
    }

    /// Puts the pages that live in a page's blocks inside that page.
    fn adopt_pages(&mut self, page: PageId, cx: &mut Context<Self>) {
        let inside: Vec<_> = self
            .links
            .get(&page)
            .into_iter()
            .flatten()
            .filter(|link| link.kind == LinkKind::SubPage)
            .filter_map(|link| Some(link.to?.page))
            .collect();
        for child in inside {
            self.adopt_page(child, page, cx);
        }
    }

    /// Puts `child` inside `page`, and out of Recently Deleted.
    pub(crate) fn adopt_page(&mut self, child: PageId, page: PageId, cx: &mut Context<Self>) {
        let is_there = self
            .note(child)
            .is_none_or(|note| note.parent == Some(page) && note.deleted_at.is_none());
        if is_there || self.is_sealed(page) || self.is_inside(page, child) {
            return;
        }
        self.restore_note(child, cx);
        self.change_note(child, cx, |note| {
            note.parent = Some(page);
            note.folder = None;
        });
    }

    /// Adds blocks to the end of a page. Returns false if a page in them would
    /// end up inside itself.
    pub(crate) fn append_blocks(
        &mut self,
        page: PageId,
        blocks: Vec<Block>,
        cx: &mut Context<Self>,
    ) -> bool {
        let inside: Vec<_> = blocks.iter().filter_map(Block::sub_page).collect();
        // What is inside a database are its rows.
        if self.note(page).is_none_or(|note| note.sealed)
            || self.is_database(page)
            || inside.iter().any(|child| self.is_inside(page, *child))
        {
            return false;
        }
        for child in inside {
            self.adopt_page(child, page, cx);
        }
        if let Some(note) = self.notes.get_mut(&page) {
            note.edited_at = now();
        }
        let Some(note) = self.notes.get(&page).cloned() else {
            return false;
        };
        let added = self.store.run(move |database| {
            database.save_note_details(&note)?;
            database.append_blocks(note.id, blocks)
        });
        cx.spawn(async move |this, cx| {
            let added = added.await;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| match added {
                Ok(facts) => {
                    this.set_facts(page, facts);
                    cx.emit(LibraryEvent::ContentChanged { page, by: None });
                    cx.notify();
                }
                Err(error) => {
                    tracing::error!(
                        error = &error as &dyn std::error::Error,
                        "could not move blocks"
                    );
                    cx.emit(LibraryEvent::SaveFailed);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
        true
    }

    // Finding pages

    /// Where a page is, in a few words.
    pub(crate) fn place_name(&self, note: &NoteSummary) -> SharedString {
        if note.deleted_at.is_some() {
            return "Recently Deleted".into();
        }
        if note.archived_at.is_some() {
            return "Archive".into();
        }
        if let Some(parent) = note.parent.and_then(|parent| self.note(parent)) {
            return parent.display_title().to_owned().into();
        }
        note.folder
            .and_then(|folder| self.folder(folder))
            .map_or_else(|| "Notes".into(), |folder| folder.name.clone().into())
    }

    /// Pages by title, best first. With nothing typed, the ones used last.
    pub(crate) fn pages_titled(
        &self,
        typed: &str,
        without: Option<PageId>,
        limit: usize,
    ) -> Vec<&NoteSummary> {
        let typed = typed.trim().to_lowercase();
        let mut found: Vec<_> = self
            .notes
            .values()
            .filter(|note| note.is_listed() && !note.is_template)
            .filter(|note| Some(note.id) != without)
            .filter_map(|note| Some((title_rank(note.display_title(), &typed)?, note)))
            .collect();
        found.sort_by_key(|(rank, note)| (*rank, Reverse(last_used(note))));
        found.truncate(limit);
        found.into_iter().map(|(_, note)| note).collect()
    }

    pub(crate) fn page_titled(&self, title: &str) -> Option<&NoteSummary> {
        let title = title.trim().to_lowercase();
        self.notes
            .values()
            .filter(|note| note.is_listed() && !note.is_template)
            .filter(|note| note.title.trim().to_lowercase() == title)
            .max_by_key(|note| last_used(note))
    }

    fn fits(&self, note: &NoteSummary, filter: &SearchFilter) -> bool {
        let is_there = match &filter.place {
            Some(source) => self.contains(source, note),
            // Rows of databases are found too.
            None => note.is_listed() && !note.is_template,
        };
        let in_range = |range: Option<DateRange>, time| {
            range.is_none_or(|range| range.contains(dates::local_date(time), dates::today()))
        };
        let in_days = |days: Option<Days>, time| {
            days.is_none_or(|days| days.contains(dates::local_date(time)))
        };
        is_there
            && in_range(filter.created, note.created_at)
            && in_range(filter.edited, note.edited_at)
            && in_days(filter.words.created, note.created_at)
            && in_days(filter.words.edited, note.edited_at)
            && [filter.kind, filter.words.having.map(NoteKind::from)]
                .into_iter()
                .flatten()
                .all(|kind| self.is_kind(note, kind))
    }

    fn is_kind(&self, note: &NoteSummary, kind: NoteKind) -> bool {
        match kind {
            NoteKind::Checklists => note.checklist != tars_core::Checklist::None,
            NoteKind::UntickedToDos => note.checklist == tars_core::Checklist::Unfinished,
            NoteKind::Links => self
                .links
                .get(&note.id)
                .is_some_and(|links| links.iter().any(|link| link.to.is_some())),
            NoteKind::Tags => !note.tags.is_empty(),
            NoteKind::Attachments => self.files.get(&note.id).is_some_and(|files| {
                files
                    .iter()
                    .any(|file| matches!(file.kind, PageFileKind::Media(_)))
            }),
            NoteKind::Locked => note.locked || note.sealed,
        }
    }

    /// The pages that fit a filter, last used first.
    pub(crate) fn recent(&self, filter: &SearchFilter, limit: usize) -> Vec<&NoteSummary> {
        let mut notes: Vec<_> = self
            .notes
            .values()
            .filter(|note| self.fits(note, filter))
            .collect();
        notes.sort_by_key(|note| Reverse(last_used(note)));
        notes.truncate(limit);
        notes
    }

    pub(crate) fn search(
        &self,
        query: SearchQuery,
        filter: &SearchFilter,
    ) -> impl Future<Output = Result<Vec<SearchHit>>> + Send + use<> {
        let pages: HashSet<_> = self
            .notes
            .values()
            .filter(|note| self.fits(note, filter))
            .map(|note| note.id)
            .collect();
        self.store
            .run(move |database| database.search(&query, |page| pages.contains(&page)))
    }

    /// The first lines of some pages, for the gallery.
    pub(crate) fn excerpts(
        &self,
        pages: Vec<PageId>,
        characters: usize,
    ) -> impl Future<Output = Result<Vec<(PageId, String)>>> + Send + use<> {
        self.store.run(move |database| {
            pages
                .into_iter()
                .map(|page| Ok((page, database.excerpt(page, characters)?)))
                .collect()
        })
    }

    // Details of a page

    pub(crate) fn toggle_lock(&mut self, page: PageId, cx: &mut Context<Self>) {
        self.change_note(page, cx, |note| note.locked = !note.locked);
    }

    /// Remembers when a page was last opened.
    pub(crate) fn opened(&mut self, page: PageId, cx: &mut Context<Self>) {
        self.change_note(page, cx, |note| note.opened_at = Some(now()));
    }

    pub(crate) fn favorites(&self) -> Vec<&NoteSummary> {
        let mut notes: Vec<_> = self
            .notes
            .values()
            .filter(|note| note.favorite.is_some() && note.is_listed())
            .collect();
        notes.sort_by_key(|note| note.favorite);
        notes
    }

    pub(crate) fn toggle_favorite(&mut self, page: PageId, cx: &mut Context<Self>) {
        let last = self.notes.values().filter_map(|note| note.favorite).max();
        self.change_note(page, cx, |note| {
            note.favorite = match note.favorite {
                Some(_) => None,
                None => Some(last.map_or(0, |last| last.saturating_add(1))),
            };
        });
    }

    /// Copies the blocks of a page for another one.
    pub(super) fn copied(mut blocks: Vec<Block>) -> Vec<Block> {
        for block in &mut blocks {
            block.id = BlockId::new();
            block.link_sub_page();
            // There is only one original.
            if let BlockKind::Synced { role, .. } = &mut block.kind {
                *role = SyncRole::Copy;
            }
        }
        blocks
    }

    /// The folder that new pages beside this one go in.
    pub(crate) fn folder_of(&self, page: PageId) -> Option<FolderId> {
        self.note(page)?.folder
    }

    pub(crate) fn title(&self, page: PageId) -> Option<Arc<str>> {
        Some(self.note(page)?.display_title().into())
    }
}

/// The pages that a page mentions or links to.
fn targets(links: &[OutgoingLink]) -> BTreeSet<PageId> {
    links
        .iter()
        .filter(|link| link.kind != LinkKind::SubPage)
        .filter_map(|link| Some(link.to?.page))
        .collect()
}

fn last_used(note: &NoteSummary) -> jiff::Timestamp {
    note.opened_at
        .map_or(note.edited_at, |opened| opened.max(note.edited_at))
}

/// How well a title fits what was typed in lower case. Lower is better.
fn title_rank(title: &str, typed: &str) -> Option<u8> {
    let title = title.to_lowercase();
    if title.starts_with(typed) {
        Some(0)
    } else if title.split_whitespace().any(|word| word.starts_with(typed)) {
        Some(1)
    } else {
        title.contains(typed).then_some(2)
    }
}
