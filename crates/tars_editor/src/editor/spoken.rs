//! What a screen reader is told about the page: its text, and where the cursor is.

use std::ops::Range;

use gpui::{A11ySubtreeBuilder, accesskit};
use tars_core::{Block, BlockKind, Level, MediaKind, Position, TextKind, number_label};
use unicode_segmentation::UnicodeSegmentation as _;

use super::Editor;

/// Screen readers hear about this many rows before and after the cursor. All of
/// a long page would be too much to build for every frame.
const ROWS_AROUND: usize = 200;
/// Where words start is counted in bytes, so no run may be longer.
const RUN_LENGTH: usize = 255;

/// One block as a line of text.
struct Line {
    /// The block, counted from the start of the page.
    block: usize,
    /// What kind of block it is, in words.
    before: String,
    text: String,
}

/// A place in the text: the line, and the character in it.
type Place = (usize, usize);

pub(crate) struct Spoken {
    lines: Vec<Line>,
    /// Where selecting started, and the cursor.
    selection: Option<(Place, Place)>,
}

const fn level_name(level: Level) -> &'static str {
    match level {
        Level::One => "Heading 1: ",
        Level::Two => "Heading 2: ",
        Level::Three => "Heading 3: ",
    }
}

/// What sighted people see of a block besides its words, or `None` for one that
/// only arranges others.
fn words_for(block: &Block, number: &str) -> Option<(String, String)> {
    let named = |kind: &str, name: &str| Some((format!("{kind}: "), name.to_owned()));
    let alone = |kind: &str| Some((String::new(), kind.to_owned()));
    match &block.kind {
        BlockKind::Text { kind, text } => {
            let before = match kind {
                TextKind::Paragraph | TextKind::Cell(_) => String::new(),
                TextKind::Heading(level) | TextKind::ToggleHeading { level, .. } => {
                    level_name(*level).into()
                }
                TextKind::Bullet => "• ".into(),
                TextKind::Number => format!("{number} "),
                TextKind::ToDo { checked: true } => "Done: ".into(),
                TextKind::ToDo { checked: false } => "To do: ".into(),
                TextKind::Toggle { open: true } => "Open toggle: ".into(),
                TextKind::Toggle { open: false } => "Closed toggle: ".into(),
                TextKind::Quote => "Quote: ".into(),
                TextKind::Callout { icon } => format!("{icon} "),
                TextKind::Caption => "Caption: ".into(),
                TextKind::Code { .. } => "Code: ".into(),
            };
            Some((before, text.to_text().into_owned()))
        }
        BlockKind::Divider => alone("Dividing line"),
        BlockKind::Page { title, .. } => named("Page", title),
        BlockKind::Table(_) => alone("Table"),
        BlockKind::Synced { .. } => alone("Synced blocks"),
        BlockKind::Contents => alone("Table of contents"),
        BlockKind::Media(media) => {
            let kind = match media.kind {
                MediaKind::Image if media.is_drawing() => "Drawing",
                MediaKind::Image => "Picture",
                MediaKind::Video => "Video",
                MediaKind::Audio => "Sound",
                MediaKind::Pdf => "PDF",
                MediaKind::File => "File",
            };
            named(kind, media.file.as_ref().map_or("empty", |file| &file.name))
        }
        BlockKind::Bookmark(bookmark) => {
            named("Bookmark", bookmark.title.as_ref().unwrap_or(&bookmark.url))
        }
        BlockKind::Embed(embed) => named("Web page", &embed.url),
        BlockKind::Equation(source) => named("Equation", source),
        BlockKind::Button(_) => alone("Button"),
        BlockKind::Unknown { .. } => alone("Block from a newer version of Tars"),
        BlockKind::Columns | BlockKind::Column { .. } | BlockKind::Row | BlockKind::Breadcrumb => {
            None
        }
    }
}

fn characters(text: &str) -> usize {
    text.graphemes(true).count()
}

impl Editor {
    /// Only worth calling while a screen reader listens.
    pub(crate) fn spoken(&self) -> Spoken {
        let blocks = self.document.blocks();
        let cursor = self
            .chosen_head()
            .and_then(|id| self.row_of_id(id))
            .or_else(|| self.row_of(self.selection.head.block))
            .unwrap_or_default();
        let first = cursor.saturating_sub(ROWS_AROUND);
        let last = (cursor + ROWS_AROUND).min(self.rows.len());
        let mut lines = Vec::with_capacity(last - first);
        let mut chosen: Option<Range<usize>> = None;
        for row in first..last {
            let shown = &self.rows[row];
            let number = number_label(shown.number, shown.list_level);
            let Some((before, text)) = words_for(&blocks[shown.block], &number) else {
                continue;
            };
            if self.is_chosen(row) {
                let start = chosen.map_or(lines.len(), |chosen| chosen.start);
                chosen = Some(start..lines.len());
            }
            lines.push(Line {
                block: shown.block,
                before,
                text,
            });
        }
        let selection = match chosen {
            Some(chosen) => {
                let last = &lines[chosen.end];
                let end = characters(&last.before) + characters(&last.text);
                Some(((chosen.start, 0), (chosen.end, end)))
            }
            None => self
                .place_of(&lines, self.selection.anchor)
                .zip(self.place_of(&lines, self.selection.head)),
        };
        Spoken { lines, selection }
    }

    /// A position that is too far away is at the first or last line.
    fn place_of(&self, lines: &[Line], at: Position) -> Option<Place> {
        let index = lines.partition_point(|line| line.block < at.block);
        let Some(line) = lines.get(index) else {
            let last = lines.last()?;
            let end = characters(&last.before) + characters(&last.text);
            return Some((lines.len() - 1, end));
        };
        if line.block != at.block {
            return Some((index, 0));
        }
        let text = self.document.text(at.block)?;
        // Mentions are one character in the page, but are written out here.
        let before = characters(&text.slice(0..at.offset).to_text());
        Some((index, characters(&line.before) + before))
    }
}

impl Spoken {
    /// Puts the text below the node of the page.
    pub(super) fn tell(self, builder: &mut A11ySubtreeBuilder) {
        // The nodes of each line.
        let mut runs: Vec<Vec<accesskit::NodeId>> = Vec::with_capacity(self.lines.len());
        let count = self.lines.len();
        for (index, line) in self.lines.into_iter().enumerate() {
            let mut text = line.before + &line.text;
            if index + 1 < count {
                text.push('\n');
            }
            let letters: Vec<&str> = text.graphemes(true).collect();
            let parts: Vec<&[&str]> = if letters.is_empty() {
                vec![&[]]
            } else {
                letters.chunks(RUN_LENGTH).collect()
            };
            let ids: Vec<_> = (0..parts.len())
                .map(|part| builder.synthetic_node_id((line.block, part)))
                .collect();
            for (part, letters) in parts.iter().enumerate() {
                let mut node = accesskit::Node::new(accesskit::Role::TextRun);
                node.set_value(letters.concat());
                let lengths = letters.iter().map(|letter| letter.len());
                // No letter is that long, except in text made to break things.
                let lengths = lengths.map(|length| u8::try_from(length).unwrap_or(u8::MAX));
                node.set_character_lengths(lengths.collect::<Vec<_>>());
                node.set_word_starts(word_starts(letters));
                if let Some(before) = part.checked_sub(1) {
                    node.set_previous_on_line(ids[before]);
                }
                if let Some(next) = ids.get(part + 1) {
                    node.set_next_on_line(*next);
                }
                builder.push_child(ids[part], node);
            }
            runs.push(ids);
        }
        let position = |(line, character): Place| {
            let ids = runs.get(line)?;
            let part = (character / RUN_LENGTH).min(ids.len() - 1);
            Some(accesskit::TextPosition {
                node: ids[part],
                character_index: character - part * RUN_LENGTH,
            })
        };
        let selection = self
            .selection
            .and_then(|(anchor, head)| position(anchor).zip(position(head)));
        if let Some((anchor, focus)) = selection {
            let selection = accesskit::TextSelection { anchor, focus };
            builder.parent_node().set_text_selection(selection);
        }
    }
}

#[cfg(test)]
impl Spoken {
    /// Each line, with `[` and `|` where the selection starts and ends.
    pub(crate) fn marked(&self) -> Vec<String> {
        let mark = |index: usize, line: &Line| {
            let text = line.before.clone() + &line.text;
            let mut letters: Vec<&str> = text.graphemes(true).collect();
            if let Some((anchor, head)) = self.selection {
                let mut marks = vec![(head, "|")];
                marks.extend((anchor != head).then_some((anchor, "[")));
                marks.sort_by_key(|(place, _)| std::cmp::Reverse(*place));
                for ((line, at), mark) in marks {
                    if line == index {
                        letters.insert(at, mark);
                    }
                }
            }
            letters.concat()
        };
        let lines = self.lines.iter().enumerate();
        lines.map(|(index, line)| mark(index, line)).collect()
    }
}

/// Which letters start a word.
fn word_starts(letters: &[&str]) -> Vec<u8> {
    let is_space = |letter: &str| letter.chars().all(char::is_whitespace);
    letters
        .iter()
        .enumerate()
        .filter(|(index, letter)| {
            !is_space(letter)
                && index
                    .checked_sub(1)
                    .is_none_or(|before| is_space(letters[before]))
        })
        .filter_map(|(index, _)| u8::try_from(index).ok())
        .collect()
}
