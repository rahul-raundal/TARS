//! Text with a look, which formulas and rollups can give.

use std::sync::Arc;

use tars_core::Color;

/// A part of a text that looks the same everywhere.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Piece {
    pub text: Arc<str>,
    pub look: Look,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Look {
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strike: bool,
    pub code: bool,
    pub color: Option<Color>,
    pub background: Option<Color>,
    pub link: Option<Arc<str>>,
}

impl Look {
    pub fn is_plain(&self) -> bool {
        *self == Self::default()
    }

    /// Adds or removes what a name such as "b" or "red_background" stands for.
    /// `false` if there is no such name.
    pub(crate) fn set(&mut self, name: &str, on: bool) -> bool {
        let name = name.trim().to_lowercase();
        let (color, is_background) = match name.strip_suffix("_background") {
            Some(color) => (color, true),
            None => (name.as_str(), false),
        };
        match color {
            "b" | "bold" => self.bold = on,
            "i" | "italic" | "italics" => self.italic = on,
            "u" | "underline" => self.underline = on,
            "s" | "strikethrough" => self.strike = on,
            "c" | "code" => self.code = on,
            "default" => {
                self.color = None;
                self.background = None;
            }
            _ => {
                let color = if color == "gray" { "grey" } else { color };
                let Some(color) = Color::ALL.into_iter().find(|one| one.name() == color) else {
                    return false;
                };
                let place = if is_background {
                    &mut self.background
                } else {
                    &mut self.color
                };
                if on {
                    *place = Some(color);
                } else if *place == Some(color) {
                    *place = None;
                }
            }
        }
        true
    }
}

pub(crate) fn plain(pieces: &[Piece]) -> String {
    pieces.iter().map(|piece| &*piece.text).collect()
}
