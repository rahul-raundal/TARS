//! Everything the user can change about a graph.

use serde::{Deserialize, Serialize};
use tars_core::{Color, FolderId};

/// Missing fields use their default, so older settings still load.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct GraphSettings {
    // Filters
    /// Shows only pages that this finds. Empty shows all.
    pub search: String,
    pub tags: bool,
    /// Shows pictures and other files.
    pub attachments: bool,
    /// Hides links to pages that don't exist.
    pub existing_only: bool,
    /// Shows pages without links.
    pub orphans: bool,
    /// Draws a line from a page to each page inside it.
    pub sub_pages: bool,
    /// Draws a line between rows of databases that are related.
    pub relations: bool,
    pub hidden_folders: Vec<FolderId>,
    /// The first group that finds a page gives it its colour.
    pub groups: Vec<Group>,

    // Display
    pub arrows: bool,
    /// Higher keeps names readable from further away.
    pub text_fade: f32,
    pub dot_size: f32,
    pub line_width: f32,

    // Forces
    pub center: f32,
    pub repel: f32,
    pub link: f32,
    pub distance: f32,

    /// Only used by the graph around one page.
    pub around: Around,
}

/// Pages that a search finds get a colour.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Group {
    pub search: String,
    pub color: Color,
}

/// How much to show around one page.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Around {
    /// How many links away a page can be.
    pub depth: u8,
    pub incoming: bool,
    pub outgoing: bool,
    /// Lines between the pages around the middle one.
    pub neighbors: bool,
}

impl Default for GraphSettings {
    fn default() -> Self {
        Self {
            search: String::new(),
            tags: false,
            attachments: false,
            existing_only: false,
            orphans: true,
            sub_pages: true,
            relations: true,
            hidden_folders: Vec::new(),
            groups: Vec::new(),
            arrows: false,
            text_fade: 0.,
            dot_size: 1.,
            line_width: 1.,
            center: 0.5,
            repel: 10.,
            link: 1.,
            distance: 100.,
            around: Around::default(),
        }
    }
}

impl Default for Around {
    fn default() -> Self {
        Self {
            depth: 1,
            incoming: true,
            outgoing: true,
            neighbors: false,
        }
    }
}

impl GraphSettings {
    /// Whether both settings show the same dots and lines, apart from what the
    /// searches find.
    pub fn shows_same(&self, other: &Self) -> bool {
        let of = |settings: &Self| Self {
            arrows: false,
            text_fade: 0.,
            dot_size: 0.,
            line_width: 0.,
            center: 0.,
            repel: 0.,
            link: 0.,
            distance: 0.,
            ..settings.clone()
        };
        of(self) == of(other)
    }
}
