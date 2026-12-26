//! Tags and smart folders.

use std::collections::BTreeMap;

use gpui::Context;
use tars_core::{
    Block, Folder, FolderId, Matching, Mention, NoteDays, NoteSummary, RichText, SmartRule,
    SmartRules, Style, Tag,
};

use super::{Library, LibraryEvent};
use crate::dates;

/// A line with some tags.
pub(super) fn line_of_tags(tags: &[Tag]) -> Block {
    let style = Style::default();
    let mut line = RichText::default();
    for tag in tags {
        line.append(&RichText::mention(Mention::Tag(tag.clone()), &style));
        line.push(" ", &style);
    }
    Block::paragraph(line)
}

/// A folder's name as a tag, such as `New-Folder`.
fn tag_from_name(name: &str) -> Option<Tag> {
    let words: Vec<String> = name
        .split_whitespace()
        .map(|word| word.chars().filter(|char| Tag::allows(*char)).collect())
        .filter(|word: &String| !word.is_empty())
        .collect();
    words.join("-").parse().ok()
}

pub(super) fn fits_rules(rules: &SmartRules, note: &NoteSummary) -> bool {
    let days = NoteDays {
        created: dates::local_date(note.created_at),
        edited: dates::local_date(note.edited_at),
        today: dates::today(),
    };
    note.deleted_at.is_none() && !note.is_template && rules.fits(note, days)
}

impl Library {
    /// Every tag in use, with how many notes have it.
    pub(crate) fn tags(&self) -> BTreeMap<&Tag, usize> {
        let mut tags = BTreeMap::new();
        let is_listed = |note: &&NoteSummary| note.deleted_at.is_none() && !note.is_template;
        let notes = self.notes.values().filter(is_listed);
        for tag in notes.flat_map(|note| &note.tags) {
            *tags.entry(tag).or_default() += 1;
        }
        tags
    }

    /// Tags that start with what was typed, the most used first.
    pub(crate) fn tags_like(&self, typed: &str) -> Vec<Tag> {
        let typed = typed.to_lowercase();
        let mut found: Vec<_> = self
            .tags()
            .into_iter()
            .filter(|(tag, _)| tag.as_str().to_lowercase().starts_with(&typed))
            .collect();
        found.sort_by_key(|(_, count)| std::cmp::Reverse(*count));
        found.into_iter().map(|(tag, _)| tag.clone()).collect()
    }

    /// Renames a tag in every note and smart folder. If the new name is already
    /// a tag, the two become one.
    pub(crate) fn rename_tag(&mut self, from: &Tag, to: Tag, cx: &mut Context<Self>) {
        let known = self
            .tags()
            .into_keys()
            .find(|tag| *tag != from && tag.is_same(&to))
            .cloned();
        self.replace_tag(from, Some(known.unwrap_or(to)), cx);
    }

    /// Turns a tag into plain text everywhere.
    pub(crate) fn delete_tag(&mut self, tag: &Tag, cx: &mut Context<Self>) {
        self.replace_tag(tag, None, cx);
    }

    fn replace_tag(&mut self, from: &Tag, to: Option<Tag>, cx: &mut Context<Self>) {
        if to.as_ref() == Some(from) {
            return;
        }
        for note in self.notes.values_mut() {
            if let Some(index) = note.tags.iter().position(|tag| tag == from) {
                note.tags.remove(index);
                note.tags.extend(to.clone());
                note.tags.sort();
                note.tags.dedup();
            }
        }
        let mut changed = Vec::new();
        for folder in &mut self.folders {
            if let Some(rules) = &mut folder.rules
                && rules.replace_tag(from, to.as_ref())
            {
                changed.push(folder.clone());
            }
        }
        // Open notes change their own text, which may not be saved yet.
        cx.emit(LibraryEvent::TagReplaced {
            from: from.clone(),
            to: to.clone(),
        });
        let from = from.clone();
        self.write(cx, move |database| {
            for folder in &changed {
                database.save_folder(folder)?;
            }
            database.replace_tag(&from, to.as_ref())
        });
        cx.notify();
    }

    // Smart folders

    pub(crate) fn create_smart_folder(
        &mut self,
        name: String,
        rules: SmartRules,
        cx: &mut Context<Self>,
    ) -> FolderId {
        let folder = Folder {
            id: FolderId::new(),
            parent: None,
            name,
            position: self.next_position(None),
            sort: None,
            rules: Some(rules),
        };
        let id = folder.id;
        self.folders.push(folder.clone());
        self.write(cx, move |database| database.save_folder(&folder));
        cx.notify();
        id
    }

    pub(crate) fn change_smart_folder(
        &mut self,
        id: FolderId,
        name: String,
        rules: SmartRules,
        cx: &mut Context<Self>,
    ) {
        self.change_folder(id, cx, |folder| {
            folder.name = name;
            folder.rules = Some(rules);
        });
    }

    /// The tag that the notes of a folder get when it becomes a smart folder.
    /// `None` if it can't become one, such as with folders inside it.
    pub(crate) fn tag_for_smart_folder(&self, id: FolderId) -> Option<Tag> {
        let folder = self.folder(id).filter(|folder| folder.rules.is_none())?;
        if !self.folders_in(Some(id)).is_empty() {
            return None;
        }
        let tag = tag_from_name(&folder.name)?;
        let known = self.tags().into_keys().find(|known| known.is_same(&tag));
        Some(known.cloned().unwrap_or(tag))
    }

    /// Moves a folder's notes to Notes with a tag, and makes the folder show
    /// every note with that tag.
    pub(crate) fn make_smart(&mut self, id: FolderId, cx: &mut Context<Self>) {
        let Some(tag) = self.tag_for_smart_folder(id) else {
            return;
        };
        let notes: Vec<_> = self
            .notes
            .values()
            .filter(|note| note.folder == Some(id))
            .map(|note| (note.id, note.tags.contains(&tag), note.edited_at))
            .collect();
        for (page, has_tag, edited) in notes {
            if !has_tag {
                self.append_blocks(page, vec![line_of_tags(std::slice::from_ref(&tag))], cx);
            }
            self.change_note(page, cx, |note| {
                note.folder = None;
                note.edited_at = edited;
                if !has_tag {
                    note.tags.push(tag.clone());
                    note.tags.sort();
                }
            });
        }
        self.change_folder(id, cx, |folder| {
            folder.parent = None;
            folder.rules = Some(SmartRules {
                matching: Matching::All,
                rules: vec![SmartRule::Tag(tag)],
            });
        });
    }

    /// The tags that a new note needs to fit in a smart folder.
    pub(super) fn tags_of_rules(rules: &SmartRules) -> Vec<Tag> {
        let mut tags = rules.rules.iter().filter_map(|rule| match rule {
            SmartRule::Tag(tag) => Some(tag.clone()),
            SmartRule::Untagged
            | SmartRule::Created(_)
            | SmartRule::Edited(_)
            | SmartRule::Checklist(_)
            | SmartRule::Pinned => None,
        });
        match rules.matching {
            Matching::All => tags.collect(),
            Matching::Any => tags.next().into_iter().collect(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn folder_names_become_tags() {
        let tag = |name| tag_from_name(name).map(|tag| tag.to_string());
        assert_eq!(tag("New Folder").as_deref(), Some("#New-Folder"));
        assert_eq!(tag("R&D (2026)").as_deref(), Some("#RD-2026"));
        assert_eq!(tag("यात्रा").as_deref(), Some("#यात्रा"));
        assert_eq!(tag("!!"), None);
    }
}
