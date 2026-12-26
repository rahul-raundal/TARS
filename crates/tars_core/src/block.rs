use std::sync::Arc;

use unicode_segmentation::UnicodeSegmentation as _;

use crate::{BlockId, Bookmark, Embed, Media, PageId, RichText, SyncId, Tint};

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
    /// Columns side by side. It only holds [`Self::Column`]s, at least two.
    Columns,
    Column {
        /// How wide it is compared with the others.
        share: u32,
    },
    /// It only holds [`Self::Row`]s of the same length.
    Table(Table),
    /// It only holds [`TextKind::Cell`]s.
    Row,
    /// Blocks that are shown in more than one place. Changing them here changes
    /// them everywhere.
    Synced {
        sync: SyncId,
        role: SyncRole,
    },
    /// The page's headings, as links.
    Contents,
    /// The pages that this one is inside.
    Breadcrumb,
    /// It may hold a [`TextKind::Caption`].
    Media(Box<Media>),
    Bookmark(Box<Bookmark>),
    /// It may hold a [`TextKind::Caption`].
    Embed(Box<Embed>),
    /// A formula written in LaTeX.
    Equation(Arc<str>),
    /// Does several things one after another when it is clicked. The steps are
    /// JSON that `tars_data` reads, as most of them are about databases.
    Button(Arc<str>),
    /// A block written by a newer version of Tars. Kept exactly as it was read.
    Unknown {
        kind: String,
        body: String,
    },
}

/// Whether synced blocks were made here or shown again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SyncRole {
    Original,
    Copy,
}

/// A table without its cells.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Table {
    /// The width of each column, in pixels at the normal text size.
    pub widths: Vec<u32>,
    pub header_row: bool,
    pub header_column: bool,
    /// Whether the columns are stretched to fill the page.
    pub fit_width: bool,
}

impl Table {
    pub const COLUMN_WIDTH: u32 = 120;
    pub const NARROWEST: u32 = 40;
    pub const WIDEST: u32 = 2000;

    pub fn new(columns: usize) -> Self {
        Self {
            widths: vec![Self::COLUMN_WIDTH; columns.max(1)],
            header_row: false,
            header_column: false,
            fit_width: false,
        }
    }
}

/// How many columns and rows a cell covers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    pub columns: usize,
    pub rows: usize,
}

impl Span {
    pub const ONE: Self = Self {
        columns: 1,
        rows: 1,
    };
}

/// Why a page is shown inside another one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PageRole {
    /// It lives here, and goes away with this block.
    SubPage,
    /// It lives here too, and is shown whole. Only databases are shown so.
    Inline,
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
    Code {
        /// A name such as `rust`. Empty for plain text.
        language: Arc<str>,
        wrap: bool,
        /// How a diagram is shown. Other languages only show the code.
        view: CodeView,
    },
    /// Text in a table.
    Cell(Span),
    /// Text under a picture, a file or code.
    Caption,
}

/// What is shown of the code of a diagram.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub enum CodeView {
    Code,
    Preview,
    #[default]
    Split,
}

impl CodeView {
    pub const ALL: [Self; 3] = [Self::Preview, Self::Code, Self::Split];

    pub const fn label(self) -> &'static str {
        match self {
            Self::Code => "Code",
            Self::Preview => "Preview",
            Self::Split => "Split",
        }
    }
}

pub const DEFAULT_ICON: &str = "💡";

impl TextKind {
    pub fn callout() -> Self {
        Self::Callout {
            icon: DEFAULT_ICON.into(),
        }
    }

    pub fn code() -> Self {
        Self::Code {
            language: "".into(),
            wrap: false,
            view: CodeView::Split,
        }
    }

    /// Whether this is code that can be drawn as a diagram.
    pub fn is_diagram(&self) -> bool {
        matches!(self, Self::Code { language, .. } if language.as_ref() == "mermaid")
    }

    /// Whether other blocks can be inside this one.
    pub const fn accepts_children(&self) -> bool {
        match self {
            Self::Paragraph
            | Self::ToggleHeading { .. }
            | Self::Bullet
            | Self::Number
            | Self::ToDo { .. }
            | Self::Toggle { .. }
            | Self::Quote
            | Self::Callout { .. } => true,
            // Code only has a caption.
            Self::Heading(_) | Self::Code { .. } | Self::Cell(_) | Self::Caption => false,
        }
    }

    /// Whether this is a part of another block, and means nothing without it.
    pub const fn is_part(&self) -> bool {
        matches!(self, Self::Cell(_) | Self::Caption)
    }

    /// Whether lines stay together in one block, so Enter adds a line.
    pub const fn keeps_lines(&self) -> bool {
        matches!(self, Self::Code { .. } | Self::Cell(_) | Self::Caption)
    }

    /// Whether its text can have formatting, links and mentions.
    pub const fn accepts_marks(&self) -> bool {
        !matches!(self, Self::Code { .. })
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
            | Self::Callout { .. }
            | Self::Code { .. }
            | Self::Cell(_)
            | Self::Caption => None,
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
            | Self::Callout { .. }
            | Self::Code { .. }
            | Self::Cell(_)
            | Self::Caption => None,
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
            | Self::Callout { .. }
            | Self::Code { .. }
            | Self::Cell(_)
            | Self::Caption => Self::Paragraph,
        }
    }
}

impl Block {
    pub fn text_block(kind: TextKind, text: impl Into<RichText>) -> Self {
        Self::new(BlockKind::Text {
            kind,
            text: text.into(),
        })
    }

    pub fn paragraph(text: impl Into<RichText>) -> Self {
        Self::text_block(TextKind::Paragraph, text)
    }

    pub fn new(kind: BlockKind) -> Self {
        Self {
            id: BlockId::new(),
            depth: 0,
            tint: None,
            kind,
        }
    }

    pub fn divider() -> Self {
        Self::new(BlockKind::Divider)
    }

    pub fn page(page: PageId, title: impl Into<Arc<str>>, role: PageRole) -> Self {
        Self::new(BlockKind::Page {
            page,
            title: title.into(),
            role,
        })
    }

    pub fn media(media: Media) -> Self {
        Self::new(BlockKind::Media(Box::new(media)))
    }

    pub fn cell(text: impl Into<RichText>) -> Self {
        Self::text_block(TextKind::Cell(Span::ONE), text)
    }

    /// The page that lives in this block.
    pub const fn sub_page(&self) -> Option<PageId> {
        match &self.kind {
            BlockKind::Page {
                page,
                role: PageRole::SubPage | PageRole::Inline,
                ..
            } => Some(*page),
            BlockKind::Page { .. }
            | BlockKind::Text { .. }
            | BlockKind::Divider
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
            BlockKind::Divider
            | BlockKind::Page { .. }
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
            | BlockKind::Unknown { .. } => None,
        }
    }

    pub(crate) const fn text_mut(&mut self) -> Option<&mut RichText> {
        match &mut self.kind {
            BlockKind::Text { text, .. } => Some(text),
            BlockKind::Divider
            | BlockKind::Page { .. }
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
            | BlockKind::Unknown { .. } => None,
        }
    }

    pub const fn text_kind(&self) -> Option<&TextKind> {
        match &self.kind {
            BlockKind::Text { kind, .. } => Some(kind),
            BlockKind::Divider
            | BlockKind::Page { .. }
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
            | BlockKind::Unknown { .. } => None,
        }
    }

    pub(crate) const fn text_kind_mut(&mut self) -> Option<&mut TextKind> {
        match &mut self.kind {
            BlockKind::Text { kind, .. } => Some(kind),
            BlockKind::Divider
            | BlockKind::Page { .. }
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
            | BlockKind::Unknown { .. } => None,
        }
    }

    /// Whether any kind of block can be inside this one.
    pub const fn accepts_children(&self) -> bool {
        match &self.kind {
            BlockKind::Text { kind, .. } => kind.accepts_children(),
            BlockKind::Column { .. } | BlockKind::Synced { .. } | BlockKind::Unknown { .. } => true,
            // Some of these hold blocks, but only of one kind.
            BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Columns
            | BlockKind::Table(_)
            | BlockKind::Row
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Media(_)
            | BlockKind::Bookmark(_)
            | BlockKind::Embed(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_) => false,
        }
    }

    /// Whether this is a part of another block, and means nothing without it.
    pub const fn is_part(&self) -> bool {
        match &self.kind {
            BlockKind::Text { kind, .. } => kind.is_part(),
            BlockKind::Column { .. } | BlockKind::Row => true,
            BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Columns
            | BlockKind::Table(_)
            | BlockKind::Synced { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Media(_)
            | BlockKind::Bookmark(_)
            | BlockKind::Embed(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => false,
        }
    }

    /// Whether a caption can be under this block.
    pub const fn has_caption(&self) -> bool {
        matches!(
            &self.kind,
            BlockKind::Media(_)
                | BlockKind::Embed(_)
                | BlockKind::Text {
                    kind: TextKind::Code { .. },
                    ..
                }
        )
    }

    /// Whether the blocks inside keep to themselves: text in them never joins
    /// text outside.
    pub(crate) const fn is_frame(&self) -> bool {
        match &self.kind {
            BlockKind::Text { kind, .. } => kind.is_part(),
            BlockKind::Column { .. } | BlockKind::Synced { .. } => true,
            BlockKind::Divider
            | BlockKind::Page { .. }
            | BlockKind::Columns
            | BlockKind::Table(_)
            | BlockKind::Row
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Media(_)
            | BlockKind::Bookmark(_)
            | BlockKind::Embed(_)
            | BlockKind::Equation(_)
            | BlockKind::Button(_)
            | BlockKind::Unknown { .. } => false,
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
            BlockKind::Media(media) => {
                if let Some(file) = &media.file {
                    lines.push(file.name.as_ref().into());
                }
            }
            BlockKind::Bookmark(bookmark) => {
                lines.push(
                    bookmark
                        .title
                        .as_ref()
                        .unwrap_or(&bookmark.url)
                        .as_ref()
                        .into(),
                );
            }
            BlockKind::Embed(embed) => lines.push(embed.url.as_ref().into()),
            BlockKind::Equation(source) => lines.push(source.as_ref().into()),
            BlockKind::Button(_)
            | BlockKind::Divider
            | BlockKind::Columns
            | BlockKind::Column { .. }
            | BlockKind::Table(_)
            | BlockKind::Row
            | BlockKind::Synced { .. }
            | BlockKind::Contents
            | BlockKind::Breadcrumb
            | BlockKind::Unknown { .. } => {}
        }
    }
    lines.join("\n")
}

/// The first line with any text, shortened for the notes list.
pub fn preview(blocks: &[Block]) -> String {
    blocks
        .iter()
        .filter(|block| block.text_kind() != Some(&TextKind::Caption))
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
}
