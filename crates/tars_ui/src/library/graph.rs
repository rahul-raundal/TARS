//! What the graph shows, and the pages that its searches find.

use std::{
    collections::{HashMap, HashSet},
    sync::Arc,
};

use gpui::Context;
use tars_core::{
    FolderId, LinkKind, NoteSummary, OutgoingLink, PageFileKind, PageId, PageLink, is_inside,
    is_same_title,
};
use tars_graph::{GraphPage, GraphTarget};
use tars_store::Result;

use super::{Library, LibraryEvent};

/// A search in the graph. `#tag` and `folder:name` can stand among the words.
#[derive(Debug, Default, PartialEq, Eq)]
struct PageQuery {
    tags: Vec<String>,
    folders: Vec<String>,
    words: String,
}

impl PageQuery {
    fn parse(text: &str) -> Self {
        let mut query = Self::default();
        let mut in_quotes = false;
        let parts = text.split(|char: char| {
            in_quotes ^= char == '"';
            char.is_whitespace() && !in_quotes
        });
        for part in parts.filter(|part| !part.is_empty()) {
            let after = |prefix: &str| {
                let start = part.get(..prefix.len())?;
                let name = part[prefix.len()..].trim_matches('"').trim();
                (start.eq_ignore_ascii_case(prefix) && !name.is_empty())
                    .then(|| name.to_lowercase())
            };
            let tag = after("tag:#")
                .or_else(|| after("tag:"))
                .or_else(|| after("#"));
            if let Some(tag) = tag {
                query.tags.push(tag);
            } else if let Some(folder) = after("folder:") {
                query.folders.push(folder);
            } else {
                if !query.words.is_empty() {
                    query.words.push(' ');
                }
                query.words.push_str(part);
            }
        }
        query
    }
}

impl Library {
    /// Every page that isn't deleted, with where its lines go.
    pub(crate) fn graph_pages(&self, hidden: &[FolderId]) -> Vec<GraphPage> {
        let is_hidden = |note: &NoteSummary| {
            !hidden.is_empty()
                && self.folder_around(note).is_some_and(|folder| {
                    hidden
                        .iter()
                        .any(|hidden| is_inside(&self.folders, folder, *hidden))
                })
        };
        // Rows belong to their database like pages inside a page.
        let mut rows: HashMap<PageId, Vec<PageId>> = HashMap::new();
        for note in self.notes.values() {
            if let Some(database) = note.parent.filter(|parent| self.is_database(*parent))
                && note.deleted_at.is_none()
                && !note.is_template
            {
                rows.entry(database).or_default().push(note.id);
            }
        }
        self.notes
            .values()
            .filter(|note| note.deleted_at.is_none() && !note.is_template)
            .map(|note| GraphPage {
                page: note.id,
                title: note.display_title().into(),
                created: note.created_at,
                tags: note.tags.clone(),
                files: self
                    .files_on(note.id)
                    .iter()
                    .filter(|file| matches!(file.kind, PageFileKind::Media(_)))
                    .filter_map(|file| Some((file.hash.clone()?, file.title.clone())))
                    .collect(),
                links: self
                    .links
                    .get(&note.id)
                    .into_iter()
                    .flatten()
                    .filter_map(|link| match (link.kind, self.target(link)) {
                        (LinkKind::SubPage, Some(to)) => Some(GraphTarget::SubPage(to)),
                        (LinkKind::Mention | LinkKind::Text | LinkKind::Block, Some(to)) => {
                            Some(GraphTarget::Page(to))
                        }
                        (LinkKind::Mention, None) => Some(GraphTarget::Missing(link.title.clone())),
                        // Only mentions know the title of a page that is gone.
                        (LinkKind::SubPage | LinkKind::Text | LinkKind::Block, None) => None,
                    })
                    .chain(
                        rows.get(&note.id)
                            .into_iter()
                            .flatten()
                            .map(|row| GraphTarget::SubPage(*row)),
                    )
                    .collect(),
                hidden: is_hidden(note),
            })
            .collect()
    }

    /// Where the relations of rows lead.
    pub(crate) fn related_pages(
        &self,
    ) -> impl Future<Output = Result<HashMap<PageId, Vec<PageId>>>> + Send + use<> {
        let found = self.store.run(|database| database.related_pages());
        async move {
            let mut related: HashMap<PageId, Vec<PageId>> = HashMap::new();
            for (row, pages) in found.await? {
                related.entry(row).or_default().extend(pages);
            }
            Ok(related)
        }
    }

    /// Where a link goes, unless that page was deleted for good.
    fn target(&self, link: &OutgoingLink) -> Option<PageId> {
        let page = link.to?.page;
        self.notes.contains_key(&page).then_some(page)
    }

    /// The folder of a note, or of the outermost page that it is inside.
    fn folder_around(&self, note: &NoteSummary) -> Option<FolderId> {
        note.folder
            .or_else(|| self.ancestors(note.id).first()?.folder)
    }

    /// The pages that a search in the graph finds, or `None` if it is empty.
    pub(crate) fn find_for_graph(
        &self,
        text: &str,
    ) -> impl Future<Output = Result<Option<HashSet<PageId>>>> + Send + use<> {
        let query = PageQuery::parse(text);
        let is_empty = query == PageQuery::default();
        let fits = |note: &&NoteSummary| {
            let has_tag = |name: &String| {
                note.tags
                    .iter()
                    .any(|tag| tag.as_str().to_lowercase() == *name)
            };
            let in_folder = |name: &String| {
                self.folder_around(note).is_some_and(|folder| {
                    self.folders.iter().any(|named| {
                        named.name.to_lowercase().contains(name)
                            && is_inside(&self.folders, folder, named.id)
                    })
                })
            };
            query.tags.iter().all(has_tag) && query.folders.iter().all(in_folder)
        };
        let mut pages: HashSet<_> = if is_empty {
            HashSet::new()
        } else {
            self.notes
                .values()
                .filter(fits)
                .map(|note| note.id)
                .collect()
        };
        let words = query.words;
        let found = (!words.is_empty())
            .then(|| self.store.run(move |database| database.pages_with(&words)));
        async move {
            if is_empty {
                return Ok(None);
            }
            if let Some(found) = found {
                let found: HashSet<_> = found.await?.into_iter().collect();
                pages.retain(|page| found.contains(page));
            }
            Ok(Some(pages))
        }
    }

    /// Makes the page that some links name, and points them at it.
    pub(crate) fn make_missing_page(&mut self, title: &str, cx: &mut Context<Self>) -> PageId {
        let title = title.trim().to_owned();
        let page = match self.page_titled(&title) {
            Some(note) => note.id,
            None => {
                let note = NoteSummary {
                    title: title.clone(),
                    ..NoteSummary::new(None)
                };
                let page = note.id;
                self.create_page(note, Vec::new(), cx);
                page
            }
        };
        let label: Arc<str> = title.as_str().into();
        let changed: Vec<_> = self
            .links
            .iter()
            .filter_map(|(from, links)| {
                let is_missing = |link: &OutgoingLink| {
                    self.target(link).is_none()
                        && link.kind == LinkKind::Mention
                        && is_same_title(&link.title, &title)
                };
                links.iter().any(is_missing).then(|| {
                    let mut links = links.clone();
                    for link in links.iter_mut().filter(|link| is_missing(link)) {
                        link.to = Some(PageLink::page(page));
                        link.title = label.clone();
                    }
                    (*from, links)
                })
            })
            .collect();
        for (from, links) in changed {
            self.set_links(from, links);
        }
        // Open notes change their own text, which may not be saved yet.
        cx.emit(LibraryEvent::MissingPageMade {
            title: title.clone(),
            page,
        });
        self.write(cx, move |database| database.find_missing_page(&title, page));
        cx.notify();
        page
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_graph_search_can_name_tags_and_folders() {
        let parse = |text| {
            let query = PageQuery::parse(text);
            format!(
                "{} | {} | {}",
                query.tags.join(","),
                query.folders.join(","),
                query.words
            )
        };
        assert_eq!(parse(""), " |  | ");
        assert_eq!(parse("red \"two words\""), " |  | red \"two words\"");
        assert_eq!(parse("#Work tag:#home TAG:x a"), "work,home,x |  | a");
        assert_eq!(parse("folder:\"Old Things\" b"), " | old things | b");
        // Nothing was named yet.
        assert_eq!(parse("tag: # folder:"), " |  | tag: # folder:");
        assert_eq!(parse("ф#a"), " |  | ф#a");
    }
}
