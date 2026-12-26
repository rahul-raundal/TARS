use std::{fmt::Write as _, sync::Arc};

use unicode_segmentation::UnicodeSegmentation as _;

use crate::{BlockId, PageId, RichText, Tint};

const PREVIEW_CHARS: usize = 160;

/// One piece of a page.
///
/// A page is a flat list. A block is inside the nearest block above it that has
/// a smaller `depth`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub id: BlockId,
    pub depth: usize,
    pub tint: Option<Tint>,
    pub kind: BlockKind,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BlockKind {
    Text {
        kind: TextKind,
        text: RichText,
    },
    Divider,
    /// Another page, shown as a line that opens it.
    Page {
        page: PageId,
        /// What it was called when last shown.
        title: Arc<str>,
        role: PageRole,
    },
    /// A block written by a newer version of Tars. Kept exactly as it was read.
    Unknown {
        kind: String,
        body: String,
    },
}

/// Why a page is shown inside another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRole {
    /// It lives here, and goes away with this block.
    SubPage,
    /// It lives somewhere else.
    Link,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    One,
    Two,
    Three,
}

impl Level {
    pub const ALL: [Self; 3] = [Self::One, Self::Two, Self::Three];

    pub const fn number(self) -> u8 {
        match self {
            Self::One => 1,
            Self::Two => 2,
            Self::Three => 3,
        }
    }

    /// Deeper headings, which other apps have, become the smallest one.
    pub const fn from_number(number: u8) -> Self {
        match number {
            0 | 1 => Self::One,
            2 => Self::Two,
            _ => Self::Three,
        }
    }
}

/// What a block of text is.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub enum TextKind {
    #[default]
    Paragraph,
    Heading(Level),
    ToggleHeading {
        level: Level,
        open: bool,
    },
    Bullet,
    Number,
    ToDo {
        checked: bool,
    },
    Toggle {
        open: bool,
    },
    Quote,
    Callout {
        /// An emoji.
        icon: Arc<str>,
    },
}

pub const DEFAULT_ICON: &str = "💡";

impl TextKind {
    pub fn callout() -> Self {
        Self::Callout {
            icon: DEFAULT_ICON.into(),
        }
    }

    /// Whether other blocks can be inside this one.
    pub const fn accepts_children(&self) -> bool {
        !matches!(self, Self::Heading(_))
    }

    pub const fn is_list(&self) -> bool {
        matches!(
            self,
            Self::Bullet | Self::Number | Self::ToDo { .. } | Self::Toggle { .. }
        )
    }

    /// `None` if the block can't be folded.
    pub const fn is_open(&self) -> Option<bool> {
        match self {
            Self::Toggle { open } | Self::ToggleHeading { open, .. } => Some(*open),
            Self::Paragraph
            | Self::Heading(_)
            | Self::Bullet
            | Self::Number
            | Self::ToDo { .. }
            | Self::Quote
            | Self::Callout { .. } => None,
        }
    }

    pub(crate) const fn open_mut(&mut self) -> Option<&mut bool> {
        match self {
            Self::Toggle { open } | Self::ToggleHeading { open, .. } => Some(open),
            Self::Paragraph
            | Self::Heading(_)
            | Self::Bullet
            | Self::Number
            | Self::ToDo { .. }
            | Self::Quote
            | Self::Callout { .. } => None,
        }
    }

    /// The same type of block, whatever its tick, icon or fold.
    pub fn is_same_type(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Heading(a), Self::Heading(b)) => a == b,
            (Self::ToggleHeading { level: a, .. }, Self::ToggleHeading { level: b, .. }) => a == b,
            _ => std::mem::discriminant(self) == std::mem::discriminant(other),
        }
    }

    /// The kind of a new item after this one.
    pub(crate) fn next_item(&self) -> Self {
        match self {
            Self::Bullet => Self::Bullet,
            Self::Number => Self::Number,
            Self::ToDo { .. } => Self::ToDo { checked: false },
            Self::Toggle { .. } => Self::Toggle { open: true },
            Self::Paragraph
            | Self::Heading(_)
            | Self::ToggleHeading { .. }
            | Self::Quote
            | Self::Callout { .. } => Self::Paragraph,
        }
    }
}

impl Block {
    pub fn text_block(kind: TextKind, text: impl Into<RichText>) -> Self {
        Self {
            id: BlockId::new(),
            depth: 0,
            tint: None,
            kind: BlockKind::Text {
                kind,
                text: text.into(),
            },
        }
    }

    pub fn paragraph(text: impl Into<RichText>) -> Self {
        Self::text_block(TextKind::Paragraph, text)
    }

    pub fn divider() -> Self {
        Self {
            id: BlockId::new(),
            depth: 0,
            tint: None,
            kind: BlockKind::Divider,
        }
    }

    pub fn page(page: PageId, title: impl Into<Arc<str>>, role: PageRole) -> Self {
        Self {
            id: BlockId::new(),
            depth: 0,
            tint: None,
            kind: BlockKind::Page {
                page,
                title: title.into(),
                role,
            },
        }
    }

    /// The page that lives in this block.
    pub const fn sub_page(&self) -> Option<PageId> {
        match &self.kind {
            BlockKind::Page {
                page,
                role: PageRole::SubPage,
                ..
            } => Some(*page),
            BlockKind::Page { .. }
            | BlockKind::Text { .. }
            | BlockKind::Divider
            | BlockKind::Unknown { .. } => None,
        }
    }

    /// Makes a page that lives here into a link to it. Copies need this, as a
    /// page can only live in one place.
    pub const fn link_sub_page(&mut self) {
        if let BlockKind::Page { role, .. } = &mut self.kind {
            *role = PageRole::Link;
        }
    }

    #[must_use]
    pub const fn at_depth(mut self, depth: usize) -> Self {
        self.depth = depth;
        self
    }

    /// The block's text, or `None` if it has none or it can't be read.
    pub const fn text(&self) -> Option<&RichText> {
        match &self.kind {
            BlockKind::Text { text, .. } => Some(text),
            BlockKind::Divider | BlockKind::Page { .. } | BlockKind::Unknown { .. } => None,
        }
    }

    pub(crate) const fn text_mut(&mut self) -> Option<&mut RichText> {
        match &mut self.kind {
            BlockKind::Text { text, .. } => Some(text),
            BlockKind::Divider | BlockKind::Page { .. } | BlockKind::Unknown { .. } => None,
        }
    }

    pub const fn text_kind(&self) -> Option<&TextKind> {
        match &self.kind {
            BlockKind::Text { kind, .. } => Some(kind),
            BlockKind::Divider | BlockKind::Page { .. } | BlockKind::Unknown { .. } => None,
        }
    }

    pub(crate) const fn text_kind_mut(&mut self) -> Option<&mut TextKind> {
        match &mut self.kind {
            BlockKind::Text { kind, .. } => Some(kind),
            BlockKind::Divider | BlockKind::Page { .. } | BlockKind::Unknown { .. } => None,
        }
    }

    pub const fn accepts_children(&self) -> bool {
        match &self.kind {
            BlockKind::Text { kind, .. } => kind.accepts_children(),
            BlockKind::Divider | BlockKind::Page { .. } => false,
            BlockKind::Unknown { .. } => true,
        }
    }

    /// Whether the blocks inside are hidden.
    pub fn is_closed(&self) -> bool {
        self.text_kind().and_then(TextKind::is_open) == Some(false)
    }
}

/// The page without formatting, with each block on its own line.
pub fn plain_text(blocks: &[Block]) -> String {
    let mut lines = Vec::with_capacity(blocks.len());
    for block in blocks {
        match &block.kind {
            BlockKind::Text { text, .. } => lines.push(text.to_text()),
            BlockKind::Page { title, .. } => lines.push(title.as_ref().into()),
            BlockKind::Divider | BlockKind::Unknown { .. } => {}
        }
    }
    lines.join("\n")
}

/// Text for other apps. Lists and headings are written as in Markdown.
pub fn text_for_other_apps(blocks: &[Block]) -> String {
    let top = blocks.iter().map(|block| block.depth).min().unwrap_or(0);
    let mut out = String::new();
    // How many items the numbered list at each depth has so far.
    let mut counts: Vec<usize> = Vec::new();
    for (index, block) in blocks.iter().enumerate() {
        if index > 0 {
            out.push('\n');
        }
        let depth = block.depth - top;
        let is_number = matches!(block.text_kind(), Some(TextKind::Number));
        counts.resize(depth + 1, 0);
        counts[depth] = if is_number { counts[depth] + 1 } else { 0 };
        out.extend(std::iter::repeat_n("    ", depth));
        match &block.kind {
            BlockKind::Divider => out.push_str("---"),
            BlockKind::Page { title, .. } => out.push_str(title),
            BlockKind::Unknown { .. } => {}
            BlockKind::Text { kind, text } => {
                match kind {
                    TextKind::Paragraph => {}
                    TextKind::Heading(level) | TextKind::ToggleHeading { level, .. } => {
                        out.extend(std::iter::repeat_n('#', level.number().into()));
                        out.push(' ');
                    }
                    TextKind::Bullet | TextKind::Toggle { .. } => out.push_str("- "),
                    // Writing to a string can't fail.
                    TextKind::Number => _ = write!(out, "{}. ", counts[depth]),
                    TextKind::ToDo { checked: true } => out.push_str("- [x] "),
                    TextKind::ToDo { checked: false } => out.push_str("- [ ] "),
                    TextKind::Quote => out.push_str("> "),
                    TextKind::Callout { icon } => _ = write!(out, "{icon} "),
                }
                out.push_str(&text.to_text());
            }
        }
    }
    out
}

/// The first line with any text, shortened for the notes list.
pub fn preview(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter_map(Block::text)
        .find_map(|text| {
            let text = text.to_text();
            let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
            Some(line.chars().take(PREVIEW_CHARS).collect())
        })
        .unwrap_or_default()
}

/// How much text there is.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct TextCount {
    pub words: usize,
    /// Characters as people see them, with spaces but without line breaks.
    pub characters: usize,
}

pub fn count_text(blocks: &[Block]) -> TextCount {
    let mut count = TextCount::default();
    for text in blocks.iter().filter_map(Block::text) {
        let text = text.to_text();
        count.words += text.unicode_words().count();
        count.characters += text.graphemes(true).filter(|part| *part != "\n").count();
    }
    count
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(lines: &[&str]) -> Vec<Block> {
        lines.iter().map(|line| Block::paragraph(*line)).collect()
    }

    #[test]
    fn preview_skips_blank_lines() {
        assert_eq!(preview(&page(&["", "   ", "\n  Hello  \nthere"])), "Hello");
        assert_eq!(preview(&page(&[""])), "");
        let long = "é".repeat(500);
        assert_eq!(preview(&page(&[&long])).chars().count(), PREVIEW_CHARS);
    }

    #[test]
    fn counting_uses_whole_words_and_visible_characters() {
        let count = count_text(&page(&["It's two", "नमस्ते 👨‍👩‍👧\nx"]));
        assert_eq!(count.words, 4);
        assert_eq!(count.characters, 8 + 3 + 1 + 1 + 1);
    }

    #[test]
    fn other_apps_get_lists_as_markdown() {
        let blocks = [
            Block::text_block(TextKind::Heading(Level::Two), "Plan"),
            Block::text_block(TextKind::Number, "one"),
            Block::text_block(TextKind::ToDo { checked: true }, "inside").at_depth(1),
            Block::text_block(TextKind::Number, "two"),
            Block::divider(),
            Block::text_block(TextKind::Number, "again"),
        ];
        assert_eq!(
            text_for_other_apps(&blocks),
            "## Plan\n1. one\n    - [x] inside\n2. two\n---\n1. again"
        );
    }
}
