mod backdrops;
pub(crate) mod calendars;
mod clock;
pub(crate) mod databases;
mod emoji;
pub(crate) mod files;
mod graph;
mod locks;
mod pages;
mod pdfs;
mod tags;
pub(crate) mod transfer;
mod versions;

pub(crate) use self::backdrops::backdrop_path;
use self::calendars::Calendars;
use self::clock::Automatic;
pub(crate) use self::clock::start_clock;
#[cfg(test)]
pub(crate) use self::clock::tick;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap, HashSet},
    time::Instant,
};

use gpui::{Context, EntityId, EventEmitter, SharedString, Task};
use tars_core::{
    Block, Cover, Folder, FolderId, Matching, NoteSort, NoteSummary, OutgoingLink, PageFacts,
    PageFile, PageIcon, PageId, PageLook, SyncId, SyncRole, Tag, TagFilter, is_inside, now,
};
use tars_store::{CustomEmoji, Database, LibraryData, Result, Saved, Store, StoreError, Vault};

use self::databases::DatabaseState;
pub(crate) use self::pages::{NoteKind, SearchFilter};
use self::pdfs::PdfReading;
use self::tags::{fits_rules, line_of_tags};
use crate::{
    dates,
    settings::{self, Settings},
};

/// A place in the sidebar that lists notes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Source {
    AllNotes,
    /// Notes that are not in any folder.
    Notes,
    Folder(FolderId),
    /// Notes with some tags.
    Tags(TagFilter),
    /// Pages that new notes are made from.
    Templates,
    /// Notes that are only found by links.
    Archive,
    RecentlyDeleted,
}

/// Number of notes in each place.
#[derive(Debug, Default)]
pub(crate) struct Counts {
    all: usize,
    archived: usize,
    deleted: usize,
    folders: HashMap<Option<FolderId>, usize>,
}

impl Counts {
    pub(crate) fn get(&self, source: &Source) -> usize {
        let folder = |id| self.folders.get(&id).copied().unwrap_or_default();
        match source {
            Source::AllNotes => self.all,
            Source::Notes => folder(None),
            Source::Folder(id) => folder(Some(*id)),
            // The sidebar shows no count for these.
            Source::Tags(_) | Source::Templates => 0,
            Source::Archive => self.archived,
            Source::RecentlyDeleted => self.deleted,
        }
    }
}

pub(crate) enum LibraryEvent {
    SaveFailed,
    /// The stored content of a page is new. `by` is the view that saved it.
    ContentChanged {
        page: PageId,
        by: Option<EntityId>,
    },
    /// A tag was renamed, or turned into text if `to` is `None`.
    TagReplaced {
        from: Tag,
        to: Option<Tag>,
    },
    /// Links with this title had no page, and now go to this one.
    MissingPageMade {
        title: String,
        page: PageId,
    },
    /// Synced blocks have new content. `by` is the view that saved it.
    SyncedChanged {
        changed: Vec<(SyncId, Vec<Block>)>,
        by: Option<EntityId>,
    },
    /// Whatever is being typed must be saved at once, as the stored notes are
    /// about to be read or changed.
    SaveNow,
    /// Notes with a password must close.
    NotesLocked,
    /// Notes with a password can be read now.
    NotesUnlocked,
    CommentsChanged {
        page: PageId,
        by: EntityId,
    },
    /// Something that the user asked for could not be done.
    Notice(SharedString),
}

/// Every folder, note summary and setting.
///
/// This is what the window shows. Each change is made here first and then
/// queued for the database, so the window never waits for the disk.
pub struct Library {
    store: Store,
    folders: Vec<Folder>,
    // Ordered by ID, so notes that sort equally keep a steady order.
    notes: BTreeMap<PageId, NoteSummary>,
    /// The links on each page.
    links: HashMap<PageId, Vec<OutgoingLink>>,
    /// The same links the other way round, without pages inside pages.
    linked_from: HashMap<PageId, BTreeSet<PageId>>,
    /// The files and websites on each page.
    files: HashMap<PageId, Vec<PageFile>>,
    /// The places on each page that show synced blocks.
    synced: HashMap<PageId, Vec<(SyncId, SyncRole)>>,
    databases: HashMap<PageId, DatabaseState>,
    /// The passwords that notes are locked with, the newest first.
    vaults: Vec<Vault>,
    automatic: Automatic,
    calendars: Calendars,
    emoji: Vec<CustomEmoji>,
    pdf_reading: PdfReading,
    /// When the user last did something in a window.
    used_at: Option<Instant>,
    settings: Settings,
}

impl EventEmitter<LibraryEvent> for Library {}

impl Library {
    /// Reads the library and removes notes that were deleted over 30 days ago.
    /// Blocks, so call it before opening a window.
    pub fn load(store: Store) -> Result<Self> {
        let limit = dates::trash_limit(now());
        transfer::remove_printed(&Self::printing_folder(&store));
        let stored = store.files();
        let (data, (vaults, runs, calendars), settings) = store.run_blocking(move |database| {
            if let Some(limit) = limit {
                let purged = database.purge_deleted_before(limit)?;
                tracing::info!(purged, "removed expired notes");
            }
            let removed = database.remove_unused_files(&stored, now())?;
            tracing::info!(removed, "removed files that no note uses");
            let settings = match database.setting(settings::KEY) {
                Ok(settings) => settings.unwrap_or_default(),
                Err(StoreError::Setting(error)) => {
                    tracing::warn!("using default settings, the saved ones are damaged: {error}");
                    Settings::default()
                }
                Err(error) => return Err(error),
            };
            let versions = database.thin_out_versions(now())?;
            tracing::info!(versions, "removed old versions of notes");
            let calendars = (database.calendars()?, database.event_notes()?);
            let kept = (database.vaults()?, database.schedule_runs()?, calendars);
            Ok((database.library()?, kept, settings))
        })?;
        let LibraryData {
            folders,
            notes,
            links,
            files,
            synced,
            databases,
            emoji,
        } = data;
        let mut links_from: HashMap<_, Vec<_>> = HashMap::new();
        for (page, link) in links {
            links_from.entry(page).or_default().push(link);
        }
        let mut files_on: HashMap<_, Vec<_>> = HashMap::new();
        for (page, file) in files {
            files_on.entry(page).or_default().push(file);
        }
        let mut synced_on: HashMap<_, Vec<_>> = HashMap::new();
        for (page, sync, role) in synced {
            synced_on.entry(page).or_default().push((sync, role));
        }
        let mut library = Self {
            store,
            folders,
            notes: notes.into_iter().map(|note| (note.id, note)).collect(),
            links: HashMap::new(),
            linked_from: HashMap::new(),
            files: files_on,
            synced: synced_on,
            databases: databases
                .into_iter()
                .map(|database| (database.page, DatabaseState::new(database)))
                .collect(),
            vaults,
            automatic: Automatic::new(runs),
            calendars: Calendars::new(calendars.0, calendars.1),
            emoji,
            pdf_reading: PdfReading::ToDo,
            used_at: None,
            settings,
        };
        for (page, links) in links_from {
            library.set_links(page, links);
        }
        library.refresh_schemas(None);
        Ok(library)
    }

    /// Queues a write. The window hears about it only if it fails.
    fn write(
        &self,
        cx: &mut Context<Self>,
        job: impl FnOnce(&mut Database) -> Result<()> + Send + 'static,
    ) {
        let saved = self.store.run(job);
        cx.spawn(async move |this, cx| {
            if let Err(error) = saved.await {
                // An error here only means the app is closing.
                this.update(cx, |_, cx| Self::save_failed(&error, cx)).ok();
            }
        })
        .detach();
    }

    // Settings

    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    pub(crate) fn update_settings(
        &mut self,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Settings),
    ) {
        let before = self.settings.clone();
        change(&mut self.settings);
        if self.settings == before {
            return;
        }
        let settings = self.settings.clone();
        self.write(cx, move |database| {
            database.save_setting(settings::KEY, &settings)
        });
        cx.notify();
    }

    // Notes

    pub(crate) fn note(&self, id: PageId) -> Option<&NoteSummary> {
        self.notes.get(&id)
    }

    pub(crate) fn contains(&self, source: &Source, note: &NoteSummary) -> bool {
        let is_deleted = note.deleted_at.is_some();
        let is_listed = note.is_listed();
        if note.is_template {
            return match source {
                Source::Templates => is_listed && !self.is_row(note),
                Source::RecentlyDeleted => is_deleted && !self.went_with_database(note),
                Source::Archive => !is_deleted && !is_listed && !self.is_row(note),
                Source::AllNotes | Source::Notes | Source::Folder(_) | Source::Tags(_) => false,
            };
        }
        match source {
            Source::Templates => false,
            // Rows are only listed in their database.
            Source::AllNotes => is_listed && !self.is_row(note),
            Source::Notes => is_listed && note.folder.is_none() && note.parent.is_none(),
            Source::Folder(id) => match self.folder(*id).and_then(|folder| folder.rules.as_ref()) {
                Some(rules) => fits_rules(rules, note),
                None => is_listed && note.folder == Some(*id),
            },
            Source::Tags(filter) => is_listed && filter.fits(&note.tags),
            // With the one they are inside of, if that is archived too.
            Source::Archive => !is_deleted && !is_listed && !self.went_with_archived(note),
            Source::RecentlyDeleted => is_deleted && !self.went_with_database(note),
        }
    }

    /// Whether a page was archived together with the one it is inside of, which
    /// stands for it.
    fn went_with_archived(&self, note: &NoteSummary) -> bool {
        note.parent
            .and_then(|parent| self.note(parent))
            .is_some_and(|parent| parent.archived_at == note.archived_at)
    }

    /// Whether a row was deleted together with its database, which stands for it.
    fn went_with_database(&self, note: &NoteSummary) -> bool {
        self.is_row(note)
            && note
                .parent
                .and_then(|parent| self.note(parent))
                .is_some_and(|database| database.deleted_at.is_some())
    }

    pub(crate) fn sort(&self, source: &Source) -> NoteSort {
        let own = match source {
            Source::Folder(id) => self.folder(*id).and_then(|folder| folder.sort),
            Source::AllNotes
            | Source::Notes
            | Source::Tags(_)
            | Source::Templates
            | Source::Archive
            | Source::RecentlyDeleted => None,
        };
        own.unwrap_or(self.settings.sort)
    }

    /// The notes in `source`, in the order the list shows them.
    pub(crate) fn notes_in(&self, source: &Source) -> Vec<&NoteSummary> {
        let mut notes: Vec<_> = self
            .notes
            .values()
            .filter(|note| self.contains(source, note))
            .collect();
        match source {
            Source::RecentlyDeleted => {
                notes.sort_by_key(|note| std::cmp::Reverse(note.deleted_at));
            }
            Source::AllNotes
            | Source::Notes
            | Source::Folder(_)
            | Source::Tags(_)
            | Source::Archive
            | Source::Templates => {
                self.sort(source).apply(&mut notes);
            }
        }
        notes
    }

    pub(crate) fn counts(&self) -> Counts {
        let mut counts = Counts::default();
        let smart: Vec<_> = self
            .folders
            .iter()
            .filter_map(|folder| Some((folder.id, folder.rules.as_ref()?)))
            .collect();
        for note in self.notes.values() {
            if note.deleted_at.is_some() {
                counts.deleted += usize::from(!self.went_with_database(note));
            } else if !note.is_listed() {
                counts.archived += usize::from(self.contains(&Source::Archive, note));
            } else if !note.is_template {
                counts.all += usize::from(!self.is_row(note));
                if note.parent.is_none() {
                    *counts.folders.entry(note.folder).or_default() += 1;
                }
                for (folder, rules) in &smart {
                    if fits_rules(rules, note) {
                        *counts.folders.entry(Some(*folder)).or_default() += 1;
                    }
                }
            }
        }
        counts
    }

    /// Makes a note that belongs in `source`, with the tags it needs there.
    pub(crate) fn create_note(&mut self, source: &Source, cx: &mut Context<Self>) -> PageId {
        let (folder, tags) = match source {
            Source::Folder(id) => match self.folder(*id).and_then(|folder| folder.rules.as_ref()) {
                Some(rules) => (None, Self::tags_of_rules(rules)),
                None => (Some(*id), Vec::new()),
            },
            Source::Tags(filter) => {
                let tags = match filter.matching {
                    Matching::All => filter.with.clone(),
                    Matching::Any => filter.with.first().cloned().into_iter().collect(),
                };
                (None, tags)
            }
            Source::AllNotes
            | Source::Notes
            | Source::Templates
            | Source::Archive
            | Source::RecentlyDeleted => (None, Vec::new()),
        };
        let mut note = NoteSummary::new(folder);
        note.is_template = *source == Source::Templates;
        let id = note.id;
        let blocks = if tags.is_empty() {
            Vec::new()
        } else {
            vec![line_of_tags(&tags), Block::paragraph("")]
        };
        self.create_page(note, blocks, cx);
        id
    }

    /// Copies a note with its content. Save the open note first, or the copy
    /// misses its latest text.
    pub(crate) fn duplicate_note(&mut self, id: PageId, cx: &mut Context<Self>) -> Option<PageId> {
        if self.database_of(id).is_some() {
            return self.duplicate_row(id, cx);
        }
        // The copy would not be locked.
        let original = self.notes.get(&id).filter(|note| !note.sealed)?;
        let mut copy = NoteSummary::new(original.folder);
        if !original.title.is_empty() {
            copy.title = format!("{} copy", original.title);
        }
        copy.is_template = original.is_template;
        let copy_id = copy.id;
        self.notes.insert(copy_id, copy);
        self.copy_page(id, copy_id, cx);
        if self.is_database(id) {
            self.copy_database(id, copy_id, cx);
        }
        Some(copy_id)
    }

    /// The templates for notes, by name.
    pub(crate) fn note_templates(&self) -> Vec<&NoteSummary> {
        let mut found = self.notes_in(&Source::Templates);
        found.sort_by_key(|note| note.display_title().to_lowercase());
        found
    }

    pub(crate) fn has_templates(&self) -> bool {
        let mut notes = self.notes.values();
        notes.any(|note| self.contains(&Source::Templates, note))
    }

    /// Copies a note to a template. Save the open note first.
    pub(crate) fn save_as_template(
        &mut self,
        id: PageId,
        cx: &mut Context<Self>,
    ) -> Option<PageId> {
        let original = self.notes.get(&id).filter(|note| !note.sealed)?;
        let template = NoteSummary {
            title: original.title.clone(),
            is_template: true,
            ..NoteSummary::new(None)
        };
        let template_id = template.id;
        self.notes.insert(template_id, template);
        self.copy_page(id, template_id, cx);
        Some(template_id)
    }

    /// Makes a note from a template, in the folder that `source` shows.
    pub(crate) fn create_from_template(
        &mut self,
        template: PageId,
        source: &Source,
        cx: &mut Context<Self>,
    ) -> Option<PageId> {
        let folder = match source {
            Source::Folder(id) => {
                let is_smart = self
                    .folder(*id)
                    .is_some_and(|folder| folder.rules.is_some());
                (!is_smart).then_some(*id)
            }
            Source::AllNotes
            | Source::Notes
            | Source::Tags(_)
            | Source::Templates
            | Source::Archive
            | Source::RecentlyDeleted => None,
        };
        let note = NoteSummary {
            title: self.note(template)?.title.clone(),
            ..NoteSummary::new(folder)
        };
        let id = note.id;
        self.notes.insert(id, note);
        self.copy_page(template, id, cx);
        Some(id)
    }

    /// Fills a page with the content and looks of another. Its title, folder and
    /// parent stay.
    fn copy_page(&mut self, id: PageId, copy_id: PageId, cx: &mut Context<Self>) {
        let (Some(original), Some(copy)) = (self.notes.get(&id), self.notes.get(&copy_id)) else {
            return;
        };
        let mut copy = copy.clone();
        copy.preview.clone_from(&original.preview);
        copy.look = original.look;
        copy.tags.clone_from(&original.tags);
        copy.checklist = original.checklist;
        copy.icon.clone_from(&original.icon);
        copy.cover.clone_from(&original.cover);
        copy.thumbnail.clone_from(&original.thumbnail);
        self.notes.insert(copy_id, copy.clone());
        let saved = self.store.run(move |database| {
            let blocks = Self::copied(database.blocks(id)?);
            let saved = database.save_note(&copy, &blocks)?;
            Ok((saved, PageFacts::new(&blocks)))
        });
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| match saved {
                Ok((saved, facts)) => {
                    this.set_facts(copy_id, facts);
                    this.others_changed(saved, None, cx);
                }
                Err(error) => Self::save_failed(&error, cx),
            })
            .ok();
        })
        .detach();
        let links = self.links.get(&id).cloned().unwrap_or_default();
        self.set_links(copy_id, links);
        cx.notify();
    }

    /// Shows new text in the list at once. [`Self::save_content`] stores it.
    pub(crate) fn note_edited(
        &mut self,
        id: PageId,
        title: String,
        preview: String,
        cx: &mut Context<Self>,
    ) {
        if let Some(note) = self.notes.get_mut(&id) {
            note.title = title;
            if !note.sealed {
                note.preview = preview;
            }
            note.edited_at = now();
            self.touch_database_of(id);
            cx.notify();
        }
    }

    pub(crate) fn load_content(
        &self,
        id: PageId,
    ) -> impl Future<Output = Result<Vec<Block>>> + Send + use<> {
        self.store.run(move |database| database.blocks(id))
    }

    /// Queues a note and its content. Does nothing if the note is gone, so a
    /// late save can't bring back a note that was deleted for good.
    pub(crate) fn save_content(
        &mut self,
        id: PageId,
        blocks: Vec<Block>,
        by: EntityId,
        cx: &mut Context<Self>,
    ) -> Option<Task<Result<()>>> {
        if !self.is_sealed(id) && self.set_facts(id, PageFacts::new(&blocks)) {
            cx.notify();
        }
        let note = self.notes.get(&id)?.clone();
        cx.emit(LibraryEvent::ContentChanged {
            page: id,
            by: Some(by),
        });
        let saved = self
            .store
            .run(move |database| database.save_note(&note, &blocks));
        Some(cx.spawn(async move |this, cx| {
            let saved = saved.await?;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| this.others_changed(saved, Some(by), cx))
                .ok();
            Ok(())
        }))
    }

    /// Saves a note that is not open.
    fn write_note(&self, note: NoteSummary, blocks: Vec<Block>, cx: &mut Context<Self>) {
        let saved = self
            .store
            .run(move |database| database.save_note(&note, &blocks));
        cx.spawn(async move |this, cx| {
            let saved = saved.await;
            // An error here only means the app is closing.
            this.update(cx, |this, cx| match saved {
                Ok(saved) => this.others_changed(saved, None, cx),
                Err(error) => Self::save_failed(&error, cx),
            })
            .ok();
        })
        .detach();
    }

    fn save_failed(error: &StoreError, cx: &mut Context<Self>) {
        tracing::error!(error = error as &dyn std::error::Error, "could not save");
        cx.emit(LibraryEvent::SaveFailed);
    }

    /// Takes in what saving a page changed on other pages.
    fn others_changed(&mut self, saved: Saved, by: Option<EntityId>, cx: &mut Context<Self>) {
        for changed in saved.pages {
            self.set_facts(changed.page, changed.facts);
            if let Some(note) = self.notes.get_mut(&changed.page) {
                note.preview = changed.preview;
            }
        }
        if !saved.synced.is_empty() {
            cx.emit(LibraryEvent::SyncedChanged {
                changed: saved.synced,
                by,
            });
            cx.notify();
        }
    }

    fn change_note(
        &mut self,
        id: PageId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut NoteSummary),
    ) {
        let Some(note) = self.notes.get_mut(&id) else {
            return;
        };
        let before = note.parent;
        change(note);
        let note = note.clone();
        self.write(cx, move |database| database.save_note_details(&note));
        self.touch_database_of(id);
        if let Some(database) = before.and_then(|parent| self.databases.get_mut(&parent)) {
            database.changed();
        }
        cx.notify();
    }

    pub(crate) fn toggle_pin(&mut self, id: PageId, cx: &mut Context<Self>) {
        self.change_note(id, cx, |note| note.pinned = !note.pinned);
    }

    pub(crate) fn change_look(
        &mut self,
        id: PageId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut PageLook),
    ) {
        self.change_note(id, cx, |note| change(&mut note.look));
    }

    pub(crate) fn set_icon(&mut self, id: PageId, icon: Option<PageIcon>, cx: &mut Context<Self>) {
        self.change_note(id, cx, |note| note.icon = icon);
    }

    pub(crate) fn set_cover(&mut self, id: PageId, cover: Option<Cover>, cx: &mut Context<Self>) {
        self.change_note(id, cx, |note| note.cover = cover);
    }

    /// Moves a note to a folder, and out of Recently Deleted if it was there.
    pub(crate) fn move_note(
        &mut self,
        id: PageId,
        folder: Option<FolderId>,
        cx: &mut Context<Self>,
    ) {
        self.restore_note(id, cx);
        self.unarchive(id, cx);
        self.change_note(id, cx, |note| {
            note.folder = folder;
            note.parent = None;
        });
    }

    fn change_notes(
        &mut self,
        ids: &[PageId],
        cx: &mut Context<Self>,
        change: impl Fn(&mut NoteSummary),
    ) {
        let mut changed = Vec::with_capacity(ids.len());
        for id in ids {
            self.touch_database_of(*id);
            if let Some(note) = self.notes.get_mut(id) {
                change(note);
                changed.push(note.clone());
            }
        }
        self.write(cx, move |database| database.save_details_of(&changed));
        cx.notify();
    }

    /// Moves a note, and the pages inside it, to Recently Deleted.
    pub(crate) fn trash_note(&mut self, id: PageId, cx: &mut Context<Self>) {
        self.trash_notes(&[id], cx);
    }

    fn trash_notes(&mut self, ids: &[PageId], cx: &mut Context<Self>) {
        if ids.is_empty() {
            return;
        }
        let time = now();
        self.change_notes(&self.with_descendants_of(ids), cx, |note| {
            note.deleted_at.get_or_insert(time);
        });
    }

    /// Like [`Self::restore_note`], for several.
    fn restore_notes(&mut self, ids: &[PageId], cx: &mut Context<Self>) {
        for id in ids {
            self.restore_note(*id, cx);
        }
    }

    /// Brings back a note, and the pages inside it that were deleted with it.
    pub(crate) fn restore_note(&mut self, id: PageId, cx: &mut Context<Self>) {
        let Some(note) = self.notes.get(&id) else {
            return;
        };
        let Some(time) = note.deleted_at else {
            return;
        };
        // It goes back to its page only if that page still shows it.
        let has_home = note.parent.is_some_and(|parent| {
            let is_there = self
                .note(parent)
                .is_some_and(|parent| parent.deleted_at.is_none());
            is_there && (self.is_database(parent) || self.holds(parent, id))
        });
        let mut together = self.with_descendants(id);
        together.retain(|page| {
            self.note(*page)
                .is_some_and(|note| note.deleted_at == Some(time))
        });
        self.change_notes(&together, cx, |note| {
            note.deleted_at = None;
            if note.id == id && !has_home {
                note.parent = None;
            }
        });
    }

    /// Whether a page lives in a block of `parent`.
    fn holds(&self, parent: PageId, page: PageId) -> bool {
        self.links.get(&parent).is_some_and(|links| {
            links.iter().any(|link| {
                link.kind == tars_core::LinkKind::SubPage
                    && link.to.is_some_and(|to| to.page == page)
            })
        })
    }

    /// Removes a note for good, with the deleted pages inside it.
    pub(crate) fn delete_note_forever(&mut self, id: PageId, cx: &mut Context<Self>) {
        let mut gone = self.with_descendants(id);
        gone.retain(|page| {
            *page == id
                || self
                    .note(*page)
                    .is_some_and(|note| note.deleted_at.is_some())
        });
        self.touch_database_of(id);
        for page in &gone {
            self.set_links(*page, Vec::new());
            self.links.remove(page);
            self.files.remove(page);
            self.synced.remove(page);
            self.databases.remove(page);
            self.notes.remove(page);
        }
        // The database does the same with `ON DELETE CASCADE`.
        self.databases.retain(|_, database| {
            !database
                .source()
                .is_some_and(|source| gone.contains(&source))
        });
        self.refresh_schemas(None);
        let removed: HashSet<_> = gone.iter().copied().collect();
        // The database does the same with `ON DELETE SET NULL`.
        for note in self.notes.values_mut() {
            if note.parent.is_some_and(|parent| removed.contains(&parent)) {
                note.parent = None;
            }
        }
        self.write(cx, move |database| {
            gone.into_iter()
                .try_for_each(|page| database.delete_note(page))
        });
        cx.notify();
    }

    // Folders

    pub(crate) fn folder(&self, id: FolderId) -> Option<&Folder> {
        self.folders.iter().find(|folder| folder.id == id)
    }

    pub(crate) fn all_folders(&self) -> impl Iterator<Item = &Folder> {
        self.folders.iter()
    }

    /// The folders directly inside `parent`, in order.
    pub(crate) fn folders_in(&self, parent: Option<FolderId>) -> Vec<&Folder> {
        let mut folders: Vec<_> = self
            .folders
            .iter()
            .filter(|folder| folder.parent == parent)
            .collect();
        folders.sort_by_key(|folder| folder.position);
        folders
    }

    fn next_position(&self, parent: Option<FolderId>) -> i64 {
        self.folders_in(parent)
            .last()
            .map_or(0, |folder| folder.position.saturating_add(1))
    }

    /// Makes a note in the folder with this name, which is made if needed.
    pub(crate) fn create_in_folder(&mut self, name: &str, cx: &mut Context<Self>) -> PageId {
        let mut folders = self.folders.iter();
        let known = folders.find(|folder| {
            folder.parent.is_none() && folder.rules.is_none() && folder.name == name
        });
        let folder = match known {
            Some(folder) => folder.id,
            None => {
                let folder = self.create_folder(None, cx);
                self.rename_folder(folder, name.to_owned(), cx);
                folder
            }
        };
        self.create_note(&Source::Folder(folder), cx)
    }

    pub(crate) fn create_folder(
        &mut self,
        parent: Option<FolderId>,
        cx: &mut Context<Self>,
    ) -> FolderId {
        let folder = Folder {
            id: FolderId::new(),
            parent,
            name: "New Folder".into(),
            position: self.next_position(parent),
            sort: None,
            rules: None,
        };
        let id = folder.id;
        self.folders.push(folder.clone());
        self.write(cx, move |database| database.save_folder(&folder));
        cx.notify();
        id
    }

    fn change_folder(
        &mut self,
        id: FolderId,
        cx: &mut Context<Self>,
        change: impl FnOnce(&mut Folder),
    ) {
        let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == id) else {
            return;
        };
        change(folder);
        let folder = folder.clone();
        self.write(cx, move |database| database.save_folder(&folder));
        cx.notify();
    }

    pub(crate) fn folder_name(&self, id: FolderId) -> Option<String> {
        let folder = self.folders.iter().find(|folder| folder.id == id)?;
        Some(folder.name.clone())
    }

    pub(crate) fn rename_folder(&mut self, id: FolderId, name: String, cx: &mut Context<Self>) {
        self.change_folder(id, cx, |folder| folder.name = name);
    }

    pub(crate) fn set_folder_sort(
        &mut self,
        id: FolderId,
        sort: Option<NoteSort>,
        cx: &mut Context<Self>,
    ) {
        self.change_folder(id, cx, |folder| folder.sort = sort);
    }

    /// Whether a folder can go inside `parent`. It can't go inside itself.
    pub(crate) fn can_move_folder(&self, id: FolderId, parent: Option<FolderId>) -> bool {
        self.folder(id)
            .is_some_and(|folder| folder.parent != parent)
            && parent.is_none_or(|parent| {
                let is_smart = |id| self.folder(id).is_some_and(|folder| folder.rules.is_some());
                !is_smart(parent) && !is_smart(id) && !is_inside(&self.folders, parent, id)
            })
    }

    pub(crate) fn move_folder(
        &mut self,
        id: FolderId,
        parent: Option<FolderId>,
        cx: &mut Context<Self>,
    ) {
        if !self.can_move_folder(id, parent) {
            return;
        }
        let position = self.next_position(parent);
        self.change_folder(id, cx, |folder| {
            folder.parent = parent;
            folder.position = position;
        });
    }

    /// Removes a folder and everything inside it. The notes go to Recently
    /// Deleted. A smart folder has no notes of its own, so they all stay.
    pub(crate) fn delete_folder(&mut self, id: FolderId, cx: &mut Context<Self>) {
        let time = now();
        // The database does the same in `Database::delete_folder`.
        let gone: Vec<_> = self
            .notes
            .values()
            .filter(|note| {
                note.folder
                    .is_some_and(|folder| is_inside(&self.folders, folder, id))
            })
            .map(|note| note.id)
            .collect();
        for page in self.with_descendants_of(&gone) {
            if let Some(note) = self.notes.get_mut(&page) {
                note.folder = None;
                note.deleted_at.get_or_insert(time);
            }
        }
        let removed: Vec<_> = self
            .folders
            .iter()
            .map(|folder| folder.id)
            .filter(|folder| is_inside(&self.folders, *folder, id))
            .collect();
        self.folders.retain(|folder| !removed.contains(&folder.id));
        self.write(cx, move |database| database.delete_folder(id, time));
        cx.notify();
    }
}
