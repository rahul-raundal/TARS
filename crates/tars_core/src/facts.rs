//! What a page says about itself: its links, tags and checklists.

use std::{collections::BTreeSet, sync::Arc};

use jiff::civil::{Date, DateTime};

use crate::{
    Block, BlockId, BlockKind, FileHash, MediaKind, Mention, PageId, PageLink, PageRole, RichText,
    StoredFile, Style, SyncId, SyncRole, Tag, TextKind, moment_label,
};

/// What the notes list and the links between pages need from a page's content.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PageFacts {
    pub links: Vec<OutgoingLink>,
    /// In alphabetical order, without repeats.
    pub tags: Vec<Tag>,
    pub checklist: Checklist,
    pub files: Vec<PageFile>,
    /// The synced blocks that the page shows, once for each place.
    pub synced: Vec<(SyncId, SyncRole)>,
    pub reminders: Vec<Reminder>,
}

/// A date in the text that the user wants to be reminded of.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Reminder {
    pub block: BlockId,
    pub at: DateTime,
}

/// A file or web page that a page shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PageFile {
    /// The block that shows it.
    pub block: BlockId,
    pub kind: PageFileKind,
    /// The name of the file or the title of the web page.
    pub title: Arc<str>,
    pub hash: Option<FileHash>,
    /// In bytes, if there is a file.
    pub size: u64,
    pub url: Option<Arc<str>>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum PageFileKind {
    Media(MediaKind),
    Website,
    /// The picture of a website. It is kept but never listed.
    Preview,
}

impl PageFacts {
    /// The picture that stands for the page in lists.
    pub fn thumbnail(&self) -> Option<&FileHash> {
        self.files
            .iter()
            .find(|file| file.kind == PageFileKind::Media(MediaKind::Image))
            .and_then(|file| file.hash.as_ref())
    }
}

/// A link from one page to another.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OutgoingLink {
    /// The block that holds the link.
    pub block: BlockId,
    /// `None` if no page has the typed title.
    pub to: Option<PageLink>,
    pub title: Arc<str>,
    pub kind: LinkKind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkKind {
    /// A title inside text.
    Mention,
    /// Other text that links to a page.
    Text,
    /// A block that links to a page.
    Block,
    /// A page inside this one.
    SubPage,
}

impl LinkKind {
    pub const ALL: [Self; 4] = [Self::Mention, Self::Text, Self::Block, Self::SubPage];
}

/// Whether a page has to-dos, and if any are left.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum Checklist {
    #[default]
    None,
    Unfinished,
    Finished,
}

impl Checklist {
    pub const ALL: [Self; 3] = [Self::None, Self::Unfinished, Self::Finished];
}

impl PageFacts {
    pub fn new(blocks: &[Block]) -> Self {
        let mut facts = Self::default();
        let mut tags = BTreeSet::new();
        // Synced blocks are stored apart from the page, with IDs that can
        // change. Links to them go to the block around them.
        let mut synced: Option<&Block> = None;
        for block in blocks {
            if synced.is_some_and(|around| block.depth <= around.depth) {
                synced = None;
            }
            if let Some(place) = block.synced() {
                facts.synced.push(place);
                synced = Some(block);
            }
            let reminders = facts.reminders.len();
            facts.read(block, synced.unwrap_or(block).id, &mut tags);
            // Only the original of a synced block reminds, not every copy.
            let place = synced.and_then(Block::synced);
            if place.is_some_and(|(_, role)| role == SyncRole::Copy) {
                facts.reminders.truncate(reminders);
            }
        }
        facts.tags = tags.into_iter().collect();
        facts
    }

    fn read_files(&mut self, block: &Block, place: BlockId) {
        let preview = |hash: &FileHash| PageFile {
            block: place,
            kind: PageFileKind::Preview,
            title: "".into(),
            hash: Some(hash.clone()),
            size: 0,
            url: None,
        };
        let website = |url: &Arc<str>, title: Option<&Arc<str>>| PageFile {
            block: place,
            kind: PageFileKind::Website,
            title: title.unwrap_or(url).clone(),
            hash: None,
            size: 0,
            url: Some(url.clone()),
        };
        match &block.kind {
            BlockKind::Media(media) => {
                let Some(StoredFile { hash, name, size }) = &media.file else {
                    return;
                };
                self.files.push(PageFile {
                    block: place,
                    kind: PageFileKind::Media(media.kind),
                    title: name.clone(),
                    hash: Some(hash.clone()),
                    size: *size,
                    url: None,
                });
            }
            BlockKind::Bookmark(bookmark) => {
                self.files
                    .push(website(&bookmark.url, bookmark.title.as_ref()));
                let pictures = bookmark.icon.iter().chain(&bookmark.picture);
                self.files.extend(pictures.map(preview));
            }
            BlockKind::Embed(embed) => {
                self.files.push(website(&embed.url, embed.title.as_ref()));
            }
            BlockKind::Text { text, .. } => {
                for mention in text.mentions() {
                    match mention {
                        Mention::Web { url, title, icon } => {
                            self.files.push(website(url, Some(title)));
                            self.files.extend(icon.iter().map(preview));
                        }
                        Mention::Emoji { hash, .. } => self.files.push(preview(hash)),
                        Mention::Page { .. }
                        | Mention::NoPage { .. }
                        | Mention::Date { .. }
                        | Mention::Tag(_)
                        | Mention::Equation { .. } => {}
                    }
                }
            }
            BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Columns
            | BlockKind::Column { .. }
            | BlockKind::Table(_)
            | BlockKind::Row
            | BlockKind::Synced { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => {}
        }
    }

    /// `place` is the block that links and files are said to be in.
    fn read(&mut self, block: &Block, place: BlockId, tags: &mut BTreeSet<Tag>) {
        self.read_files(block, place);
        let mut link = |to, title: &Arc<str>, kind| {
            self.links.push(OutgoingLink {
                block: place,
                to,
                title: title.clone(),
                kind,
            });
        };
        let (kind, text) = match &block.kind {
            BlockKind::Text { kind, text } => (kind, text),
            BlockKind::Page { page, title, role } => {
                let kind = match role {
                    PageRole::SubPage | PageRole::Inline => LinkKind::SubPage,
                    PageRole::Link => LinkKind::Block,
                };
                return link(Some(PageLink::page(*page)), title, kind);
            }
            BlockKind::Divider
            | BlockKind::Columns
            | BlockKind::Column { .. }
            | BlockKind::Table(_)
            | BlockKind::Row
            | BlockKind::Synced { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Media(_)
            | BlockKind::Bookmark(_)
            | BlockKind::Embed(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => return,
        };
        let mut last_link = None;
        for (range, style) in text.runs() {
            match &style.mention {
                Some(Mention::Page { link: to, title }) => {
                    link(Some(*to), title, LinkKind::Mention);
                }
                Some(Mention::NoPage { title }) => link(None, title, LinkKind::Mention),
                Some(Mention::Tag(tag)) => _ = tags.insert(tag.clone()),
                Some(Mention::Date {
                    date,
                    time,
                    remind: Some(remind),
                    ..
                }) => self.reminders.extend(
                    remind
                        .at(*date, *time)
                        .map(|at| Reminder { block: place, at }),
                ),
                Some(
                    Mention::Date { .. }
                    | Mention::Equation { .. }
                    | Mention::Emoji { .. }
                    | Mention::Web { .. },
                )
                | None => {}
            }
            // One link can be several runs, such as when a word in it is bold.
            let is_new = style.link != last_link;
            last_link.clone_from(&style.link);
            let to = style.link.as_deref().filter(|_| is_new);
            if let Some(to) = to.and_then(|to| to.parse().ok()) {
                link(Some(to), &text.as_str()[range].into(), LinkKind::Text);
            }
        }
        if let TextKind::ToDo { checked } = kind {
            self.checklist = match (self.checklist, checked) {
                (Checklist::Unfinished, _) | (_, false) => Checklist::Unfinished,
                (Checklist::None | Checklist::Finished, true) => Checklist::Finished,
            };
        }
    }
}

/// Brings titles and dates in some blocks up to date, and returns which blocks
/// changed. A page that `title` doesn't know keeps the title it had.
///
/// This only changes how mentions read, never the length of the text.
pub fn relabel(
    blocks: &mut [Block],
    today: Date,
    title: impl Fn(PageId) -> Option<Arc<str>>,
) -> Vec<usize> {
    let refresh = |slot: &mut Arc<str>, new: Option<Arc<str>>| match new {
        Some(new) if *slot != new => {
            *slot = new;
            true
        }
        _ => false,
    };
    let mut changed = Vec::new();
    for (index, block) in blocks.iter_mut().enumerate() {
        let is_changed = match &mut block.kind {
            BlockKind::Page {
                page, title: slot, ..
            } => refresh(slot, title(*page)),
            BlockKind::Text { text, .. } => {
                let mut is_changed = false;
                for mention in text.mentions_mut() {
                    is_changed |= match mention {
                        Mention::Page { link, title: slot } => refresh(slot, title(link.page)),
                        Mention::Date {
                            date, label, time, ..
                        } => refresh(label, Some(moment_label(*date, *time, today).into())),
                        Mention::NoPage { .. }
                        | Mention::Tag(_)
                        | Mention::Equation { .. }
                        | Mention::Emoji { .. }
                        | Mention::Web { .. } => false,
                    };
                }
                is_changed
            }
            BlockKind::Divider
            | BlockKind::Columns
            | BlockKind::Column { .. }
            | BlockKind::Table(_)
            | BlockKind::Row
            | BlockKind::Synced { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Media(_)
            | BlockKind::Bookmark(_)
            | BlockKind::Embed(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => false,
        };
        if is_changed {
            changed.push(index);
        }
    }
    changed
}

/// Whether two titles name the same page. Capital letters don't matter.
pub fn is_same_title(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

/// Points links without a page at one that now has their title. `is_gone` tells
/// which pages were deleted for good. Returns whether anything changed. The length
/// of the text stays the same.
pub fn find_missing_page(
    blocks: &mut [Block],
    title: &str,
    page: PageId,
    is_gone: impl Fn(PageId) -> bool,
) -> bool {
    let mut changed = false;
    for mention in blocks
        .iter_mut()
        .filter_map(Block::text_mut)
        .flat_map(RichText::mentions_mut)
    {
        let missing = match mention {
            Mention::NoPage { title } => Some(title),
            Mention::Page { link, title } if is_gone(link.page) => Some(title),
            Mention::Page { .. }
            | Mention::Date { .. }
            | Mention::Tag(_)
            | Mention::Equation { .. }
            | Mention::Emoji { .. }
            | Mention::Web { .. } => None,
        };
        if missing.is_some_and(|missing| is_same_title(missing, title)) {
            *mention = Mention::Page {
                link: PageLink::page(page),
                title: title.into(),
            };
            changed = true;
        }
    }
    changed
}

/// Renames a tag in some blocks, or turns it into plain text if `to` is `None`.
/// Returns whether anything changed.
pub fn replace_tag(blocks: &mut [Block], from: &Tag, to: Option<&Tag>) -> bool {
    let is_from =
        |mention: Option<&Mention>| matches!(mention, Some(Mention::Tag(tag)) if tag == from);
    let mut changed = false;
    for text in blocks.iter_mut().filter_map(Block::text_mut) {
        if !text.mentions().any(|mention| is_from(Some(mention))) {
            continue;
        }
        changed = true;
        let mut new = RichText::default();
        for (range, style) in text.runs() {
            if !is_from(style.mention.as_ref()) {
                new.push(&text.as_str()[range], style);
                continue;
            }
            for _ in text.as_str()[range].chars() {
                match to {
                    Some(tag) => {
                        let mention = Mention::Tag(tag.clone());
                        new.append(&RichText::mention(mention, style));
                    }
                    None => {
                        let style = Style {
                            mention: None,
                            ..style.clone()
                        };
                        // Without the `#`, or the next edit could make it a tag again.
                        new.push(from.as_str(), &style);
                    }
                }
            }
        }
        *text = new;
    }
    changed
}

#[cfg(test)]
mod tests {
    use jiff::civil::date;

    use super::*;

    fn mention(mention: Mention) -> RichText {
        RichText::mention(mention, &Style::default())
    }

    fn tag(name: &str) -> Tag {
        name.parse().unwrap()
    }

    fn page_mention(page: PageId, title: &str) -> RichText {
        mention(Mention::Page {
            link: PageLink::page(page),
            title: title.into(),
        })
    }

    #[test]
    fn a_page_knows_its_links_tags_and_checklists() {
        let (a, b, c) = (PageId::new(), PageId::new(), PageId::new());
        let mut line = page_mention(a, "A");
        line.append(&mention(Mention::Tag(tag("work"))));
        line.append(&mention(Mention::NoPage {
            title: "Later".into(),
        }));
        let link = Style {
            link: Some(PageLink::page(b).to_string().into()),
            ..Style::default()
        };
        line.push("bee", &link);
        let web = Style {
            link: Some("https://a.b".into()),
            ..Style::default()
        };
        line.push("web", &web);
        let mut again = mention(Mention::Tag(tag("work")));
        again.append(&mention(Mention::Tag(tag("home"))));
        let blocks = [
            Block::paragraph(line),
            Block::text_block(TextKind::ToDo { checked: true }, again),
            Block::page(c, "C", PageRole::SubPage),
        ];
        let facts = PageFacts::new(&blocks);
        assert_eq!(facts.tags, [tag("home"), tag("work")]);
        assert_eq!(facts.checklist, Checklist::Finished);
        let links: Vec<_> = facts
            .links
            .iter()
            .map(|link| (link.to.map(|to| to.page), &*link.title, link.kind))
            .collect();
        assert_eq!(
            links,
            [
                (Some(a), "A", LinkKind::Mention),
                (None, "Later", LinkKind::Mention),
                (Some(b), "bee", LinkKind::Text),
                (Some(c), "C", LinkKind::SubPage),
            ]
        );
    }

    #[test]
    fn one_open_to_do_makes_a_checklist_unfinished() {
        let to_do = |checked| Block::text_block(TextKind::ToDo { checked }, "x");
        let of = |blocks: &[Block]| PageFacts::new(blocks).checklist;
        assert_eq!(of(&[]), Checklist::None);
        assert_eq!(
            of(&[to_do(true), to_do(false), to_do(true)]),
            Checklist::Unfinished
        );
    }

    #[test]
    fn renaming_a_page_changes_labels_but_no_offsets() {
        let page = PageId::new();
        let mut line = RichText::from("see ");
        line.append(&page_mention(page, "Old"));
        let mut blocks = [
            Block::paragraph(line),
            Block::paragraph("other"),
            Block::page(page, "Old", PageRole::Link),
        ];
        let length = blocks[0].text().unwrap().len();
        let today = date(2026, 12, 26);
        let title = |id| (id == page).then(|| "A longer title".into());
        assert_eq!(relabel(&mut blocks, today, title), [0, 2]);
        assert_eq!(blocks[0].text().unwrap().to_text(), "see A longer title");
        assert_eq!(blocks[0].text().unwrap().len(), length);
        assert!(relabel(&mut blocks, today, title).is_empty());
        // A page that is gone keeps its last title.
        assert!(relabel(&mut blocks, today, |_| None).is_empty());
    }

    #[test]
    fn links_without_a_page_find_one_that_was_made_later() {
        let no_page = |title: &str| {
            mention(Mention::NoPage {
                title: title.into(),
            })
        };
        let mut line = RichText::from("see ");
        line.append(&no_page("later"));
        line.append(&no_page("Other"));
        let gone = PageId::new();
        line.append(&mention(Mention::Page {
            link: PageLink::page(gone),
            title: "Later".into(),
        }));
        let mut blocks = [Block::paragraph(line)];
        let page = PageId::new();
        let mut find = || find_missing_page(&mut blocks, "Later", page, |page| page == gone);
        assert!(find());
        assert!(!find());
        let links = PageFacts::new(&blocks).links;
        assert_eq!(links[0].to, Some(PageLink::page(page)));
        assert_eq!(&*links[0].title, "Later");
        assert_eq!(links[1].to, None);
        assert_eq!(links[2].to, links[0].to);
    }

    #[test]
    fn tags_can_be_renamed_merged_and_turned_into_text() {
        let mut line = mention(Mention::Tag(tag("old")));
        line.append(&mention(Mention::Tag(tag("new"))));
        let mut blocks = [Block::paragraph(line), Block::paragraph("old")];
        assert!(replace_tag(&mut blocks, &tag("old"), Some(&tag("new"))));
        assert_eq!(PageFacts::new(&blocks).tags, [tag("new")]);
        assert!(!replace_tag(&mut blocks, &tag("old"), None));
        assert!(replace_tag(&mut blocks, &tag("new"), None));
        assert_eq!(blocks[0].text(), Some(&RichText::from("newnew")));
    }
}
