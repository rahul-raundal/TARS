//! Dragging the edges of columns, tables, pictures and web pages.

use gpui::{
    Context, CursorStyle, Div, MouseButton, MouseDownEvent, Pixels, Size, Window, div, prelude::*,
    px,
};
use tars_core::{BlockId, BlockKind, Crop, Embed, Table};

use super::{Editor, media::dragged_crop};

/// The narrowest that a column can be dragged to.
const NARROWEST_COLUMN: Pixels = px(60.);
/// In thousandths of the room there is.
const NARROWEST_PICTURE: f32 = 60.;

/// What is being resized, and how large it was.
#[derive(Debug, Clone)]
pub(super) enum Resizing {
    /// The edge after one of the columns.
    Columns {
        after: usize,
        widths: Vec<Pixels>,
    },
    /// The right edge of a table's column.
    Table {
        column: usize,
        widths: Vec<u32>,
        /// Pixels on screen for each one that is stored.
        scale: f32,
    },
    Picture {
        width: Pixels,
        room: Pixels,
        /// How far the width changes when the pointer moves right.
        step: f32,
    },
    Embed {
        height: u32,
        scale: f32,
    },
    /// A corner of the part of a picture that is kept.
    Crop {
        crop: Crop,
        on_left: bool,
        on_top: bool,
        shown: Size<Pixels>,
    },
}

/// The sizes to draw while an edge is dragged.
#[derive(Debug, Clone, PartialEq)]
pub(super) enum Resized {
    Shares(Vec<u32>),
    Table(Vec<u32>),
    Picture(u16),
    Embed(u32),
    Crop(Crop),
}

impl Resizing {
    fn moved(&self, by: gpui::Point<Pixels>) -> Resized {
        match self {
            Self::Columns { after, widths } => {
                let (left, right) = (widths[*after], widths[after + 1]);
                let least = NARROWEST_COLUMN.min(left).min(right);
                let by = by.x.clamp(least - left, right - least);
                let mut widths = widths.clone();
                widths[*after] = left + by;
                widths[after + 1] = right - by;
                Resized::Shares(
                    widths
                        .into_iter()
                        .map(|width| (f32::from(width) as u32).max(1))
                        .collect(),
                )
            }
            Self::Table {
                column,
                widths,
                scale,
            } => {
                let mut widths = widths.clone();
                let width = widths[*column] as f32 + f32::from(by.x) / scale;
                widths[*column] = (width.max(0.) as u32).clamp(Table::NARROWEST, Table::WIDEST);
                Resized::Table(widths)
            }
            Self::Picture { width, room, step } => {
                let width = (*width + by.x * *step) / *room * 1000.;
                Resized::Picture(width.clamp(NARROWEST_PICTURE, 1000.) as u16)
            }
            Self::Embed { height, scale } => {
                let height = *height as f32 + f32::from(by.y) / scale;
                Resized::Embed((height.max(0.) as u32).clamp(Embed::LOWEST, Embed::HIGHEST))
            }
            Self::Crop {
                crop,
                on_left,
                on_top,
                shown,
            } => Resized::Crop(dragged_crop(*crop, (*on_left, *on_top), *shown, by)),
        }
    }
}

impl Editor {
    fn resized(&self, block: BlockId) -> Option<&Resized> {
        let (resized, sizes) = self.resized.as_ref()?;
        (*resized == block).then_some(sizes)
    }

    pub(super) fn resized_shares(&self, block: BlockId) -> Option<&[u32]> {
        match self.resized(block)? {
            Resized::Shares(shares) => Some(shares),
            Resized::Table(_) | Resized::Picture(_) | Resized::Embed(_) | Resized::Crop(_) => None,
        }
    }

    pub(super) fn resized_table(&self, block: BlockId) -> Option<&Vec<u32>> {
        match self.resized(block)? {
            Resized::Table(widths) => Some(widths),
            Resized::Shares(_) | Resized::Picture(_) | Resized::Embed(_) | Resized::Crop(_) => None,
        }
    }

    pub(super) fn resized_picture(&self, block: BlockId) -> Option<u16> {
        match self.resized(block)? {
            Resized::Picture(width) => Some(*width),
            Resized::Shares(_) | Resized::Table(_) | Resized::Embed(_) | Resized::Crop(_) => None,
        }
    }

    pub(super) fn resized_embed(&self, block: BlockId) -> Option<u32> {
        match self.resized(block)? {
            Resized::Embed(height) => Some(*height),
            Resized::Shares(_) | Resized::Table(_) | Resized::Picture(_) | Resized::Crop(_) => None,
        }
    }

    /// Makes `edge` something that can be dragged to change a size.
    pub(super) fn resizes(
        &self,
        edge: Div,
        id: (&'static str, usize),
        block: BlockId,
        from: Resizing,
        cx: &Context<Self>,
    ) -> gpui::Stateful<Div> {
        let cursor = match from {
            Resizing::Embed { .. } => CursorStyle::ResizeUpDown,
            Resizing::Columns { .. } | Resizing::Table { .. } | Resizing::Picture { .. } => {
                CursorStyle::ResizeLeftRight
            }
            Resizing::Crop {
                on_left, on_top, ..
            } => {
                if on_left == on_top {
                    CursorStyle::ResizeUpLeftDownRight
                } else {
                    CursorStyle::ResizeUpRightDownLeft
                }
            }
        };
        edge.id(id).cursor(cursor).on_mouse_down(
            MouseButton::Left,
            cx.listener(move |this, event: &MouseDownEvent, _, cx| {
                cx.stop_propagation();
                if this.can_edit() {
                    this.start_resizing(block, from.clone(), event.position);
                }
            }),
        )
    }

    pub(super) fn resize_to(&mut self, block: BlockId, from: &Resizing, by: gpui::Point<Pixels>) {
        match from.moved(by) {
            Resized::Crop(crop) => self.cropping = Some((block, crop)),
            sizes => self.resized = Some((block, sizes)),
        }
        self.remeasure_block(block);
    }

    /// Keeps the new size, now that the button was let go.
    pub(super) fn finish_resizing(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some((id, resized)) = self.resized.take() else {
            return;
        };
        self.edit(window, cx, |document, selection| {
            let block = document.index_of(id)?;
            match resized {
                Resized::Shares(shares) => document.set_shares(block, &shares, selection),
                Resized::Table(widths) => document
                    .change_table(block, selection, |table| table.widths.clone_from(&widths)),
                Resized::Picture(width) => document.change_kind(block, selection, |kind| {
                    if let BlockKind::Media(media) = kind {
                        media.width = Some(width);
                    }
                }),
                Resized::Embed(height) => document.change_kind(block, selection, |kind| {
                    if let BlockKind::Embed(embed) = kind {
                        embed.height = height;
                    }
                }),
                // Kept once the user is done with the picture.
                Resized::Crop(_) => None,
            }
        });
        self.reveal = false;
    }
}

/// A bar that shows an edge can be dragged.
pub(super) fn edge_bar(editor: &Editor) -> Div {
    div()
        .rounded_full()
        .bg(editor.style.muted)
        .opacity(0.)
        .group_hover("edge", |bar| bar.opacity(0.6))
}

#[cfg(test)]
mod tests {
    use gpui::point;

    use super::*;

    #[test]
    fn columns_share_the_same_room_and_never_vanish() {
        let from = Resizing::Columns {
            after: 0,
            widths: vec![px(200.), px(100.), px(300.)],
        };
        let shares = |by| match from.moved(point(px(by), px(0.))) {
            Resized::Shares(shares) => shares,
            other => panic!("{other:?}"),
        };
        assert_eq!(shares(30.), [230, 70, 300]);
        assert_eq!(shares(500.), [240, 60, 300]);
        assert_eq!(shares(-500.), [60, 240, 300]);
    }

    #[test]
    fn sizes_stay_within_their_limits() {
        let picture = Resizing::Picture {
            width: px(300.),
            room: px(600.),
            step: 2.,
        };
        let width = |by| picture.moved(point(px(by), px(0.)));
        assert_eq!(width(60.), Resized::Picture(700));
        assert_eq!(width(900.), Resized::Picture(1000));
        assert_eq!(width(-900.), Resized::Picture(60));
        let embed = Resizing::Embed {
            height: 200,
            scale: 2.,
        };
        assert_eq!(embed.moved(point(px(0.), px(50.))), Resized::Embed(225));
        assert_eq!(embed.moved(point(px(0.), px(-900.))), Resized::Embed(120));
    }
}
