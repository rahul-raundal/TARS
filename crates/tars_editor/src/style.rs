use gpui::{Hsla, Rems, SharedString};
use tars_core::Color;

/// Colours and sizes, chosen by the owner of the editor.
#[derive(Debug, Clone, PartialEq)]
pub struct EditorStyle {
    /// Uses the window's font if there is none.
    pub font: Option<SharedString>,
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
    pub code_text: Hsla,
    pub code_background: Hsla,
    pub code_font: SharedString,
    /// In the order of [`Color::ALL`].
    pub text_tints: [Hsla; 9],
    pub background_tints: [Hsla; 9],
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
