//! Turns what other apps write as text into what Tars has for it: pages inside
//! pages, links by title, tags and properties at the start of a file.

use std::{collections::HashMap, sync::Arc};

use jiff::civil::Date;
use tars_core::{
    Block, BlockKind, Mark, Media, Mention, PageId, PageLink, PageRole, RichText, Style, Tag,
    TextKind, is_same_title, relabel, tidy_blocks,
};

use crate::import::Links;

pub(crate) struct Polish<'a> {
    pub links: &'a Links<'a>,
    /// The titles of all pages that are imported.
    pub titles: &'a HashMap<PageId, String>,
    /// The pages inside this one.
    pub own: &'a [PageId],
    /// Whether `[[Title]]` and `#tag` mean something.
    pub finds_words: bool,
    pub today: Date,
}

#[derive(Default)]
pub(crate) struct Finished {
    pub blocks: Vec<Block>,
}

impl Polish<'_> {
    pub(crate) fn run(&self, blocks: Vec<Block>) -> Finished {
        let mut out: Vec<Block> = Vec::with_capacity(blocks.len());
        let mut missing: Vec<PageId> = self.own.to_vec();
        let depths: Vec<_> = blocks.iter().map(|block| block.depth).collect();
        for (index, mut block) in blocks.into_iter().enumerate() {
            let has_inside = depths
                .get(index + 1)
                .is_some_and(|next| *next > block.depth);
            let BlockKind::Text { kind, text } = &mut block.kind else {
                out.push(block);
                continue;
            };
            if !kind.accepts_marks() {
                out.push(block);
                continue;
            }
            let is_paragraph = *kind == TextKind::Paragraph;
            let is_cell = matches!(kind, TextKind::Cell(_));
            let mut media = Vec::new();
            *text = self.text(text, (!is_cell).then_some(&mut media));
            if is_paragraph
                && !has_inside
                && media.is_empty()
                && let Some((page, title)) = self.only_page(text, &missing)
            {
                let place = missing.iter().position(|own| *own == page);
                let role = if let Some(place) = place {
                    missing.remove(place);
                    PageRole::SubPage
                } else {
                    PageRole::Link
                };
                out.push(Block {
                    kind: Block::page(page, title, role).kind,
                    ..block
                });
                continue;
            }
            let is_gone = is_paragraph && !media.is_empty() && text.as_str().trim().is_empty();
            let depth = block.depth;
            let inner = usize::from(has_inside || (!is_paragraph && block.accepts_children()));
            if !is_gone {
                out.push(block);
            }
            out.extend(media.into_iter().map(|media| media.at_depth(depth + inner)));
        }
        out.extend(missing.into_iter().map(|page| {
            let title = self.titles.get(&page).map_or("", |title| title);
            Block::page(page, title, PageRole::SubPage)
        }));
        let mut blocks = tidy_blocks(&out);
        relabel(&mut blocks, self.today, |page| {
            self.titles.get(&page).map(|title| title.as_str().into())
        });
        Finished { blocks }
    }

    /// The page that a line is only about.
    fn only_page(&self, text: &RichText, missing: &[PageId]) -> Option<(PageId, Arc<str>)> {
        let mut runs = text
            .runs()
            .filter(|(range, _)| !text.as_str()[range.clone()].trim().is_empty());
        let (range, style) = runs.next()?;
        if runs.next().is_some() {
            return None;
        }
        if let Some(Mention::Page { link, title }) = &style.mention {
            let is_one = range.len() == tars_core::MENTION.len_utf8();
            return is_one.then(|| (link.page, title.clone()));
        }
        let link = style.link.as_ref()?.parse::<PageLink>().ok()?;
        // Its text would be lost, but a page inside has to be somewhere.
        let title = self.titles.get(&link.page)?;
        missing
            .contains(&link.page)
            .then(|| (link.page, title.as_str().into()))
    }

    /// `media` takes the pictures in the text, if there is room for them.
    fn text(&self, text: &RichText, mut media: Option<&mut Vec<Block>>) -> RichText {
        let mut out = RichText::default();
        for (range, style) in text.runs() {
            let run = &text.as_str()[range.clone()];
            if style.mention.is_some() || style.marks.has(Mark::Code) {
                out.append(&text.slice(range));
                continue;
            }
            if let Some(link) = &style.link {
                let link = link.parse::<PageLink>().ok();
                match link.and_then(|link| Some((link, self.titles.get(&link.page)?))) {
                    Some((link, title)) if is_title(run, title) => {
                        let title = title.as_str().into();
                        out.append(&page_mention(link, title, style));
                    }
                    _ => out.push(run, style),
                }
                continue;
            }
            if !self.finds_words {
                out.push(run, style);
                continue;
            }
            let before = text.as_str()[..range.start].chars().next_back();
            self.words(run, before, style, &mut media, &mut out);
        }
        out
    }

    /// Finds `[[Title]]`, `![[picture.png]]` and `#tag`.
    fn words(
        &self,
        text: &str,
        mut before: Option<char>,
        style: &Style,
        media: &mut Option<&mut Vec<Block>>,
        out: &mut RichText,
    ) {
        let mut plain = 0;
        let mut at = 0;
        while let Some(char) = text[at..].chars().next() {
            let rest = &text[at..];
            let (is_shown, after) = match rest.strip_prefix('!') {
                Some(after) => (true, after),
                None => (false, rest),
            };
            let named = after
                .strip_prefix("[[")
                .and_then(|after| after.split_once("]]"))
                .map(|(name, _)| name)
                .filter(|name| !name.trim().is_empty() && !name.contains(['[', '\n']));
            let mut end = at + char.len_utf8();
            if let Some(name) = named
                && let Some(found) = self.wiki(name, is_shown, style, media)
            {
                out.push(&text[plain..at], style);
                out.append(&found);
                end = at + usize::from(is_shown) + name.len() + 4;
                plain = end;
            } else if char == '#'
                && before.is_none_or(|before| before.is_whitespace() || before == '(')
            {
                let name = rest[1..]
                    .split(|char| !Tag::allows(char))
                    .next()
                    .unwrap_or_default();
                if let Ok(tag) = name.parse::<Tag>() {
                    out.push(&text[plain..at], style);
                    out.append(&RichText::mention(Mention::Tag(tag), style));
                    end = at + 1 + name.len();
                    plain = end;
                }
            }
            before = text[..end].chars().next_back();
            at = end;
        }
        out.push(&text[plain..], style);
    }

    fn wiki(
        &self,
        name: &str,
        is_shown: bool,
        style: &Style,
        media: &mut Option<&mut Vec<Block>>,
    ) -> Option<RichText> {
        let (target, label) = match name.split_once('|') {
            Some((target, label)) => (target.trim(), Some(label.trim())),
            None => (name.trim(), None),
        };
        // Obsidian also links to headings and blocks.
        let title = target.split(['#', '^']).next().unwrap_or_default().trim();
        if title.is_empty() {
            return None;
        }
        let file = self.links.find_named(title);
        let page = file.and_then(|file| self.links.page_of(file));
        let page = page.and_then(|page| Some((page, self.titles.get(&page)?)));
        if let Some((page, known)) = page {
            let link = PageLink::page(page);
            // The label of a page that is shown whole is its size.
            return Some(
                match label.filter(|label| !is_shown && !is_title(label, known)) {
                    Some(label) => {
                        let link = Some(link.to_string().into());
                        RichText::styled(
                            label,
                            &Style {
                                link,
                                ..style.clone()
                            },
                        )
                    }
                    None => page_mention(link, known.as_str().into(), style),
                },
            );
        }
        if let Some(file) = file
            && let Some(media) = media
            && let Some(file) = self.links.keep_file(file)
        {
            media.push(Block::media(Media::of(file)));
            return Some(RichText::default());
        }
        let shown = title.rsplit('/').next().unwrap_or(title);
        Some(RichText::mention(
            Mention::NoPage {
                title: shown.into(),
            },
            style,
        ))
    }
}

fn page_mention(link: PageLink, title: Arc<str>, style: &Style) -> RichText {
    let style = Style {
        link: None,
        ..style.clone()
    };
    RichText::mention(Mention::Page { link, title }, &style)
}

/// Whether a text is only the title of the page that it leads to.
fn is_title(text: &str, title: &str) -> bool {
    is_same_title(text, title)
        || (title.is_empty() && matches!(text.trim(), "New Note" | "Untitled"))
}

/// Names and values between lines of `---` at the start of a Markdown file.
#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct FrontMatter(Vec<(String, Vec<String>)>);

fn unquoted(text: &str) -> String {
    let text = text.trim();
    let inner = ['"', '\'']
        .into_iter()
        .find_map(|sign| text.strip_prefix(sign)?.strip_suffix(sign));
    inner.unwrap_or(text).to_owned()
}

/// Splits a file into its properties and the rest.
pub(crate) fn front_matter(text: &str) -> (Option<FrontMatter>, &str) {
    let Some(inner) = text.strip_prefix("---\n") else {
        return (None, text);
    };
    let mut end = 0;
    let mut found: Vec<(String, Vec<String>)> = Vec::new();
    for line in inner.split_inclusive('\n') {
        end += line.len();
        let line = line.trim_end();
        if line == "---" {
            return (Some(FrontMatter(found)), &inner[end..]);
        }
        let item = line.trim_start().strip_prefix("- ");
        if let (Some(item), Some((_, values))) = (item, found.last_mut()) {
            values.push(unquoted(item));
        } else if let Some((name, value)) = line.split_once(':')
            && !name.is_empty()
            && !name.starts_with(char::is_whitespace)
        {
            let value = value.trim();
            let list = value
                .strip_prefix('[')
                .and_then(|list| list.strip_suffix(']'));
            let values = match list {
                Some(list) => list.split(',').map(unquoted).collect(),
                None => vec![unquoted(value)],
            };
            let values = values.into_iter().filter(|value| !value.is_empty());
            found.push((unquoted(name), values.collect()));
        } else if let (false, Some((_, values))) = (line.trim().is_empty(), found.last_mut()) {
            values.push(line.trim().to_owned());
        } else if !line.trim().is_empty() {
            // Only a line across the page, and not properties.
            return (None, text);
        }
    }
    (None, text)
}

impl FrontMatter {
    /// Puts the properties where a note has them.
    pub(crate) fn apply(self, title: &mut Option<String>, blocks: &mut Vec<Block>) {
        let mut tags = RichText::default();
        let mut others = Vec::new();
        for (name, values) in self.0 {
            match name.to_lowercase().as_str() {
                "title" => {
                    if let Some(value) = values.into_iter().next() {
                        title.get_or_insert(value);
                    }
                }
                "tags" | "tag" => {
                    // One value can have several, with commas or spaces.
                    let names = values.iter().flat_map(|value| value.split([',', ' ']));
                    for name in names.filter(|name| !name.is_empty()) {
                        // A tag in a tag is one word here.
                        let name = name.replace('/', "-");
                        if !tags.is_empty() {
                            tags.push(" ", &Style::default());
                        }
                        match name.parse() {
                            Ok(tag) => {
                                tags.append(&RichText::mention(
                                    Mention::Tag(tag),
                                    &Style::default(),
                                ));
                            }
                            Err(_) => tags.push(&name, &Style::default()),
                        }
                    }
                }
                _ if values.is_empty() => {}
                _ => others.push(format!("{name}: {}", values.join(", "))),
            }
        }
        let mut start = Vec::new();
        if !tags.is_empty() {
            start.push(Block::paragraph(tags));
        }
        if !others.is_empty() {
            start.push(Block::text_block(
                TextKind::Toggle { open: false },
                "Properties",
            ));
            let lines = others
                .iter()
                .map(|line| Block::text_block(TextKind::Bullet, line.as_str()).at_depth(1));
            start.extend(lines);
        }
        blocks.splice(..0, start);
    }
}
