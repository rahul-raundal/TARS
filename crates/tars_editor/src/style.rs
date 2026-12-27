use gpui::{Hsla, Rems, SharedString};
use tars_core::Color;
use tars_media::Token;

/// Colours and sizes, chosen by the owner of the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorStyle {
    /// Uses the window's font if there is none.
    pub font: Option<SharedString>,
    /// Headings use the font of the text if there is none.
    pub heading_font: Option<SharedString>,
    pub text_size: Rems,
    /// Height of a line compared with the text size.
    pub line_height: f32,
    /// Space to the left and right of the text. The buttons for a block are
    /// drawn in it.
    pub margin: Rems,
    /// The widest that text can be. It fills the page if there is none.
    pub max_width: Option<Rems>,
    pub text: Hsla,
    pub muted: Hsla,
    pub link: Hsla,
    pub selection: Hsla,
    pub accent: Hsla,
    pub accent_text: Hsla,
    pub border: Hsla,
    pub popover: Hsla,
    pub hover: Hsla,
    /// Behind text that is being looked for, and behind the one shown now.
    pub found: Hsla,
    pub found_now: Hsla,
    /// Behind text with a comment.
    pub comment: Hsla,
    pub code_text: Hsla,
    pub code_background: Hsla,
    pub code_font: SharedString,
    pub code_colors: CodeColors,
    /// For something that went wrong.
    pub danger: Hsla,
    /// Around blocks that are shown in more than one place.
    pub synced: Hsla,
    pub is_dark: bool,
    /// In the order of [`Color::ALL`].
    pub text_tints: [Hsla; 9],
    pub background_tints: [Hsla; 9],
}

/// Colours of the parts of code.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CodeColors {
    pub comment: Hsla,
    pub text: Hsla,
    pub number: Hsla,
    pub keyword: Hsla,
    pub function: Hsla,
    pub kind: Hsla,
    pub name: Hsla,
    pub added: Hsla,
    pub removed: Hsla,
}

impl CodeColors {
    pub(crate) const fn of(&self, token: Token) -> Hsla {
        match token {
            Token::Comment => self.comment,
            Token::Text => self.text,
            Token::Number => self.number,
            Token::Keyword => self.keyword,
            Token::Function => self.function,
            Token::Type => self.kind,
            Token::Name => self.name,
            Token::Added => self.added,
            Token::Removed => self.removed,
        }
    }
}

impl EditorStyle {
    pub(crate) const fn text_tint(&self, color: Color) -> Hsla {
        self.text_tints[color as usize]
    }

    pub(crate) const fn background_tint(&self, color: Color) -> Hsla {
        self.background_tints[color as usize]
    }

    /// The widest that the text and its margins can be together.
    pub fn column_width(&self) -> Option<Rems> {
        Some(Rems(self.max_width?.0 + self.margin.0 * 2.))
    }
}
